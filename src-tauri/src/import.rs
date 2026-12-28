//! Bringing in mods from other mod managers.
//!
//! - Vortex keeps a copy of every mod in its staging folder, one folder per mod, named
//!   after the download ("Content Patcher-1915-2-7-2-1700000000": name, Nexus mod id,
//!   version, time). Modnip copies those and leaves Vortex as it was.
//! - The CurseForge app (and installing by hand) puts mods straight into the game's
//!   folder. Modnip moves those into its own folder and links them back, so the game
//!   sees the same files. The originals are kept in a backup folder, not deleted.
//!   Where a mod came from is read from its files: a WoW addon's .toc
//!   ("## X-Curse-Project-ID: 3358"), a Stardew mod's manifest.json ("Nexus:1915"),
//!   or a Thunderstore-style "Owner-Name" folder with a manifest.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::games::{Game, Source};
use crate::mcinstances::Instance;
use crate::minecraft::Target;
use crate::state::{Origin, State};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ImportItem {
    /// Name the mod gets in Modnip.
    pub name: String,
    /// Folders it's made of: one for most mods, several for a WoW addon pack.
    pub folders: Vec<String>,
    pub origin: Option<Origin>,
    /// A mod with this name is already in Modnip.
    pub exists: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportScan {
    /// Vortex's staging folder for this game, if found.
    pub vortex_dir: Option<String>,
    pub vortex: Vec<ImportItem>,
    /// Vortex has deployed mods into the game, so they must be purged there first.
    pub vortex_deployed: bool,
    /// Mods sitting in the game's own mods folder (CurseForge app, installed by hand).
    pub game_folder: Vec<ImportItem>,
    /// Folder those were found in.
    pub game_dir: Option<String>,
    /// Minecraft: the CurseForge app's profiles that have mods, each in a folder of its own.
    pub curseforge: Vec<Profile>,
}

/// One of the CurseForge app's Minecraft profiles.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub name: String,
    pub dir: String,
    /// "1.21.4 · Fabric"
    pub label: String,
    #[serde(skip)]
    pub target: Target,
    /// Its mods. `folders` holds each one's file name.
    pub mods: Vec<ImportItem>,
}

/// The CurseForge app's Minecraft profiles with mods in them. Which mod a file is comes from the
/// app's own list, minecraftinstance.json; one that isn't in it goes by its file name.
pub fn curseforge_profiles(instances: &[Instance], central: &Path, origins: &BTreeMap<String, Origin>) -> Vec<Profile> {
    let mut out = Vec::new();
    for i in instances.iter().filter(|i| i.launcher == "curseforge") {
        let Some(target) = i.target() else { continue };
        let dir = Path::new(&i.dir);
        let doc: serde_json::Value = fs::read_to_string(dir.join("minecraftinstance.json")).ok()
            .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok()).unwrap_or_default();
        let mut mods: Vec<ImportItem> = Vec::new();
        for e in fs::read_dir(dir.join("mods")).into_iter().flatten().flatten() {
            let file = e.file_name().to_string_lossy().to_string();
            let Some(stem) = file.strip_suffix(".jar").filter(|_| e.path().is_file()) else { continue };
            let addon = doc["installedAddons"].as_array().into_iter().flatten()
                .find(|a| [&a["fileNameOnDisk"], &a["installedFile"]["fileNameOnDisk"], &a["installedFile"]["fileName"]].iter().any(|n| n.as_str() == Some(&file)));
            let id = addon.and_then(|a| a["addonID"].as_u64()).map(|id| id.to_string());
            // A mod that's already here keeps its folder, so this version's file joins the others.
            let known = id.as_ref().and_then(|id| origins.iter().find(|(_, o)| o.source == "curseforge" && crate::modinfo::base_id(&o.source, &o.id) == id.as_str()).map(|(n, _)| n.clone()));
            let taken = |n: &str| mods.iter().any(|m| m.name.eq_ignore_ascii_case(n));
            let title = addon.and_then(|a| a["name"].as_str()).map(crate::clean_name).filter(|n| !n.is_empty() && !n.starts_with('.') && !taken(n));
            let name = known.clone().filter(|n| !taken(n)).or(title).unwrap_or_else(|| stem.to_string());
            let at = central.join(&name);
            mods.push(ImportItem {
                exists: if known.as_ref() == Some(&name) { at.join(target.id()).exists() } else { at.exists() },
                name,
                folders: vec![file.clone()],
                origin: id.map(|id| Origin { source: "curseforge".into(), id, version: stem.to_string(), ..Default::default() }),
            });
        }
        if !mods.is_empty() {
            mods.sort_by_key(|m| m.name.to_lowercase());
            out.push(Profile { name: i.name.clone(), dir: i.dir.clone(), label: target.label(), target, mods });
        }
    }
    out
}

