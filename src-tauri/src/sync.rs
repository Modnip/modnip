//! Backup folder: keep a copy of mods, presets and custom artwork in a folder of
//! your choosing (a network share works), and bring in what other PCs added.
//!
//! Layout inside the chosen folder:
//!   <Game name>\<mod>\...          one folder per game, named so it's easy to browse
//!   .modnip\presets.json            every game's presets
//!   .modnip\artwork.json            which artwork each game uses
//!   .modnip\art\...                 custom artwork
//!
//! Nothing is ever deleted from either side. When a mod is on both sides with
//! different contents, the copy that changed most recently replaces the other.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::Serialize;

use crate::artwork;
use crate::games::Game;
use crate::state::{self, Preset, State};

const META: &str = ".modnip";
/// Where 0.8.0 and earlier kept presets and artwork in the backup folder; renamed on first sync.
const OLD_META: &str = ".modmanager";

/// Folder name for a game in the backup folder: its name, minus characters Windows doesn't allow.
pub fn game_folder(game: &Game) -> String {
    game.name.replace(':', " -").chars().filter(|c| !r#"<>"/\|?*"#.contains(*c)).collect()
}

fn mods_in(dir: &Path) -> BTreeSet<String> {
    let Ok(entries) = fs::read_dir(dir) else { return BTreeSet::new() };
    entries
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| !n.starts_with('.'))
        .collect()
}

/// The mods here to back up. A mod session's own copies come and go with it, so they stay out.
fn mods_here(state: &State, key: &str) -> BTreeSet<String> {
    let borrowed = crate::session::borrowed(state, key);
    mods_in(&state.central_dir(key)).into_iter().filter(|n| !borrowed.contains(n)).collect()
}

/// File count, total size and newest change time of everything in a folder.
#[derive(Debug, Default, PartialEq)]
struct Fingerprint {
    files: u64,
    bytes: u64,
    newest: u64,
}

fn fingerprint(dir: &Path) -> io::Result<Fingerprint> {
    let mut fp = Fingerprint::default();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in fs::read_dir(&d)? {
            let entry = entry?;
            let meta = entry.metadata()?;
            if meta.is_dir() {
                stack.push(entry.path());
            } else {
                fp.files += 1;
                fp.bytes += meta.len();
                let t = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                fp.newest = fp.newest.max(t);
            }
        }
    }
    Ok(fp)
}

fn copy_dir(source: &Path, dest: &Path) -> io::Result<()> {
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let to = dest.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &to)?;
        } else {
            patiently(|| fs::copy(entry.path(), &to))?; // keeps the file's change time on Windows
        }
    }
    Ok(())
}

/// Try again for a few seconds when Windows says no. Virus scanners, search indexing and network
/// shares hold on to files for a moment after they're written or deleted, and a folder can't be
/// renamed or removed until they let go.
fn patiently<T>(mut action: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    // Denied, in use, locked, and "not empty" for files that are still being deleted.
    let busy = |e: &io::Error| e.kind() == io::ErrorKind::PermissionDenied || cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33 | 145));
    for wait in [100, 250, 500, 1000, 2000] {
        match action() {
            Err(e) if busy(&e) => std::thread::sleep(std::time::Duration::from_millis(wait)),
            done => return done,
        }
    }
    action()
}

/// Remove a folder if it's there.
fn remove(dir: &Path) -> io::Result<()> {
    patiently(|| match fs::remove_dir_all(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    })
}

