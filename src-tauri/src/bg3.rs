//! Baldur's Gate 3: mods are .pak files directly in the game's own Mods folder, and each one also
//! needs an entry in modsettings.lsx, the game's list of mods that are on, in load order.
//! The entry's details (the mod's id, name, folder and version) are in a meta.lsx inside the .pak.
//!
//! Modnip only adds, updates and removes its own entries. The game's own ones, and mods from the
//! in-game mod manager or another mod manager, stay as they are and in the order they were in.
//! Patch 7 and later is supported (before that the file had a separate ModOrder list).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::linker;
use crate::service::GameStatus;
use crate::state::State;

pub const KEY: &str = "bg3";
/// The Script Extender's loader. It downloads and updates the extender itself when the game starts.
pub const EXTENDER_DLL: &str = "DWrite.dll";

/// The main campaign from Patch 8 on, and the one before it.
const GUSTAV_X: (&str, &str) = ("GustavX", "cb555efe-2d9e-131f-8195-a89329d218ea");
const GUSTAV_DEV: (&str, &str) = ("GustavDev", "28ac9ce2-2aba-8cda-b3b5-6e922f71b6b8");

/// Parts of the game itself. Mods list these as needed, but they're always there.
const BUILT_IN: &[&str] = &[
    GUSTAV_X.1,
    GUSTAV_DEV.1,
    "991c9c7a-fb80-40cb-8f0d-b92d4e80e9b1", // Gustav
    "ed539163-bb70-431b-96a7-f5b2eda5376b", // Shared
    "3d0c5ff8-c95d-c907-ff3e-34b204f1c630", // SharedDev
    "9dff4c3b-fda7-43de-a763-ce1383039999", // Engine
    "e842840a-2449-588c-b0c4-22122cfce31b", // DiceSet_01 to DiceSet_07
    "b176a0ac-d79f-ed9d-5a87-5c2c80874e10",
    "e0a4d990-7b9b-8fa9-d7c6-04017c6cf5b1",
    "77a2155f-4b35-4f0c-e7ff-4338f91426a4",
    "6efc8f44-cc2a-0273-d4b1-681d3faa411b",
    "ee4989eb-aab8-968f-8674-812ea2f4bfd7",
    "bf19bab4-4908-ef39-9065-ced469c0f877",
    "b77b6210-ac50-4cb1-a3d5-5702fb9c744c", // Honour
    "767d0062-d82c-279c-e16b-dfee7fe94cdd", // HonourX
    "ee5a55ff-eb38-0b27-c5b0-f358dc306d34", // ModBrowser
    "630daa32-70f8-3da5-41b9-154fe8410236", // MainUI
    "e1ce736b-52e6-e713-e9e7-e6abbb15a198", // CrossplayUI
    "55ef175c-59e3-b44b-3fb2-8f86acc5d550", // PhotoMode
];

pub fn is_bg3(key: &str) -> bool {
    key == KEY
}

pub fn is_pak(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pak"))
}

// Where things are

/// The game's folder for saves, settings and mods:
/// %LOCALAPPDATA%\Larian Studios\Baldur's Gate 3, inside the Proton prefix on Linux.
pub fn data_dir(install_dir: &Path) -> Option<PathBuf> {
    let ours = |local: PathBuf| local.join("Larian Studios").join("Baldur's Gate 3");
    let native = dirs::data_local_dir().map(ours);
    if cfg!(windows) {
        return native;
    }
    let proton = local_app_data(install_dir).map(ours);
    // The Windows version (Proton) and the Steam Deck's native one can both have been played:
    // use the one whose mod list the game wrote last.
    let written = |d: &Option<PathBuf>| d.as_ref().and_then(|d| fs::metadata(settings_in(d)).ok()?.modified().ok());
    if proton.is_some() && (written(&proton) >= written(&native)) { proton } else { native }
}

/// Windows' Local AppData folder as the game sees it.
fn local_app_data(install_dir: &Path) -> Option<PathBuf> {
    if cfg!(windows) {
        return dirs::data_local_dir();
    }
    let prefix = install_dir.parent()?.parent()?.join("compatdata/1086940/pfx/drive_c/users/steamuser/AppData/Local");
    prefix.is_dir().then_some(prefix)
}

fn settings_in(data_dir: &Path) -> PathBuf {
    data_dir.join("PlayerProfiles").join("Public").join("modsettings.lsx")
}

/// The mod list that goes with a Mods folder.
fn settings_for(mods_folder: &Path) -> Option<PathBuf> {
    mods_folder.parent().map(settings_in)
}

/// The version of the Script Extender the loader downloaded, once the game has been started with it.
pub fn extender_version(install_dir: &Path) -> Option<String> {
    let mut stack = vec![(local_app_data(install_dir)?.join("BG3ScriptExtender"), 0)];
    let mut best: Option<Vec<u32>> = None;
    while let Some((dir, depth)) = stack.pop() {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = e.path();
            if path.is_dir() && depth < 4 {
                stack.push((path, depth + 1));
            } else if e.file_name().eq_ignore_ascii_case("BG3ScriptExtender.dll") {
                let v = crate::fileinfo::file_version(&path).map(|v| v.split('.').filter_map(|p| p.parse().ok()).collect());
                best = best.max(v);
            }
        }
    }
    best.map(|v| v.iter().map(u32::to_string).collect::<Vec<_>>().join("."))
}