/// Copy the named mods of a profile into Modnip, kept for the version the profile plays.
/// Returns how many came in, and what went wrong with the others.
pub fn import_profile(state: &mut State, key: &str, profile: &Profile, names: &[String]) -> (usize, Vec<String>) {
    let (mut count, mut warnings) = (0, Vec::new());
    for m in profile.mods.iter().filter(|m| !m.exists && names.contains(&m.name)) {
        let keep = state.central_dir(key).join(&m.name).join(profile.target.id());
        let file = &m.folders[0];
        if let Err(e) = fs::create_dir_all(&keep).and_then(|_| fs::copy(Path::new(&profile.dir).join("mods").join(file), keep.join(file))) {
            let _ = fs::remove_dir_all(&keep);
            let _ = fs::remove_dir(state.central_dir(key).join(&m.name)); // only when nothing else is in it
            warnings.push(format!("Couldn't import {}: {e}", m.name));
            continue;
        }
        let version = file.trim_end_matches(".jar").to_string();
        let origin = state.game(key).origins.entry(m.name.clone()).or_default();
        if let Some(o) = &m.origin {
            (origin.source, origin.id) = (o.source.clone(), o.id.clone());
        }
        origin.version = version.clone();
        origin.versions.insert(profile.target.id(), version);
        count += 1;
    }
    (count, warnings)
}

// Vortex

/// The game's id in Vortex, which is its Nexus domain for the games Modnip knows.
fn vortex_id(game: &Game) -> Option<&'static str> {
    game.sources.iter().find_map(|s| match s {
        Source::Nexus(domain) => Some(*domain),
        _ => None,
    })
}

/// Vortex's default staging folder for a game: %APPDATA%\Vortex\<game>\mods.
pub fn vortex_staging(game: &Game) -> Option<PathBuf> {
    let dir = dirs::config_dir()?.join("Vortex").join(vortex_id(game)?).join("mods");
    dir.is_dir().then_some(dir)
}

/// A Nexus collection's recipe, as Vortex keeps it: the mods and their exact files.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionRecipe {
    pub name: String,
    pub author: String,
    pub domain: String,
    /// From Vortex's file name ("collection_tckf0m_114_…7z"), when known.
    pub slug: String,
    pub revision: u64,
    pub mods: Vec<crate::platforms::CollectionMod>,
    /// Mods from outside Nexus (a website or a bundled file), which Modnip can't fetch.
    pub skipped: Vec<String>,
}

/// Read a collection.json.
pub fn parse_collection_json(text: &str) -> Option<CollectionRecipe> {
    let v: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let s = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_string();
    let info = &v["info"];
    let domain = s(&info["domainName"]).to_ascii_lowercase();
    let mut mods = Vec::new();
    let mut skipped = Vec::new();
    for m in v["mods"].as_array()? {
        let src = &m["source"];
        let mod_id = src["modId"].as_u64();
        let file_id = src["fileId"].as_u64();
        let mod_domain = m["domainName"].as_str().map(str::to_ascii_lowercase).unwrap_or_else(|| domain.clone());
        match (src["type"].as_str(), mod_id, file_id) {
            (Some("nexus"), Some(mid), Some(fid)) => mods.push(crate::platforms::CollectionMod {
                id: format!("{mid}:{fid}"),
                name: s(&m["name"]),
                version: s(&m["version"]),
                page_url: format!("https://www.nexusmods.com/{mod_domain}/mods/{mid}"),
                optional: m["optional"].as_bool().unwrap_or(false),
            }),
            _ => skipped.push(s(&m["name"])),
        }
    }
    Some(CollectionRecipe { name: s(&info["name"]), author: s(&info["author"]), domain, slug: String::new(), revision: 0, mods, skipped })
}

