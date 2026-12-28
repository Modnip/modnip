//! Freelancer's mods, put straight into the game without Freelancer Mod Manager.
//!
//! Freelancer has no mods folder: a mod replaces the game's own files, or edits them through its
//! script.xml (see flscript.rs). Modnip works out what every file should be with all the mods that
//! are on, one after the other and always starting from the original files, then writes only what's
//! different. The original of each file it changes is kept in the game's "Modnip originals" folder,
//! next to a list of what was changed, and put back when no mod needs it changed any more.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::flres::TextDll;
use crate::flscript::{self, Lines, Method, Script};
use crate::linker::fingerprint;

pub const KEY: &str = "freelancer";
/// Separate copies of the game are custom games whose key starts like this. Other custom games
/// never get two dashes in a row.
pub const COPY_PREFIX: &str = "custom-freelancer--";
const ORIGINALS: &str = "Modnip originals";
const CHANGED: &str = "Changed files";
const LIST: &str = "modnip.json";
/// Where mods keep saved games; these go to the player's saves rather than the game's folder.
const SAVES: &str = "singleplayer/";
const FREELANCER_INI: &str = "exe/freelancer.ini";

/// Freelancer itself or a separate copy of it.
pub fn is(key: &str) -> bool {
    key == KEY || is_copy(key)
}

pub fn is_copy(key: &str) -> bool {
    key.starts_with(COPY_PREFIX)
}

/// A folder that belongs in the game's own folder, rather than one a mod was packed in.
pub fn is_game_folder(name: &str) -> bool {
    ["data", "exe", "dlls"].contains(&name.to_lowercase().as_str())
}

/// A download's name without the endings that pile up on them, like "Name.zip" from "Name.zip.flmod".
pub fn mod_name(stem: &str) -> String {
    let cut = [".zip", ".flmod", ".rar", ".7z"].iter().find(|e| stem.len() > e.len() && stem.to_lowercase().ends_with(**e)).map_or(0, |e| e.len());
    stem[..stem.len() - cut].to_string()
}

/// A key for a new copy, unique among the ones given.
pub fn copy_key(name: &str, taken: &[String]) -> String {
    let slug = crate::games::custom_key(name, &[]);
    let base = format!("{COPY_PREFIX}{}", slug.trim_start_matches("custom-"));
    (1..).map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") }).find(|k| !taken.contains(k)).unwrap_or(base)
}

pub fn is_install(dir: &Path) -> bool {
    resolve(dir, "EXE/Freelancer.exe").is_file()
}

/// Documents\My Games\Freelancer\Accts\SinglePlayer, which every copy of the game shares.
pub fn saves_dir() -> Option<PathBuf> {
    Some(dirs::document_dir()?.join("My Games").join("Freelancer").join("Accts").join("SinglePlayer"))
}

/// A path inside a folder, matching names whatever their case, as the game does.
fn resolve(base: &Path, rel: &str) -> PathBuf {
    let mut path = base.to_path_buf();
    for part in rel.split('/').filter(|p| !p.is_empty()) {
        let direct = path.join(part);
        if !cfg!(windows) && !direct.exists() {
            let found = fs::read_dir(&path).ok().and_then(|d| d.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(part)));
            path = found.map_or(direct, |e| e.path());
        } else {
            path = direct;
        }
    }
    path
}

/// A path from a mod, with "/" between its parts. It can't lead out of the game's folder.
fn clean(path: &str) -> Result<String, String> {
    let path = path.trim().replace('\\', "/");
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty() && *p != ".").collect();
    let unsafe_part = |p: &&str| p.trim_end_matches([' ', '.']).is_empty() || p.contains(':') || p.eq_ignore_ascii_case(ORIGINALS);
    if parts.is_empty() || path.starts_with('/') || parts.iter().any(unsafe_part) {
        return Err(format!("“{path}” isn't a file in Freelancer's folder"));
    }
    Ok(parts.join("/"))
}

/// Every file under `dir`, as (path from `dir` with "/", full path), leaving out hidden ones.
fn files_in(dir: &Path) -> io::Result<Vec<(String, PathBuf)>> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) -> io::Result<()> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_string();
            let kind = entry.file_type()?;
            if name.starts_with('.') || kind.is_symlink() {
                continue;
            }
            let rel = format!("{prefix}{name}");
            if kind.is_dir() { walk(&entry.path(), &format!("{rel}/"), out)?; } else { out.push((rel, entry.path())); }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, "", &mut out)?;
    out.sort_by_key(|(rel, _)| rel.to_lowercase());
    Ok(out)
}

/// Whether Freelancer Mod Manager has mods on in this copy of the game: it keeps the originals
/// beside the changed files as .flmmbak (or, from version 2, in a flmmbak folder).
pub fn flmm_active(dir: &Path) -> bool {
    fn walk(dir: &Path) -> bool {
        fs::read_dir(dir).is_ok_and(|d| d.flatten().any(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if e.file_type().is_ok_and(|t| t.is_dir()) { name != ORIGINALS.to_lowercase() && walk(&e.path()) } else { name.ends_with(".flmmbak") || name == "file.lst" && dir.to_string_lossy().to_lowercase().contains("flmmbak") }
        }))
    }
    walk(dir)
}

// Mods

pub struct Mod {
    pub name: String,
    pub dir: PathBuf,
    /// Choices made: option to item.
    pub chosen: BTreeMap<i64, i64>,
}

/// The folder in a download that holds the mod itself: the one with script.xml or with the game's
/// own folders in it.
fn mod_root(dir: &Path) -> Result<PathBuf, String> {
    let mut level = vec![dir.to_path_buf()];
    for _ in 0..4 {
        let mut next = Vec::new();
        let mut found = Vec::new();
        for d in &level {
            let entries: Vec<_> = fs::read_dir(d).map_err(|e| e.to_string())?.flatten().collect();
            let mut here = false;
            for e in entries {
                let name = e.file_name().to_string_lossy().to_lowercase();
                let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
                here |= if is_dir { matches!(name.as_str(), "data" | "exe" | "dlls") } else { name == "script.xml" };
                if is_dir && !name.starts_with('.') { next.push(e.path()); }
            }
            if here { found.push(d.clone()); }
        }
        found.sort();
        match found.len() {
            0 => level = next,
            1 => return Ok(found.remove(0)),
            _ => {
                let names: Vec<_> = found.iter().filter_map(|f| f.file_name()).map(|n| n.to_string_lossy().to_string()).collect();
                return Err(format!("it holds more than one mod ({}). Add the folder of the one you want instead", names.join(", ")));
            }
        }
    }
    Err("there's no script.xml and no DATA, EXE or DLLS folder in it, so it doesn't look like a Freelancer mod. If it came with its own installer, run that on a separate copy of Freelancer".into())
}

