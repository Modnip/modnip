//! Sending mods between PCs in a mod session.
//!
//! A mod travels as a "pack": a short list of its files, then their contents. It goes straight from
//! the host's PC to a friend's over an encrypted iroh connection (through a relay, which can't read
//! it, when the two PCs can't reach each other), or through a temporary copy on modnip.app.
//! Settings files are never sent: they can hold passwords and paths, and mods make their own.
//!
//! The host only answers PCs whose key modnip.app lists for this session, and a friend only keeps
//! what has the hash the session names.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, presets};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, RelayUrl, TransportAddr};
use tokio::io::AsyncReadExt;
use tokio::time::timeout;

use crate::{applog, session};

const ALPN: &[u8] = b"modnip/session-files/1";
const CHUNK: usize = 256 * 1024;
const MAX_FILES: usize = 50_000;
const MAX_LIST: usize = 16 * 1024 * 1024;
/// No mod is this big; a wrong size would only fill the disk.
const MAX_SIZE: u64 = 200 * 1024 * 1024 * 1024;
/// How long to wait for the other side before giving up.
const STALLED: Duration = Duration::from_secs(60);

/// A mod's folder and, for Minecraft, its files for one version.
pub type Files = (PathBuf, Option<Vec<PathBuf>>);

fn plain(e: impl std::fmt::Display) -> String { e.to_string() }

// Packs

/// A mod ready to be sent.
pub struct Pack {
    /// What hasn't been sent yet of the list, or of a file that was read.
    waiting: Vec<u8>,
    files: std::vec::IntoIter<(PathBuf, u64)>,
    open: Option<(tokio::fs::File, u64)>,
    pub size: u64,
}

impl Pack {
    /// List a mod's files. This reads the disk, so do it away from the window's thread.
    pub fn of((dir, files): &Files) -> io::Result<Pack> {
        let paths: Vec<(String, PathBuf)> = match files {
            Some(f) => f.iter().map(|p| (p.file_name().unwrap_or_default().to_string_lossy().to_string(), p.clone())).collect(),
            None => session::files_in(dir).into_iter().map(|p| {
                let parts: Vec<String> = p.strip_prefix(dir).unwrap_or(&p).components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
                (parts.join("/"), p)
            }).collect(),
        };
        let mut list = Vec::with_capacity(paths.len());
        let mut files = Vec::with_capacity(paths.len());
        for (name, path) in paths {
            let size = fs::metadata(&path)?.len();
            list.push((name, size));
            files.push((path, size));
        }
        let list = serde_json::to_vec(&list)?;
        let mut waiting = (list.len() as u32).to_be_bytes().to_vec();
        waiting.extend(list);
        let size = waiting.len() as u64 + files.iter().map(|(_, s)| s).sum::<u64>();
        Ok(Pack { waiting, files: files.into_iter(), open: None, size })
    }

    /// The next bytes: exactly `n` of them, or fewer at the very end. Empty when it's all sent.
    pub async fn next(&mut self, n: usize) -> io::Result<Vec<u8>> {
        let mut out = std::mem::take(&mut self.waiting);
        while out.len() < n {
            match &mut self.open {
                Some((_, 0)) => self.open = None,
                Some((file, left)) => {
                    let at = out.len();
                    out.resize(at + (n - at).min(usize::try_from(*left).unwrap_or(usize::MAX)), 0);
                    // A file that got shorter since the list was made fails here, rather than shifting the rest.
                    file.read_exact(&mut out[at..]).await?;
                    *left -= (out.len() - at) as u64;
                }
                None => match self.files.next() {
                    Some((path, size)) => self.open = Some((tokio::fs::File::open(path).await?, size)),
                    None => break,
                },
            }
        }
        if out.len() > n { self.waiting = out.split_off(n); }
        Ok(out)
    }
}

