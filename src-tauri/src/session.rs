//! Mod sessions: friends playing with the same mods and versions.
//!
//! The host's mods, with their exact versions, are kept on modnip.app for up to 24 hours under a
//! short link (modnip.app/s/<id>). Joining compares them with what's installed here and makes a
//! plan: what to install, what to change to the host's version, and which extras to turn off.
//! Each mod's site, id, version and a hash of its files are listed there. When the host shares
//! files too, they're sent by peer.rs.
//!
//! This file is the comparing and the talking to modnip.app; the commands are in session_app.rs.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::state::{Origin, State};

/// One of the host's mods.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionMod {
    /// nexus, curseforge, thunderstore, modrinth or beatsaver; empty for one added from a zip or folder.
    pub s: String,
    /// The site's name for the game.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub sg: String,
    /// The site's id for the mod.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub i: String,
    pub v: String,
    /// The site's id for the exact file, when known (Thunderstore goes by version instead).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub f: String,
    #[serde(rename = "fn", skip_serializing_if = "String::is_empty")]
    pub file_name: String,
    /// The host's name for it.
    pub n: String,
    /// Hash of its files (see `hash_files`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub h: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    pub name: String,
    pub avatar: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Member {
    pub name: String,
    pub avatar: String,
    pub host: bool,
    pub you: bool,
    /// How many of the mods they have; None until they've looked at the newest list.
    pub have: Option<u32>,
    pub ready: bool,
    /// For the host: what to remove them by. Empty for the host, and when modnip.app can't.
    pub p: String,
}

/// The mods a host sends to friends, as modnip.app gives it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Share {
    /// The key of the host's PC, and the relay it can be reached through. Empty when it doesn't
    /// send mods itself, or when you haven't joined.
    pub k: String,
    pub r: String,
    /// Hashes of the mods that are shared.
    pub o: Vec<String>,
    /// The host's Modnip is running, so its PC can be asked.
    pub online: bool,
    /// Hashes of the mods modnip.app has a temporary copy of.
    pub files: Vec<String>,
}

/// A friend who has trouble getting mods from the host's PC.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Trouble {
    pub name: String,
    /// "slow" or "failed".
    pub why: String,
}

/// What the host lets friends get from them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Sharing {
    /// Straight from this PC, while Modnip is running.
    pub direct: bool,
    /// Also from a temporary copy on modnip.app, once a friend had trouble getting them from this PC.
    pub online: bool,
    /// Nexus mods the host confirmed having permission to share, by their id. Others aren't sent.
    pub nexus: Vec<String>,
}

impl Sharing {
    pub fn on(&self) -> bool { self.direct || self.online }

    pub fn allows(&self, m: &SessionMod) -> bool {
        self.on() && !m.h.is_empty() && match m.s.as_str() {
            "nexus" => self.nexus.contains(&m.i),
            _ => true,
        }
    }
}

/// A session as modnip.app gives it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Remote {
    pub id: String,
    pub url: String,
    pub g: String,
    pub t: String,
    pub m: Vec<SessionMod>,
    pub rev: u32,
    /// When it ends by itself (milliseconds since 1970).
    pub expires: u64,
    pub host: Person,
    pub yours: bool,
    pub joined: bool,
    pub count: u32,
    pub members: Vec<Member>,
    pub share: Option<Share>,
    /// For the host: friends who have trouble getting mods from this PC.
    pub trouble: Vec<Trouble>,
    /// For the host: modnip.app can keep temporary copies to help them.
    pub space: bool,
    /// The trouble you told the host about: "slow", "failed" or nothing.
    pub asked: String,
    /// For the host: the keys of friends' PCs, which may ask for the shared mods.
    pub keys: Vec<String>,
}

impl Remote {
    /// Whether this mod can be had from the host right now, from their PC or its temporary copy.
    pub fn offers(&self, m: &SessionMod) -> bool {
        self.share.as_ref().is_some_and(|s| !m.h.is_empty() && s.o.contains(&m.h) && (s.online || s.files.contains(&m.h)))
    }
}