fn read_script(root: &Path) -> Result<Script, String> {
    let main = resolve(root, "script.xml");
    let mut files = Vec::new();
    if main.is_file() { files.push(main.clone()); }
    let mut others: Vec<PathBuf> = fs::read_dir(root).map_err(|e| e.to_string())?.flatten().map(|e| e.path())
        .filter(|p| p.is_file() && *p != main && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml")) && !p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("update.xml")))
        .collect();
    others.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    if !files.is_empty() { files.extend(others); }
    let read: Result<Vec<_>, String> = files.iter().map(|f| Ok((f.file_name().unwrap_or_default().to_string_lossy().to_string(), fs::read(f).map_err(|e| e.to_string())?))).collect();
    Script::parse(&read?)
}

// What the game's files should be

enum Content {
    /// A file from the mod, as it is.
    File(PathBuf, String),
    Text(Lines),
    Bytes(Vec<u8>),
    /// The game's file is taken away.
    Gone,
}

struct Node {
    path: String,
    content: Content,
}

/// Files by their path in lower case.
type Layer = BTreeMap<String, Node>;

impl Content {
    fn bytes(&self) -> Result<Option<Vec<u8>>, String> {
        Ok(match self {
            Content::File(p, _) => Some(fs::read(p).map_err(|e| e.to_string())?),
            Content::Text(l) => Some(flscript::join_lines(l)),
            Content::Bytes(b) => Some(b.clone()),
            Content::Gone => None,
        })
    }
}

/// A Freelancer folder and what Modnip changed in it.
struct Place<'a> {
    dir: &'a Path,
    saves: Option<&'a Path>,
    list: Changes,
}

/// The list kept with the originals.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Changes {
    /// The mods that are in the game, in order.
    mods: Vec<String>,
    files: BTreeMap<String, Changed>,
    /// Folders Modnip made for mods' files.
    dirs: Vec<String>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Changed {
    path: String,
    /// The game had this file, and its original is kept.
    original: bool,
    /// What was put there, and the file's size and time then. Empty until it's written.
    source: String,
    stamp: String,
}

const GONE: &str = "gone";

impl Place<'_> {
    fn open<'a>(dir: &'a Path, saves: Option<&'a Path>) -> io::Result<Place<'a>> {
        let path = dir.join(ORIGINALS).join(LIST);
        let list = match fs::read(&path) {
            // Never carry on without the list: the game's changed files would pass for originals.
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| io::Error::other(format!("{} is damaged, so Modnip can't tell which game files are original: {e}", path.display())))?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Changes::default(),
            Err(e) => return Err(e),
        };
        Ok(Place { dir, saves, list })
    }

    fn save(&self) -> io::Result<()> {
        let folder = self.dir.join(ORIGINALS);
        if self.list.files.is_empty() {
            return match fs::remove_file(folder.join(LIST)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        fs::create_dir_all(&folder)?;
        put(&folder.join(LIST), |tmp| fs::write(tmp, serde_json::to_vec_pretty(&self.list)?))
    }

    /// Where a file is in the game (or among the saves).
    fn at(&self, path: &str) -> Option<PathBuf> {
        if path.to_lowercase().starts_with(SAVES) { Some(resolve(self.saves?, &path[SAVES.len()..])) } else { Some(resolve(self.dir, path)) }
    }

    /// A path the way the game's folder spells it.
    fn named(&self, path: &str) -> String {
        let full = resolve(self.dir, path);
        let plain = || full.strip_prefix(self.dir).map_or_else(|_| path.to_string(), |p| p.to_string_lossy().replace('\\', "/"));
        if !cfg!(windows) { return plain() }
        // Windows opens a file whatever the case, so ask it for the name on disk: of the file, or
        // of the nearest folder that's there already.
        let real = |there: &Path| Some(there.canonicalize().ok()?.strip_prefix(self.dir.canonicalize().ok()?).ok()?.to_path_buf());
        full.ancestors().take_while(|p| p.starts_with(self.dir)).find(|p| p.exists())
            .and_then(|there| Some(real(there)?.join(full.strip_prefix(there).ok()?)))
            .map_or_else(plain, |p| p.to_string_lossy().trim_end_matches('\\').replace('\\', "/"))
    }

    fn kept(&self, path: &str) -> PathBuf {
        resolve(&self.dir.join(ORIGINALS), path)
    }

    /// The game's own version of a file, as it was before any mod.
    fn original(&self, key: &str) -> Option<PathBuf> {
        let path = match self.list.files.get(key) {
            Some(c) => c.original.then(|| self.kept(&c.path))?,
            None => self.at(key)?,
        };
        path.is_file().then_some(path)
    }
}

fn remove_empty(dir: &Path) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir()) { remove_empty(&e.path()); }
    }
    let _ = fs::remove_dir(dir);
}

/// Allow a file to be replaced: files from discs and old mods are often read-only.
fn unlock(path: &Path) {
    if let Ok(meta) = fs::metadata(path) {
        let mut p = meta.permissions();
        if p.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            p.set_readonly(false);
            let _ = fs::set_permissions(path, p);
        }
    }
}

/// Write a file in full beside its place and then swap it in, so it's never half there.
fn put(target: &Path, write: impl Fn(&Path) -> io::Result<()>) -> io::Result<()> {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".modnip-new");
    let tmp = target.with_file_name(name);
    let result = write(&tmp).and_then(|_| {
        unlock(&tmp);
        unlock(target);
        fs::rename(&tmp, target)
    });
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn copy_whole(from: &Path, to: &Path) -> io::Result<()> {
    let copied = fs::copy(from, to)?;
    if copied != fs::metadata(from)?.len() {
        return Err(io::Error::other(format!("{} wasn't copied in full", from.display())));
    }
    Ok(())
}

