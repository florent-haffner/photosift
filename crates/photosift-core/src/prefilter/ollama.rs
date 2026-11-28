//! Level 2: a local vision-language model through Ollama.

use std::time::Duration;

use image::RgbImage;
use serde_json::{Value, json};

use super::*;

pub const OLLAMA: &str = "http://localhost:11434";

const VLM_PROMPT: &str = "Classify this image from a personal photo library. Answer with exactly one word among: \
photo, screenshot, screen_photo, document, ephemeral, meme, other. \
photo = a real photo of the world; screenshot = a capture made by a phone or computer; \
screen_photo = a camera photo of a monitor, TV or phone screen; document = ID, contract, letter worth keeping; \
ephemeral = receipt, label, parking spot, timetable; meme = meme, sticker, illustration; \
other = blurry, black, accidental or anything else.";

pub fn ollama_models(host: &str) -> Vec<String> {
    let host = std::env::var("OLLAMA_HOST").ok().filter(|h| h.starts_with("http")).unwrap_or_else(|| host.to_string());
    let Ok(resp) = ureq::get(&format!("{host}/api/tags")).timeout(Duration::from_secs(2)).call() else {
        return vec![];
    };
    let data: Value = resp.into_json().unwrap_or_default();
    data["models"].as_array().into_iter().flatten().filter_map(|m| m["name"].as_str().map(str::to_string)).collect()
}

pub fn ask_vlm(img: &RgbImage, model: &str, host: &str) -> Option<String> {
    let body = json!({
        "model": model,
        "prompt": VLM_PROMPT,
        "images": [crate::vision::encode(img).ok()?],
        "stream": false,
        "think": false,
        "options": {"temperature": 0},
    });
    let resp = ureq::post(&format!("{host}/api/generate")).timeout(Duration::from_secs(300)).send_json(body).ok()?;
    let data: Value = resp.into_json().ok()?;
    let text = data["response"].as_str()?.trim().to_lowercase();
    let word: String = text.split_whitespace().next()?.trim_matches(|c: char| ".,:;\"'`*".contains(c)).to_string();
    HEAD_CLASSES.contains(&word.as_str()).then_some(word)
}