/// Whether a file name from someone else's PC is safe to use here, on Windows too.
fn safe_path(name: &str) -> bool {
    let device = |part: &str| {
        let stem = part.split('.').next().unwrap_or_default().trim_end().to_uppercase();
        matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
            || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.chars().count() == 4)
    };
    !name.is_empty() && name.len() <= 1000 && name.split('/').all(|p| {
        !p.is_empty() && !p.starts_with('.') && !p.ends_with(['.', ' ']) && !device(p)
            && !p.chars().any(|c| c.is_control() || r#"<>:"\|?*"#.contains(c))
    })
}

/// A pack being received into an empty folder.
pub struct Unpack {
    dir: PathBuf,
    /// The list, until it's complete.
    head: Vec<u8>,
    files: Option<std::vec::IntoIter<(String, u64)>>,
    open: Option<(fs::File, u64)>,
}

impl Unpack {
    pub fn into(dir: &Path) -> io::Result<Unpack> {
        let _ = fs::remove_dir_all(dir);
        fs::create_dir_all(dir)?;
        Ok(Unpack { dir: dir.into(), head: Vec::new(), files: None, open: None })
    }

    pub fn add(&mut self, mut data: &[u8]) -> io::Result<()> {
        let odd = || io::Error::other("What arrived isn't a mod from Modnip.");
        if self.files.is_none() {
            self.head.extend(data);
            let Some(size) = self.head.first_chunk::<4>().map(|b| u32::from_be_bytes(*b) as usize) else { return Ok(()) };
            if size > MAX_LIST { return Err(odd()); }
            if self.head.len() < 4 + size { return Ok(()); }
            let list: Vec<(String, u64)> = serde_json::from_slice(&self.head[4..4 + size]).map_err(|_| odd())?;
            if list.is_empty() || list.len() > MAX_FILES || !list.iter().all(|(n, _)| safe_path(n)) { return Err(odd()); }
            self.files = Some(list.into_iter());
            let rest = self.head.split_off(4 + size);
            self.head.clear();
            self.open_next()?;
            return self.add(&rest);
        }
        while !data.is_empty() {
            let Some((file, left)) = &mut self.open else { return Err(odd()) };
            let n = data.len().min(usize::try_from(*left).unwrap_or(usize::MAX));
            file.write_all(&data[..n])?;
            *left -= n as u64;
            data = &data[n..];
            if *left == 0 { self.open_next()?; }
        }
        Ok(())
    }

    /// Open the next file that has something in it, making empty ones on the way.
    fn open_next(&mut self) -> io::Result<()> {
        self.open = None;
        while let Some((name, size)) = self.files.as_mut().and_then(Iterator::next) {
            let path = name.split('/').fold(self.dir.clone(), |p, part| p.join(part));
            if let Some(parent) = path.parent() { fs::create_dir_all(parent)?; }
            // Two names for one file is refused, also where capitals don't count.
            let file = fs::File::create_new(path)?;
            if size > 0 { self.open = Some((file, size)); break; }
        }
        Ok(())
    }

    pub fn finish(self) -> io::Result<()> {
        if self.files.is_none() || self.open.is_some() { return Err(io::Error::other("The mod didn't arrive whole.")); }
        Ok(())
    }
}

// The host's PC

/// What the host shares, by hash, and which PCs may ask.
#[derive(Default)]
struct Shared {
    session: String,
    token: String,
    files: HashMap<String, Files>,
    keys: HashSet<EndpointId>,
    /// PCs of people the host removed, so an answer from just before that can't let them in again.
    barred: HashSet<EndpointId>,
    /// When modnip.app was last asked about a PC that isn't known.
    asked: Option<Instant>,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);
/// Friends' open connections to this PC.
static OPEN: Mutex<Vec<Connection>> = Mutex::new(Vec::new());
static HOST: tokio::sync::Mutex<Option<Endpoint>> = tokio::sync::Mutex::const_new(None);
/// Tests run without a relay, so there the friend is told the host's address on this PC.
#[cfg(test)]
pub static ADDRESSES: Mutex<Vec<std::net::SocketAddr>> = Mutex::new(Vec::new());
/// Send as if over a slow connection, about 0.6 MB/s.
#[cfg(test)]
pub static SLOWLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

