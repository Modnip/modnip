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
use crate::state::Origin;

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
