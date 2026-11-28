//! The Anthropic API, with the user's own key: one `POST /v1/messages` per batch, the answer constrained by the
//! same JSON schema as the CLI's (structured outputs). Billed per token on the key's Console account; the cost of
//! each batch is worked out from the tokens the API reports.

use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};

use super::*;

pub const API_URL: &str = "https://api.anthropic.com";
const API_VERSION: &str = "2026-10-21";
/// The model when the cleanup names none (the subscription picks its own through the CLI).
pub const DEFAULT_MODEL: &str = "claude-opus-5-5";
/// Room for the thinking and the verdicts of a large batch.
const MAX_TOKENS: u32 = 16_000;

pub struct Api {
    key: String,
    /// `https://api.anthropic.com`, or a local stand-in in tests.
    base: String,
}

/// The model id the API expects for what the user typed: the CLI's short names (`opus`, `sonnet`, `haiku`,
/// `fable`) become the current model of that family; anything else is sent as typed.
pub fn model_id(model: &str) -> String {
    match model.trim().to_ascii_lowercase().as_str() {
        "" | "opus" => DEFAULT_MODEL.into(),
        "sonnet" => "claude-sonnet-5-5".into(),
        "haiku" => "claude-haiku-5-5".into(),
        "fable" => "claude-fable-5-2".into(),
        _ => model.trim().into(),
    }
}

/// US dollars per million input and output tokens, for the models PhotoSift knows.
fn price(model: &str) -> Option<(f64, f64)> {
    Some(match model {
        "claude-fable-5-2" => (8.0, 40.0),
        "claude-opus-5-5" => (4.0, 20.0),
        "claude-sonnet-5-5" | "claude-sonnet-5" => (2.0, 10.0),
        "claude-haiku-5-5" => (0.10, 0.50),
        _ => return None,
    })
}

/// What a request cost, from the `usage` of its answer (0 for a model without a known price).
fn cost(model: &str, usage: &Value) -> f64 {
    let Some((input, output)) = price(model) else { return 0.0 };
    let n = |k: &str| usage[k].as_f64().unwrap_or(0.0);
    let read = n("input_tokens") + n("cache_creation_input_tokens") * 1.25 + n("cache_read_input_tokens") * 0.1;
    (read * input + n("output_tokens") * output) / 1e6
}

/// The structured answer of a message: the JSON of its text block.
fn answer(message: &Value) -> Result<Value> {
    match message["stop_reason"].as_str() {
        Some("refusal") => bail!("Claude declined to look at this batch"),
        Some("max_tokens") => bail!("Claude's answer was cut short"),
        _ => {}
    }
    let text = message["content"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|b| b["type"] == "text")
        .and_then(|b| b["text"].as_str())
        .ok_or_else(|| anyhow!("no result from Claude"))?;
    serde_json::from_str(text).map_err(|e| anyhow!("unreadable answer from Claude: {e}"))
}

/// An error answer, short and readable: `authentication_error: invalid x-api-key` (the batch loop stops at the
/// first one that mentions authentication).
fn api_error(e: ureq::Error) -> anyhow::Error {
    match e {
        ureq::Error::Status(code, resp) => {
            let body: Value = resp.into_string().ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
            let kind = body["error"]["type"].as_str().unwrap_or("error");
            let msg: String = body["error"]["message"].as_str().unwrap_or("").chars().take(200).collect();
            anyhow!("Anthropic API {code} {kind}: {msg}")
        }
        other => anyhow!("Anthropic API unreachable: {other}"),
    }
}

impl Api {
    pub fn new(key: impl Into<String>, base: impl Into<String>) -> Self {
        Self { key: key.into(), base: base.into().trim_end_matches('/').to_string() }
    }

    /// With the key saved in the settings.
    pub fn from_key_file() -> Result<Self> {
        load_key().map(|k| Self::new(k, API_URL)).ok_or_else(|| anyhow!(NO_KEY))
    }

    fn request(&self, method: &str, path: &str, timeout: Duration) -> ureq::Request {
        ureq::AgentBuilder::new()
            .timeout(timeout)
            .user_agent(&format!("PhotoSift/{}", crate::VERSION))
            .build()
            .request(method, &format!("{}{path}", self.base))
            .set("x-api-key", &self.key)
            .set("anthropic-version", API_VERSION)
    }
}

