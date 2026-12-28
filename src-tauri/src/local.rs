//! A small read-only service on this PC for Modnip's browser extension, so mod pages can
//! show "Installed" or "Update available". It only listens on 127.0.0.1, only answers the
//! browser extension (by its Origin), and can't change anything: installing still goes
//! through modnip:// links and Modnip's own window.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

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

/// The extension version this copy of Modnip was built with (the newest it knows of).
pub fn extension_latest() -> String {
    serde_json::from_str::<serde_json::Value>(include_str!("../../extension/manifest.json"))
        .ok()
        .and_then(|m| m.get("version").and_then(|v| v.as_str()).map(str::to_string))
        .unwrap_or_default()
}

static ENABLED: AtomicBool = AtomicBool::new(true);
static LISTENING: AtomicBool = AtomicBool::new(false);
static SERVICE: OnceLock<(&'static str, Arc<Lookup>, Arc<Games>)> = OnceLock::new();
/// The extension's version and when Modnip last heard from it.
static SEEN: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// What Settings shows: whether the service is on and listening, and the extension's last visit.
pub struct Status {
    pub enabled: bool,
    pub listening: bool,
    pub seen: Option<(String, u64)>,
}

pub fn status() -> Status {
    Status {
        enabled: ENABLED.load(Ordering::SeqCst),
        listening: LISTENING.load(Ordering::SeqCst),
        seen: SEEN.lock().unwrap().as_ref().map(|(v, at)| (v.clone(), at.elapsed().as_secs())),
    }
}

/// Turn the service on or off. Turning it on starts it if Modnip started with it off.
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::SeqCst);
    if on && !LISTENING.load(Ordering::SeqCst) {
        if let Some((version, lookup, games)) = SERVICE.get() {
            listen(version, lookup.clone(), games.clone());
        }
    }
}

/// Set up the service. It starts now unless it's turned off in Settings.
pub fn start(version: &'static str, lookup: Arc<Lookup>, games: Arc<Games>, enabled: bool) {
    ENABLED.store(enabled, Ordering::SeqCst);
    let _ = SERVICE.set((version, lookup.clone(), games.clone()));
    if enabled {
        listen(version, lookup, games);
    }
}

/// Listen in the background. Does nothing if the port is taken (another copy of Modnip).
fn listen(version: &'static str, lookup: Arc<Lookup>, games: Arc<Games>) {
    if LISTENING.swap(true, Ordering::SeqCst) {
        return;
    }
    let listener = match TcpListener::bind(("127.0.0.1", PORT)) {
        Ok(l) => l,
        Err(e) => {
            crate::applog::info("extension", &format!("Not answering the browser extension: port {PORT} is busy ({e})."));
            LISTENING.store(false, Ordering::SeqCst);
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

/// The browser extension is asking. Browsers leave the Origin out of an extension's own GET
/// requests, so the status check (which says nothing about mods) may go by the extension's own
/// header instead: a web page can't send that one without its Origin being checked first.
fn from_extension(method: &str, path: &str, headers: &HashMap<String, String>) -> bool {
    match headers.get("origin") {
        Some(origin) => allowed_origin(origin),
        None => method == "GET" && path == "/v1/ping" && headers.contains_key("x-modnip-extension"),
    }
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
        .map(|o| format!("Access-Control-Allow-Origin: {o}\r\nAccess-Control-Allow-Methods: GET, POST\r\nAccess-Control-Allow-Headers: Content-Type, X-Modnip-Extension\r\nVary: Origin\r\n"))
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
    if !allowed_host(host) || !from_extension(&req.method, &req.path, &req.headers) {
        respond(&mut stream, "403 Forbidden", None, r#"{"error":"forbidden"}"#);
        return Some(());
    }
    let o = req.headers.get("origin").map(String::as_str);
    if !ENABLED.load(Ordering::SeqCst) {
        respond(&mut stream, "403 Forbidden", o, r#"{"error":"off"}"#);
        return Some(());
    }
    if let Some(v) = req.headers.get("x-modnip-extension").filter(|v| v.len() < 32) {
        *SEEN.lock().unwrap() = Some((v.clone(), Instant::now()));
    }
    match (req.method.as_str(), req.path.as_str()) {
        ("OPTIONS", _) => respond(&mut stream, "204 No Content", o, ""),
        ("GET" | "POST", "/v1/games") => respond(&mut stream, "200 OK", o, &games().to_string()),
        ("GET" | "POST", "/v1/ping") => respond(&mut stream, "200 OK", o, &serde_json::json!({ "app": "Modnip", "version": version, "extensionLatest": extension_latest() }).to_string()),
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

    #[test]
    fn the_status_check_works_without_an_origin() {
        let headers = |list: &[(&str, &str)]| list.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<HashMap<_, _>>();
        let hello = headers(&[("x-modnip-extension", "0.4.3")]);
        assert!(from_extension("GET", "/v1/ping", &hello));
        // Only the status check, and only with the extension's header.
        assert!(!from_extension("POST", "/v1/lookup", &hello));
        assert!(!from_extension("GET", "/v1/games", &hello));
        assert!(!from_extension("GET", "/v1/ping", &headers(&[])));
        // A web page is refused whatever headers it sends.
        assert!(!from_extension("GET", "/v1/ping", &headers(&[("origin", "https://evil.example"), ("x-modnip-extension", "0.4.3")])));
        assert!(from_extension("POST", "/v1/lookup", &headers(&[("origin", "chrome-extension://abcdef")])));
    }
}