/// Put the Script Extender's loader in the game's bin folder, from its release's .zip.
pub fn install_extender(zip: &[u8], install_dir: &Path) -> io::Result<()> {
    let bin = install_dir.join("bin");
    if !bin.is_dir() {
        return Err(io::Error::other("The game's bin folder wasn't found."));
    }
    let dll = crate::loaders::zip_entry(zip, EXTENDER_DLL).ok_or_else(|| io::Error::other("That download didn't contain the Script Extender."))?;
    fs::write(bin.join(EXTENDER_DLL), dll)
}

// Reading .pak files

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Module {
    pub uuid: String,
    pub name: String,
    pub folder: String,
    pub md5: String,
    pub version: String,
    pub handle: String,
    /// Mods this one needs, as (id, name).
    pub needs: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pak {
    /// None for a .pak that only replaces the game's own files. The game loads those without an entry.
    pub module: Option<Module>,
    pub needs_extender: bool,
}

fn bad(text: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, text)
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

struct PakFile {
    name: String,
    offset: u64,
    part: u32,
    method: u8,
    packed: u64,
    size: u64,
}

/// The files in a .pak (Larian's LSPK format, versions 15, 16 and 18: every release of the game).
fn list_files(file: &mut fs::File) -> io::Result<Vec<PakFile>> {
    let total = file.metadata()?.len();
    let mut head = [0u8; 21];
    file.read_exact(&mut head)?;
    if &head[..4] != b"LSPK" {
        return Err(bad("it isn't a Baldur's Gate 3 .pak file"));
    }
    let version = u32_at(&head, 4);
    let entry = match version { 15 | 16 => 296, 18 => 272, v => return Err(bad(&format!("it's in a .pak format Modnip doesn't know (version {v})"))) };
    if head[20] & 4 != 0 {
        return Err(bad("it's packed as one solid block, which Modnip can't read"));
    }
    file.seek(SeekFrom::Start(u64_at(&head, 8)))?;
    let mut sizes = [0u8; 8];
    file.read_exact(&mut sizes)?;
    let (count, packed) = (u32_at(&sizes, 0) as usize, u32_at(&sizes, 4) as u64);
    if packed > total || count > 1_000_000 {
        return Err(bad("the file is damaged"));
    }
    let mut data = vec![0u8; packed as usize];
    file.read_exact(&mut data)?;
    let list = lz4_block(&data, count * entry)?;
    Ok(list.chunks_exact(entry).map(|e| {
        let name = &e[..256];
        let name = String::from_utf8_lossy(&name[..name.iter().position(|&b| b == 0).unwrap_or(256)]).replace('\\', "/");
        if version == 18 {
            let offset = u32_at(e, 256) as u64 | (u16::from_le_bytes([e[260], e[261]]) as u64) << 32;
            PakFile { name, offset, part: e[262] as u32, method: e[263] & 0x0f, packed: u32_at(e, 264) as u64, size: u32_at(e, 268) as u64 }
        } else {
            PakFile { name, offset: u64_at(e, 256), packed: u64_at(e, 264), size: u64_at(e, 272), part: u32_at(e, 280), method: (u32_at(e, 284) & 0x0f) as u8 }
        }
    }).collect())
}

/// Unpack an LZ4 block (no frame around it) of a known size.
fn lz4_block(data: &[u8], size: usize) -> io::Result<Vec<u8>> {
    let damaged = || bad("the file is damaged");
    let mut out: Vec<u8> = Vec::new();
    let mut at = 0;
    // A length of 15 goes on in the next bytes, until one that isn't 255.
    let more = |at: &mut usize, len: usize| -> io::Result<usize> {
        let mut len = len;
        if len == 15 {
            loop {
                let b = *data.get(*at).ok_or_else(damaged)?;
                *at += 1;
                len += b as usize;
                if b != 255 { break; }
            }
        }
        Ok(len)
    };
    while at < data.len() {
        let token = data[at];
        at += 1;
        let literals = more(&mut at, (token >> 4) as usize)?;
        out.extend_from_slice(data.get(at..at + literals).ok_or_else(damaged)?);
        at += literals;
        if at == data.len() {
            break; // the last part has no match
        }
        let back = data.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize).ok_or_else(damaged)?;
        at += 2;
        let len = more(&mut at, (token & 15) as usize)? + 4;
        if back == 0 || back > out.len() || out.len() + len > size {
            return Err(damaged());
        }
        for _ in 0..len {
            out.push(out[out.len() - back]);
        }
    }
    if out.len() == size { Ok(out) } else { Err(damaged()) }
}

/// One packed file's contents. Only used for the small text files a mod describes itself with.
fn read_file(pak: &Path, f: &PakFile) -> io::Result<Vec<u8>> {
    const MAX: u64 = 16 * 1024 * 1024;
    if f.packed > MAX || f.size > MAX {
        return Err(bad("its description is too large"));
    }
    let path = if f.part == 0 { pak.to_path_buf() } else {
        pak.with_file_name(format!("{}_{}.pak", pak.file_stem().unwrap_or_default().to_string_lossy(), f.part))
    };
    let mut file = fs::File::open(path)?;
    file.seek(SeekFrom::Start(f.offset))?;
    let mut data = vec![0u8; f.packed as usize];
    file.read_exact(&mut data)?;
    let mut out = Vec::new();
    match f.method {
        0 => return Ok(data),
        1 => { flate2::read::ZlibDecoder::new(&data[..]).take(MAX).read_to_end(&mut out)?; }
        2 => return lz4_block(&data, f.size as usize),
        3 => { zstd::stream::read::Decoder::new(&data[..])?.take(MAX).read_to_end(&mut out)?; }
        _ => return Err(bad("it's compressed in a way Modnip doesn't know")),
    }
    Ok(out)
}