/// How a game was before a session's loadout was turned on, to put back when leaving.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Before {
    /// Minecraft: the folder it's played from (see mcinstances.rs). Empty for other games.
    pub place: String,
    pub enabled: Vec<String>,
    pub active_preset: String,
    pub mc_target: String,
}

/// The session you're in, kept in settings so it's still there after a restart.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Current {
    pub id: String,
    pub key: String,
    pub hosting: bool,
    pub host_name: String,
    /// The loadout made for the session.
    pub loadout: String,
    pub before: Vec<Before>,
    /// The host's versions of mods you have in another version. Deleted when you leave.
    pub copies: Vec<String>,
    /// Mods you didn't have. You choose whether to keep them when you leave.
    pub added: Vec<String>,
    /// Hosting: what the mods were when they were last sent.
    pub sent: String,
    /// Hosting: which files friends can get.
    pub sharing: Sharing,
}

/// Mods in this game that belong to the session rather than to you: they aren't backed up or updated.
pub fn borrowed(state: &State, key: &str) -> BTreeSet<String> {
    state.session.iter().filter(|s| s.key == key).flat_map(|s| s.copies.iter().chain(&s.added)).cloned().collect()
}

// Hashes of installed files

/// Files that change by themselves or hold settings, so they're left out: two people with the
/// same mod can have different ones.
fn is_setting(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with('.') || n.starts_with("__folder_managed_by_vortex")
        || matches!(n.as_str(), "config.json" | "desktop.ini" | "thumbs.db" | "meta.ini")
        || matches!(n.rsplit('.').next(), Some("cfg" | "ini" | "log" | "bak" | "tmp" | "old"))
}

/// Whether a mod has settings files that may have come with it. Those aren't sent, so it's better got
/// from its site. SMAPI mods make their config.json themselves, so that one doesn't count.
pub fn has_settings(dir: &Path) -> bool {
    fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
        let name = e.file_name().to_string_lossy().to_lowercase();
        match e.file_type() {
            Ok(t) if t.is_dir() => has_settings(&e.path()),
            Ok(t) if t.is_file() => (name.ends_with(".ini") || name.ends_with(".cfg")) && !matches!(name.as_str(), "desktop.ini" | "meta.ini"),
            _ => false,
        }
    })
}

/// Past this size only names and sizes are compared (Flight Simulator scenery can be many GB).
const READ_UP_TO: u64 = 512 * 1024 * 1024;

static HASHES: Mutex<Option<HashMap<PathBuf, (String, String)>>> = Mutex::new(None);

fn walk(dir: &Path, base: &str, out: &mut Vec<(String, PathBuf)>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Ok(kind) = e.file_type() else { continue };
        if is_setting(&name) { continue; }
        if kind.is_dir() {
            walk(&e.path(), &format!("{base}{name}/"), out);
        } else if kind.is_file() {
            out.push((format!("{base}{name}").to_lowercase(), e.path()));
        }
    }
}

/// The files that make a mod what it is: everything but settings.
pub fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut list = Vec::new();
    walk(dir, "", &mut list);
    list.sort();
    list.into_iter().map(|(_, p)| p).collect()
}

