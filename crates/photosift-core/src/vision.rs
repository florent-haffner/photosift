//! Claude looks at the photos, through the Claude Code CLI signed in with the user's Claude subscription.
//!
//! Each batch is one `claude -p` process speaking stream-json: a single user message holding the images (base64
//! JPEG, 640 px) and a one-line hint each, and a JSON schema for the answer. No tools, no settings, no MCP, no
//! session saved; `ANTHROPIC_API_KEY` is removed so the subscription is always what pays.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use base64::Engine;
use image::RgbImage;
use serde::Serialize;
use serde_json::{Value, json};

use crate::config::CATEGORIES;
use crate::media;
use crate::tools;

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

fn cli_path() -> Option<PathBuf> {
    tools::find("claude")
}

/// Whether the Claude CLI is signed in, and how. Never fails.
pub fn auth_status() -> Value {
    let Some(cli) = cli_path() else {
        return json!({"ok": false, "reason": "Claude Code CLI not found", "cli": null});
    };
    let out = tools::command(&cli).args(["auth", "status"]).env_remove("ANTHROPIC_API_KEY").output();
    let data: Value = match out {
        Ok(o) => serde_json::from_slice(&o.stdout).unwrap_or_default(),
        Err(e) => return json!({"ok": false, "reason": format!("Could not read Claude status: {e}")}),
    };
    let ok = data["loggedIn"].as_bool().unwrap_or(false);
    json!({
        "ok": ok,
        "method": data["authMethod"],
        "subscription": data["authMethod"] == "claude.ai",
        "plan": data["subscriptionType"],
        "account": data["email"],
        "expires": data["loginExpiresAt"],
        "cli": cli.to_string_lossy(),
        "reason": if ok { "" } else { "Not signed in. Run `claude` in a terminal and sign in." },
    })
}

/// Who answers a batch: the real CLI, or a stand-in in tests.
pub trait Runner: Send + Sync {
    fn classify(&self, batch: &[VisionItem], ask: &Ask) -> Result<(Vec<Verdict>, f64)>;

    /// Whether it can answer now, and how (`ok`, `reason`, `subscription`, `method`).
    fn status(&self) -> Value {
        auth_status()
    }
}

/// What a cleanup asks for: the language of the explanations and the model (empty = the subscription's default).
#[derive(Clone, Debug, Default)]
pub struct Ask {
    pub lang: String,
    pub model: String,
}

/// The `claude` command line, signed in with the user's subscription.
pub struct Cli;

/// An image as Claude and the local vision model receive it: JPEG, 640 px at most, base64.
pub fn encode(img: &RgbImage) -> Result<String> {
    let small = media::shrink(img.clone(), 640);
    Ok(base64::engine::general_purpose::STANDARD.encode(media::jpeg_bytes(&small, 80)?))
}

/// Parse the stream-json lines the CLI prints and return the structured answer and its cost.
fn parse_result(stdout: &str) -> Result<(Value, f64)> {
    let mut last_error = String::new();
    for line in stdout.lines().rev() {
        let Ok(msg) = serde_json::from_str::<Value>(line) else { continue };
        if msg["type"] != "result" {
            continue;
        }
        let cost = msg["total_cost_usd"].as_f64().unwrap_or(0.0);
        let mut data = msg["structured_output"].clone();
        if data.is_null()
            && let Some(text) = msg["result"].as_str()
        {
            data = serde_json::from_str(text).unwrap_or(Value::Null);
        }
        if !data.is_null() {
            return Ok((data, cost));
        }
        last_error = msg["result"].as_str().or(msg["subtype"].as_str()).unwrap_or("error").to_string();
        break;
    }
    if last_error.is_empty() {
        last_error = "no result from Claude".into();
    }
    bail!(last_error)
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

impl Runner for Cli {
    fn classify(&self, batch: &[VisionItem], ask: &Ask) -> Result<(Vec<Verdict>, f64)> {
        let cli = cli_path().ok_or_else(|| anyhow!("Claude Code CLI not found"))?;
        let mut content = vec![];
        for item in batch {
            content.push(json!({"type": "text", "text": format!("id={} — {}", item.id, item.hint)}));
            content.push(json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": encode(&item.image)?}}));
        }
        content.push(json!({"type": "text", "text": format!("Classify these {} images.", batch.len())}));
        let message =
            json!({"type": "user", "message": {"role": "user", "content": content}, "parent_tool_use_id": null});
        let system = SYSTEM.replace("{lang}", lang_name(&ask.lang));
        let mut cmd = tools::command(&cli);
        cmd.args(["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose"])
            .args(["--setting-sources", "", "--tools", "", "--strict-mcp-config", "--no-session-persistence"])
            .args(["--max-turns", "3", "--system-prompt", &system, "--json-schema", &schema().to_string()]);
        if !ask.model.is_empty() {
            cmd.args(["--model", &ask.model]);
        }
        let mut child = cmd
            .env_remove("ANTHROPIC_API_KEY")
            .current_dir(std::env::temp_dir())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        {
            let mut stdin = child.stdin.take().ok_or_else(|| anyhow!("no stdin"))?;
            writeln!(stdin, "{message}")?;
        }
        let stdout = child.stdout.take().ok_or_else(|| anyhow!("no stdout"))?;
        let mut text = String::new();
        for line in BufReader::new(stdout).lines() {
            let line = line?;
            let done = line.contains("\"type\":\"result\"");
            text.push_str(&line);
            text.push('\n');
            if done {
                break;
            }
        }
        let output = child.wait_with_output()?;
        let (data, cost) = parse_result(&text).map_err(|e| {
            let err = String::from_utf8_lossy(&output.stderr);
            if err.trim().is_empty() { e } else { anyhow!("{e}: {}", err.trim().chars().take(300).collect::<String>()) }
        })?;
        Ok((verdicts_from(&data, batch), cost))
    }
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

/// Shared handle so tests can swap the CLI for a stand-in.
pub type SharedRunner = Arc<dyn Runner>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_cli_stream() {
        let out = r#"{"type":"system","subtype":"init"}
{"type":"assistant","message":{}}
{"type":"result","subtype":"success","is_error":false,"structured_output":{"items":[{"id":1,"category":"photo","confidence":1.5,"reason":"r","caption":"c"},{"id":9,"category":"photo","confidence":1,"reason":"","caption":""},{"id":2,"category":"nope","confidence":1,"reason":"","caption":""}]},"total_cost_usd":0.01}"#;
        let (data, cost) = parse_result(out).unwrap();
        assert_eq!(cost, 0.01);
        let batch = vec![
            VisionItem { id: 1, image: RgbImage::new(1, 1), hint: String::new() },
            VisionItem { id: 2, image: RgbImage::new(1, 1), hint: String::new() },
        ];
        let v = verdicts_from(&data, &batch);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].confidence, 1.0);
        let err = parse_result(r#"{"type":"result","subtype":"error_max_turns","result":"Please run /login"}"#);
        assert!(err.unwrap_err().to_string().contains("login"));
    }
}
