//! Claude looks at the photos, the way the user chose in the settings ([`access`]): through the Claude Code CLI
//! signed in with their Claude subscription ([`Cli`]), or straight through the Anthropic API with their own key
//! ([`Api`]). [`Claude`] reads that choice at each batch, so changing it in the settings applies at once.
//!
//! Both send the same request: one user message holding the images (base64 JPEG, 640 px) and a one-line hint each,
//! the same system prompt, and a JSON schema the answer must follow.

mod access;
mod api;
mod cli;

pub use access::*;
pub use api::*;
pub use cli::*;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, bail};
use base64::Engine;
use image::RgbImage;
use serde::Serialize;
use serde_json::{Value, json};

use crate::config::CATEGORIES;
use crate::media;

fn vision_categories() -> Vec<&'static str> {
    CATEGORIES.iter().copied().filter(|c| !matches!(*c, "video" | "live_motion" | "junk")).collect()
}

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {"items": {"type": "array", "items": {
            "type": "object",
            "properties": {
                "id": {"type": "integer"},
                "category": {"type": "string", "enum": vision_categories()},
                "confidence": {"type": "number"},
                "reason": {"type": "string"},
                "caption": {"type": "string"},
            },
            "required": ["id", "category", "confidence", "reason", "caption"],
            "additionalProperties": false,
        }}},
        "required": ["items"],
        "additionalProperties": false,
    })
}

const SYSTEM: &str = "You sort a personal photo library. For every image you receive, pick exactly one category:

- photo: a genuine photo or video frame of the real world worth keeping (people, places, pets, food, events,
  objects, landscapes), even if imperfect. When in doubt between photo and anything else, prefer photo.
- screenshot: a capture of a phone, tablet or computer screen made by the device itself: flat pixels, status
  bars, app UI, chat threads, web pages, maps, games, tweets, error dialogs.
- screen_photo: a photo taken *with a camera of* a monitor, TV, laptop, phone or projector screen: moiré,
  glare, perspective, visible bezel or pixels, the room around the screen.
- blurry: so out of focus or motion-blurred that the subject cannot be made out. A soft background behind a
  sharp subject, artistic blur or a slightly soft but usable photo is NOT blurry.
- accidental: pocket shot, black or white frame, finger over the lens, floor or ceiling by mistake.
- duplicate: only use when the hint says it is a near-identical burst shot and this one is clearly worse.
- document: a paper worth archiving: ID card, passport, contract, certificate, prescription or medical paper,
  diploma, letter, a child's drawing or school report kept as a keepsake.
- ephemeral: a throw-away visual note: shop receipt, parking spot or floor number, timetable, price tag,
  product label, menu, slide or whiteboard snapped in a meeting, wifi password, delivery note.
- meme: meme, sticker, greeting card graphic, forwarded image with overlaid text, wallpaper, logo, clip art.

confidence: 0 to 1. reason: one short sentence a non-technical person understands, in {lang}.
caption: at most 8 words describing the image, in {lang}. Answer for every id you received, using that id.";

fn lang_name(lang: &str) -> &'static str {
    match lang {
        "fr" => "French",
        "de" => "German",
        "es" => "Spanish",
        "it" => "Italian",
        _ => "English",
    }
}

pub struct VisionItem {
    pub id: i64,
    pub image: RgbImage,
    pub hint: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Verdict {
    pub id: i64,
    pub category: String,
    pub confidence: f64,
    pub reason: String,
    pub caption: String,
}

/// Who answers a batch: the CLI, the API, or a stand-in in tests.
pub trait Runner: Send + Sync {
    /// The verdicts of a batch and what it cost, in US dollars.
    fn classify(&self, batch: &[VisionItem], ask: &Ask) -> Result<(Vec<Verdict>, f64)>;

    /// Whether it can answer now, and how (`ok`, `reason`, `subscription`, `method`).
    fn status(&self) -> Value;
}

/// Claude the way the settings say: the subscription, the API key, or nobody until the user has chosen.
pub struct Claude;

impl Runner for Claude {
    fn classify(&self, batch: &[VisionItem], ask: &Ask) -> Result<(Vec<Verdict>, f64)> {
        match Mode::load() {
            Mode::Subscription => Cli.classify(batch, ask),
            Mode::Api => Api::from_key_file()?.classify(batch, ask),
            Mode::Unset => bail!(NOT_CHOSEN),
        }
    }