/// "collection_tckf0m_114_2026-10-28T18-00-53Z.7z" → ("tckf0m", 114).
fn recipe_file_name(name: &str) -> Option<(String, u64)> {
    let rest = name.strip_prefix("collection_")?;
    let mut parts = rest.split('_');
    let slug = parts.next()?.to_string();
    let rev = parts.next()?.parse().ok()?;
    Some((slug, rev))
}

/// Read a collection recipe: Vortex's .7z, or a collection.json.
pub fn read_recipe(path: &Path) -> Result<CollectionRecipe, String> {
    let file_name = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    let text = if file_name.to_lowercase().ends_with(".json") {
        fs::read_to_string(path).map_err(|e| e.to_string())?
    } else {
        if fs::metadata(path).map(|m| m.len()).unwrap_or(0) > 64 * 1024 * 1024 {
            return Err("That file is too big to be a collection.".into());
        }
        let tmp = std::env::temp_dir().join(format!("modnip-collection-{}-{}", std::process::id(), crate::service::now()));
        let unpacked = crate::service::unpack(path, &tmp).map_err(|e| e.to_string());
        let text = unpacked.and_then(|_| fs::read_to_string(tmp.join("collection.json")).map_err(|_| "That file has no collection.json in it, so it isn't a Nexus collection.".to_string()));
        let _ = fs::remove_dir_all(&tmp);
        text?
    };
    let mut recipe = parse_collection_json(&text).ok_or("That collection's list couldn't be read.")?;
    if let Some((slug, rev)) = recipe_file_name(&file_name) {
        recipe.slug = slug;
        recipe.revision = rev;
    }
    Ok(recipe)
}

/// Collection recipes Vortex has for a game: downloaded ones in its downloads folder and
/// installed ones in its staging folder. The newest revision of each collection.
pub fn vortex_recipes(game: &Game) -> Vec<CollectionRecipe> {
    let Some(id) = vortex_id(game) else { return Vec::new() };
    let Some(vortex) = dirs::config_dir().map(|d| d.join("Vortex")) else { return Vec::new() };
    let mut files: Vec<PathBuf> = Vec::new();
    for e in fs::read_dir(vortex.join("downloads").join(id)).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_lowercase();
        if n.starts_with("collection_") && n.ends_with(".7z") {
            files.push(e.path());
        }
    }
    for e in fs::read_dir(vortex.join(id).join("mods")).into_iter().flatten().flatten() {
        let json = e.path().join("collection.json");
        if json.is_file() {
            files.push(json);
        }
    }
    let mut out: Vec<CollectionRecipe> = Vec::new();
    for f in files {
        let Ok(r) = read_recipe(&f) else { continue };
        if r.mods.is_empty() {
            continue;
        }
        // The same collection downloaded and installed: keep the newest revision, and its slug.
        match out.iter_mut().find(|o| (!r.slug.is_empty() && o.slug == r.slug) || ((o.slug.is_empty() || r.slug.is_empty()) && o.name == r.name)) {
            Some(o) => {
                let slug = if o.slug.is_empty() { r.slug.clone() } else { o.slug.clone() };
                if o.revision < r.revision || (o.slug.is_empty() && !r.slug.is_empty()) {
                    *o = r;
                }
                if o.slug.is_empty() {
                    o.slug = slug;
                }
            }
            None => out.push(r),
        }
    }
    out
}

/// Split a Vortex mod folder name into the mod's name and, when it came from Nexus,
/// its mod id and version. Without that pattern the folder name is used as is.
pub fn parse_vortex_name(folder: &str) -> (String, Option<(String, String)>) {
    let parts: Vec<&str> = folder.split('-').collect();
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    if parts.len() >= 4 && digits(parts[parts.len() - 1]) && parts[parts.len() - 1].len() >= 9 {
        let last = parts.len() - 1;
        for i in 1..last - 1 {
            if digits(parts[i]) {
                let name = parts[..i].join("-").trim().to_string();
                let version = parts[i + 1..last].join(".");
                if !name.is_empty() {
                    return (name, Some((parts[i].to_string(), version)));
                }
            }
        }
    }
    (folder.trim().to_string(), None)
}