/// A mod's files as one hash, or None when it has none. The same download gives the same hash on
/// every PC. `files` is Minecraft's files for the version being played, whose names don't matter.
pub fn hash_files(dir: &Path, files: Option<Vec<PathBuf>>) -> Option<String> {
    let mut list = Vec::new();
    match files {
        Some(f) => list.extend(f.into_iter().map(|p| (String::new(), p))),
        None => walk(dir, "", &mut list),
    }
    if list.is_empty() { return None; }
    list.sort();
    let mut stamp = Sha256::new();
    let mut total = 0;
    let mut sizes = Vec::with_capacity(list.len());
    for (_, path) in &list {
        let meta = fs::metadata(path).ok()?;
        let changed = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
        stamp.update(format!("{}|{}|{changed}\n", path.display(), meta.len()));
        total += meta.len();
        sizes.push(meta.len());
    }
    let stamp = hex(&stamp.finalize());
    if let Some((s, h)) = HASHES.lock().unwrap().as_ref().and_then(|c| c.get(dir)) {
        if *s == stamp { return Some(h.clone()); }
    }
    let mut parts = Vec::with_capacity(list.len());
    for ((name, path), size) in list.iter().zip(&sizes) {
        let content = if total <= READ_UP_TO { hash_file(path)? } else { String::new() };
        parts.push(format!("{name}|{size}|{content}\n"));
    }
    parts.sort();
    let hash = hex(&Sha256::digest(parts.concat()));
    HASHES.lock().unwrap().get_or_insert_with(HashMap::new).insert(dir.to_path_buf(), (stamp, hash.clone()));
    Some(hash)
}

fn hash_file(path: &Path) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 { return Some(hex(&hash.finalize())); }
        hash.update(&buf[..n]);
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// Comparing

/// An installed mod, as the comparison needs it.
#[derive(Debug, Clone, Default)]
pub struct Have {
    pub name: String,
    pub enabled: bool,
    pub origin: Option<Origin>,
    /// None when it has no files (or, for Minecraft, none for the session's version).
    pub hash: Option<String>,
    /// Minecraft data packs belong to a world, so sessions leave them alone.
    pub ignore: bool,
}

/// The site's id for the mod itself, without a file or version.
pub fn mod_id(source: &str, id: &str) -> String {
    let base = crate::modinfo::base_id(source, id);
    if source == "nexus" { base.split(':').next().unwrap_or_default().to_string() } else { base }
}

/// The exact file an origin names, when it does.
pub fn file_id(o: &Origin) -> String {
    if !o.file.is_empty() { return o.file.clone(); }
    match o.source.as_str() {
        "nexus" | "curseforge" => o.id.split_once(':').map(|(_, f)| f.to_string()).unwrap_or_default(),
        _ => String::new(),
    }
}

/// The version an origin names.
pub fn version_of(o: &Origin, target: &str) -> String {
    if o.source == "thunderstore" {
        if let Some((_, _, v)) = crate::platforms::split_thunderstore(&o.id) { return v.to_string(); }
    }
    o.versions.get(target).cloned().unwrap_or_else(|| o.version.clone())
}

fn same_mod(m: &SessionMod, o: &Origin) -> bool {
    !m.s.is_empty() && o.source == m.s && mod_id(&o.source, &o.id).eq_ignore_ascii_case(&m.i)
}

fn plain(version: &str) -> &str { version.trim().trim_start_matches(['v', 'V']) }

/// Whether this installed mod is exactly the host's.
fn exact(m: &SessionMod, h: &Have, minecraft: bool) -> bool {
    let Some(hash) = &h.hash else { return false };
    // The same files are the same mod, wherever they came from.
    if !m.h.is_empty() && *hash == m.h { return true; }
    let Some(o) = h.origin.as_ref().filter(|o| same_mod(m, o)) else { return false };
    // Minecraft mods are single files that nothing changes, so there the hash is the answer.
    if minecraft && !m.h.is_empty() { return false; }
    let file = file_id(o);
    if !m.f.is_empty() && !file.is_empty() { return m.f == file; }
    let version = version_of(o, "");
    if m.s == "curseforge" && !m.file_name.is_empty() && version == m.file_name { return true; }
    // A host whose version isn't known can't ask for one.
    if m.v.is_empty() && m.f.is_empty() { return true; }
    !m.v.is_empty() && plain(&m.v) == plain(&version)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    /// Installed in the host's version, and on.
    Ready,
    /// Installed in the host's version, but off.
    On,
    Install,
    /// Installed in another version.
    Change,
    /// Only the host has it: added from a zip or folder.
    Host,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    /// Which of the session's mods.
    pub index: usize,
    pub name: String,
    pub action: Action,
    pub source: String,
    pub id: String,
    pub version: String,
    /// The version you have, for Change.
    pub from: Option<String>,
    /// The installed mod it is now, if any.
    pub installed: Option<String>,
    /// Modnip can download it. If not, `page` has the right version and `note` says why.
    pub auto: bool,
    /// It comes from the host's PC.
    pub via_host: bool,
    /// Modnip can also download it from its site, for when the host's PC can't send it.
    pub from_site: bool,
    pub note: Option<String>,
    pub page: String,
    pub file_name: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub steps: Vec<Step>,
    /// Mods that are on here and not in the session.
    pub extras: Vec<String>,
    /// Minecraft: the version and loader to switch to first ("1.21.4 · Fabric").
    pub switch_to: Option<String>,
    /// Why Modnip can't switch to it by itself.
    pub switch_problem: Option<String>,
    pub have: usize,
    pub ready: bool,
}