/// What a .pak says about itself.
fn read_pak(path: &Path) -> io::Result<Pak> {
    let files = list_files(&mut fs::File::open(path)?)?;
    let needs_extender = files.iter().any(|f| f.name.to_lowercase().ends_with("/scriptextender/config.json"));
    // Mods/<folder>/meta.lsx. With several, the one for the folder the .pak is named after.
    let folder = |f: &PakFile| -> Option<String> {
        let lower = f.name.to_lowercase();
        let inner = lower.strip_prefix("mods/")?.strip_suffix("/meta.lsx")?;
        (!inner.contains('/')).then(|| inner.to_string())
    };
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    let metas: Vec<&PakFile> = files.iter().filter(|f| folder(f).is_some()).collect();
    let meta = metas.iter().find(|f| folder(f).is_some_and(|n| stem.contains(&n))).or(metas.first());
    let module = match meta {
        Some(f) => parse_meta(&String::from_utf8_lossy(&read_file(path, f)?)).filter(|m| !BUILT_IN.contains(&m.uuid.as_str())),
        None => None,
    };
    Ok(Pak { module, needs_extender })
}

/// `read_pak`, remembered until the file changes.
fn pak_info(path: &Path) -> io::Result<Pak> {
    static SEEN: Mutex<Option<HashMap<(PathBuf, u64, std::time::SystemTime), Pak>>> = Mutex::new(None);
    let meta = fs::metadata(path)?;
    let id = (path.to_path_buf(), meta.len(), meta.modified()?);
    if let Some(p) = SEEN.lock().unwrap().as_ref().and_then(|m| m.get(&id)) {
        return Ok(p.clone());
    }
    let pak = read_pak(path)?;
    SEEN.lock().unwrap().get_or_insert_default().insert(id, pak.clone());
    Ok(pak)
}

// The game's .lsx files (a small, regular kind of XML)

#[derive(Debug)]
struct Tag<'a> {
    name: &'a str,
    attrs: Vec<(&'a str, String)>,
    closing: bool,
    /// `<node ... />`: it has no contents.
    empty: bool,
    at: Range<usize>,
}

impl Tag<'_> {
    fn get(&self, name: &str) -> &str {
        self.attrs.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str()).unwrap_or_default()
    }

    fn is_node(&self, id: &str) -> bool {
        self.name == "node" && !self.closing && self.get("id") == id
    }
}

/// The tags in an .lsx file. Values may hold bare < and & characters: some mods' tools write them.
fn tags(text: &str) -> Vec<Tag<'_>> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(start) = text[at..].find('<').map(|i| at + i) {
        if text[start..].starts_with("<!--") {
            at = text[start..].find("-->").map_or(text.len(), |i| start + i + 3);
            continue;
        }
        let mut quote = 0u8;
        let mut end = start + 1;
        while end < bytes.len() && (quote != 0 || bytes[end] != b'>') {
            match bytes[end] {
                b if quote == b && b != 0 => quote = 0,
                b @ (b'"' | b'\'') if quote == 0 => quote = b,
                _ => {}
            }
            end += 1;
        }
        if end >= bytes.len() {
            break;
        }
        at = end + 1;
        let mut inner = &text[start + 1..end];
        if inner.starts_with(['?', '!']) {
            continue;
        }
        let closing = inner.starts_with('/');
        let empty = inner.ends_with('/');
        inner = inner.trim_matches('/');
        let (name, mut rest) = inner.split_once(char::is_whitespace).unwrap_or((inner, ""));
        let mut attrs = Vec::new();
        while let Some((key, after)) = rest.split_once('=') {
            let after = after.trim_start();
            let Some(q) = after.chars().next().filter(|c| matches!(c, '"' | '\'')) else { break };
            let Some((value, next)) = after[1..].split_once(q) else { break };
            attrs.push((key.trim(), unescape(value)));
            rest = next;
        }
        out.push(Tag { name: name.trim(), attrs, closing, empty, at: start..end + 1 });
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

/// The index of the tag that closes the node or list opened at `open`.
fn end_of(tags: &[Tag], open: usize) -> Option<usize> {
    if tags[open].empty {
        return Some(open);
    }
    let mut depth = 0;
    for (i, t) in tags.iter().enumerate().skip(open).filter(|(_, t)| t.name == tags[open].name && !t.empty) {
        depth += if t.closing { -1 } else { 1 };
        if depth == 0 {
            return Some(i);
        }
    }
    None
}

/// A node's own attributes, without those of nodes inside it.
fn values(tags: &[Tag], open: usize) -> HashMap<String, String> {
    let Some(end) = end_of(tags, open) else { return HashMap::new() };
    let mut out = HashMap::new();
    let mut depth = 0;
    for t in &tags[open..end] {
        match t.name {
            "node" if !t.empty => depth += if t.closing { -1 } else { 1 },
            "attribute" if depth == 1 && !t.closing => { out.insert(t.get("id").to_string(), t.get("value").to_string()); }
            _ => {}
        }
    }
    out
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36 && s.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
}