/// One mod being worked out on top of the ones before it.
struct Build<'a> {
    place: &'a Place<'a>,
    done: &'a Layer,
    layer: Layer,
    /// Files this mod replaces outright rather than edits.
    whole: BTreeSet<String>,
}

impl Build<'_> {
    fn node(&self, key: &str) -> Option<&Node> {
        self.layer.get(key).or_else(|| self.done.get(key))
    }

    fn exists(&self, key: &str) -> bool {
        match self.node(key) {
            Some(n) => !matches!(n.content, Content::Gone),
            None => self.place.original(key).is_some(),
        }
    }

    fn bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        let key = path.to_lowercase();
        let found = match self.node(&key) {
            Some(n) => n.content.bytes()?,
            None => self.place.original(&key).map(fs::read).transpose().map_err(|e| e.to_string())?,
        };
        found.ok_or_else(|| format!("{path} isn't in the game"))
    }

    fn set(&mut self, path: &str, content: Content) {
        // Keep the name the game already uses for it.
        let key = path.to_lowercase();
        let path = self.node(&key).map_or_else(|| self.place.named(path), |n| n.path.clone());
        self.layer.insert(key, Node { path, content });
    }

    fn lines(&self, path: &str) -> Result<Lines, String> {
        match self.node(&path.to_lowercase()) {
            Some(Node { content: Content::Text(l), .. }) => Ok(l.clone()),
            _ => flscript::read_lines(&self.bytes(path)?).map_err(|e| format!("{path} can't be edited: {e}")),
        }
    }

    /// A file's lines, ready to be changed.
    fn text(&mut self, path: &str) -> Result<&mut Lines, String> {
        let key = path.to_lowercase();
        if !matches!(self.layer.get(&key), Some(Node { content: Content::Text(_), .. })) {
            let lines = self.lines(path)?;
            self.set(path, Content::Text(lines));
        }
        match self.layer.get_mut(&key).map(|n| &mut n.content) {
            Some(Content::Text(l)) => Ok(l),
            _ => Err(format!("{path} can't be edited")),
        }
    }

    /// List a .dll in freelancer.ini, whose texts the game then finds by its place in the list.
    fn list_dll(&mut self, name: &str) -> Result<(), String> {
        let lines = self.text("EXE/freelancer.ini")?;
        let span = resources(lines)?;
        lines.insert(span.end, format!("DLL = {name}"));
        Ok(())
    }

    fn add(&mut self, m: &Mod, root: &Path, script: &Script, number: usize) -> Result<(), String> {
        // Files the script copies itself aren't copied where they stand as well.
        let mut scripted = BTreeSet::new();
        for e in script.edits.iter().filter(|e| e.method == Method::CopyFile) {
            scripted.insert(copy_source(e)?.to_lowercase());
        }
        let file = |full: &Path, rel: &str| Content::File(full.to_path_buf(), format!("{}/{rel}", m.name));
        let mut dlls = Vec::new();
        for (rel, full) in files_in(root).map_err(|e| e.to_string())? {
            let key = rel.to_lowercase();
            let Some((top, _)) = key.split_once('/') else {
                // Loose files are the mod's own readmes, apart from .dlls with text.
                if key.ends_with(".dll") { dlls.push((rel, full)); }
                continue;
            };
            if matches!(top, "extras" | "options" | "update") || key.ends_with(".flmmbak") || scripted.contains(&key) {
                continue;
            }
            let path = if key.ends_with("/restart.fl") { "SinglePlayer/Restart.fl".to_string() } else { clean(&rel)? };
            self.whole.insert(path.to_lowercase());
            self.set(&path, file(&full, &rel));
        }
        for (name, full) in dlls {
            let path = format!("EXE/{name}");
            let new = !self.exists(&path.to_lowercase());
            self.whole.insert(path.to_lowercase());
            self.set(&path, file(&full, &name));
            if new { self.list_dll(&name)?; }
        }

        let mut cursors: HashMap<String, usize> = HashMap::new();
        let mut started = BTreeSet::new();
        let (mut with_options, mut with_texts) = (BTreeSet::new(), BTreeSet::new());
        for e in script.edits.iter().filter(|e| script.wanted(e, &m.chosen)) {
            let mut path = clean(&e.file)?;
            if path.eq_ignore_ascii_case("restart.fl") { path = "SinglePlayer/Restart.fl".into(); }
            let key = path.to_lowercase();
            if e.option_values { with_options.insert(path.clone()); }
            if e.resources { with_texts.insert(path.clone()); }
            let result = match e.method {
                Method::CopyFile => {
                    let rel = copy_source(e)?;
                    let full = resolve(root, &rel);
                    if full.is_file() {
                        self.whole.insert(key.clone());
                        self.set(&path, file(&full, &rel));
                        Ok(())
                    } else { Err(format!("{rel} is missing from the mod")) }
                }
                Method::RenameFile => match (self.exists(&key), &e.other) {
                    (false, _) => Err(format!("{path} isn't in the game")),
                    (true, None) => { self.set(&path, Content::Gone); Ok(()) }
                    (true, Some(to)) => {
                        let to = clean(to)?;
                        let bytes = self.bytes(&path)?;
                        self.set(&path, Content::Gone);
                        self.set(&to, Content::Bytes(bytes));
                        Ok(())
                    }
                },
                Method::HexEdit => self.bytes(&path).and_then(|mut bytes| {
                    // The disc's first Freelancer.exe is scrambled until it's patched, so edits would break it.
                    if key == "exe/freelancer.exe" && bytes.get(0x1000..0x1004) != Some(&[0xA1, 0x2C, 0x73, 0x5C]) {
                        return Err("your Freelancer.exe is copy-protected, so it can't be edited".into());
                    }
                    let mut lines = e.sources[0].clone();
                    script.fill_options(&mut lines, &m.chosen)?;
                    e.apply_hex(&lines, &mut bytes)?;
                    self.set(&path, Content::Bytes(bytes));
                    Ok(())
                }),
                _ => {
                    if e.new_file && started.insert(key.clone()) && !cursors.contains_key(&key) {
                        self.set(&path, Content::Text(Lines::new()));
                    }
                    let cursor = cursors.entry(key).or_default();
                    self.text(&path).and_then(|lines| e.apply(lines, cursor))
                }
            };
            match result {
                Err(problem) if !e.ignore_errors => return Err(format!("{problem} ({})", e.place)),
                _ => {}
            }
        }
        for path in with_options {
            if self.exists(&path.to_lowercase()) { script.fill_options(self.text(&path)?, &m.chosen)?; }
        }
        self.fill_texts(script, with_texts, number)
    }

    /// Put the texts from GENERATE… macros in a .dll of their own, and their numbers in the files.
    fn fill_texts(&mut self, script: &Script, paths: BTreeSet<String>, number: usize) -> Result<(), String> {
        if paths.is_empty() { return Ok(()) }
        let ini = self.lines("EXE/freelancer.ini")?;
        let list = resources(&ini)?;
        // The first .dll of texts is the game's own, before the ones in the list.
        let listed = ini[list.first..list.end].iter().filter(|l| l.split('=').next().unwrap_or("").trim().eq_ignore_ascii_case("dll")).count();
        let base = (listed as u32 + 1) << 16;
        let mut dll = TextDll::default();
        for path in paths {
            if !self.exists(&path.to_lowercase()) { continue }
            for line in self.text(&path)?.iter_mut() {
                while let Some(filled) = fill_text(line, script, &mut dll, base)? { *line = filled; }
            }
        }
        if !dll.is_empty() {
            let name = format!("modnip{number}.dll");
            self.set(&format!("EXE/{name}"), Content::Bytes(dll.build()));
            self.list_dll(&name)?;
        }
        Ok(())
    }
}

