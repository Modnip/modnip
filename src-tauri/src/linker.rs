//! Create and remove folder links (junctions on Windows, symlinks elsewhere).
//!
//! Only links are ever removed. A real folder at a target path is never touched.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub fn is_link(path: &Path) -> bool {
    if fs::symlink_metadata(path).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
        return true;
    }
    #[cfg(windows)]
    {
        if junction::exists(path).unwrap_or(false) {
            return true;
        }
    }
    false
}

/// Something (a link, folder or file) is at this path, even a broken link.
fn occupied(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

pub fn make_link(source: &Path, link: &Path) -> io::Result<()> {
    if let Some(parent) = link.parent() {
        fs::create_dir_all(parent)?;
    }
    #[cfg(windows)]
    {
        // Directory junctions need no admin rights or Developer Mode.
        junction::create(source, link)
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(source, link)
    }
}

pub fn remove_link(link: &Path) -> io::Result<()> {
    if !is_link(link) {
        return Err(io::Error::other(format!("Refusing to remove {}: it is not a link", link.display())));
    }
    #[cfg(windows)]
    {
        // Removes only the junction itself, never its target.
        junction::delete(link)?;
        fs::remove_dir(link)
    }
    #[cfg(not(windows))]
    {
        fs::remove_file(link)
    }
}

/// Remove the named links from `dir`. Anything that isn't a link is left alone.
/// Returns the names that couldn't be removed.
pub fn remove_named(dir: &Path, names: &[String]) -> Vec<String> {
    let mut kept = Vec::new();
    for name in names {
        let link = dir.join(name);
        if is_link(&link) {
            if remove_link(&link).is_err() {
                kept.push(name.clone());
            }
        }
    }
    kept
}

/// Make `target_dir` match the enabled mods.
///
/// `enabled`: mod name -> folder on disk. `previous`: names this app linked last time.
/// Returns (links now present, warnings).
pub fn sync(
    target_dir: &Path,
    enabled: &BTreeMap<String, PathBuf>,
    previous: &BTreeSet<String>,
) -> io::Result<(BTreeSet<String>, Vec<String>)> {
    let mut warnings = Vec::new();
    fs::create_dir_all(target_dir)?;

    // Remove links for mods that are no longer enabled.
    for name in previous.iter().filter(|n| !enabled.contains_key(*n)) {
        let link = target_dir.join(name);
        if is_link(&link) {
            remove_link(&link)?;
        } else if occupied(&link) {
            warnings.push(format!("{name}: a real folder is in the way, so it was left alone."));
        }
    }

    let mut present = BTreeSet::new();
    for (name, source) in enabled {
        let link = target_dir.join(name);
        if is_link(&link) {
            present.insert(name.clone());
            continue;
        }
        if occupied(&link) {
            warnings.push(format!("{name}: a real folder already exists in the game's mods folder, so it was skipped."));
            continue;
        }
        make_link(source, &link)?;
        present.insert(name.clone());
    }
    Ok((present, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_links_enabled_and_removes_disabled() {
        let tmp = tempfile::tempdir().unwrap();
        let mod_a = tmp.path().join("central/ModA");
        let mod_b = tmp.path().join("central/ModB");
        fs::create_dir_all(&mod_a).unwrap();
        fs::create_dir_all(&mod_b).unwrap();
        fs::write(mod_b.join("manifest.json"), "{}").unwrap();
        let target = tmp.path().join("game/Mods");

        let enabled = BTreeMap::from([("ModA".to_string(), mod_a.clone()), ("ModB".to_string(), mod_b.clone())]);
        let (present, warnings) = sync(&target, &enabled, &BTreeSet::new()).unwrap();
        assert_eq!(present.len(), 2);
        assert!(warnings.is_empty());
        assert!(is_link(&target.join("ModA")));
        assert!(target.join("ModB/manifest.json").exists(), "link points at the mod");

        let enabled = BTreeMap::from([("ModA".to_string(), mod_a)]);
        let (present, _) = sync(&target, &enabled, &present).unwrap();
        assert_eq!(present, BTreeSet::from(["ModA".to_string()]));
        assert!(!occupied(&target.join("ModB")));
        assert!(mod_b.join("manifest.json").exists(), "removing a link must not delete the mod itself");
    }

    #[test]
    fn real_folder_is_never_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("game/Mods");
        fs::create_dir_all(target.join("Mine")).unwrap();
        fs::write(target.join("Mine/keep.txt"), "keep").unwrap();
        let previous = BTreeSet::from(["Mine".to_string()]);
        let (_, warnings) = sync(&target, &BTreeMap::new(), &previous).unwrap();
        assert!(target.join("Mine/keep.txt").exists());
        assert!(!warnings.is_empty());
        assert!(remove_link(&target.join("Mine")).is_err());
    }

    #[test]
    fn real_folder_blocks_link_without_touching_it() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("central/Mine");
        fs::create_dir_all(&source).unwrap();
        let target = tmp.path().join("game/Mods");
        fs::create_dir_all(target.join("Mine")).unwrap();
        fs::write(target.join("Mine/keep.txt"), "keep").unwrap();
        let enabled = BTreeMap::from([("Mine".to_string(), source)]);
        let (present, warnings) = sync(&target, &enabled, &BTreeSet::new()).unwrap();
        assert!(present.is_empty());
        assert_eq!(warnings.len(), 1);
        assert!(!is_link(&target.join("Mine")));
        assert!(target.join("Mine/keep.txt").exists());
    }
}
