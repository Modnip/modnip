//! Watching the Downloads folder for mods the user downloads by hand from a mod site,
//! so Modnip can add them as soon as the download finishes.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

/// How long a watch lasts before Modnip gives up on that download.
const WATCH_FOR: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Watch {
    pub key: String,
    pub source: String,
    pub id: String,
    pub name: String,
    /// The exact file name, when the browser extension said which download it is.
    #[serde(default)]
    pub file: Option<String>,
    /// The loadout to add the mod to once it's in.
    #[serde(default)]
    pub loadout: Option<String>,
    #[serde(skip, default = "SystemTime::now")]
    pub since: SystemTime,
}

struct Watching {
    watch: Watch,
    started: Instant,
}

static WATCHES: Mutex<Vec<Watching>> = Mutex::new(Vec::new());
static RUNNING: AtomicBool = AtomicBool::new(false);

pub fn folder() -> Option<PathBuf> {
    dirs::download_dir()
}

/// Start watching for one mod. Returns true when the watcher loop needs starting.
pub fn add(mut watch: Watch) -> bool {
    // A little slack, for a download that started just before the watch. The browser
    // extension says once a download has finished, so give it longer (Modnip may be starting).
    watch.since = SystemTime::now() - Duration::from_secs(if watch.file.is_some() { 120 } else { 5 });
    let mut list = WATCHES.lock().unwrap();
    list.retain(|w| !(w.watch.key == watch.key && w.watch.source == watch.source && w.watch.id == watch.id));
    list.push(Watching { watch, started: Instant::now() });
    !RUNNING.swap(true, Ordering::SeqCst)
}

/// What happened to a finished download.
pub enum Found {
    /// A finished download, matched to the mod it's for.
    Matched(Watch, PathBuf),
    /// A finished download that isn't a .zip or .7z.
    NotArchive(Watch, PathBuf),
    /// A finished archive, but with several watches it wasn't clear which mod it is.
    Unmatched(PathBuf),
}

/// Partly downloaded files, which browsers rename when they finish.
fn in_progress(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "crdownload" | "part" | "partial" | "tmp" | "download" | "opdownload")
}

/// Lower-case words of 3+ letters or digits.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() >= 3).map(str::to_string).collect()
}

/// The watch a file most likely belongs to: the one sharing the most words with its name,
/// or the only watch there is.
fn best_match<'a>(file: &str, watches: &'a [Watching]) -> Option<&'a Watching> {
    // A watch for an exact file (from the browser extension) takes only that file.
    if let Some(w) = watches.iter().find(|w| w.watch.file.as_deref().is_some_and(|f| f.eq_ignore_ascii_case(file))) {
        return Some(w);
    }
    let watches: Vec<&Watching> = watches.iter().filter(|w| w.watch.file.is_none()).collect();
    let file_words = words(file);
    let score = |w: &Watching| words(&w.watch.name).iter().filter(|x| file_words.contains(x)).count();
    let best = *watches.iter().max_by_key(|w| score(w))?;
    if score(best) > 0 || watches.len() == 1 { Some(best) } else { None }
}

/// Run until no watches are left, calling `found` for each finished download.
pub fn run(found: impl Fn(Found)) {
    let Some(dir) = folder() else {
        RUNNING.store(false, Ordering::SeqCst);
        return;
    };
    let mut seen: HashSet<PathBuf> = HashSet::new();
    // Size when last seen, so a file only counts once it stops growing.
    let mut sizes: std::collections::HashMap<PathBuf, u64> = Default::default();
    loop {
        std::thread::sleep(Duration::from_secs(2));
        let since = {
            let mut list = WATCHES.lock().unwrap();
            list.retain(|w| w.started.elapsed() < WATCH_FOR);
            if list.is_empty() {
                RUNNING.store(false, Ordering::SeqCst);
                return;
            }
            list.iter().map(|w| w.watch.since).min().unwrap()
        };
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if seen.contains(&path) || in_progress(&path) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() || meta.modified().map_or(true, |m| m < since) {
                continue;
            }
            if sizes.insert(path.clone(), meta.len()) != Some(meta.len()) || meta.len() == 0 {
                continue; // still growing (or new): look again next time
            }
            seen.insert(path.clone());
            let file = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            let mut list = WATCHES.lock().unwrap();
            let picked = best_match(&file, &list).map(|w| w.watch.clone());
            // Minecraft mods are single .jar files.
            let jar = file.to_lowercase().ends_with(".jar");
            let archive = crate::service::is_archive(&path);
            match picked {
                Some(w) if jar && crate::minecraft::is_minecraft(&w.key) => {
                    list.retain(|x| !(x.watch.key == w.key && x.watch.source == w.source && x.watch.id == w.id));
                    drop(list);
                    found(Found::Matched(w, path));
                }
                Some(w) => {
                    list.retain(|x| !(x.watch.key == w.key && x.watch.source == w.source && x.watch.id == w.id));
                    drop(list);
                    found(if archive { Found::Matched(w, path) } else { Found::NotArchive(w, path) });
                }
                None if archive => {
                    drop(list);
                    found(Found::Unmatched(path));
                }
                None => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watching(name: &str) -> Watching {
        Watching { watch: Watch { key: "wow-forever".into(), source: "curseforge".into(), id: "1".into(), name: name.into(), file: None, loadout: None, since: SystemTime::now() }, started: Instant::now() }
    }

    #[test]
    fn matches_downloads_to_the_mod_by_name() {
        let list = vec![watching("Details! Damage Meter"), watching("Spoken English voice packs")];
        assert_eq!(best_match("Details-v1.2.3.zip", &list).unwrap().watch.name, "Details! Damage Meter");
        assert_eq!(best_match("Spoken-English-2.0.zip", &list).unwrap().watch.name, "Spoken English voice packs");
        assert!(best_match("something-else.zip", &list).is_none(), "unclear with two watches");
        let one = vec![watching("Questie")];
        assert!(best_match("x7.zip", &one).is_some(), "the only watch takes it");
        let mut exact = watching("Some mod");
        exact.watch.file = Some("SomeMod-12-1-0.zip".into());
        let list = vec![exact, watching("Questie")];
        assert_eq!(best_match("somemod-12-1-0.zip", &list).unwrap().watch.name, "Some mod");
        assert_eq!(best_match("Questie-9.zip", &list).unwrap().watch.name, "Questie");
        assert!(best_match("x7.zip", &list).unwrap().watch.name == "Questie", "a watch for an exact file takes nothing else");
    }

    #[test]
    fn skips_partly_downloaded_files() {
        assert!(in_progress(Path::new("mod.zip.crdownload")));
        assert!(in_progress(Path::new("mod.zip.part")));
        assert!(!in_progress(Path::new("mod.zip")));
    }
}