/// Copy a mod folder into `dest_parent\name`, replacing an older copy only once the new one is complete.
/// If the new one can't be put in place, the older copy stays.
fn copy_mod(source: &Path, dest_parent: &Path, name: &str) -> io::Result<()> {
    fs::create_dir_all(dest_parent)?;
    let staging = dest_parent.join(format!(".incoming-{name}"));
    remove(&staging)?;
    if let Err(e) = copy_dir(source, &staging) {
        let _ = remove(&staging);
        return Err(e);
    }
    let dest = dest_parent.join(name);
    let old = dest_parent.join(format!(".previous-{name}"));
    let replacing = dest.exists();
    let result = (|| {
        if replacing {
            remove(&old)?;
            patiently(|| fs::rename(&dest, &old))?;
        }
        patiently(|| fs::rename(&staging, &dest)).inspect_err(|_| {
            if replacing { let _ = patiently(|| fs::rename(&old, &dest)); }
        })
    })();
    if result.is_err() {
        let _ = remove(&staging);
    } else if replacing {
        let _ = remove(&old); // anything left goes with the next update
    }
    result
}

/// The backup folder's own folder for presets and artwork, renamed from the old name once.
fn meta_dir(root: &Path) -> PathBuf {
    let (old, new) = (root.join(OLD_META), root.join(META));
    if old.is_dir() && !new.exists() {
        let _ = fs::rename(&old, &new);
    }
    new
}

fn presets_path(root: &Path) -> PathBuf {
    meta_dir(root).join("presets.json")
}