/// The mod's page on its site, on the host's version where the site has a page for one.
pub fn page(m: &SessionMod) -> String {
    match m.s.as_str() {
        "nexus" if m.f.is_empty() => format!("https://www.nexusmods.com/{}/mods/{}?tab=files", m.sg, m.i),
        "nexus" => format!("https://www.nexusmods.com/{}/mods/{}?tab=files&file_id={}", m.sg, m.i, m.f),
        "modrinth" if m.f.is_empty() => format!("https://modrinth.com/project/{}", m.i),
        "modrinth" => format!("https://modrinth.com/project/{}/version/{}", m.i, m.f),
        "" => String::new(),
        _ => crate::share::page_url(&m.s, &m.sg, &m.i),
    }
}

/// Compare the session's mods with what's installed. `can` says why a mod can't be downloaded here.
/// Minecraft on another version passes `switch_to`, and nothing counts as ready until it's switched.
pub fn plan(mods: &[SessionMod], have: &[Have], minecraft: bool, switch_to: Option<String>, can: impl Fn(&SessionMod) -> Result<(), String>) -> Plan {
    let mut used: BTreeSet<usize> = BTreeSet::new();
    let free = |used: &BTreeSet<usize>, i: usize| !used.contains(&i) && !have[i].ignore;
    // Exact copies first, ones that are on before ones that are off, so a second version of the
    // same mod isn't taken for it.
    let mut found: Vec<Option<usize>> = mods.iter().map(|m| {
        let hit = (0..have.len()).filter(|i| free(&used, *i) && exact(m, &have[*i], minecraft)).max_by_key(|i| (have[*i].enabled, std::cmp::Reverse(*i)));
        if let Some(i) = hit { used.insert(i); }
        hit
    }).collect();
    let is_exact: Vec<bool> = found.iter().map(Option::is_some).collect();
    for (n, m) in mods.iter().enumerate().filter(|(n, _)| !is_exact[*n]) {
        let hit = (0..have.len()).filter(|i| free(&used, *i)).filter(|i| match &have[*i].origin {
            Some(o) if !m.s.is_empty() => same_mod(m, o),
            _ => m.s.is_empty() && have[*i].name.eq_ignore_ascii_case(&m.n),
        }).max_by_key(|i| (have[*i].enabled, std::cmp::Reverse(*i)));
        if let Some(i) = hit { used.insert(i); }
        found[n] = hit;
    }
    let steps: Vec<Step> = mods.iter().enumerate().map(|(index, m)| {
        let h = found[index].map(|i| &have[i]);
        let action = match h {
            Some(h) if is_exact[index] => if h.enabled { Action::Ready } else { Action::On },
            _ if m.s.is_empty() => Action::Host,
            Some(h) if h.hash.is_some() => Action::Change,
            _ => Action::Install,
        };
        let needs = matches!(action, Action::Change | Action::Install);
        let problem = if needs { can(m).err() } else { None };
        Step {
            index,
            name: m.n.clone(),
            action,
            source: m.s.clone(),
            id: m.i.clone(),
            version: m.v.clone(),
            from: h.filter(|_| action == Action::Change).and_then(|h| h.origin.as_ref()).map(|o| version_of(o, "")).filter(|v| !v.is_empty()),
            installed: h.map(|h| h.name.clone()),
            auto: needs && problem.is_none(),
            via_host: false,
            from_site: needs && problem.is_none(),
            note: match action {
                Action::Host if h.is_some() => Some("Yours has different files. Get the host's copy from them.".into()),
                Action::Host => Some("The host added this from a file, so get it from them.".into()),
                _ => problem,
            },
            page: page(m),
            file_name: m.file_name.clone(),
        }
    }).collect();
    let extras: Vec<String> = (0..have.len()).filter(|i| have[*i].enabled && free(&used, *i)).map(|i| have[i].name.clone()).collect();
    let have_now = if switch_to.is_some() { 0 } else { steps.iter().filter(|s| s.action == Action::Ready).count() };
    Plan { ready: have_now == mods.len() && extras.is_empty(), have: have_now, steps, extras, switch_to, switch_problem: None }
}

