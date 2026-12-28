//! Create and remove folder links (junctions on Windows, symlinks elsewhere).
//!
//! Only links are ever removed. A real folder at a target path is never touched.
//! Games that only load files sitting directly in their mods folder (Minecraft) get files instead:
//! see `sync_files`.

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

// Files, for games that need them (Minecraft loads only .jar files directly in its mods folder)

/// A file's size and modified time, to recognise a file Modnip put somewhere.
pub fn fingerprint(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(format!("{}:{modified}", meta.len()))
}

/// Put a file at `dest`: a symlink on Linux and macOS; on Windows a hard link (which needs no
/// admin rights, but only works on the same drive), or else a copy.
fn place_file(source: &Path, dest: &Path) -> io::Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    #[cfg(windows)]
    {
        if fs::hard_link(source, dest).is_ok() {
            return Ok(());
        }
        fs::copy(source, dest).map(|_| ())
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(source, dest)
    }
}

/// Whether `path` is a file Modnip put there: a link, or a file just as it was left.
fn is_ours(path: &Path, fingerprint_then: Option<&String>) -> bool {
    is_link(path) || fingerprint_then.is_some_and(|f| fingerprint(path).as_ref() == Some(f))
}

fn remove_ours(path: &Path) -> io::Result<()> {
    if is_link(path) { remove_link(path) } else { fs::remove_file(path) }
}

/// Remove the named files from `dir` that Modnip put there (`placed` holds their fingerprints).
/// A file that was changed or replaced since is left alone. Returns the names that weren't removed.
pub fn remove_files(dir: &Path, names: &[String], placed: &BTreeMap<String, String>) -> Vec<String> {
    let mut kept = Vec::new();
    for name in names {
        let path = dir.join(name);
        if !occupied(&path) {
            continue;
        }
        if !is_ours(&path, placed.get(name)) || remove_ours(&path).is_err() {
            kept.push(name.clone());
        }
    }
    kept
}

/// Make `target_dir` hold exactly the enabled files. `enabled`: file name -> file in Modnip's
/// mods folder. `previous`: name -> fingerprint of what Modnip put there last time.
/// Returns (name -> fingerprint now present, warnings). A file Modnip didn't put there, or one
/// changed since, is never removed or replaced.
pub fn sync_files(
    target_dir: &Path,
    enabled: &BTreeMap<String, PathBuf>,
    previous: &BTreeMap<String, String>,
) -> io::Result<(BTreeMap<String, String>, Vec<String>)> {
    let mut warnings = Vec::new();
    fs::create_dir_all(target_dir)?;
    for name in previous.keys().filter(|n| !enabled.contains_key(*n)) {
        let path = target_dir.join(name);
        if !occupied(&path) {
            continue;
        }
        if is_ours(&path, previous.get(name)) {
            remove_ours(&path)?;
        } else {
            warnings.push(format!("{name} was changed in the game's mods folder, so it was left there."));
        }
    }
    let mut present = BTreeMap::new();
    for (name, source) in enabled {
        let path = target_dir.join(name);
        let mine = is_ours(&path, previous.get(name));
        if occupied(&path) {
            if !mine {
                warnings.push(format!("{name} is already in the game's mods folder (not put there by Modnip), so it was skipped."));
                continue;
            }
            // Still the same file (a link, a hard link, or an unchanged copy): keep it.
            // A link has to point at this file: another mod can have one with the same name.
            let same = if is_link(&path) { fs::read_link(&path).is_ok_and(|to| to == *source) } else { fingerprint(&path) == fingerprint(source) };
            if same {
                present.insert(name.clone(), fingerprint(&path).unwrap_or_default());
                continue;
            }
            remove_ours(&path)?;
        }
        // Resource packs and shaders go in folders beside the mods folder, made if needed.
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        place_file(source, &path)?;
        present.insert(name.clone(), fingerprint(&path).unwrap_or_default());
    }
    Ok((present, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_placed_and_only_ours_are_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let store = tmp.path().join("store");
        fs::create_dir_all(&store).unwrap();
        fs::write(store.join("a.jar"), "a").unwrap();
        fs::write(store.join("b.jar"), "bb").unwrap();
        let mods = tmp.path().join(".minecraft/mods");
        fs::create_dir_all(&mods).unwrap();
        fs::write(mods.join("mine.jar"), "player's own").unwrap();

        let enabled = BTreeMap::from([("a.jar".to_string(), store.join("a.jar")), ("b.jar".to_string(), store.join("b.jar"))]);
        let (present, warnings) = sync_files(&mods, &enabled, &BTreeMap::new()).unwrap();
        assert!(warnings.is_empty());
        assert_eq!(fs::read_to_string(mods.join("a.jar")).unwrap(), "a");
        assert_eq!(present.len(), 2);

        // Turning one off removes only it; the player's own jar stays.
        let enabled = BTreeMap::from([("a.jar".to_string(), store.join("a.jar"))]);
        let (present, _) = sync_files(&mods, &enabled, &present).unwrap();
        assert!(!mods.join("b.jar").exists());
        assert!(store.join("b.jar").exists(), "the mod itself stays in Modnip's folder");
        assert!(mods.join("mine.jar").exists());

        // A file put there by someone else isn't replaced.
        let enabled = BTreeMap::from([("mine.jar".to_string(), store.join("a.jar"))]);
        let (_, warnings) = sync_files(&mods, &enabled, &present).unwrap();
        assert_eq!(fs::read_to_string(mods.join("mine.jar")).unwrap(), "player's own");
        assert_eq!(warnings.len(), 1);

        // Our file, replaced by the player afterwards, is left alone when turned off.
        #[cfg(windows)]
        {
            let (present, _) = sync_files(&mods, &BTreeMap::from([("b.jar".to_string(), store.join("b.jar"))]), &BTreeMap::new()).unwrap();
            fs::remove_file(mods.join("b.jar")).unwrap();
            fs::write(mods.join("b.jar"), "a different, longer file").unwrap();
            let kept = remove_files(&mods, &["b.jar".to_string()], &present);
            assert_eq!(kept, vec!["b.jar".to_string()]);
            assert!(mods.join("b.jar").exists());
        }
    }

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
