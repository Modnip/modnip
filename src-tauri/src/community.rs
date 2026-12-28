//! Mods people uploaded to Modnip. Each was scanned, and approved by Modnip's admin, before it got here.
//!
//! The list and the files are on GitHub. Modnip reads the list straight from there, so modnip.app
//! can't change what's installed, and only installs a file whose SHA-256 is the one that was approved.
//! Sending one in goes through modnip.app, signed in with Discord (account.rs).

use std::collections::HashSet;
use std::io::Read;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::modinfo::ModSiteInfo;
use crate::platforms::{client, err};
use crate::state::Origin;

pub const SOURCE: &str = "modnip";
/// The GitHub repo ("Owner/name") with the list and the files. Empty: there are no uploaded mods yet,
/// and nothing about them shows. Only ever a repo that exists and is ours.
const REPO: &str = "";
const MAX_SIZE: u64 = 100 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct File {
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mod {
    pub id: String,
    /// Modnip's key for the game.
    pub game: String,
    pub name: String,
    pub summary: String,
    #[serde(default)]
    pub description: String,
    pub version: String,
    pub by: String,
    /// Its page elsewhere, if it has one.
    #[serde(default)]
    pub link: String,
    #[serde(default)]
    pub picture: String,
    pub file: File,
    #[serde(default)]
    pub updated: String,
    /// Its page on GitHub (worked out here).
    #[serde(default)]
    pub page: String,
}

/// A mod that was taken down for a reason people who have it should know.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Removed {
    pub id: String,
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default)]
pub struct List {
    pub mods: Vec<Mod>,
    pub removed: Vec<Removed>,
}

/// The list as this version can use it: only files and pictures from the repo itself.
fn read(v: &Value, repo: &str) -> List {
    fn each<T: serde::de::DeserializeOwned>(v: &Value) -> impl Iterator<Item = T> + '_ {
        v.as_array().into_iter().flatten().filter_map(|e| serde_json::from_value(e.clone()).ok())
    }
    let downloads = format!("https://github.com/{repo}/releases/download/");
    let pictures = format!("https://raw.githubusercontent.com/{repo}/");
    let mods = each::<Mod>(&v["mods"])
        .filter(|m| m.file.url.starts_with(&downloads) && !m.file.url.contains("..") && m.file.url.ends_with(".zip"))
        .filter(|m| m.file.size <= MAX_SIZE && m.file.sha256.len() == 64)
        .map(|mut m| {
            if !m.picture.starts_with(&pictures) { m.picture.clear(); }
            if !m.link.starts_with("https://") { m.link.clear(); }
            let tag = m.file.url[downloads.len()..].split('/').next().unwrap_or_default();
            m.page = format!("https://github.com/{repo}/releases/tag/{tag}");
            m
        })
        .collect();
    List { mods, removed: each(&v["removed"]).collect() }
}

static LIST: Mutex<Option<(Instant, List)>> = Mutex::new(None);

/// The list, kept for ten minutes.
pub async fn list() -> Result<List, String> {
    if REPO.is_empty() {
        return Ok(List::default());
    }
    if let Some((_, l)) = LIST.lock().unwrap().as_ref().filter(|(at, _)| at.elapsed() < Duration::from_secs(600)) {
        return Ok(l.clone());
    }
    let resp = client().get(format!("https://raw.githubusercontent.com/{REPO}/main/mods.json")).send().await.map_err(|e| format!("Couldn't reach the list of uploaded mods: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("The list of uploaded mods didn't load (HTTP {}).", resp.status().as_u16()));
    }
    let l = read(&resp.json().await.map_err(err)?, REPO);
    *LIST.lock().unwrap() = Some((Instant::now(), l.clone()));
    Ok(l)
}

pub async fn find(id: &str) -> Result<Mod, String> {
    list().await?.mods.into_iter().find(|m| m.id == id).ok_or_else(|| "That mod isn't on Modnip any more.".into())
}

fn hash_of(path: &Path) -> Result<String, String> {
    let mut f = std::fs::File::open(path).map_err(err)?;
    let (mut hash, mut buf) = (Sha256::new(), vec![0u8; 1 << 20]);
    loop {
        let n = f.read(&mut buf).map_err(err)?;
        if n == 0 { break; }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Whether a download is exactly the file that was approved.
pub fn verify(path: &Path, m: &Mod) -> Result<(), String> {
    if hash_of(path)?.eq_ignore_ascii_case(&m.file.sha256) { Ok(()) } else { Err("The download isn't the file that was approved, so it wasn't installed. Try again in a few minutes.".into()) }
}

/// Installed ones, compared with the list. One that's no longer listed has nothing to say.
pub async fn check(mine: &[(&String, &Origin)]) -> Result<Vec<ModSiteInfo>, String> {
    Ok(compare(mine, &list().await?))
}

fn compare(mine: &[(&String, &Origin)], l: &List) -> Vec<ModSiteInfo> {
    mine.iter().filter_map(|(name, o)| {
        let m = l.mods.iter().find(|m| m.id == o.id)?;
        let update = !o.version.is_empty() && o.version != m.version;
        Some(ModSiteInfo {
            mod_name: (*name).clone(), source: SOURCE.into(), title: m.name.clone(), author: m.by.clone(), summary: m.summary.clone(),
            page_url: m.page.clone(), files_url: m.page.clone(), image: Some(m.picture.clone()).filter(|p| !p.is_empty()),
            installed_version: o.version.clone(), latest_version: m.version.clone(), update, update_id: update.then(|| m.id.clone()), update_note: None, dependencies: Vec::new(),
        })
    }).collect()
}

/// Something wrong with a .zip that the check on GitHub would refuse, to say it before uploading.
fn problem_in(path: &Path, types: &[String]) -> Result<(), String> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(path).map_err(err)?).map_err(|_| "That isn't a .zip Modnip can read.".to_string())?;
    let mut bad = Vec::new();
    let mut files = 0;
    for i in 0..z.len() {
        let e = z.by_index_raw(i).map_err(err)?;
        if e.is_dir() { continue; }
        files += 1;
        if e.encrypted() { return Err("That .zip has a password.".into()); }
        let base = e.name().map_err(err)?.rsplit(['/', '\\']).next().unwrap_or_default().to_lowercase();
        let ok = match base.rsplit_once('.') { Some((_, x)) => types.iter().any(|t| t == x), None => ["license", "readme", "credits"].contains(&base.as_str()) };
        if !ok { bad.push(base); }
    }
    if files == 0 { return Err("That .zip is empty.".into()); }
    if bad.is_empty() { return Ok(()); }
    let more = if bad.len() > 3 { format!(" and {} more", bad.len() - 3) } else { String::new() };
    Err(format!("These files can't be uploaded: {}{more}. Mods with programs or code libraries (.dll, .jar) aren't accepted yet.", bad[..bad.len().min(3)].join(", ")))
}

/// Send in a mod for approval: what it is, then its .zip.
pub async fn upload(token: &str, path: &Path, mut about: Value) -> Result<(), String> {
    let open = crate::account::mods(token).await?;
    let game = about["game"].as_str().unwrap_or_default();
    let types: Vec<String> = serde_json::from_value(open["types"][game].clone()).map_err(|_| "Mods for this game can't be uploaded yet.".to_string())?;
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        return Err("Choose a .zip file.".into());
    }
    let max = open["max"].as_u64().unwrap_or(0);
    let bytes = tokio::fs::read(path).await.map_err(err)?;
    if bytes.len() as u64 > max {
        return Err(format!("The file can be up to {} MB.", max / 1024 / 1024));
    }
    problem_in(path, &types)?;
    about["size"] = bytes.len().into();
    about["sha256"] = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect::<String>().into();
    crate::account::send_mod(token, about, bytes).await
}