    fn status(&self) -> Value {
        status()
    }
}

/// How Claude is reached right now, and whether it answers. Never fails.
pub fn status() -> Value {
    match Mode::load() {
        Mode::Subscription => auth_status(),
        Mode::Api => match Api::from_key_file() {
            Ok(api) => api.status(),
            Err(e) => json!({"ok": false, "method": "api", "subscription": false, "reason": e.to_string()}),
        },
        Mode::Unset => json!({"ok": false, "method": null, "subscription": false, "reason": NOT_CHOSEN}),
    }
}

/// What a cleanup asks for: the language of the explanations and the model (empty = the subscription's default,
/// or [`DEFAULT_MODEL`] through the API).
#[derive(Clone, Debug, Default)]
pub struct Ask {
    pub lang: String,
    pub model: String,
}

/// An image as Claude and the local vision model receive it: JPEG, 640 px at most, base64.
pub fn encode(img: &RgbImage) -> Result<String> {
    let small = media::shrink(img.clone(), 640);
    Ok(base64::engine::general_purpose::STANDARD.encode(media::jpeg_bytes(&small, 80)?))
}

fn system(ask: &Ask) -> String {
    SYSTEM.replace("{lang}", lang_name(&ask.lang))
}

/// The user message of a batch: each image after its id and hint, then the request.
fn content(batch: &[VisionItem]) -> Result<Vec<Value>> {
    let mut content = vec![];
    for item in batch {
        content.push(json!({"type": "text", "text": format!("id={} — {}", item.id, item.hint)}));
        content.push(json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": encode(&item.image)?}}));
    }
    content.push(json!({"type": "text", "text": format!("Classify these {} images.", batch.len())}));
    Ok(content)
}

fn verdicts_from(data: &Value, batch: &[VisionItem]) -> Vec<Verdict> {
    let wanted: Vec<i64> = batch.iter().map(|i| i.id).collect();
    let cats = vision_categories();
    data["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let id = v["id"].as_i64()?;
            let category = v["category"].as_str()?;
            (wanted.contains(&id) && cats.contains(&category)).then(|| Verdict {
                id,
                category: category.to_string(),
                confidence: v["confidence"].as_f64().unwrap_or(0.5).clamp(0.0, 1.0),
                reason: v["reason"].as_str().unwrap_or("").chars().take(300).collect(),
                caption: v["caption"].as_str().unwrap_or("").chars().take(120).collect(),
            })
        })
        .collect()
}

/// Called as each batch finishes, with its verdicts or the error.
pub type OnBatch<'a> = &'a (dyn Fn(&[VisionItem], Result<Vec<Verdict>, String>) + Sync);

/// Send `batches` with `concurrency` parallel requests; `on_batch` is called as each one finishes.
pub fn run(
    runner: &dyn Runner,
    ask: &Ask,
    batches: Vec<Vec<VisionItem>>,
    concurrency: usize,
    on_batch: OnBatch,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> (usize, f64) {
    let queue = Mutex::new(batches.into_iter());
    let calls = AtomicUsize::new(0);
    let cost = Mutex::new(0.0f64);
    let fatal = AtomicBool::new(false);
    std::thread::scope(|s| {
        for _ in 0..concurrency.max(1) {
            s.spawn(|| {
                loop {
                    let Some(batch) = queue.lock().unwrap().next() else { break };
                    if cancelled() || fatal.load(Ordering::Relaxed) {
                        on_batch(&batch, Err("stopped".into()));
                        continue;
                    }
                    let mut last = String::new();
                    let mut answer = None;
                    for attempt in 0..3u32 {
                        match runner.classify(&batch, ask) {
                            Ok((v, c)) => {
                                calls.fetch_add(1, Ordering::Relaxed);
                                *cost.lock().unwrap() += c;
                                answer = Some(v);
                                break;
                            }
                            Err(e) => {
                                last = e.to_string();
                                let lower = last.to_lowercase();
                                if lower.contains("login") || lower.contains("not found") || lower.contains("auth") {
                                    fatal.store(true, Ordering::Relaxed);
                                    break;
                                }
                                std::thread::sleep(Duration::from_millis(
                                    3000 * 2u64.pow(attempt) + fastrand::u64(0..2000),
                                ));
                            }
                        }
                    }
                    on_batch(&batch, answer.ok_or(last));
                }
            });
        }
    });
    let total = *cost.lock().unwrap();
    (calls.into_inner(), total)
}

/// Shared handle so tests can swap Claude for a stand-in.
pub type SharedRunner = Arc<dyn Runner>;