/// Every mod the host shares comes from the host's PC. Its site is only for when that doesn't work.
pub fn from_host(plan: &mut Plan, r: &Remote) {
    for step in &mut plan.steps {
        if matches!(step.action, Action::Install | Action::Change | Action::Host) && r.offers(&r.m[step.index]) {
            (step.auto, step.via_host, step.note) = (true, true, None);
        }
    }
}

/// The folder a downloaded session mod goes in, and whether it's a copy beside your own version.
/// `taken` is every installed mod's folder; `ours` the ones that already belong to the session.
pub fn folder_for(m: &SessionMod, step: &Step, taken: &[String], ours: &BTreeSet<String>) -> (String, bool) {
    // You have it with other files: another version, or your own mod with the same name.
    let differs = step.action == Action::Change || (step.action == Action::Host && step.installed.is_some());
    // A session copy from before the host changed something is replaced where it is.
    if let Some(i) = step.installed.as_ref().filter(|i| ours.contains(*i)) {
        return (i.clone(), differs);
    }
    let clean: String = crate::clean_name(&m.n).trim_start_matches('.').trim_end_matches(['.', ' ']).chars().take(100).collect();
    let base = if clean.is_empty() { m.i.clone() } else { clean };
    let is_free = |n: &str| !taken.iter().any(|t| t.eq_ignore_ascii_case(n));
    if !differs && is_free(&base) { return (base, false); }
    let first = format!("{base} (session)");
    let name = if is_free(&first) { first } else { (2..).map(|n| format!("{base} (session {n})")).find(|n| is_free(n)).unwrap() };
    (name, differs)
}

// modnip.app

/// Why modnip.app didn't do it.
#[derive(Debug, PartialEq)]
pub enum Problem {
    /// The session ended, or never was.
    Gone,
    /// The host took you out of it, for good.
    Removed,
    SignIn,
    Other(String),
}

impl From<Problem> for String {
    fn from(p: Problem) -> String {
        match p {
            Problem::Gone => "This session has ended, or its link was copied wrong.".into(),
            Problem::Removed => "The host removed you from this session.".into(),
            Problem::SignIn => "Sign in with Discord first, in Settings → Profile.".into(),
            Problem::Other(e) => e,
        }
    }
}

fn site() -> String {
    // Test builds can talk to a copy of the website running on this PC.
    if cfg!(debug_assertions) {
        if let Ok(s) = std::env::var("MODNIP_SITE") { return s; }
    }
    crate::account::SITE.into()
}

/// The id in a session link: modnip.app/s/<id> or modnip://session/<id>.
pub fn id_in(input: &str) -> Option<String> {
    let input = input.trim();
    let rest = ["https://modnip.app/s/", "http://modnip.app/s/", "https://www.modnip.app/s/", "modnip.app/s/", "modnip://session/"]
        .iter()
        .find_map(|p| input.get(..p.len()).filter(|s| s.eq_ignore_ascii_case(p)).map(|_| &input[p.len()..]))?;
    let id: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    (id.len() == 10 && rest[id.len()..].trim_start_matches('/').split(['?', '#']).next() == Some("")).then_some(id)
}