fn copy_source(e: &flscript::Edit) -> Result<String, String> {
    match &e.other {
        Some(f) => clean(f),
        None => Ok(format!("Options/{}", clean(&e.file)?.rsplit('/').next().unwrap_or_default())),
    }
}

fn resources(lines: &[String]) -> Result<flscript::Span, String> {
    flscript::find_section(lines, &["[Resources]".into()], 0, false, false).ok_or_else(|| "the game's freelancer.ini has no [Resources] list".into())
}

/// The last GENERATESTRRES(…) or GENERATEXMLRES(…) in a line, turned into its text's number:
/// "ids_name = 0 ;GENERATESTRRES("Beam")" becomes "ids_name = 458752".
fn fill_text(line: &str, script: &Script, dll: &mut TextDll, base: u32) -> Result<Option<String>, String> {
    let (Some(at), Some(end)) = (line.rfind("GENERATE"), line.rfind(')')) else { return Ok(None) };
    let infocard = line[at..].starts_with("GENERATEXMLRES(");
    if !infocard && !line[at..].starts_with("GENERATESTRRES(") || end < at + 15 {
        return Ok(None);
    }
    // It stands for the value it's written in: after the last comma before it, or the "=".
    let Some(start) = line[..at].rfind([',', '=']) else { return Ok(None) };
    let given = line[at + 15..end].trim();
    let text = match given.strip_prefix('"').and_then(|g| g.strip_suffix('"')) {
        Some(t) => t.to_string(),
        None => {
            let named = if infocard { &script.infocards } else { &script.strings };
            named.get(&given.to_lowercase()).cloned().ok_or_else(|| format!("the in-game text “{}” is missing from the mod's script", flscript::readable(given)))?
        }
    };
    let id = base + dll.add(&flscript::readable(&text), infocard)?;
    Ok(Some(format!("{} {id}{}", &line[..=start], &line[end + 1..])))
}

// Putting it in place

#[derive(Debug, Default)]
pub struct Outcome {
    pub warnings: Vec<String>,
    /// Mods whose changes couldn't be made; nothing of them is in the game.
    pub failed: Vec<String>,
    /// Nothing was changed, and why. The mods in the game are still the ones in `mods`.
    pub blocked: Option<String>,
    pub mods: Vec<String>,
}

