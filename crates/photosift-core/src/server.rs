//! A small HTTP server on 127.0.0.1 that carries the API and the web interface to the app's window (or to a
//! browser with `photosift serve`).
//!
//! The API can read folders and move files, so it only answers this machine, and only a page opened with the
//! session key: a strict Host check (DNS rebinding), a SameSite=Strict cookie set from the key in the first URL
//! (other sites cannot send it), and a custom header on writes (cross-site requests cannot set it).

use std::collections::HashMap;
use std::sync::Arc;
use std::thread::JoinHandle;

use anyhow::{Result, anyhow};

use crate::api::{Api, Body, Request};

pub struct Running {
    pub url: String,
    pub port: u16,
    pub threads: Vec<JoinHandle<()>>,
}

pub fn new_key() -> String {
    (0..32).map(|_| format!("{:x}", fastrand::u8(..16))).collect()
}

fn cookie(req: &tiny_http::Request, name: &str) -> Option<String> {
    req.headers()
        .iter()
        .filter(|h| h.field.as_str().as_str().eq_ignore_ascii_case("cookie"))
        .flat_map(|h| h.value.as_str().split(';').map(str::trim).map(str::to_string).collect::<Vec<_>>())
        .find_map(|c| c.strip_prefix(&format!("{name}=")).map(str::to_string))
}

fn header(req: &tiny_http::Request, name: &str) -> Option<String> {
    req.headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str().to_string())
}

/// Serve on 127.0.0.1:`port` (0 = any free port). The page must first be opened as `url` (it carries the key).
pub fn serve(api: Arc<Api>, port: u16, key: String) -> Result<Running> {
    let server = Arc::new(tiny_http::Server::http(("127.0.0.1", port)).map_err(|e| anyhow!("{e}"))?);
    let port = server.server_addr().to_ip().map(|a| a.port()).ok_or_else(|| anyhow!("no port"))?;
    let hosts = [format!("127.0.0.1:{port}"), format!("localhost:{port}"), format!("[::1]:{port}")];
    let mut threads = vec![];
    for _ in 0..8 {
        let (server, api, key, hosts) = (server.clone(), api.clone(), key.clone(), hosts.clone());
        threads.push(std::thread::spawn(move || {
            while let Ok(req) = server.recv() {
                handle(&api, &key, &hosts, req);
            }
        }));
    }
    Ok(Running { url: format!("http://127.0.0.1:{port}/?k={key}"), port, threads })
}

fn handle(api: &Api, key: &str, hosts: &[String], mut req: tiny_http::Request) {
    let deny = |req: tiny_http::Request, code: u16, msg: &str| {
        let _ = req.respond(tiny_http::Response::from_string(msg).with_status_code(code));
    };
    if !header(&req, "Host").is_some_and(|h| hosts.contains(&h)) {
        return deny(req, 403, "forbidden host");
    }
    let url = req.url().to_string();
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    let query: HashMap<String, String> = form_urlencoded::parse(query.as_bytes()).into_owned().collect();
    let opened_with_key = query.get("k").is_some_and(|k| k == key);
    let has_cookie = cookie(&req, "ps_k").is_some_and(|c| c == key);
    let page = path == "/" || path == "/index.html" || path.starts_with("/assets/");
    if !has_cookie && !(page && (opened_with_key || path.starts_with("/assets/"))) {
        return deny(req, 403, "Open PhotoSift from its window (or the address printed by `photosift serve`).");
    }
    let method = req.method().as_str().to_uppercase();
    if !matches!(method.as_str(), "GET" | "HEAD") && header(&req, "X-PhotoSift").is_none() {
        return deny(req, 403, "missing X-PhotoSift header");
    }
    let mut body = vec![];
    let _ = req.as_reader().read_to_end(&mut body);
    let request = Request { method, path: path.to_string(), query, body };
    let resp = api.handle(&request);
    let mut headers = vec![
        tiny_http::Header::from_bytes("Content-Type", resp.content_type.as_bytes()).unwrap(),
        tiny_http::Header::from_bytes("X-Content-Type-Options", "nosniff").unwrap(),
        tiny_http::Header::from_bytes("Referrer-Policy", "no-referrer").unwrap(),
        tiny_http::Header::from_bytes("Cache-Control", if resp.cache { "private, max-age=86400" } else { "no-cache" })
            .unwrap(),
    ];
    if opened_with_key {
        let c = format!("ps_k={key}; Path=/; HttpOnly; SameSite=Strict");
        headers.push(tiny_http::Header::from_bytes("Set-Cookie", c.as_bytes()).unwrap());
    }
    let status = tiny_http::StatusCode(resp.status);
    let _ = match resp.body {
        Body::Bytes(b) => {
            let mut r = tiny_http::Response::from_data(b).with_status_code(status);
            for h in headers {
                r.add_header(h);
            }
            req.respond(r)
        }
        Body::File(p) => match std::fs::File::open(&p) {
            Ok(f) => {
                let mut r = tiny_http::Response::from_file(f).with_status_code(status);
                for h in headers {
                    r.add_header(h);
                }
                req.respond(r)
            }
            Err(_) => req.respond(tiny_http::Response::from_string("not found").with_status_code(404)),
        },
    };
}
