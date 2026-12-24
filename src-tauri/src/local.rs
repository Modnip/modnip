//! A small read-only service on this PC for Modnip's browser extension, so mod pages can
//! show "Installed" or "Update available". It only listens on 127.0.0.1, only answers the
//! browser extension (by its Origin), and can't change anything: installing still goes
//! through modnip:// links and Modnip's own window.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

pub const PORT: u16 = 47683;
const MAX_BODY: usize = 256 * 1024;
const MAX_URLS: usize = 300;

/// Latest known update state of each mod, by game and mod name: (update available, latest version).
fn updates() -> &'static Mutex<HashMap<(String, String), (bool, String)>> {
    static U: OnceLock<Mutex<HashMap<(String, String), (bool, String)>>> = OnceLock::new();
    U.get_or_init(Default::default)
}

/// Remember what an update check found, for the extension's badges.
pub fn remember_updates(key: &str, mods: &[crate::modinfo::ModSiteInfo]) {
    let mut u = updates().lock().unwrap();
    for m in mods {
        u.insert((key.to_string(), m.mod_name.clone()), (m.update, m.latest_version.clone()));
    }
}

pub fn update_of(key: &str, name: &str) -> Option<(bool, String)> {
    updates().lock().unwrap().get(&(key.to_string(), name.to_string())).cloned()
}

type Lookup = dyn Fn(&[String]) -> serde_json::Value + Send + Sync;
type Games = dyn Fn() -> serde_json::Value + Send + Sync;

/// Start the service in the background. Does nothing if the port is taken (another copy of Modnip).
pub fn start(version: &'static str, lookup: Arc<Lookup>, games: Arc<Games>) {
    let listener = match TcpListener::bind(("127.0.0.1", PORT)) {
        Ok(l) => l,
        Err(e) => {
            crate::applog::info("extension", &format!("Not answering the browser extension: port {PORT} is busy ({e})."));
            return;
        }
    };
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (lookup, games) = (lookup.clone(), games.clone());
            std::thread::spawn(move || {
                let _ = handle(stream, version, &*lookup, &*games);
            });
        }
    });
}

/// The Origin is allowed: only browser extensions.
pub fn allowed_origin(origin: &str) -> bool {
    origin.starts_with("chrome-extension://") || origin.starts_with("moz-extension://")
}

/// The Host header names this service (guards against DNS rebinding).
pub fn allowed_host(host: &str) -> bool {
    host == format!("127.0.0.1:{PORT}") || host == format!("localhost:{PORT}")
}

struct Request {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if buf.len() > 16 * 1024 {
            return None;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split_whitespace();
    let method = first.next()?.to_string();
    let path = first.next()?.to_string();
    let headers: HashMap<String, String> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let len: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    if len > MAX_BODY {
        return None;
    }
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < len {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(len);
    Some(Request { method, path, headers, body })
}

fn respond(stream: &mut TcpStream, status: &str, origin: Option<&str>, body: &str) {
    let cors = origin
        .map(|o| format!("Access-Control-Allow-Origin: {o}\r\nAccess-Control-Allow-Methods: GET, POST\r\nAccess-Control-Allow-Headers: Content-Type\r\nVary: Origin\r\n"))
        .unwrap_or_default();
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\n{cors}Connection: close\r\n\r\n{body}",
        body.len()
    );
}

fn handle(mut stream: TcpStream, version: &str, lookup: &Lookup, games: &Games) -> Option<()> {
    let req = read_request(&mut stream)?;
    let host = req.headers.get("host").map(String::as_str).unwrap_or("");
    let origin = req.headers.get("origin").map(String::as_str).unwrap_or("");
    if !allowed_host(host) || !allowed_origin(origin) {
        respond(&mut stream, "403 Forbidden", None, r#"{"error":"forbidden"}"#);
        return Some(());
    }
    let o = Some(origin);
    match (req.method.as_str(), req.path.as_str()) {
        ("OPTIONS", _) => respond(&mut stream, "204 No Content", o, ""),
        ("GET" | "POST", "/v1/games") => respond(&mut stream, "200 OK", o, &games().to_string()),
        ("GET", "/v1/ping") => respond(&mut stream, "200 OK", o, &serde_json::json!({ "app": "Modnip", "version": version }).to_string()),
        ("POST", "/v1/lookup") => {
            let urls: Vec<String> = serde_json::from_slice::<serde_json::Value>(&req.body)
                .ok()
                .and_then(|v| v.get("urls").cloned())
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default();
            let urls: Vec<String> = urls.into_iter().take(MAX_URLS).filter(|u| u.len() < 2048).collect();
            respond(&mut stream, "200 OK", o, &lookup(&urls).to_string());
        }
        _ => respond(&mut stream, "404 Not Found", o, r#"{"error":"not found"}"#),
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_extensions_and_this_host_are_answered() {
        assert!(allowed_origin("chrome-extension://abcdef"));
        assert!(allowed_origin("moz-extension://1234"));
        assert!(!allowed_origin("https://www.nexusmods.com"));
        assert!(!allowed_origin(""));
        assert!(allowed_host("127.0.0.1:47683"));
        assert!(allowed_host("localhost:47683"));
        assert!(!allowed_host("evil.example:47683"));
    }
}