/// Make the game's files what they should be with exactly these mods on, in this order.
/// `taken`: files among the saves that another copy's mods have changed.
pub fn apply(dir: &Path, saves: Option<&Path>, mods: &[Mod], taken: &BTreeSet<String>) -> io::Result<Outcome> {
    let mut place = Place::open(dir, saves)?;
    let mut out = Outcome { mods: place.list.mods.clone(), ..Default::default() };
    if mods.is_empty() && place.list.files.is_empty() && place.list.mods.is_empty() {
        out.mods.clear();
        return Ok(out);
    }
    if flmm_active(dir) {
        out.blocked = Some("Freelancer Mod Manager has mods on in this game. Open it and deactivate them first, so Modnip starts from the game's original files.".into());
        return Ok(out);
    }

    let mut done = Layer::new();
    let mut by: HashMap<String, String> = HashMap::new();
    let mut on: Vec<(String, bool)> = Vec::new();
    let mut idle = Vec::new();
    for m in mods {
        let mut build = Build { place: &place, done: &done, layer: Layer::new(), whole: BTreeSet::new() };
        let result = mod_root(&m.dir).and_then(|root| {
            let script = read_script(&root)?;
            build.add(m, &root, &script, on.len() + 1)?;
            if build.layer.is_empty() {
                if script.choices.is_empty() { return Err("it doesn't change anything in the game".into()); }
                if !place.list.mods.contains(&m.name) { idle.push(format!("{} is on, but changes nothing with the options chosen for it. Choose others in its options.", m.name)); }
            }
            if let Some(k) = build.layer.keys().find(|k| k.starts_with(SAVES)) {
                if saves.is_none() { return Err("your saved games folder wasn't found".into()); }
                if taken.contains(k) { return Err("it changes how a new game starts, which mods in another copy of Freelancer already do. Turn those off first".into()); }
            }
            Ok(script.exclusive)
        });
        let Build { layer, whole, .. } = build;
        match result {
            Err(problem) => {
                out.warnings.push(format!("{} couldn't be turned on: {problem}.", m.name));
                out.failed.push(m.name.clone());
            }
            Ok(exclusive) => {
                let mut lost: BTreeMap<&String, Vec<&String>> = BTreeMap::new();
                for k in &whole {
                    if let Some(other) = by.get(k) { lost.entry(other).or_default().push(k); }
                }
                for (other, files) in lost {
                    let more = if files.len() > 1 { format!(" and {} more", files.len() - 1) } else { String::new() };
                    out.warnings.push(format!("{} replaces {}{more}, which {other} also changes. If something's missing from {other}, move it below {} in the mod order.", m.name, files[0], m.name));
                }
                for (k, node) in layer {
                    if k != FREELANCER_INI { by.insert(k.clone(), m.name.clone()); }
                    done.insert(k, node);
                }
                on.push((m.name.clone(), exclusive));
            }
        }
    }
    if on.len() > 1 {
        for (name, _) in on.iter().filter(|(_, exclusive)| *exclusive) {
            out.warnings.push(format!("{name} is made to be the only mod that's on, so others may not work with it."));
        }
    }

    out.warnings.extend(idle);

    // What differs from what's there now.
    let mut todo: Vec<(String, Node, String, Option<Vec<u8>>)> = Vec::new();
    let wanted: BTreeSet<String> = done.keys().filter(|k| !matches!(done[*k].content, Content::Gone) || place.original(k).is_some()).cloned().collect();
    for (key, node) in done.into_iter().filter(|(k, _)| wanted.contains(k)) {
        let (source, bytes) = match &node.content {
            Content::File(p, id) => (format!("{id} {}", fingerprint(p).unwrap_or_default()), None),
            Content::Gone => (GONE.to_string(), None),
            c => {
                let bytes = c.bytes().map_err(io::Error::other)?.unwrap_or_default();
                (crate::halo::sha1_hex(&bytes), Some(bytes))
            }
        };
        let same = place.list.files.get(&key).is_some_and(|c| c.source == source && !c.stamp.is_empty() && c.stamp == stamp(place.at(&c.path).as_deref()));
        if !same { todo.push((key, node, source, bytes)); }
    }
    let back: Vec<String> = place.list.files.keys().filter(|k| !wanted.contains(*k)).cloned().collect();
    let names: Vec<String> = on.into_iter().map(|(n, _)| n).collect();
    if todo.is_empty() && back.is_empty() {
        if place.list.mods != names {
            place.list.mods = names.clone();
            place.save()?;
        }
        out.mods = names;
        return Ok(out);
    }
    if crate::running::game_running(dir) {
        out.warnings.clear();
        out.failed.clear();
        out.blocked = Some("Freelancer is running. Close it first, then change its mods.".into());
        return Ok(out);
    }

    // Keep the originals first, and write down that they're kept, before changing anything.
    let mut new = false;
    for (key, node, _, _) in &todo {
        if place.list.files.contains_key(key) { continue }
        let Some(target) = place.at(&node.path) else { continue };
        let original = target.is_file();
        if original {
            let kept = place.kept(&node.path);
            fs::create_dir_all(kept.parent().unwrap_or(dir))?;
            put(&kept, |tmp| copy_whole(&target, tmp))?;
        }
        place.list.files.insert(key.clone(), Changed { path: node.path.clone(), original, ..Default::default() });
        new = true;
    }
    if new { place.save()?; }

    let mut result = Ok(());
    let mut spent = Vec::new();
    for key in &back {
        result = put_back(&mut place, key, &mut out.warnings).map(|kept| spent.extend(kept));
        if result.is_err() { break }
    }
    if result.is_ok() {
        for (key, node, source, bytes) in &todo {
            result = write_node(&mut place, key, node, source, bytes.as_deref(), &mut out.warnings);
            if result.is_err() { break }
        }
    }
    if result.is_ok() { place.list.mods = names.clone(); }
    // Deepest first, so a folder is empty once the ones in it are gone.
    let mut dirs = std::mem::take(&mut place.list.dirs);
    dirs.sort_by_key(|d| std::cmp::Reverse(d.len()));
    place.list.dirs = dirs.into_iter().filter(|d| fs::remove_dir(resolve(dir, d)).is_err_and(|e| e.kind() != io::ErrorKind::NotFound)).collect();
    place.save()?;
    // Originals that are back in the game go only once the list no longer counts on them.
    for kept in spent {
        unlock(&kept);
        let _ = fs::remove_file(&kept);
    }
    remove_empty(&dir.join(ORIGINALS));
    result?;
    out.mods = names;
    Ok(out)
}

/// A file's size and time, or that there's no file.
fn stamp(path: Option<&Path>) -> String {
    path.and_then(fingerprint).unwrap_or_else(|| GONE.into())
}

/// If a file isn't as Modnip left it, someone changed it since: keep that version too.
fn keep_changed(place: &Place, changed: &Changed, target: &Path, warnings: &mut Vec<String>) -> io::Result<()> {
    if changed.stamp.is_empty() || !target.is_file() || stamp(Some(target)) == changed.stamp {
        return Ok(());
    }
    let to = place.dir.join(ORIGINALS).join(CHANGED).join(crate::service::now().to_string()).join(&changed.path);
    fs::create_dir_all(to.parent().unwrap_or(place.dir))?;
    fs::copy(target, &to)?;
    warnings.push(format!("{} was changed outside Modnip, so that version was kept in {}.", changed.path, to.display()));
    Ok(())
}

/// Put a file back as the game had it. Returns the kept original, which isn't needed any more.
fn put_back(place: &mut Place, key: &str, warnings: &mut Vec<String>) -> io::Result<Option<PathBuf>> {
    let changed = place.list.files[key].clone();
    let Some(target) = place.at(&changed.path) else { return Ok(None) };
    keep_changed(place, &changed, &target, warnings)?;
    if changed.original {
        let kept = place.kept(&changed.path);
        if !kept.is_file() {
            return Err(io::Error::other(format!("the original of {} is missing from {}", changed.path, place.dir.join(ORIGINALS).display())));
        }
        put(&target, |tmp| copy_whole(&kept, tmp))?;
        place.list.files.remove(key);
        return Ok(Some(kept));
    } else {
        if target.is_file() {
            unlock(&target);
            fs::remove_file(&target)?;
        }
        place.list.files.remove(key);
    }
    Ok(None)
}