async fn endpoint(listen: bool) -> Result<Endpoint, String> {
    // No address lookup service: modnip.app introduces the PCs, so nothing else has to know them.
    Endpoint::builder(presets::Minimal)
        .relay_mode(if cfg!(test) { RelayMode::Disabled } else { RelayMode::Default })
        .alpns(if listen { vec![ALPN.to_vec()] } else { Vec::new() })
        .bind().await
        .map_err(|e| format!("Couldn't open a connection for sending mods: {e}"))
}

/// Say what's shared and who may have it. An empty list keeps the door shut.
pub fn share(session: &str, token: &str, files: HashMap<String, Files>, keys: &[String]) {
    let mut shared = SHARED.lock().unwrap();
    let (asked, barred) = shared.take().filter(|s| s.session == session).map(|s| (s.asked, s.barred)).unwrap_or_default();
    *shared = Some(Shared { session: session.into(), token: token.into(), files, keys: &parse_keys(keys) - &barred, barred, asked });
}

/// Someone was removed: only the PCs in `keys` may ask from now on, and the others stop getting
/// what's being sent.
pub fn shut_out(keys: &[String]) {
    let mut shared = SHARED.lock().unwrap();
    let Some(s) = shared.as_mut() else { return };
    let keys = parse_keys(keys);
    OPEN.lock().unwrap().retain(|c| {
        if keys.contains(&c.remote_id()) { return c.close_reason().is_none(); }
        s.barred.insert(c.remote_id());
        c.close(1u32.into(), b"not in this session");
        false
    });
    s.barred.extend(s.keys.difference(&keys));
    s.keys = keys;
}

fn parse_keys(keys: &[String]) -> HashSet<EndpointId> {
    keys.iter().filter_map(|k| EndpointId::from_str(k).ok()).collect()
}

/// What's shared under this hash.
pub fn shared_files(hash: &str) -> Option<Files> {
    SHARED.lock().unwrap().as_ref()?.files.get(hash).cloned()
}

/// Let friends connect to this PC. Returns its key and the relay it can be reached through (empty
/// while there's no connection to one).
pub async fn open() -> Result<(String, String), String> {
    let mut host = HOST.lock().await;
    if host.is_none() {
        let ep = endpoint(true).await?;
        tauri::async_runtime::spawn(answer(ep.clone()));
        #[cfg(test)]
        { *ADDRESSES.lock().unwrap() = ep.bound_sockets().into_iter().filter(|a| a.is_ipv4()).map(|a| ([127, 0, 0, 1], a.port()).into()).collect(); }
        let _ = timeout(Duration::from_secs(if cfg!(test) { 0 } else { 10 }), ep.online()).await;
        *host = Some(ep);
    }
    let ep = host.as_ref().unwrap();
    Ok((ep.id().to_string(), ep.addr().relay_urls().next().map(ToString::to_string).unwrap_or_default()))
}

/// Stop sharing and close every connection.
pub async fn close() {
    *SHARED.lock().unwrap() = None;
    if let Some(ep) = HOST.lock().await.take() { ep.close().await; }
}

async fn answer(ep: Endpoint) {
    while let Some(incoming) = ep.accept().await {
        tauri::async_runtime::spawn(async move {
            let Ok(Ok(conn)) = timeout(STALLED, async { incoming.await }).await else { return };
            if !allowed(conn.remote_id()).await {
                conn.close(1u32.into(), b"not in this session");
                return;
            }
            {
                let mut open = OPEN.lock().unwrap();
                open.retain(|c| c.close_reason().is_none());
                open.push(conn.clone());
            }
            // One stream for each mod, until the friend is done.
            while let Ok(streams) = conn.accept_bi().await {
                if !allowed(conn.remote_id()).await { conn.close(1u32.into(), b"not in this session"); return; }
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = send(streams).await { applog::info("session", &format!("Sending a mod stopped: {e}")); }
                });
            }
        });
    }
}