fn read_presets(root: &Path) -> BTreeMap<String, Vec<Preset>> {
    fs::read_to_string(presets_path(root)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Presets in `remote` that are missing here or newer than the copy here.
fn presets_to_pull(state: &State, remote: &BTreeMap<String, Vec<Preset>>) -> usize {
    remote
        .iter()
        .flat_map(|(key, list)| list.iter().map(move |p| (key, p)))
        .filter(|(key, p)| {
            let local = state.game_ref(key).and_then(|g| g.presets.iter().find(|l| l.name == p.name));
            local.is_none_or(|l| p.updated > l.updated)
        })
        .count()
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameSync {
    pub key: String,
    /// In the backup folder but not on this PC.
    pub to_pull: Vec<String>,
    /// On this PC but not in the backup folder.
    pub to_push: Vec<String>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub available: bool,
    pub error: Option<String>,
    pub games: Vec<GameSync>,
    pub presets_to_pull: usize,
    /// Artwork choices that are newer in the backup folder, and newer here.
    pub art_to_pull: usize,
    pub art_to_push: usize,
}

fn reachable(root: &Path) -> Result<(), String> {
    match fs::metadata(root) {
        Ok(m) if m.is_dir() => Ok(()),
        Ok(_) => Err(format!("{} isn't a folder.", root.display())),
        Err(_) => Err(format!("Can't reach {}. If it's a network share, check the server is on and Windows has its login saved.", root.display())),
    }
}

/// A quick look that only compares mod names, so it's cheap enough to run often.
pub fn check(state: &State, root: &Path) -> Check {
    if let Err(e) = reachable(root) {
        return Check { error: Some(e), ..Default::default() };
    }
    let games = crate::games::all()
        .into_iter()
        .map(|g| {
            let here = mods_here(state, g.key);
            let there = mods_in(&root.join(game_folder(g)));
            GameSync {
                key: g.key.into(),
                to_pull: there.difference(&here).cloned().collect(),
                to_push: here.difference(&there).cloned().collect(),
            }
        })
        .filter(|s| !s.to_pull.is_empty() || !s.to_push.is_empty())
        .collect();
    let (art_to_pull, art_to_push) = artwork::waiting(state, &meta_dir(root));
    Check { available: true, error: None, games, presets_to_pull: presets_to_pull(state, &read_presets(root)), art_to_pull, art_to_push }
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub pulled: usize,
    pub pushed: usize,
    pub updated: usize,
    pub presets_in: usize,
    /// Pictures copied, either way.
    pub art: usize,
    /// Artwork choices from other PCs, to be put into the saved settings with `artwork::adopt`.
    #[serde(skip)]
    pub art_in: Vec<(String, String, artwork::Pick)>,
    pub errors: Vec<String>,
}

/// Copy mods and artwork both ways. Presets are merged separately with `merge_presets`, and
/// artwork choices that came in with `artwork::adopt`, since that needs to change the saved settings.
pub fn sync_files(state: &State, root: &Path, art_dir: &Path) -> Result<Report, String> {
    reachable(root)?;
    let mut report = Report::default();
    for game in crate::games::all() {
        let local = state.central_dir(game.key);
        let remote = root.join(game_folder(game));
        let here = mods_here(state, game.key);
        let there = mods_in(&remote);
        for name in here.union(&there) {
            let (l, r) = (local.join(name), remote.join(name));
            let result = match (here.contains(name), there.contains(name)) {
                (true, false) => copy_mod(&l, &remote, name).map(|_| report.pushed += 1),
                (false, true) => copy_mod(&r, &local, name).map(|_| report.pulled += 1),
                _ => match (fingerprint(&l), fingerprint(&r)) {
                    (Ok(a), Ok(b)) if a.files == b.files && a.bytes == b.bytes => Ok(()),
                    (Ok(a), Ok(b)) if a.newest >= b.newest => copy_mod(&l, &remote, name).map(|_| report.updated += 1),
                    (Ok(_), Ok(_)) => copy_mod(&r, &local, name).map(|_| report.updated += 1),
                    (Err(e), _) | (_, Err(e)) => Err(e),
                },
            };
            if let Err(e) = result {
                report.errors.push(format!("{} / {name} couldn't be synced: {e}. Sync again to retry it.", game.name));
            }
        }
    }
    let art = artwork::sync(state, art_dir, &meta_dir(root));
    report.art = art.copied;
    report.art_in = art.came_in;
    report.errors.extend(art.errors);
    Ok(report)
}

/// Bring in presets that are new or newer in the backup folder, then write the combined
/// set back so other PCs get this one's. Returns how many presets came in.
pub fn merge_presets(state: &mut State, root: &Path) -> io::Result<usize> {
    let remote = read_presets(root);
    let mut came_in = 0;
    for (key, list) in &remote {
        let game = state.game(key);
        for p in list {
            match game.presets.iter_mut().find(|l| l.name == p.name) {
                Some(local) if p.updated > local.updated => {
                    *local = p.clone();
                    came_in += 1;
                }
                Some(_) => {}
                None => {
                    game.presets.push(p.clone());
                    came_in += 1;
                }
            }
        }
    }
    let combined: BTreeMap<String, Vec<Preset>> = state
        .games
        .iter()
        .map(|(k, g)| (k.clone(), g.presets.iter().filter(|p| !p.session).cloned().collect::<Vec<_>>()))
        .filter(|(_, presets)| !presets.is_empty())
        .collect();
    let path = presets_path(root);
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(&combined)?)?;
    fs::rename(tmp, path)?;
    Ok(came_in)
}

/// Where custom artwork is kept on this PC.
pub fn art_dir() -> PathBuf {
    state::app_dir().join("art")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn setup() -> (tempfile::TempDir, State, PathBuf, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = State::default();
        state.central_root = tmp.path().join("local").to_string_lossy().into();
        let root = tmp.path().join("backup");
        fs::create_dir_all(&root).unwrap();
        let art = tmp.path().join("art");
        (tmp, state, root, art)
    }

    #[test]
    fn folder_names_are_valid() {
        let silksong = crate::games::GAMES.iter().find(|g| g.key == "silksong").unwrap();
        assert_eq!(game_folder(silksong), "Hollow Knight - Silksong");
    }

    #[test]
    fn copies_both_ways_and_never_deletes() {
        let (_tmp, state, root, art) = setup();
        let stardew = crate::games::GAMES.iter().find(|g| g.key == "stardew").unwrap();
        write(&state.central_dir("stardew").join("Local Mod").join("a.txt"), "here");
        write(&root.join(game_folder(stardew)).join("Remote Mod").join("b.txt"), "there");

        let c = check(&state, &root);
        assert!(c.available);
        assert_eq!(c.games[0].to_pull, vec!["Remote Mod"]);
        assert_eq!(c.games[0].to_push, vec!["Local Mod"]);

        let r = sync_files(&state, &root, &art).unwrap();
        assert_eq!((r.pulled, r.pushed, r.updated), (1, 1, 0));
        assert!(state.central_dir("stardew").join("Remote Mod").join("b.txt").exists());
        assert!(root.join("Stardew Valley").join("Local Mod").join("a.txt").exists());
        assert!(check(&state, &root).games.is_empty());

        // A second run changes nothing.
        let r = sync_files(&state, &root, &art).unwrap();
        assert_eq!((r.pulled, r.pushed, r.updated), (0, 0, 0));
    }

    #[test]
    fn newer_copy_wins() {
        let (_tmp, state, root, art) = setup();
        let local = state.central_dir("stardew").join("Mod");
        let remote = root.join("Stardew Valley").join("Mod");
        write(&local.join("a.txt"), "old");
        write(&remote.join("a.txt"), "newer and longer");
        let past = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        fs::File::options().write(true).open(local.join("a.txt")).unwrap().set_modified(past).unwrap();

        let r = sync_files(&state, &root, &art).unwrap();
        assert_eq!(r.updated, 1);
        assert_eq!(fs::read_to_string(local.join("a.txt")).unwrap(), "newer and longer");
        assert!(!state.central_dir("stardew").join(".incoming-Mod").exists());
    }

    #[test]
    fn waits_for_a_busy_folder() {
        let mut tries = 0;
        let r = patiently(|| { tries += 1; if tries < 3 { Err(io::ErrorKind::PermissionDenied.into()) } else { Ok(tries) } });
        assert_eq!(r.unwrap(), 3);
        // Other errors aren't tried again.
        let mut tries = 0;
        assert!(patiently(|| -> io::Result<()> { tries += 1; Err(io::ErrorKind::NotFound.into()) }).is_err());
        assert_eq!(tries, 1);
    }

    #[test]
    fn replacing_leaves_nothing_behind() {
        let tmp = tempfile::tempdir().unwrap();
        let (source, parent) = (tmp.path().join("new"), tmp.path().join("backup"));
        write(&source.join("a.txt"), "new");
        write(&parent.join("Mod/a.txt"), "old");
        write(&parent.join("Mod/gone.txt"), "old");
        copy_mod(&source, &parent, "Mod").unwrap();
        assert_eq!(fs::read_to_string(parent.join("Mod/a.txt")).unwrap(), "new");
        assert!(!parent.join("Mod/gone.txt").exists());
        assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
    }

    #[test]
    fn presets_merge_by_newest() {
        let (_tmp, mut state, root, _art) = setup();
        state.game("stardew").presets.push(Preset { name: "Mine".into(), mods: vec!["A".into()], updated: 10, ..Default::default() });
        assert_eq!(merge_presets(&mut state, &root).unwrap(), 0);

        // Another PC changes "Mine" later and adds "Theirs".
        let mut other = State::default();
        other.game("stardew").presets.push(Preset { name: "Mine".into(), mods: vec!["B".into()], updated: 20, ..Default::default() });
        other.game("stardew").presets.push(Preset { name: "Theirs".into(), mods: vec![], updated: 5, ..Default::default() });
        merge_presets(&mut other, &root).unwrap();

        assert_eq!(check(&state, &root).presets_to_pull, 2);
        assert_eq!(merge_presets(&mut state, &root).unwrap(), 2);
        let presets = &state.game("stardew").presets;
        assert_eq!(presets.iter().find(|p| p.name == "Mine").unwrap().mods, vec!["B"]);
        assert!(presets.iter().any(|p| p.name == "Theirs"));
    }

    #[test]
    fn unreachable_folder_is_reported() {
        let (_tmp, state, root, _art) = setup();
        let c = check(&state, &root.join("missing"));
        assert!(!c.available);
        assert!(c.error.unwrap().contains("Can't reach"));
    }
}