fn write_node(place: &mut Place, key: &str, node: &Node, source: &str, bytes: Option<&[u8]>, warnings: &mut Vec<String>) -> io::Result<()> {
    let changed = place.list.files[key].clone();
    let Some(target) = place.at(&changed.path) else { return Ok(()) };
    keep_changed(place, &changed, &target, warnings)?;
    match &node.content {
        Content::Gone => if target.is_file() {
            unlock(&target);
            fs::remove_file(&target)?;
        },
        content => {
            // Remember the folders this makes, to take them away again.
            if !key.starts_with(SAVES) {
                let mut upto = String::new();
                for part in changed.path.split('/').rev().skip(1).collect::<Vec<_>>().into_iter().rev() {
                    upto = if upto.is_empty() { part.to_string() } else { format!("{upto}/{part}") };
                    let folder = resolve(place.dir, &upto);
                    if !folder.is_dir() {
                        fs::create_dir(&folder)?;
                        place.list.dirs.push(upto.clone());
                    }
                }
            } else if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            put(&target, |tmp| match content {
                Content::File(from, _) => copy_whole(from, tmp),
                _ => fs::write(tmp, bytes.unwrap_or_default()),
            })?;
        }
    }
    if let Some(c) = place.list.files.get_mut(key) {
        c.source = source.to_string();
        c.stamp = stamp(Some(&target));
    }
    Ok(())
}

/// The mods Modnip has put in this copy of the game, in order.
pub fn mods_in(dir: &Path) -> Vec<String> {
    Place::open(dir, None).map(|p| p.list.mods).unwrap_or_default()
}

/// Whether Modnip has changed anything in this copy of the game.
pub fn changed(dir: &Path) -> bool {
    dir.join(ORIGINALS).join(LIST).is_file()
}

/// Files among the saves that mods in this copy of the game have changed.
pub fn saves_changed(dir: &Path) -> BTreeSet<String> {
    Place::open(dir, None).map(|p| p.list.files.into_keys().filter(|k| k.starts_with(SAVES)).collect()).unwrap_or_default()
}

/// Copy the game to an empty folder as it was before any mods.
pub fn copy_clean(from: &Path, to: &Path) -> Result<(), String> {
    if flmm_active(from) {
        return Err("Freelancer Mod Manager has mods on in this game. Open it and deactivate them first, so the copy is clean.".into());
    }
    let place = Place::open(from, None).map_err(|e| e.to_string())?;
    let copy = |source: &Path, path: &str| -> io::Result<()> {
        let dest = to.join(path);
        fs::create_dir_all(dest.parent().unwrap_or(to))?;
        copy_whole(source, &dest)?;
        unlock(&dest);
        Ok(())
    };
    for (path, full) in files_in(from).map_err(|e| e.to_string())? {
        let key = path.to_lowercase();
        if key.starts_with(&format!("{}/", ORIGINALS.to_lowercase())) || place.list.files.contains_key(&key) {
            continue;
        }
        copy(&full, &path).map_err(|e| format!("Copying Freelancer failed: {e}"))?;
    }
    for c in place.list.files.values().filter(|c| c.original && !c.path.to_lowercase().starts_with(SAVES)) {
        copy(&place.kept(&c.path), &c.path).map_err(|e| format!("Copying Freelancer failed: {e}"))?;
    }
    Ok(())
}

// For the game's page

#[derive(Debug, Serialize)]
pub struct ItemInfo { id: i64, name: String }

#[derive(Debug, Serialize)]
pub struct ChoiceInfo { id: i64, name: String, label: bool, checkbox: bool, items: Vec<ItemInfo>, picked: i64 }

#[derive(Debug, Default, Serialize)]
pub struct ModInfo {
    pub name: String,
    author: String,
    description: String,
    choices: Vec<ChoiceInfo>,
    /// Why it can't be used, found before turning it on.
    problem: Option<String>,
}