/// Installed mods of a game that were taken down for a reason.
pub async fn taken_down(origins: &std::collections::BTreeMap<String, Origin>) -> Vec<(String, String)> {
    let ids: HashSet<&str> = origins.values().filter(|o| o.source == SOURCE).map(|o| o.id.as_str()).collect();
    if ids.is_empty() { return Vec::new(); }
    let removed = list().await.unwrap_or_default().removed;
    origins.iter().filter(|(_, o)| o.source == SOURCE).filter_map(|(n, o)| removed.iter().find(|r| r.id == o.id).map(|r| (n.clone(), r.reason.clone()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn entry(id: &str, url: &str) -> Value {
        serde_json::json!({ "id": id, "game": "stardew", "name": "Blue Boats", "summary": "Boats.", "version": "1.1", "by": "Ann", "link": "javascript:x",
            "picture": "https://evil.example/a.jpg", "file": { "url": url, "size": 10, "sha256": "a".repeat(64) } })
    }

    #[test]
    fn only_files_from_the_repo_count() {
        let v = serde_json::json!({ "mods": [
            entry("good-abc123", "https://github.com/o/mods/releases/download/mod-1/a.zip"),
            entry("other-abc123", "https://github.com/evil/mods/releases/download/mod-1/a.zip"),
            entry("up-abc123", "https://github.com/o/mods/releases/download/../../../../x/a.zip"),
            entry("exe-abc123", "https://github.com/o/mods/releases/download/mod-1/a.exe"),
            { "id": "broken" },
        ], "removed": [{ "id": "gone-abc123", "name": "Gone", "reason": "Broke saves." }] });
        let l = read(&v, "o/mods");
        assert_eq!(l.mods.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["good-abc123"]);
        assert_eq!((l.mods[0].picture.as_str(), l.mods[0].link.as_str(), l.mods[0].page.as_str()), ("", "", "https://github.com/o/mods/releases/tag/mod-1"));
        assert_eq!(l.removed.len(), 1);
        let name = "Blue Boats".to_string();
        let o = |v: &str| Origin { source: SOURCE.into(), id: "good-abc123".into(), version: v.into(), ..Default::default() };
        assert!(compare(&[(&name, &o("1.0"))], &l)[0].update);
        assert!(!compare(&[(&name, &o("1.1"))], &l)[0].update);
    }

    #[test]
    fn a_changed_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.zip");
        std::fs::write(&p, "hello").unwrap();
        let mut m: Mod = serde_json::from_value(entry("a", "x")).unwrap();
        assert!(verify(&p, &m).is_err());
        m.file.sha256 = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824".into();
        assert!(verify(&p, &m).is_ok());
    }

    #[test]
    fn says_what_cant_be_uploaded() {
        let dir = tempfile::tempdir().unwrap();
        let types = ["png".to_string(), "json".to_string()];
        let make = |names: &[&str]| {
            let p = dir.path().join("m.zip");
            let mut z = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
            for n in names { z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap(); z.write_all(b"x").unwrap(); }
            z.finish().unwrap();
            problem_in(&p, &types)
        };
        assert!(make(&["Boats/a.PNG", "Boats/LICENSE", "content.json"]).is_ok());
        assert!(make(&["Boats/boats.dll"]).unwrap_err().contains("boats.dll"));
        assert!(make(&["run"]).is_err());
        assert!(make(&[]).is_err());
    }
}