fn module_from(mut v: HashMap<String, String>) -> Option<Module> {
    let mut take = |k: &str| v.remove(k).unwrap_or_default();
    let uuid = take("UUID").trim().to_lowercase();
    if !is_uuid(&uuid) {
        return None;
    }
    let number = |s: String| s.trim().parse::<u64>().ok();
    // Early mods have a 32-bit version, with the same four parts in fewer bits.
    let old = number(take("Version")).map(|v| ((v >> 28) << 55) | ((v >> 24 & 15) << 47) | ((v >> 16 & 255) << 31) | (v & 0xffff));
    let version = number(take("Version64")).or(old).filter(|v| *v > 0).unwrap_or(1 << 55);
    let folder = take("Folder");
    let name = take("Name");
    Some(Module {
        uuid,
        name: if name.is_empty() { folder.clone() } else { name },
        folder,
        md5: take("MD5"),
        version: version.to_string(),
        handle: number(take("PublishHandle")).unwrap_or(0).to_string(),
        needs: Vec::new(),
    })
}

/// Read a mod's meta.lsx.
fn parse_meta(text: &str) -> Option<Module> {
    let tags = tags(text);
    let mut module = module_from(values(&tags, tags.iter().position(|t| t.is_node("ModuleInfo"))?))?;
    if let Some(start) = tags.iter().position(|t| t.is_node("Dependencies")) {
        let end = end_of(&tags, start)?;
        module.needs = (start..end)
            .filter(|&i| tags[i].is_node("ModuleShortDesc"))
            .filter_map(|i| module_from(values(&tags, i)))
            .map(|m| (m.uuid, m.name))
            .filter(|(id, _)| !BUILT_IN.contains(&id.as_str()))
            .collect();
    }
    Some(module)
}

fn entry(m: &Module) -> String {
    let line = |id: &str, kind: &str, value: &str| format!("\n                            <attribute id=\"{id}\" type=\"{kind}\" value=\"{}\"/>", escape(value));
    format!("<node id=\"ModuleShortDesc\">{}{}{}{}{}{}\n                        </node>",
        line("Folder", "LSString", &m.folder), line("MD5", "LSString", &m.md5), line("Name", "LSString", &m.name),
        line("PublishHandle", "uint64", &m.handle), line("UUID", "guid", &m.uuid), line("Version64", "int64", &m.version))
}

/// The mod list with Modnip's mods brought up to date. `before`: ids Modnip listed last time.
/// `ours`: the mods to list now, in order. Other entries keep their text and place; a mod goes
/// after the ones it needs. Returns the new text and the ids it lists.
fn update_settings(text: &str, before: &[String], ours: &[Module]) -> Result<(String, BTreeSet<String>), String> {
    let unreadable = || "Modnip couldn't read the game's mod list (modsettings.lsx), so it was left alone. Start the game once so it writes a new one.".to_string();
    let tags = tags(text);
    let version = |part: &str| tags.iter().find(|t| t.name == "version").and_then(|t| t.get(part).parse::<u32>().ok()).unwrap_or(0);
    let version = (version("major"), version("minor"));
    if version < (4, 7) && tags.iter().any(|t| t.is_node("ModOrder")) {
        return Err("The game's mod list is from before Patch 7, which Modnip doesn't support. Update the game and start it once.".into());
    }
    let mods = tags.iter().position(|t| t.is_node("Mods")).ok_or_else(unreadable)?;
    let mods_end = end_of(&tags, mods).ok_or_else(unreadable)?;
    // The list itself: what's between <children> and </children>, if there is any.
    let list = (mods + 1..mods_end).find(|&i| tags[i].name == "children" && !tags[i].closing);
    let list_end = match list { Some(i) => end_of(&tags, i).ok_or_else(unreadable)?, None => mods };

    let mut entries: Vec<(String, String)> = Vec::new();
    for i in list.unwrap_or(mods)..list_end {
        if tags[i].is_node("ModuleShortDesc") {
            let end = end_of(&tags, i).ok_or_else(unreadable)?;
            let own = values(&tags, i);
            let id = own.get("UUID").map(|u| u.to_lowercase()).unwrap_or_default();
            let raw = &text[tags[i].at.start..tags[end].at.end];
            let raw = match ours.iter().find(|m| m.uuid == id) {
                // The game may fill in the other details, so only a real change replaces its entry.
                Some(m) if own.get("Folder") != Some(&m.folder) || own.get("Name") != Some(&m.name) || own.get("Version64") != Some(&m.version) => entry(m),
                Some(_) => raw.to_string(),
                None if before.contains(&id) => continue,
                None => raw.to_string(),
            };
            if id.is_empty() || !entries.iter().any(|(e, _)| *e == id) {
                entries.push((id, raw));
            }
        }
    }
    // The campaign comes first; without it the game starts with no mods at all.
    if !entries.iter().any(|(id, _)| id == GUSTAV_X.1 || id == GUSTAV_DEV.1) {
        let (name, uuid) = if version >= (4, 8) { GUSTAV_X } else { GUSTAV_DEV };
        let m = Module { uuid: uuid.into(), name: name.into(), folder: name.into(), version: (1u64 << 55).to_string(), handle: "0".into(), ..Default::default() };
        entries.insert(0, (m.uuid.clone(), entry(&m)));
    }
    for m in ours {
        if !entries.iter().any(|(id, _)| *id == m.uuid) {
            entries.push((m.uuid.clone(), entry(m)));
        }
    }

    // Put each mod after the ones it needs, and otherwise keep the order.
    fn place(i: usize, entries: &[(String, String)], ours: &[Module], seen: &mut HashSet<usize>, order: &mut Vec<usize>) {
        if !seen.insert(i) {
            return;
        }
        for (need, _) in ours.iter().find(|m| m.uuid == entries[i].0).map(|m| m.needs.as_slice()).unwrap_or_default() {
            if let Some(n) = entries.iter().position(|(id, _)| id == need) {
                place(n, entries, ours, seen, order);
            }
        }
        order.push(i);
    }
    let (mut seen, mut order) = (HashSet::new(), Vec::new());
    for i in 0..entries.len() {
        place(i, &entries, ours, &mut seen, &mut order);
    }

    let mut inside = String::new();
    for i in order {
        inside.push_str("\n                        ");
        inside.push_str(&entries[i].1);
    }
    inside.push_str("\n                    ");
    let new = match list {
        Some(i) if !tags[i].empty => format!("{}{inside}{}", &text[..tags[i].at.end], &text[tags[list_end].at.start..]),
        Some(i) => format!("{}<children>{inside}</children>{}", &text[..tags[i].at.start], &text[tags[i].at.end..]),
        None if tags[mods].empty => format!("{}<node id=\"Mods\"><children>{inside}</children></node>{}", &text[..tags[mods].at.start], &text[tags[mods].at.end..]),
        None => format!("{}<children>{inside}</children>{}", &text[..tags[mods].at.end], &text[tags[mods].at.end..]),
    };
    Ok((new, entries.into_iter().map(|(id, _)| id).collect()))
}