pub fn scan_vortex(dir: &Path, existing: &[String]) -> Vec<ImportItem> {
    let mut items = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else { return items };
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue; // Vortex's own marker files
        }
        let folder = entry.file_name().to_string_lossy().to_string();
        if folder.starts_with("__") || folder.starts_with('.') {
            continue;
        }
        // An installed collection is a folder with its recipe, not a mod: it's offered as a loadout.
        if entry.path().join("collection.json").is_file() {
            continue;
        }
        let (name, nexus) = parse_vortex_name(&folder);
        let origin = nexus.map(|(id, version)| Origin { source: "nexus".into(), id, version, ..Default::default() });
        items.push(ImportItem { exists: existing.iter().any(|e| e.eq_ignore_ascii_case(&name)), name, folders: vec![folder], origin });
    }
    items.sort_by_key(|i| i.name.to_lowercase());
    items
}

/// Vortex leaves "vortex.deployment.json" (or ".<type>.json") where it deployed mods.
pub fn vortex_deployed(dirs: &[&Path]) -> bool {
    dirs.iter().any(|dir| {
        fs::read_dir(dir).is_ok_and(|entries| {
            entries.flatten().any(|e| {
                let n = e.file_name().to_string_lossy().to_lowercase();
                n.starts_with("vortex.deployment") && n.ends_with(".json")
            })
        })
    })
}

// Mods already in the game's folder

/// A line like "## Title: Deadly Boss Mods" in a WoW .toc file.
fn toc_field(text: &str, field: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("##")?.trim();
        let (k, v) = rest.split_once(':')?;
        (k.trim().eq_ignore_ascii_case(field)).then(|| strip_colors(v.trim()))
    })
}

/// WoW titles carry colour codes like "|cff33ff99Name|r".
fn strip_colors(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '|' {
            match chars.peek() {
                Some('c') | Some('C') => {
                    chars.next();
                    for _ in 0..8 {
                        chars.next();
                    }
                    continue;
                }
                Some('r') | Some('R') => {
                    chars.next();
                    continue;
                }
                _ => {}
            }
        }
        out.push(c);
    }
    out.trim().to_string()
}

/// The .toc of an addon folder: "Name.toc", or a flavour one like "Name_Mainline.toc".
fn read_toc(dir: &Path) -> Option<String> {
    let name = dir.file_name()?.to_string_lossy().to_lowercase();
    let mut tocs: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("toc")))
        .collect();
    tocs.sort_by_key(|p| p.file_stem().map(|s| s.to_string_lossy().to_lowercase() != name));
    fs::read_to_string(tocs.first()?).ok()
}

/// A manifest.json in the folder or one level down (SMAPI mods are often nested).
fn read_manifest(dir: &Path) -> Option<String> {
    if let Ok(text) = fs::read_to_string(dir.join("manifest.json")) {
        return Some(text);
    }
    fs::read_dir(dir).ok()?.flatten().find_map(|e| fs::read_to_string(e.path().join("manifest.json")).ok())
}

/// The value of "Key": "value" in a manifest. SMAPI manifests allow comments and
/// trailing commas, so this reads the text rather than parsing JSON.
fn manifest_field(text: &str, key: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let at = lower.find(&format!("\"{}\"", key.to_ascii_lowercase()))?;
    let rest = &text[at + key.len() + 2..];
    let rest = rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_string())
}

/// The Nexus id in a manifest's update keys ("Nexus:1915").
fn nexus_update_key(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let at = lower.find("\"nexus:")? + 7;
    let id: String = text[at..].chars().take_while(|c| c.is_ascii_digit()).collect();
    (!id.is_empty()).then_some(id)
}