/// What a mod's script says about it, and what it lets you choose.
pub fn describe(m: &Mod) -> ModInfo {
    match mod_root(&m.dir).and_then(|root| read_script(&root)) {
        Err(problem) => ModInfo { name: m.name.clone(), problem: Some(problem), ..Default::default() },
        Ok(script) => ModInfo {
            name: m.name.clone(),
            problem: None,
            choices: script.choices.iter().map(|c| ChoiceInfo {
                id: c.id, name: c.name.clone(), label: c.label, checkbox: c.checkbox,
                items: c.items.iter().map(|i| ItemInfo { id: i.id, name: i.name.clone() }).collect(),
                picked: c.picked(&m.chosen).map_or(0, |i| i.id),
            }).collect(),
            author: script.author,
            description: script.description,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Setup { _tmp: tempfile::TempDir, game: PathBuf, saves: PathBuf, mods: PathBuf }

    const INI: &str = "[Freelancer]\r\nx = 1\r\n\r\n[Resources]\r\nDLL = InfoCards.dll\r\nDLL = MiscText.dll\r\n\r\n[Data]\r\ny = 1\r\n";

    fn setup() -> Setup {
        let tmp = tempfile::tempdir().unwrap();
        let s = Setup { game: tmp.path().join("Freelancer"), saves: tmp.path().join("saves"), mods: tmp.path().join("mods"), _tmp: tmp };
        for (f, t) in [("EXE/Freelancer.exe", "exe"), ("EXE/freelancer.ini", INI), ("DATA/goods.ini", "[Good]\r\nnickname = a\r\nprice = 1\r\n"), ("DATA/SHIPS/ship.3db", "ship")] {
            write(&s.game.join(f), t);
        }
        s
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    impl Setup {
        fn a_mod(&self, name: &str, files: &[(&str, &str)]) -> Mod {
            for (f, t) in files { write(&self.mods.join(name).join(f), t); }
            Mod { name: name.into(), dir: self.mods.join(name), chosen: BTreeMap::new() }
        }
        fn apply(&self, mods: &[&Mod]) -> Outcome {
            let mods: Vec<Mod> = mods.iter().map(|m| Mod { name: m.name.clone(), dir: m.dir.clone(), chosen: m.chosen.clone() }).collect();
            apply(&self.game, Some(&self.saves), &mods, &BTreeSet::new()).unwrap()
        }
        fn read(&self, path: &str) -> String { flscript::to_text(&fs::read(self.game.join(path)).unwrap()) }
        /// Every file in the game and the saves.
        fn all(&self) -> Vec<(String, Vec<u8>)> {
            files_in(self.game.parent().unwrap()).unwrap().into_iter().filter(|(p, _)| !p.starts_with("mods/")).map(|(p, f)| (p, fs::read(f).unwrap())).collect()
        }
    }

    fn price(to: u32) -> String {
        format!("<script>\n<data file=\"data\\GOODS.ini\" method=\"sectionreplace\">\n<section>\n[Good]\nnickname = a\n</section>\n<dest>\nprice = 1\n</dest>\n<source>\nprice = {to}\nids_name = 0 ;GENERATESTRRES(\"Gun {to}\")\n</source>\n</data>\n</script>")
    }

    #[test]
    fn turning_mods_off_puts_every_file_back() {
        let s = setup();
        let before = s.all();
        let files = s.a_mod("Files", &[("Pack/data/ships/SHIP.3db", "new ship"), ("Pack/DATA/NEW/Deep/x.ini", "x"), ("Pack/readme.txt", "hi"), ("Pack/Names.dll", "names"), ("Pack/data/restart.fl", "save")]);
        let script = s.a_mod("Script", &[("script.xml", &price(5))]);
        let out = s.apply(&[&files, &script]);
        assert!(out.warnings.is_empty() && out.blocked.is_none(), "{out:?}");
        assert_eq!(s.read("DATA/SHIPS/ship.3db"), "new ship");
        assert_eq!(fs::read_to_string(s.saves.join("Restart.fl")).unwrap(), "save");
        assert!(!s.game.join("readme.txt").exists());
        // Names.dll is third in the list, so the script's own texts are in the fourth.
        assert!(s.read("EXE/freelancer.ini").contains("DLL = MiscText.dll\r\nDLL = Names.dll\r\nDLL = modnip2.dll\r\n"));
        assert_eq!(s.read("DATA/goods.ini"), format!("[Good]\r\nnickname = a\r\nprice = 5\r\nids_name = {}\r\n", (4 << 16) + 1));
        assert!(s.read("EXE/modnip2.dll").starts_with("MZ"));

        s.apply(&[&script]);
        assert_eq!(s.read("DATA/SHIPS/ship.3db"), "ship");
        assert!(!s.game.join("DATA/NEW").exists(), "folders the mod added go too");
        assert!(s.read("DATA/goods.ini").contains(&format!("ids_name = {}", (3 << 16) + 1)), "numbered again without the other .dll");
        s.apply(&[]);
        let _ = fs::remove_dir(&s.saves);
        assert_eq!(s.all(), before);
        assert!(!s.game.join(ORIGINALS).exists());
    }

    #[test]
    fn a_mod_that_doesnt_fit_changes_nothing() {
        let s = setup();
        let (one, two) = (s.a_mod("One", &[("script.xml", &price(5))]), s.a_mod("Two", &[("script.xml", &price(9)), ("DATA/two.ini", "2")]));
        let out = s.apply(&[&one, &two]);
        assert_eq!((out.failed, out.mods), (vec!["Two".to_string()], vec!["One".to_string()]));
        assert!(out.warnings[0].contains("price = 1") && out.warnings[0].contains("script.xml, line 2"), "{:?}", out.warnings);
        assert!(s.read("DATA/goods.ini").contains("price = 5") && !s.game.join("DATA/two.ini").exists());
        let out = s.apply(&[&s.a_mod("Bad", &[("script.xml", "<script>\n<data file=\"..\\..\\x.ini\" method=\"append\" newfile=\"true\">\n<source>\nx\n</source>\n</data>\n</script>")])]);
        assert_eq!(out.failed, ["Bad"]);
    }

    #[test]
    fn later_mods_win_and_say_so() {
        let s = setup();
        let (a, b) = (s.a_mod("A", &[("DATA/SHIPS/ship.3db", "a")]), s.a_mod("B", &[("DATA/SHIPS/ship.3db", "bb")]));
        let out = s.apply(&[&a, &b]);
        assert_eq!(s.read("DATA/SHIPS/ship.3db"), "bb");
        assert!(out.warnings[0].contains("B replaces data/ships/ship.3db, which A also changes"), "{:?}", out.warnings);
        s.apply(&[&b, &a]);
        assert_eq!(s.read("DATA/SHIPS/ship.3db"), "a");
    }

    #[test]
    fn your_own_changes_and_flmm_are_respected() {
        let s = setup();
        let a = s.a_mod("A", &[("DATA/SHIPS/ship.3db", "a")]);
        s.apply(&[&a]);
        write(&s.game.join("DATA/SHIPS/ship.3db"), "edited by hand");
        let out = s.apply(&[]);
        assert_eq!(s.read("DATA/SHIPS/ship.3db"), "ship");
        assert_eq!(out.warnings.len(), 1);
        assert!(files_in(&s.game.join(ORIGINALS)).unwrap().iter().any(|(_, f)| fs::read(f).unwrap() == b"edited by hand"));

        write(&s.game.join("DATA/goods.ini.flmmbak"), "original");
        let out = s.apply(&[&a]);
        assert!(out.blocked.is_some() && out.mods.is_empty());
        assert_eq!(s.read("DATA/SHIPS/ship.3db"), "ship");
        assert!(copy_clean(&s.game, &s.mods.join("copy")).is_err());
    }

    #[test]
    fn a_copy_is_the_game_without_mods() {
        let s = setup();
        let before: Vec<_> = files_in(&s.game).unwrap().into_iter().map(|(p, f)| (p, fs::read(f).unwrap())).collect();
        s.apply(&[&s.a_mod("A", &[("DATA/SHIPS/ship.3db", "a"), ("DATA/new.ini", "n"), ("script.xml", &price(3))])]);
        let to = s.mods.join("copy");
        copy_clean(&s.game, &to).unwrap();
        let after: Vec<_> = files_in(&to).unwrap().into_iter().map(|(p, f)| (p, fs::read(f).unwrap())).collect();
        assert_eq!(after, before);
        assert!(is_install(&to));
    }

    #[test]
    fn a_mod_whose_options_change_nothing_can_be_on() {
        let s = setup();
        let options = "<script><header name=\"M\"><options><option name=\"Which\"><item name=\"None\"></item><item name=\"Dear\"></item></option></options></header>\n<data file=\"DATA\\goods.ini\" method=\"sectionappend\" options=\"1:2\">\n<section>\n[Good]\nnickname = a\n</section>\n<source>\nextra = 1\n</source>\n</data></script>";
        let mut m = s.a_mod("M", &[("script.xml", options)]);
        let out = s.apply(&[&m]);
        assert_eq!((out.mods.len(), out.warnings.len()), (1, 1), "{out:?}");
        assert!(s.apply(&[&m]).warnings.is_empty() || !changed(&s.game));
        m.chosen.insert(1, 2);
        assert!(s.apply(&[&m]).warnings.is_empty());
        assert!(s.read("DATA/goods.ini").contains("extra = 1"));
        s.apply(&[]);
        assert!(!changed(&s.game) && !s.read("DATA/goods.ini").contains("extra"));
    }

    #[test]
    fn names_copies_and_downloads() {
        assert_eq!(copy_key("Discovery", &[]), "custom-freelancer--discovery");
        assert_eq!(copy_key("Discovery", &["custom-freelancer--discovery".into()]), "custom-freelancer--discovery-2");
        assert!(!is_copy(&crate::games::custom_key("Freelancer  Discovery", &[])));
        assert_eq!(mod_name("Beam Weapons.zip"), "Beam Weapons");
    }

    #[test]
    fn renames_and_unchanged_files_are_left_alone() {
        let s = setup();
        let ghost = s.a_mod("Ghost", &[("script.xml", "<script>\n<data file=\"DATA\\SHIPS\\ship.3db\" method=\"renamefile\" newfilename=\"DATA\\SHIPS\\ship_.3db\">\n</data>\n</script>")]);
        s.apply(&[&ghost]);
        assert!(!s.game.join("DATA/SHIPS/ship.3db").exists());
        assert_eq!(s.read("DATA/SHIPS/ship_.3db"), "ship");
        let time = fs::metadata(s.game.join("DATA/SHIPS/ship_.3db")).unwrap().modified().unwrap();
        s.apply(&[&ghost, &s.a_mod("Other", &[("DATA/o.ini", "o")])]);
        assert_eq!(fs::metadata(s.game.join("DATA/SHIPS/ship_.3db")).unwrap().modified().unwrap(), time);
        s.apply(&[]);
        assert_eq!(s.read("DATA/SHIPS/ship.3db"), "ship");
    }

    /// Each mod in "mods" goes on and comes off again, with every one of its choices.
    #[test]
    #[ignore = "needs a copy of Freelancer"]
    fn real_mods_go_on_and_off() {
        let base = PathBuf::from(std::env::var("MODNIP_FL_TEST").unwrap());
        let read = |d: &Path| files_in(d).unwrap().into_iter().map(|(p, f)| (p, fs::read(f).unwrap())).collect::<Vec<_>>();
        let before = read(&base.join("game"));
        let mut failed = 0;
        for entry in fs::read_dir(base.join("mods")).unwrap().flatten() {
            let script = read_script(&mod_root(&entry.path()).unwrap()).unwrap();
            let mut tries = vec![BTreeMap::new()];
            for c in &script.choices { tries.extend(c.items.iter().map(|i| BTreeMap::from([(c.id, i.id)]))); }
            for chosen in tries {
                let tmp = tempfile::tempdir().unwrap();
                copy_clean(&base.join("game"), tmp.path()).unwrap();
                let m = [Mod { name: entry.file_name().to_string_lossy().into(), dir: entry.path(), chosen }];
                let out = apply(tmp.path(), None, &m, &BTreeSet::new()).unwrap();
                println!("{} {:?}: {:?}, {} files changed", m[0].name, m[0].chosen, out.warnings, Place::open(tmp.path(), None).unwrap().list.files.len());
                failed += out.failed.len();
                apply(tmp.path(), None, &[], &BTreeSet::new()).unwrap();
                assert!(read(tmp.path()) == before, "{} left something behind", m[0].name);
            }
        }
        assert_eq!(failed, 0);
    }

    /// Against Freelancer Mod Manager's own result: set MODNIP_FL_TEST to a folder with "game"
    /// (original files), "mods" and "expected" (the game after FLMM), and MODNIP_FL_MODS to the
    /// mods that were on, in order, separated by commas.
    #[test]
    #[ignore = "needs a copy of Freelancer"]
    fn matches_freelancer_mod_manager() {
        let base = PathBuf::from(std::env::var("MODNIP_FL_TEST").unwrap());
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("game");
        copy_clean(&base.join("game"), &game).unwrap();
        let mods: Vec<Mod> = std::env::var("MODNIP_FL_MODS").unwrap().split(',').map(|n| Mod { name: n.into(), dir: base.join("mods").join(n), chosen: BTreeMap::new() }).collect();
        let out = apply(&game, None, &mods, &BTreeSet::new()).unwrap();
        println!("{:#?}", out.warnings);
        assert!(out.failed.is_empty() && out.blocked.is_none(), "{out:?}");
        let mut different = 0;
        for (path, full) in files_in(&base.join("expected")).unwrap().into_iter().filter(|(p, _)| p.to_lowercase().ends_with(".ini")) {
            let tidy = |f: &Path| -> Lines { flscript::read_lines(&fs::read(f).unwrap()).unwrap().into_iter().filter(|l| !l.is_empty() && !l.contains("flmm") && !l.contains("modnip")).collect() };
            let (theirs, ours) = (tidy(&full), tidy(&resolve(&game, &path)));
            let wrong: Vec<_> = theirs.iter().zip(&ours).filter(|(a, b)| !flscript::same_line(a, b)).collect();
            if theirs.len() != ours.len() || !wrong.is_empty() {
                different += 1;
                println!("{path}: {} lines, FLMM has {}; first differences: {:#?}", ours.len(), theirs.len(), &wrong[..wrong.len().min(5)]);
            }
        }
        assert_eq!(different, 0);
        if let Ok(to) = std::env::var("MODNIP_FL_KEEP") { fs::write(to, fs::read(game.join("EXE/modnip2.dll")).unwrap()).unwrap(); }
        let none = apply(&game, None, &[], &BTreeSet::new()).unwrap();
        assert!(none.warnings.is_empty());
        let read = |d: &Path| files_in(d).unwrap().into_iter().map(|(p, f)| (p, fs::read(f).unwrap())).collect::<Vec<_>>();
        assert!(read(&game) == read(&base.join("game")), "every file is back");
    }
}