/// Replace the mod list in one step, so the game never finds half a file. A read-only file
/// (some guides say to make it one) is written anyway, and stays read-only.
fn write_settings(path: &Path, text: &str) -> io::Result<()> {
    let old = fs::metadata(path)?.permissions();
    let tmp = path.with_extension("lsx.modnip");
    fs::write(&tmp, text)?;
    if old.readonly() {
        let mut open = old.clone();
        #[allow(clippy::permissions_set_readonly_false)]
        open.set_readonly(false);
        fs::set_permissions(path, open)?;
    }
    let done = fs::rename(&tmp, path);
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    fs::set_permissions(path, old)?;
    done
}

/// Take Modnip's entries out of the mod list that goes with `mods_folder`.
pub fn unlist(mods_folder: &Path, ids: &[String]) -> Result<(), String> {
    let Some(path) = settings_for(mods_folder).filter(|p| p.is_file() && !ids.is_empty()) else { return Ok(()) };
    let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let listed: BTreeSet<String> = tags(&text).iter().filter(|t| t.name == "attribute" && t.get("id") == "UUID").map(|t| t.get("value").to_lowercase()).collect();
    if !ids.iter().any(|i| listed.contains(i)) {
        return Ok(());
    }
    write_settings(&path, &update_settings(&text, ids, &[])?.0).map_err(|e| e.to_string())
}

// Turning mods on and off

/// Every .pak in a mod's folder, however deep.
fn paks_in(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let path = e.path();
            if path.is_dir() { stack.push(path); } else if is_pak(&path) { out.push(path); }
        }
    }
    out.sort();
    out
}

/// "Big_1.pak" beside "Big.pak" holds more of the same mod.
fn is_extra_part(path: &Path, all: &[PathBuf]) -> bool {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let Some((base, n)) = stem.rsplit_once('_') else { return false };
    !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && all.contains(&path.with_file_name(format!("{base}.pak")))
}