/// Real folders in the game's mods folder that Modnip didn't put there.
fn real_folders(dir: &Path, our_links: &[String]) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && !crate::linker::is_link(&e.path()))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| !n.starts_with('.') && !our_links.iter().any(|l| l.eq_ignore_ascii_case(n)))
        .collect();
    out.sort_by_key(|n| n.to_lowercase());
    out
}

pub fn scan_game_folder(game: &Game, dir: &Path, our_links: &[String], existing: &[String]) -> Vec<ImportItem> {
    let folders = real_folders(dir, our_links);
    let exists = |name: &str| existing.iter().any(|e| e.eq_ignore_ascii_case(name));
    let mut items = Vec::new();
    if game.link_children {
        // WoW: folders with the same CurseForge project are one download.
        let mut groups: BTreeMap<String, Vec<(String, String, String)>> = BTreeMap::new();
        for folder in folders {
            if folder.starts_with("Blizzard_") {
                continue;
            }
            let toc = read_toc(&dir.join(&folder)).unwrap_or_default();
            let title = toc_field(&toc, "Title").filter(|t| !t.is_empty()).unwrap_or_else(|| folder.clone());
            let version = toc_field(&toc, "Version").unwrap_or_default();
            let group = toc_field(&toc, "X-Curse-Project-ID").filter(|id| id.chars().all(|c| c.is_ascii_digit()) && !id.is_empty());
            let key = group.clone().map(|id| format!("cf:{id}")).unwrap_or_else(|| format!("dir:{folder}"));
            groups.entry(key).or_default().push((folder, title, version));
        }
        for (key, mut members) in groups {
            members.sort_by_key(|(f, _, _)| f.len());
            let (_, title, version) = members[0].clone();
            let origin = key.strip_prefix("cf:").map(|id| Origin { source: "curseforge".into(), id: id.into(), version: version.clone(), ..Default::default() });
            let name = title.replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], " ").trim().to_string();
            items.push(ImportItem { exists: exists(&name), name, folders: members.into_iter().map(|m| m.0).collect(), origin });
        }
    } else {
        for folder in folders {
            let path = dir.join(&folder);
            let manifest = read_manifest(&path).unwrap_or_default();
            let version = manifest_field(&manifest, "Version").or_else(|| manifest_field(&manifest, "version_number")).unwrap_or_default();
            let origin = if let Some(id) = nexus_update_key(&manifest) {
                Some(Origin { source: "nexus".into(), id, version, ..Default::default() })
            } else if game.sources.iter().any(|s| matches!(s, Source::Thunderstore(_)))
                && folder.contains('-')
                && manifest_field(&manifest, "version_number").is_some()
            {
                // r2modman and Thunderstore installs name the folder "Owner-Name".
                Some(Origin { source: "thunderstore".into(), id: format!("{folder}-{version}"), version, ..Default::default() })
            } else if game.key == crate::beatsaver::KEY {
                crate::beatsaver::id_in_folder(&folder).map(|id| Origin { source: "beatsaver".into(), id, ..Default::default() })
            } else {
                None
            };
            items.push(ImportItem { exists: exists(&folder), name: folder.clone(), folders: vec![folder], origin });
        }
    }
    items.sort_by_key(|i| i.name.to_lowercase());
    items
}

/// Where originals of imported mods are kept, for every game.
pub fn backup_root() -> PathBuf {
    crate::state::app_dir().join("import-backup")
}

/// Total size in bytes and number of files in the import backups.
pub fn backup_size() -> (u64, u64) {
    let (mut bytes, mut files) = (0u64, 0u64);
    let mut stack = vec![backup_root()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() { stack.push(e.path()); } else { files += 1; bytes += e.metadata().map(|m| m.len()).unwrap_or(0); }
        }
    }
    (bytes, files)
}

/// Move a folder out of the game into Modnip's import backup, so nothing is deleted.
pub fn backup_dir(key: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default();
    crate::state::app_dir().join("import-backup").join(key).join(stamp.to_string())
}