impl Runner for Api {
    fn classify(&self, batch: &[VisionItem], ask: &Ask) -> Result<(Vec<Verdict>, f64)> {
        let model = model_id(&ask.model);
        let body = json!({
            "model": model,
            "max_tokens": MAX_TOKENS,
            "system": system(ask),
            "messages": [{"role": "user", "content": content(batch)?}],
            "output_config": {"format": {"type": "json_schema", "schema": schema()}},
        });
        let message: Value = self
            .request("POST", "/v1/messages", Duration::from_secs(600))
            .send_json(body)
            .map_err(api_error)?
            .into_json()?;
        let data = answer(&message)?;
        Ok((verdicts_from(&data, batch), cost(&model, &message["usage"])))
    }

    /// Whether the key is accepted: one request listing a model, which costs nothing.
    fn status(&self) -> Value {
        let base = json!({"method": "api", "subscription": false, "account": masked(&self.key)});
        let checked = self.request("GET", "/v1/models?limit=1", Duration::from_secs(10)).call();
        let (ok, reason) = match checked {
            Ok(_) => (true, String::new()),
            Err(ureq::Error::Status(401 | 403, _)) => (false, "The API key was refused".to_string()),
            Err(e) => (false, api_error(e).to_string()),
        };
        let mut s = base;
        s["ok"] = json!(ok);
        s["reason"] = json!(reason);
        s
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    use super::*;

    /// A one-request HTTP server: answers `status` and `body`, and hands back the request it received.
    fn serve(status: u16, body: Value) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut head, mut len) = (String::new(), 0usize);
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap();
                }
                head.push_str(&line);
                if line == "\r\n" {
                    break;
                }
            }
            let mut req = vec![0; len];
            reader.read_exact(&mut req).unwrap();
            let body = body.to_string();
            let mut out = stream;
            write!(
                out,
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            head + &String::from_utf8(req).unwrap()
        });
        (url, handle)
    }

    fn batch() -> Vec<VisionItem> {
        vec![VisionItem { id: 7, image: RgbImage::new(8, 8), hint: "IMG_7.jpg".into() }]
    }

    #[test]
    fn a_batch_goes_to_the_messages_api() {
        let verdicts =
            json!({"items": [{"id": 7, "category": "screenshot", "confidence": 0.9, "reason": "r", "caption": "c"}]});
        let (url, server) = serve(
            200,
            json!({
                "type": "message", "stop_reason": "end_turn",
                "content": [{"type": "thinking", "thinking": ""}, {"type": "text", "text": verdicts.to_string()}],
                "usage": {"input_tokens": 100_000, "output_tokens": 10_000},
            }),
        );
        let api = Api::new("sk-ant-test-key-0000", url);
        let (v, cost) = api.classify(&batch(), &Ask { lang: "fr".into(), model: "sonnet".into() }).unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].category, "screenshot");
        assert!((cost - 0.3).abs() < 1e-9, "{cost}"); // 0.1 M × $2 + 0.01 M × $10
        let req = server.join().unwrap();
        assert!(req.starts_with("POST /v1/messages "));
        assert!(req.to_ascii_lowercase().contains("x-api-key: sk-ant-test-key-0000"));
        assert!(req.contains(&format!("anthropic-version: {API_VERSION}")));
        let body: Value = serde_json::from_str(&req[req.find("\r\n\r\n").unwrap() + 4..]).unwrap();
        assert_eq!(body["model"], "claude-sonnet-5-5");
        assert_eq!(body["output_config"]["format"]["type"], "json_schema");
        assert!(body["system"].as_str().unwrap().contains("French"));
        assert_eq!(body["messages"][0]["content"][1]["type"], "image");
    }

    #[test]
    fn refused_keys_and_refusals_are_errors() {
        let (url, server) = serve(
            401,
            json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}}),
        );
        let err = Api::new("sk-ant-bad", url).classify(&batch(), &Ask::default()).unwrap_err().to_string();
        assert!(err.contains("authentication_error"), "{err}");
        server.join().unwrap();

        let (url, server) = serve(401, json!({}));
        let s = Api::new("sk-ant-bad-key-0000", url).status();
        assert_eq!(s["ok"], false);
        assert_eq!(s["reason"], "The API key was refused");
        assert_eq!(s["account"], "sk-ant-…0000");
        assert!(server.join().unwrap().starts_with("GET /v1/models?limit=1 "));

        assert!(answer(&json!({"stop_reason": "refusal", "content": []})).is_err());
        assert_eq!(model_id(""), DEFAULT_MODEL);
        assert_eq!(model_id("claude-haiku-4-5"), "claude-haiku-4-5");
        assert_eq!(cost("unknown-model", &json!({"input_tokens": 1000})), 0.0);
    }
}