/// Ask modnip.app: GET without a body, POST with one. `path` is what follows /api/sessions.
pub async fn ask(token: &str, path: &str, body: Option<serde_json::Value>) -> Result<Remote, Problem> {
    let url = format!("{}/api/sessions{path}", site());
    let client = crate::platforms::client();
    let req = match &body { Some(b) => client.post(url).json(b), None => client.get(url) };
    let res = req.bearer_auth(token).timeout(Duration::from_secs(20)).send().await
        .map_err(|_| Problem::Other("Couldn't reach modnip.app. Check your internet connection.".into()))?;
    match res.status().as_u16() {
        200 => res.json::<Remote>().await.map_err(|_| Problem::Other("modnip.app sent something that isn't a session.".into())).and_then(checked),
        401 => Err(Problem::SignIn),
        404 => {
            // A page that isn't the session service answering means the site doesn't have it yet.
            let known = res.json::<serde_json::Value>().await.is_ok_and(|v| v["error"].as_str().is_some_and(|e| e != "Not found."));
            Err(if known { Problem::Gone } else { Problem::Other("Mod sessions aren't available on modnip.app yet.".into()) })
        }
        _ => {
            let v = res.json::<serde_json::Value>().await.unwrap_or_default();
            if v["removed"] == true { return Err(Problem::Removed); }
            let e = v["error"].as_str().map(str::to_string);
            Err(Problem::Other(e.unwrap_or_else(|| "modnip.app couldn't do that right now. Try again in a minute.".into())))
        }
    }
}

/// Send or get part of a mod's temporary copy. `path` is what follows /api/sessions.
pub async fn file_request(token: &str, method: reqwest::Method, path: &str, body: Option<Vec<u8>>) -> Result<reqwest::Response, String> {
    let mut req = crate::platforms::client().request(method, format!("{}/api/sessions{path}", site())).bearer_auth(token).timeout(Duration::from_secs(6 * 3600));
    if let Some(b) = body { req = req.body(b); }
    let res = req.send().await.map_err(|_| "Couldn't reach modnip.app.".to_string())?;
    if res.status().is_success() { return Ok(res); }
    let e = res.json::<serde_json::Value>().await.ok().and_then(|v| v["error"].as_str().map(str::to_string));
    Err(e.unwrap_or_else(|| "modnip.app couldn't do that right now.".into()))
}

