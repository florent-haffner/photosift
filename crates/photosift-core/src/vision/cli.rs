//! The Claude Code CLI, signed in with the user's Claude subscription.
//!
//! Each batch is one `claude -p` process speaking stream-json. No tools, no settings, no MCP, no session saved;
//! `ANTHROPIC_API_KEY` is removed so the subscription is always what pays.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::Stdio;

use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};

use super::*;
use crate::tools;

/// The `claude` command line, signed in with the user's subscription.
pub struct Cli;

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

impl Runner for Cli {
    fn classify(&self, batch: &[VisionItem], ask: &Ask) -> Result<(Vec<Verdict>, f64)> {
        let cli = cli_path().ok_or_else(|| anyhow!("Claude Code CLI not found"))?;
        let message = json!({"type": "user", "message": {"role": "user", "content": content(batch)?}, "parent_tool_use_id": null});
        let system = system(ask);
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

    fn status(&self) -> Value {
        auth_status()
    }
}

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