pub fn move_folder(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    crate::service::copy_dir(from, to)?;
    fs::remove_dir_all(from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_from_curseforge_profiles() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("curseforge/minecraft");
        let dir = root.join("Instances/My Pack");
        fs::create_dir_all(dir.join("mods")).unwrap();
        fs::write(dir.join("minecraftinstance.json"), r#"{"name":"My Pack","gameVersion":"1.21.1","baseModLoader":{"name":"neoforge-21.1.77"},
            "installedAddons":[{"addonID":238222,"name":"Just Enough Items (JEI)","installedFile":{"id":1,"fileName":"jei-1.jar"}}]}"#).unwrap();
        for f in ["jei-1.jar", "by-hand.jar", "off.jar.disabled"] {
            fs::write(dir.join("mods").join(f), f).unwrap();
        }
        let found = crate::mcinstances::find(&crate::mcinstances::Roots { curseforge: vec![root], ..Default::default() });
        let key = crate::minecraft::KEY;
        let mut state = State { central_root: tmp.path().join("mods").to_string_lossy().into(), ..Default::default() };
        let scan = |s: &State| curseforge_profiles(&found, &s.central_dir(key), &s.game_ref(key).map(|g| g.origins.clone()).unwrap_or_default());

        let p = scan(&state);
        assert_eq!((p.len(), p[0].label.as_str()), (1, "1.21.1 · NeoForge"));
        assert_eq!(p[0].mods.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["by-hand", "Just Enough Items (JEI)"]);
        let (count, warnings) = import_profile(&mut state, key, &p[0], &["by-hand".into(), "Just Enough Items (JEI)".into()]);
        assert_eq!((count, warnings.len()), (2, 0));
        assert!(state.central_dir(key).join("Just Enough Items (JEI)/1.21.1-neoforge/jei-1.jar").is_file());
        assert_eq!(state.game(key).origins["Just Enough Items (JEI)"].id, "238222");
        assert!(state.game(key).enabled.is_empty(), "left off");
        assert!(dir.join("mods/jei-1.jar").is_file(), "the profile keeps its own");
        assert!(scan(&state)[0].mods.iter().all(|m| m.exists));
    }

    #[test]
    fn reads_collection_recipes() {
        let text = r#"{"info":{"name":"Very Configured","author":"Someone","domainName":"stardewvalley"},
          "mods":[{"name":"Content Patcher","version":"2.0","optional":false,"domainName":"stardewvalley","source":{"type":"nexus","modId":1915,"fileId":120000}},
                  {"name":"Extra","version":"1","optional":true,"source":{"type":"nexus","modId":2400,"fileId":5}},
                  {"name":"From a website","source":{"type":"browse","url":"https://example.com"}}]}"#;
        let r = parse_collection_json(text).unwrap();
        assert_eq!(r.name, "Very Configured");
        assert_eq!(r.mods.len(), 2);
        assert_eq!(r.mods[0].id, "1915:120000");
        assert_eq!(r.mods[0].page_url, "https://www.nexusmods.com/stardewvalley/mods/1915");
        assert!(r.mods[1].optional);
        assert_eq!(r.skipped, vec!["From a website".to_string()]);
        assert_eq!(recipe_file_name("collection_tckf0m_114_2026-10-28T18-00-53Z.7z"), Some(("tckf0m".into(), 114)));
    }

    #[test]
    #[ignore = "reads the collection Vortex downloaded on this PC"]
    fn reads_vortex_recipe_on_this_pc() {
        let game = crate::games::by_key("stardew").unwrap();
        for r in vortex_recipes(game) {
            println!("{} by {} ({} r{}): {} mods, {} skipped", r.name, r.author, r.slug, r.revision, r.mods.len(), r.skipped.len());
        }
    }

    #[test]
    fn leaves_collection_folders_out_of_the_mod_list() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("Content Patcher-1915-2-7-2-1700000000")).unwrap();
        fs::create_dir_all(dir.path().join("collection_tckf0m_114_x")).unwrap();
        fs::write(dir.path().join("collection_tckf0m_114_x").join("collection.json"), "{}").unwrap();
        let items = scan_vortex(dir.path(), &[]);
        assert_eq!(items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["Content Patcher"]);
    }

    #[test]
    fn reads_vortex_folder_names() {
        let (name, nexus) = parse_vortex_name("Content Patcher-1915-2-7-2-1700000000");
        assert_eq!(name, "Content Patcher");
        assert_eq!(nexus, Some(("1915".into(), "2.7.2".into())));
        let (name, nexus) = parse_vortex_name("DBM-Core-8814-11-0-5-1712345678");
        assert_eq!(name, "DBM-Core");
        assert_eq!(nexus, Some(("8814".into(), "11.0.5".into())));
        assert_eq!(parse_vortex_name("My hand-made mod"), ("My hand-made mod".into(), None));
        assert_eq!(parse_vortex_name("Mod-1-2-3"), ("Mod-1-2-3".into(), None), "no time stamp");
    }

    #[test]
    fn reads_toc_and_manifest_fields() {
        let toc = "## Interface: 110005\n## Title: |cffffd200Deadly Boss Mods|r - Core\n## Version: 11.0.5\n## X-Curse-Project-ID: 3358\n";
        assert_eq!(toc_field(toc, "Title").as_deref(), Some("Deadly Boss Mods - Core"));
        assert_eq!(toc_field(toc, "x-curse-project-id").as_deref(), Some("3358"));
        let manifest = "{\n  // comments are allowed\n  \"Name\": \"Content Patcher\",\n  \"Version\": \"2.7.2\",\n  \"UpdateKeys\": [ \"Nexus:1915\" ],\n}";
        assert_eq!(manifest_field(manifest, "version").as_deref(), Some("2.7.2"));
        assert_eq!(nexus_update_key(manifest).as_deref(), Some("1915"));
    }

    #[test]
    fn finds_mods_in_the_game_folder() {
        let root = std::env::temp_dir().join(format!("modnip-import-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        // WoW: two folders of one CurseForge project and one addon without an id.
        let addons = root.join("AddOns");
        for (folder, id) in [("DBM-Core", Some("3358")), ("DBM-StatusBarTimers", Some("3358")), ("MyAddon", None)] {
            fs::create_dir_all(addons.join(folder)).unwrap();
            let mut toc = format!("## Title: {folder}\n## Version: 1.0\n");
            if let Some(id) = id {
                toc.push_str(&format!("## X-Curse-Project-ID: {id}\n"));
            }
            fs::write(addons.join(folder).join(format!("{folder}.toc")), toc).unwrap();
        }
        fs::create_dir_all(addons.join("Blizzard_Ignored")).unwrap();
        let wow = crate::games::by_key("wow-retail").unwrap();
        let items = scan_game_folder(wow, &addons, &[], &["myaddon".into()]);
        assert_eq!(items.len(), 2);
        let dbm = items.iter().find(|i| i.name == "DBM-Core").unwrap();
        assert_eq!(dbm.folders, ["DBM-Core", "DBM-StatusBarTimers"]);
        assert_eq!(dbm.origin.as_ref().map(|o| o.id.as_str()), Some("3358"));
        assert!(items.iter().find(|i| i.name == "MyAddon").unwrap().exists);

        // Stardew: a nested SMAPI mod with an update key; a folder Modnip linked is skipped.
        let mods = root.join("Mods");
        fs::create_dir_all(mods.join("ContentPatcher").join("inner")).unwrap();
        fs::write(mods.join("ContentPatcher").join("inner").join("manifest.json"), "{\"Version\": \"2.7.2\", \"UpdateKeys\": [\"Nexus:1915\"]}").unwrap();
        fs::create_dir_all(mods.join("Ours")).unwrap();
        let stardew = crate::games::by_key("stardew").unwrap();
        let items = scan_game_folder(stardew, &mods, &["Ours".into()], &[]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].origin, Some(Origin { source: "nexus".into(), id: "1915".into(), version: "2.7.2".into(), ..Default::default() }));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn spots_vortex_deployments() {
        let dir = std::env::temp_dir().join(format!("modnip-vortex-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert!(!vortex_deployed(&[&dir]));
        fs::write(dir.join("vortex.deployment.json"), "{}").unwrap();
        assert!(vortex_deployed(&[&dir]));
        let _ = fs::remove_dir_all(&dir);
    }
}