/// Make the game's Mods folder and mod list match the mods that are on. Returns warnings.
pub fn apply(state: &mut State, status: &GameStatus, target: &Path) -> io::Result<Vec<String>> {
    if status.install_dir.as_deref().is_some_and(|d| crate::running::game_running(&Path::new(d).join("bin"))) {
        return Ok(vec!["Baldur's Gate 3 is running, so its mods haven't changed yet. Close it, then press Play in Modnip to start it with your changes.".into()]);
    }
    let central = state.central_dir(KEY);
    let game = state.game(KEY);
    let mut warnings = Vec::new();

    // If the game's mods folder moved, take everything out of the old one first.
    if !game.linked_dir.is_empty() && Path::new(&game.linked_dir) != target {
        let old = PathBuf::from(&game.linked_dir);
        linker::remove_files(&old, &game.links, &game.placed);
        if let Err(e) = unlist(&old, &game.listed) {
            warnings.push(e);
        }
        game.placed.clear();
        game.links.clear();
        game.listed.clear();
    }

    // Mods already there that Modnip didn't add (from the in-game mod manager, for example).
    let others: BTreeSet<String> = fs::read_dir(target).into_iter().flatten().flatten()
        .map(|e| e.path())
        .filter(|p| is_pak(p) && !game.placed.contains_key(p.file_name().unwrap_or_default().to_string_lossy().as_ref()))
        .filter_map(|p| Some(pak_info(&p).ok()?.module?.uuid))
        .collect();

    game.enabled.retain(|n| central.join(n).is_dir());
    let mut files: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut modules: Vec<(String, Pak, Module)> = Vec::new();
    for name in &game.enabled {
        let paks = paks_in(&central.join(name));
        if paks.is_empty() {
            warnings.push(format!("{name} has no .pak file, so Modnip can't put it in the game. Its page should say where its files go."));
        }
        for path in &paks {
            let file = path.file_name().unwrap_or_default().to_string_lossy().to_string();
            if files.keys().any(|f| f.eq_ignore_ascii_case(&file)) {
                warnings.push(format!("{file} is in more than one mod, so only the first was used."));
                continue;
            }
            if !is_extra_part(path, &paks) {
                let pak = match pak_info(path) {
                    Ok(p) => p,
                    Err(e) => {
                        warnings.push(format!("{file} was skipped: {e}."));
                        continue;
                    }
                };
                if let Some(m) = pak.module.clone() {
                    if others.contains(&m.uuid) {
                        warnings.push(format!("{} is already in the game's mods folder (not put there by Modnip), so it was skipped.", m.name));
                        continue;
                    }
                    if let Some((other, ..)) = modules.iter().find(|(_, _, o)| o.uuid == m.uuid) {
                        warnings.push(format!("{file} is another version of {}, which is already on ({other}), so it was skipped.", m.name));
                        continue;
                    }
                    modules.push((file.clone(), pak, m));
                }
            }
            files.insert(file, path.clone());
        }
    }

    let (present, more) = linker::sync_files(target, &files, &game.placed)?;
    warnings.extend(more);
    modules.retain(|(file, ..)| present.contains_key(file));
    game.links = present.keys().cloned().collect();
    game.placed = present;
    game.linked_dir = target.to_string_lossy().into();

    let ours: Vec<Module> = modules.iter().map(|(_, _, m)| m.clone()).collect();
    let path = settings_for(target).filter(|p| p.is_file());
    let Some(path) = path else {
        game.listed.clear();
        if !ours.is_empty() {
            warnings.push("Baldur's Gate 3 hasn't made its mod list yet. Start it once, get to the main menu and close it. Then press Play in Modnip to turn your mods on.".into());
        }
        return Ok(warnings);
    };
    if ours.is_empty() && game.listed.is_empty() {
        return Ok(warnings);
    }
    let text = fs::read_to_string(&path)?;
    let listed = match update_settings(&text, &game.listed, &ours) {
        Ok((new, listed)) => {
            let squash = |s: &str| s.split_whitespace().collect::<String>();
            if squash(&new) != squash(&text) {
                write_settings(&path, &new)?;
            }
            listed
        }
        Err(e) => {
            warnings.push(e);
            return Ok(warnings);
        }
    };

    // Say once, when a mod is turned on, what it still needs.
    let extender = status.loader.as_ref().is_some_and(|l| l.version.is_some());
    for (_, pak, m) in modules.iter().filter(|(_, _, m)| !game.listed.contains(&m.uuid)) {
        for (_, need) in m.needs.iter().filter(|(id, _)| !listed.contains(id)) {
            warnings.push(format!("{} needs {need}, which isn't on.", m.name));
        }
        if pak.needs_extender && !extender {
            warnings.push(format!("{} needs the Script Extender. Get it at the top of the Baldur's Gate 3 page.", m.name));
        }
    }
    game.listed = ours.into_iter().map(|m| m.uuid).collect();
    Ok(warnings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const A: &str = "aaaaaaaa-1111-2222-3333-444444444444";
    const B: &str = "bbbbbbbb-1111-2222-3333-444444444444";
    const OTHER: &str = "cccccccc-1111-2222-3333-444444444444";

    fn meta(id: &str, name: &str, needs: &[(&str, &str)]) -> String {
        let deps: String = needs.iter().map(|(i, n)| format!(r#"<node id="ModuleShortDesc"><attribute id="Folder" type="LSString" value="{n}"/><attribute id="Name" type="LSString" value="{n}"/><attribute id="UUID" type="guid" value="{i}"/></node>"#)).collect();
        format!(r#"<?xml version="1.0" encoding="UTF-8"?><save><version major="4" minor="0" revision="9" build="331"/><region id="Config"><node id="root"><children>
            <node id="Dependencies"><children>{deps}</children></node>
            <node id="ModuleInfo"><attribute id="Author" type="LSString" value="Me"/><attribute id="Folder" type="LSString" value="{name}"/>
              <attribute id="MD5" type="LSString" value=""/><attribute id="Name" type="LSString" value="{name} &amp; <co>"/>
              <attribute id="UUID" type="FixedString" value="{id}"/><attribute id="Version64" type="int64" value="36028797018963969"/>
              <children><node id="PublishVersion"><attribute id="Version64" type="int64" value="5"/></node></children></node>
            </children></node></region></save>"#)
    }

    /// An LZ4 block of only literals, which is valid and needs no packer.
    fn lz4(data: &[u8]) -> Vec<u8> {
        let mut out = vec![if data.len() < 15 { (data.len() as u8) << 4 } else { 0xf0 }];
        if data.len() >= 15 {
            let mut left = data.len() - 15;
            while left >= 255 { out.push(255); left -= 255; }
            out.push(left as u8);
        }
        out.extend_from_slice(data);
        out
    }

    fn pak(version: u32, method: u8, files: &[(&str, &str)]) -> Vec<u8> {
        let head = if version == 15 { 38 } else { 40 };
        let (mut body, mut list) = (Vec::new(), Vec::new());
        for (name, text) in files {
            let packed = match method {
                0 => text.as_bytes().to_vec(),
                1 => { let mut z = flate2::write::ZlibEncoder::new(Vec::new(), Default::default()); z.write_all(text.as_bytes()).unwrap(); z.finish().unwrap() }
                2 => lz4(text.as_bytes()),
                _ => zstd::encode_all(text.as_bytes(), 3).unwrap(),
            };
            let offset = (head + body.len()) as u64;
            let mut e = name.as_bytes().to_vec();
            e.resize(256, 0);
            if version == 18 {
                e.extend((offset as u32).to_le_bytes());
                e.extend([0, 0, 0, method]);
                e.extend((packed.len() as u32).to_le_bytes());
                e.extend((text.len() as u32).to_le_bytes());
            } else {
                e.extend(offset.to_le_bytes());
                e.extend((packed.len() as u64).to_le_bytes());
                e.extend((text.len() as u64).to_le_bytes());
                e.extend(0u32.to_le_bytes());
                e.extend((method as u32).to_le_bytes());
                e.extend([0; 8]);
            }
            list.extend(e);
            body.extend(packed);
        }
        let packed = lz4(&list);
        let mut out = b"LSPK".to_vec();
        out.extend(version.to_le_bytes());
        out.extend(((head + body.len()) as u64).to_le_bytes());
        out.extend((packed.len() as u32 + 8).to_le_bytes());
        out.resize(head, 0);
        out.extend(body);
        out.extend((files.len() as u32).to_le_bytes());
        out.extend((packed.len() as u32).to_le_bytes());
        out.extend(packed);
        out
    }

    fn mod_pak(id: &str, name: &str, needs: &[(&str, &str)]) -> Vec<u8> {
        pak(18, 2, &[(&format!("Mods/{name}/meta.lsx"), &meta(id, name, needs)), (&format!("Public/{name}/x.txt"), "x")])
    }

    fn fresh_settings() -> String {
        let g = Module { uuid: GUSTAV_X.1.into(), name: "GustavX".into(), folder: "GustavX".into(), version: "36028797018963968".into(), handle: "0".into(), ..Default::default() };
        let o = Module { uuid: OTHER.into(), name: "In-game mod".into(), folder: "Other".into(), version: "1".into(), handle: "42".into(), ..Default::default() };
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<save>\n    <version major=\"4\" minor=\"8\" revision=\"0\" build=\"10\"/>\n    <region id=\"ModuleSettings\"><node id=\"root\"><children><node id=\"Mods\"><children>\n{}\n{}\n</children></node></children></node></region>\n</save>\n", entry(&g), entry(&o))
    }

    fn ids(text: &str) -> Vec<String> {
        let t = tags(text);
        (0..t.len()).filter(|&i| t[i].is_node("ModuleShortDesc")).map(|i| values(&t, i)["UUID"].clone()).collect()
    }

    #[test]
    fn unpacks_lz4_with_matches() {
        // "abcd", then 12 bytes copied from 4 back (overlapping), then "end12".
        let data = [0x48, b'a', b'b', b'c', b'd', 4, 0, 0x50, b'e', b'n', b'd', b'1', b'2'];
        assert_eq!(lz4_block(&data, 21).unwrap(), b"abcdabcdabcdabcdend12");
        assert!(lz4_block(&data, 20).is_err());
        assert!(lz4_block(&[0x10, b'a', 9, 0], 10).is_err(), "a match from before the start");
        assert!(lz4_block(&[0xf0, 255], 10).is_err(), "cut short");
    }

    #[test]
    fn reads_every_kind_of_pak() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("Cool.pak");
        for version in [15, 16, 18] {
            for method in 0..4 {
                fs::write(&path, pak(version, method, &[("Mods/Cool/meta.lsx", &meta(A, "Cool", &[(B, "Lib"), (GUSTAV_DEV.1, "GustavDev")])), ("Mods/Cool/ScriptExtender/Config.json", "{}")])).unwrap();
                let p = read_pak(&path).unwrap();
                let m = p.module.unwrap();
                assert_eq!((m.uuid.as_str(), m.name.as_str(), m.folder.as_str()), (A, "Cool & <co>", "Cool"), "v{version} method {method}");
                assert_eq!(m.version, "36028797018963969", "not the version inside PublishVersion");
                assert_eq!(m.needs, [(B.to_string(), "Lib".to_string())], "the game's own parts aren't mods it needs");
                assert!(p.needs_extender);
            }
        }
        fs::write(&path, pak(18, 2, &[("Public/Shared/icons.dds", "x")])).unwrap();
        assert_eq!(read_pak(&path).unwrap(), Pak::default(), "replaces game files, so it has no entry");
        fs::write(&path, "not a pak, but long enough to look at").unwrap();
        assert!(read_pak(&path).is_err());
        fs::write(&path, &mod_pak(A, "Cool", &[])[..60]).unwrap();
        assert!(read_pak(&path).is_err());
    }

    #[test]
    fn keeps_other_entries_and_orders_by_need() {
        let a = parse_meta(&meta(A, "A", &[(B, "B")])).unwrap();
        let b = parse_meta(&meta(B, "B", &[])).unwrap();
        let start = fresh_settings();
        let (text, _) = update_settings(&start, &[], &[a.clone(), b.clone()]).unwrap();
        assert_eq!(ids(&text), [GUSTAV_X.1, OTHER, B, A], "B is needed by A, so it comes first");
        assert!(text.contains(r#"value="A &amp; &lt;co&gt;""#));
        assert_eq!(update_settings(&text, &[A.into(), B.into()], &[a.clone(), b]).unwrap().0, text, "nothing to do the second time");
        let (off, _) = update_settings(&text, &[A.into(), B.into()], &[]).unwrap();
        assert_eq!(ids(&off), [GUSTAV_X.1, OTHER]);
        // A list the game left empty gets the campaign back.
        let empty = r#"<save><version major="4" minor="8" revision="0" build="10"/><region id="ModuleSettings"><node id="root"><children><node id="Mods"/></children></node></region></save>"#;
        assert_eq!(ids(&update_settings(empty, &[], &[a.clone()]).unwrap().0), [GUSTAV_X.1, A]);
        let empty = empty.replace(r#"<node id="Mods"/>"#, r#"<node id="Mods"><children/></node>"#);
        assert_eq!(ids(&update_settings(&empty, &[], &[a.clone()]).unwrap().0), [GUSTAV_X.1, A]);
        let old = r#"<save><version major="4" minor="0"/><node id="root"><children><node id="ModOrder"/><node id="Mods"/></children></node></save>"#;
        assert!(update_settings(old, &[], &[a.clone()]).unwrap_err().contains("Patch 7"));
        assert!(update_settings("", &[], &[a]).is_err());
    }

    #[test]
    fn turns_mods_on_and_off() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = State { central_root: tmp.path().join("central").to_string_lossy().into(), ..State::default() };
        let store = state.central_dir(KEY);
        let target = tmp.path().join("Baldur's Gate 3").join("Mods");
        let settings = settings_for(&target).unwrap();
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("InGame.pak"), mod_pak(OTHER, "Other", &[])).unwrap();
        for (name, file, data) in [("Mod A", "sub/A.pak", mod_pak(A, "A", &[(B, "Lib B")])), ("Mod B", "B.pak", mod_pak(B, "B", &[])),
            ("Mod B copy", "B2.pak", mod_pak(B, "B", &[])), ("Same as in game", "O.pak", mod_pak(OTHER, "Other", &[])),
            ("Textures", "Tex.pak", pak(18, 0, &[("Public/Shared/x.dds", "x")])), ("Loose", "Data/x.dds", b"x".to_vec())] {
            let path = store.join(name).join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, data).unwrap();
        }
        let mut status = crate::service::status_for(crate::games::by_key(KEY).unwrap(), &state, &HashMap::new());
        status.target_dir = Some(target.to_string_lossy().into());
        let mut go = |state: &mut State, on: &[&str]| {
            state.game(KEY).enabled = on.iter().map(|s| s.to_string()).collect();
            crate::service::apply(state, &status).unwrap()
        };
        let there = || {
            let mut n: Vec<String> = fs::read_dir(&target).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
            n.sort();
            n
        };

        let w = go(&mut state, &["Mod B"]);
        assert!(w.len() == 1 && w[0].contains("Start it once"), "{w:?}");
        assert!(!settings.exists());

        fs::create_dir_all(settings.parent().unwrap()).unwrap();
        fs::write(&settings, fresh_settings()).unwrap();
        let mut locked = fs::metadata(&settings).unwrap().permissions();
        locked.set_readonly(true);
        fs::set_permissions(&settings, locked).unwrap();
        let list = || ids(&fs::read_to_string(&settings).unwrap());

        let w = go(&mut state, &["Mod A"]);
        assert!(w.len() == 1 && w[0].contains("needs Lib B"), "{w:?}");
        assert_eq!(there(), ["A.pak", "InGame.pak"]);
        assert_eq!(list(), [GUSTAV_X.1, OTHER, A]);
        assert!(fs::metadata(&settings).unwrap().permissions().readonly(), "read-only stays read-only");

        let w = go(&mut state, &["Mod A", "Mod B", "Mod B copy", "Same as in game", "Textures", "Loose"]);
        assert_eq!(w.len(), 3, "{w:?}");
        assert_eq!(there(), ["A.pak", "B.pak", "InGame.pak", "Tex.pak"]);
        assert_eq!(list(), [GUSTAV_X.1, OTHER, B, A]);
        let before = fs::read_to_string(&settings).unwrap();
        go(&mut state, &["Mod A", "Mod B", "Textures"]);
        assert_eq!(fs::read_to_string(&settings).unwrap(), before);

        crate::service::remove_mod(&mut state, KEY, "Mod B").unwrap();
        go(&mut state, &["Mod A"]);
        assert_eq!(there(), ["A.pak", "InGame.pak"]);
        assert_eq!(list(), [GUSTAV_X.1, OTHER, A]);

        assert!(crate::service::remove_all_links(&mut state).is_empty());
        assert_eq!(there(), ["InGame.pak"]);
        assert_eq!(list(), [GUSTAV_X.1, OTHER]);
        go(&mut state, &["Mod A"]);
        assert_eq!(list(), [GUSTAV_X.1, OTHER, A], "back after a reinstall");
    }

    #[test]
    fn puts_the_script_extender_in_bin() {
        let tmp = tempfile::tempdir().unwrap();
        let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        zip.start_file("DWrite.dll", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"dll").unwrap();
        let zip = zip.finish().unwrap().into_inner();
        assert!(install_extender(&zip, tmp.path()).is_err());
        fs::create_dir(tmp.path().join("bin")).unwrap();
        install_extender(&zip, tmp.path()).unwrap();
        assert!(crate::games::loader_present(tmp.path(), r"bin\DWrite.dll"));
    }

    #[test]
    fn adds_a_bare_pak() {
        let tmp = tempfile::tempdir().unwrap();
        let state = State { central_root: tmp.path().join("central").to_string_lossy().into(), ..State::default() };
        let file = tmp.path().join("Cool.pak");
        fs::write(&file, mod_pak(A, "Cool", &[])).unwrap();
        assert_eq!(crate::service::add_mod_zip(&state, KEY, &file, None).unwrap(), "Cool");
        assert!(state.central_dir(KEY).join("Cool/Cool.pak").is_file());
        assert!(crate::service::can_add(KEY, &file) && !crate::service::can_add("stardew", &file));
    }
}