/// Whether this PC belongs to someone in the session. A friend who just joined isn't known yet, so
/// modnip.app is asked once more, at most every two seconds.
async fn allowed(key: EndpointId) -> bool {
    let (session, token) = {
        let mut shared = SHARED.lock().unwrap();
        let Some(s) = shared.as_mut() else { return false };
        if s.keys.contains(&key) { return true; }
        if s.asked.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) { return false; }
        s.asked = Some(Instant::now());
        (s.session.clone(), s.token.clone())
    };
    let Ok(r) = session::ask(&token, &format!("/{session}"), None).await else { return false };
    let mut shared = SHARED.lock().unwrap();
    let Some(s) = shared.as_mut().filter(|s| s.session == session) else { return false };
    s.keys = &parse_keys(&r.keys) - &s.barred;
    s.keys.contains(&key)
}

async fn send((mut to, mut from): (iroh::endpoint::SendStream, iroh::endpoint::RecvStream)) -> Result<(), String> {
    let hash = timeout(STALLED, from.read_to_end(64)).await.map_err(plain)?.map_err(plain)?;
    let files = shared_files(&String::from_utf8_lossy(&hash));
    let pack = match files {
        Some(f) => tauri::async_runtime::spawn_blocking(move || Pack::of(&f)).await.map_err(plain)?.ok(),
        None => None,
    };
    // No size means it isn't shared (any more).
    let Some(mut pack) = pack else { let _ = to.finish(); return Ok(()); };
    to.write_all(&pack.size.to_be_bytes()).await.map_err(plain)?;
    loop {
        let bytes = pack.next(CHUNK).await.map_err(plain)?;
        if bytes.is_empty() { break; }
        #[cfg(test)]
        if SLOWLY.load(std::sync::atomic::Ordering::SeqCst) { tokio::time::sleep(Duration::from_millis(400)).await; }
        timeout(STALLED, to.write_all(&bytes)).await.map_err(|_| "the other PC stopped answering")?.map_err(plain)?;
    }
    to.finish().map_err(plain)
}

// A friend's PC

/// Whether a mod is coming in too slowly from the host's PC: under 1 MB/s after 20 seconds, with
/// more than a minute to go.
pub fn too_slow(done: u64, size: u64, took: Duration) -> bool {
    let speed = done as f64 / took.as_secs_f64().max(0.001);
    took >= Duration::from_secs(20) && speed < 1_000_000.0 && size.saturating_sub(done) as f64 > speed * 60.0
}

/// A friend's side, for one sync.
pub struct Friend {
    ep: Endpoint,
    conn: Option<Connection>,
    /// Why the host's PC couldn't be reached, so a sync doesn't wait for it again with every mod.
    unreachable: Option<String>,
}

impl Friend {
    pub async fn new() -> Result<Friend, String> { Ok(Friend { ep: endpoint(false).await?, conn: None, unreachable: None }) }

    pub fn key(&self) -> String { self.ep.id().to_string() }

    async fn connect(&mut self, key: &str, relay: &str) -> Result<Connection, String> {
        if let Some(c) = self.conn.as_ref().filter(|c| c.close_reason().is_none()) { return Ok(c.clone()); }
        if let Some(why) = &self.unreachable { return Err(why.clone()); }
        let conn = self.reach(key, relay).await;
        self.unreachable = conn.as_ref().err().cloned();
        conn
    }