/// What came from modnip.app ends up in addresses and folder names, so anything odd is refused.
fn checked(mut r: Remote) -> Result<Remote, Problem> {
    let safe = |s: &str| s.len() <= 120 && s.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c));
    let ok = r.m.iter().all(|m| {
        matches!(m.s.as_str(), "" | "nexus" | "curseforge" | "thunderstore" | "modrinth" | "beatsaver")
            && safe(&m.i) && safe(&m.sg) && safe(&m.f) && !m.n.trim().is_empty() && (m.s.is_empty() || !m.i.is_empty())
            && !m.i.contains("..") && !m.sg.contains("..")
    });
    if !ok { return Err(Problem::Other("modnip.app sent something that isn't a session.".into())); }
    if let Some(s) = &mut r.share {
        let hash = |h: &String| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit());
        s.o.retain(hash);
        s.files.retain(hash);
        if !s.r.starts_with("https://") { s.r.clear(); }
    }
    let picture = |a: &mut String| if !a.starts_with("https://cdn.discordapp.com/") { a.clear(); };
    picture(&mut r.host.avatar);
    r.members.iter_mut().for_each(|m| picture(&mut m.avatar));
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jotunn(v: &str) -> SessionMod {
        SessionMod { s: "thunderstore".into(), sg: "valheim".into(), i: "ValheimModding-Jotunn".into(), v: v.into(), n: "Jotunn".into(), ..Default::default() }
    }

    fn have(name: &str, source: &str, id: &str, version: &str, enabled: bool) -> Have {
        let origin = (!source.is_empty()).then(|| Origin { source: source.into(), id: id.into(), version: version.into(), ..Default::default() });
        Have { name: name.into(), enabled, origin, hash: Some(format!("hash of {name}")), ignore: false }
    }

    #[test]
    fn plans_what_to_install_change_and_turn_off() {
        let by_hand = SessionMod { n: "Homemade".into(), h: "abc".into(), ..Default::default() };
        let nexus = SessionMod { s: "nexus".into(), sg: "valheim".into(), i: "42".into(), v: "1.0".into(), f: "900".into(), n: "Bigger Bags".into(), ..Default::default() };
        let mods = [jotunn("2.20.0"), nexus, by_hand];
        let mine = [
            have("Jotunn", "thunderstore", "ValheimModding-Jotunn", "2.19.0", true),
            have("Shiny", "thunderstore", "A-Shiny", "1.0.0", true),
            have("Off", "thunderstore", "A-Off", "1.0.0", false),
        ];
        let p = plan(&mods, &mine, false, None, |m| if m.s == "nexus" { Err("Premium".into()) } else { Ok(()) });
        let actions: Vec<Action> = p.steps.iter().map(|s| s.action).collect();
        assert_eq!(actions, [Action::Change, Action::Install, Action::Host]);
        assert!(p.steps[0].auto && p.steps[0].from.as_deref() == Some("2.19.0"));
        assert!(!p.steps[1].auto && p.steps[1].page.ends_with("/valheim/mods/42?tab=files&file_id=900"));
        assert_eq!(p.extras, ["Shiny"], "the other version of Jotunn isn't an extra, and mods that are off don't count");
        assert!(!p.ready && p.have == 0);
    }

    #[test]
    fn settings_that_came_with_a_mod_are_noticed() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("a/b")).unwrap();
        for plain in ["mod.dll", "config.json", "a/desktop.ini"] { fs::write(tmp.path().join(plain), "x").unwrap(); }
        assert!(!has_settings(tmp.path()));
        fs::write(tmp.path().join("a/b/Defaults.INI"), "x").unwrap();
        assert!(has_settings(tmp.path()));
    }

    #[test]
    fn a_session_copy_beside_your_own_version_counts() {
        let mine = [
            have("Jotunn", "thunderstore", "ValheimModding-Jotunn", "2.19.0", false),
            have("Jotunn (session)", "thunderstore", "ValheimModding-Jotunn-2.20.0", "", true),
        ];
        let p = plan(&[jotunn("2.20.0")], &mine, false, None, |_| Ok(()));
        assert!(p.ready, "{p:?}");
        assert_eq!(p.steps[0].installed.as_deref(), Some("Jotunn (session)"));
        // With both on, the wrong version is an extra to turn off.
        let mut both = mine.clone();
        both[0].enabled = true;
        let p = plan(&[jotunn("2.20.0")], &both, false, None, |_| Ok(()));
        assert!(!p.ready && p.extras == ["Jotunn"]);
    }

    #[test]
    fn the_same_files_match_however_they_were_added() {
        let m = SessionMod { n: "Homemade".into(), h: "hash of Something".into(), ..Default::default() };
        let p = plan(&[m], &[have("Something", "", "", "", true)], false, None, |_| Ok(()));
        assert!(p.ready);
    }

    #[test]
    fn minecraft_goes_by_the_file_itself() {
        let m = SessionMod { s: "modrinth".into(), sg: "minecraft".into(), i: "AANobbMI".into(), v: "0.6.0".into(), h: "x".into(), n: "Sodium".into(), ..Default::default() };
        let mut h = have("Sodium", "modrinth", "AANobbMI", "0.6.0", true);
        assert_eq!(plan(std::slice::from_ref(&m), std::slice::from_ref(&h), true, None, |_| Ok(())).steps[0].action, Action::Change);
        h.hash = None;
        assert_eq!(plan(std::slice::from_ref(&m), std::slice::from_ref(&h), true, None, |_| Ok(())).steps[0].action, Action::Install, "no file for this version yet");
        h.hash = Some("x".into());
        assert!(plan(std::slice::from_ref(&m), std::slice::from_ref(&h), true, None, |_| Ok(())).ready);
        assert!(!plan(&[m], &[h], true, Some("1.21.4 · Fabric".into()), |_| Ok(())).ready, "wrong Minecraft version");
    }

    #[test]
    fn versions_match_by_exact_file_first() {
        let m = SessionMod { s: "curseforge".into(), i: "100".into(), f: "555".into(), v: "a.zip".into(), n: "Addon".into(), ..Default::default() };
        assert!(exact(&m, &have("Addon", "curseforge", "100:555", "b", true), false));
        assert!(!exact(&m, &have("Addon", "curseforge", "100:556", "a.zip", true), false));
        let unknown = SessionMod { s: "nexus".into(), i: "7".into(), n: "Mod".into(), ..Default::default() };
        assert!(exact(&unknown, &have("Mod", "nexus", "7", "1.2", true), false), "the host's version isn't known");
    }

    #[test]
    fn session_copies_never_take_your_own_folder() {
        let mods = [jotunn("2.20.0")];
        let mine = [have("Jotunn", "thunderstore", "ValheimModding-Jotunn", "2.19.0", true)];
        let p = plan(&mods, &mine, false, None, |_| Ok(()));
        let none = BTreeSet::new();
        assert_eq!(folder_for(&mods[0], &p.steps[0], &["jotunn".into()], &none), ("Jotunn (session)".into(), true));
        assert_eq!(folder_for(&mods[0], &p.steps[0], &["Jotunn".into(), "Jotunn (session)".into()], &none), ("Jotunn (session 2)".into(), true));
        let p = plan(&mods, &[], false, None, |_| Ok(()));
        assert_eq!(folder_for(&mods[0], &p.steps[0], &[], &none), ("Jotunn".into(), false));
        let odd = SessionMod { n: "..\\..\\evil. ".into(), ..mods[0].clone() };
        assert_eq!(folder_for(&odd, &p.steps[0], &[], &none).0, "evil");
    }

    #[test]
    fn hashes_ignore_settings_and_notice_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        for d in [&a, &b] {
            fs::create_dir_all(d.join("Assets")).unwrap();
            fs::write(d.join("Mod.dll"), "code").unwrap();
            fs::write(d.join("Assets/x.png"), "art").unwrap();
        }
        fs::write(b.join("config.json"), "mine").unwrap();
        let same = hash_files(&a, None);
        assert!(same.is_some());
        assert_eq!(same, hash_files(&b, None));
        fs::write(b.join("Mod.dll"), "other code").unwrap();
        assert_ne!(same, hash_files(&b, None));
        assert_eq!(hash_files(&tmp.path().join("missing"), None), None);
    }

    #[test]
    fn reads_session_links() {
        for l in ["https://modnip.app/s/Ab3dEf6hIj", "modnip.app/s/Ab3dEf6hIj/", " modnip://session/Ab3dEf6hIj ", "modnip://session/Ab3dEf6hIj?x=1"] {
            assert_eq!(id_in(l).as_deref(), Some("Ab3dEf6hIj"), "{l}");
        }
        for l in ["https://modnip.app/l/EgswHD7y", "https://modnip.app/s/short", "https://modnip.app/s/Ab3dEf6hIjK", "modnip://signin?code=1", "é"] {
            assert_eq!(id_in(l), None, "{l}");
        }
    }

    #[test]
    fn refuses_odd_mods_from_the_server() {
        let bad = |m: SessionMod| checked(Remote { m: vec![m], ..Default::default() }).is_err();
        assert!(bad(SessionMod { i: "../x".into(), ..jotunn("1.0.0") }));
        assert!(bad(SessionMod { f: "1/../2".into(), ..jotunn("1.0.0") }));
        assert!(bad(SessionMod { s: "elsewhere".into(), ..jotunn("1.0.0") }));
        assert!(!bad(jotunn("1.0.0")));
    }
}