    async fn reach(&mut self, key: &str, relay: &str) -> Result<Connection, String> {
        let id = EndpointId::from_str(key).map_err(|_| "The host's PC can't be reached.")?;
        let mut ways: Vec<TransportAddr> = RelayUrl::from_str(relay).ok().map(TransportAddr::Relay).into_iter().collect();
        #[cfg(test)]
        ways.extend(ADDRESSES.lock().unwrap().iter().copied().map(TransportAddr::Ip));
        if ways.is_empty() { return Err("The host's PC can't be reached.".into()); }
        let conn = timeout(Duration::from_secs(20), self.ep.connect(EndpointAddr::from_parts(id, std::mem::take(&mut ways)), ALPN)).await
            .map_err(|_| "The host's PC didn't answer.".to_string())?
            .map_err(|e| format!("Couldn't connect to the host's PC: {e}"))?;
        self.conn = Some(conn.clone());
        Ok(conn)
    }

    /// Get a mod from the host's PC into `dir`.
    pub async fn get(&mut self, key: &str, relay: &str, hash: &str, dir: &Path, progress: &(dyn Fn(u64, u64) + Sync)) -> Result<(), String> {
        let conn = self.connect(key, relay).await?;
        let lost = |e: &dyn std::fmt::Display| format!("The connection to the host's PC was lost: {e}");
        let (mut to, mut from) = conn.open_bi().await.map_err(|e| lost(&e))?;
        to.write_all(hash.as_bytes()).await.map_err(|e| lost(&e))?;
        to.finish().map_err(plain)?;
        let mut size = [0; 8];
        match timeout(STALLED, from.read_exact(&mut size)).await {
            Ok(Ok(())) => {}
            Ok(Err(iroh::endpoint::ReadExactError::FinishedEarly(_))) => return Err("The host doesn't share this mod any more.".into()),
            Ok(Err(e)) => return Err(lost(&e)),
            Err(_) => return Err("The host's PC stopped answering.".into()),
        }
        let size = u64::from_be_bytes(size);
        if size > MAX_SIZE { return Err("What arrived isn't a mod from Modnip.".into()); }
        let mut unpack = Unpack::into(dir).map_err(plain)?;
        let mut done = 0;
        while let Some(chunk) = timeout(STALLED, from.read_chunk(CHUNK)).await.map_err(|_| "The host's PC stopped answering.")?.map_err(|e| lost(&e))? {
            done += chunk.len() as u64;
            if done > size { return Err("What arrived isn't a mod from Modnip.".into()); }
            unpack.add(&chunk).map_err(plain)?;
            progress(done, size);
        }
        unpack.finish().map_err(plain)
    }

    pub async fn close(self) { self.ep.close().await; }
}

// The temporary copy on modnip.app

/// Put a mod on modnip.app until the session ends.
pub async fn keep_online(token: &str, id: &str, hash: &str, files: Files) -> Result<(), String> {
    let mut pack = tauri::async_runtime::spawn_blocking(move || Pack::of(&files)).await.map_err(plain)?.map_err(plain)?;
    let path = format!("/{id}/files/{hash}");
    let start = session::file_request(token, reqwest::Method::POST, &path, Some(serde_json::json!({ "size": pack.size }).to_string().into_bytes())).await?;
    let start: serde_json::Value = start.json().await.map_err(plain)?;
    if start["done"] == true { return Ok(()); }
    let part = start["part"].as_u64().filter(|p| (1..=100 * 1024 * 1024).contains(p)).ok_or("modnip.app sent something unexpected.")? as usize;
    let mut n = 0;
    loop {
        let bytes = pack.next(part).await.map_err(plain)?;
        if bytes.is_empty() { break; }
        n += 1;
        // Once more, for a connection that dropped.
        if session::file_request(token, reqwest::Method::PUT, &format!("{path}/{n}"), Some(bytes.clone())).await.is_err() {
            session::file_request(token, reqwest::Method::PUT, &format!("{path}/{n}"), Some(bytes)).await?;
        }
    }
    session::file_request(token, reqwest::Method::POST, &format!("{path}/done"), Some(b"{}".to_vec())).await.map(|_| ())
}

/// Get a mod's temporary copy from modnip.app into `dir`.
pub async fn get_online(token: &str, id: &str, hash: &str, dir: &Path, progress: &(dyn Fn(u64, u64) + Sync)) -> Result<(), String> {
    let mut res = session::file_request(token, reqwest::Method::GET, &format!("/{id}/files/{hash}"), None).await?;
    let size = res.content_length().unwrap_or(0);
    let mut unpack = Unpack::into(dir).map_err(plain)?;
    let mut done = 0;
    while let Some(chunk) = timeout(STALLED, res.chunk()).await.map_err(|_| "modnip.app stopped answering.")?.map_err(plain)? {
        done += chunk.len() as u64;
        unpack.add(&chunk).map_err(plain)?;
        progress(done, size.max(done));
    }
    unpack.finish().map_err(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, bytes: &[u8]) {
        let p = dir.join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    }

    #[tokio::test]
    async fn a_pack_arrives_the_same_in_any_pieces_without_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let from = tmp.path().join("Mod");
        write(&from, "Mod.dll", &[7; 5000]);
        write(&from, "assets/Deep/pic.png", b"picture");
        write(&from, "assets/empty.txt", b"");
        write(&from, "zz-empty.txt", b"");
        write(&from, "config.json", b"password");
        write(&from, "server.cfg", b"password");
        let files = (from.clone(), None);
        for (send, receive) in [(1, 1), (7, 3), (4096, 1000), (1 << 20, 1 << 20)] {
            let mut pack = Pack::of(&files).unwrap();
            let size = pack.size;
            let mut all = Vec::new();
            loop {
                let bytes = pack.next(send).await.unwrap();
                if bytes.is_empty() { break; }
                all.extend(bytes);
            }
            assert_eq!(all.len() as u64, size);
            assert!(!String::from_utf8_lossy(&all).contains("password"));
            let to = tmp.path().join("got");
            let mut unpack = Unpack::into(&to).unwrap();
            for piece in all.chunks(receive) { unpack.add(piece).unwrap(); }
            unpack.finish().unwrap();
            assert_eq!(session::hash_files(&to, None), session::hash_files(&from, None));
            assert_eq!(fs::read(to.join("assets/Deep/pic.png")).unwrap(), b"picture");
            assert!(to.join("zz-empty.txt").is_file() && !to.join("server.cfg").exists());

            let mut short = Unpack::into(&to).unwrap();
            short.add(&all[..all.len() - 1]).unwrap();
            assert!(short.finish().is_err());
            let mut long = Unpack::into(&to).unwrap();
            all.push(0);
            assert!(long.add(&all).is_err());
        }
    }

    #[test]
    fn slow_is_only_what_really_takes_long() {
        const MB: u64 = 1_000_000;
        let s = Duration::from_secs;
        assert!(too_slow(5 * MB, 500 * MB, s(20)));
        assert!(!too_slow(5 * MB, 500 * MB, s(19)), "it may still speed up");
        assert!(!too_slow(5 * MB, 15 * MB, s(20)), "nearly there");
        assert!(!too_slow(200 * MB, 9000 * MB, s(20)), "big, but quick");
    }

    #[test]
    fn names_that_could_land_elsewhere_are_refused() {
        for ok in ["Mod.dll", "a/b c/d.pak", "~mods/x_P.pak", "company.txt", "Älg/ö.dll"] { assert!(safe_path(ok), "{ok}"); }
        for bad in ["", "/etc/x", "../x", "a/../b", "a//b", "C:/x", "a\\b", "x.dll:stream", "nul", "a/CON.txt", "com1.dll", "x.", "x ", "a\nb", ".hidden/x"] {
            assert!(!safe_path(bad), "{bad:?}");
            let tmp = tempfile::tempdir().unwrap();
            let list = serde_json::to_vec(&[(bad, 1)]).unwrap();
            let mut data = (list.len() as u32).to_be_bytes().to_vec();
            data.extend(list);
            assert!(Unpack::into(&tmp.path().join("in")).unwrap().add(&data).is_err(), "{bad:?}");
        }
    }
}
