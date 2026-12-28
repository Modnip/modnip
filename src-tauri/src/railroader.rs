//! Getting Railroader ready for mods: a checklist, and setting up Unity Mod Manager (UMM)
//! the way its own installer does with its "DoorstopProxy" method.
//!
//! UMM's installer only works by hand (it has no command line), but it is open source (MIT)
//! and just copies files: its libraries and a Config.xml go into
//! `Railroader_Data\Managed\UnityModManager`, and winhttp.dll with doorstop_config.ini go
//! next to Railroader.exe, which makes the game start UMM.

use crate::fileinfo::file_version;
use crate::halo::Step;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const KEY: &str = "railroader";
/// The download the author links in UMM's own readme. It can be a little behind Nexus.
pub const UMM_ZIP: &str = "https://www.dropbox.com/s/wz8x8e4onjdfdbm/UnityModManager.zip?dl=1";

const EXE: &str = "Railroader.exe";
const PROXY: &str = "winhttp.dll";
const PROXY_SETTINGS: &str = "doorstop_config.ini";
const CONFIG: &str = "UnityModManagerConfig.xml";
/// UMM's libraries for a game that needs UMM 0.22 or newer, as Railroader does.
const LIBRARIES: [&str; 4] = ["0Harmony.dll", "dnlib.dll", "UnityModManager.dll", "UnityModManager.xml"];

fn managed(dir: &Path) -> PathBuf {
    dir.join("Railroader_Data").join("Managed")
}

fn umm_dir(dir: &Path) -> PathBuf {
    managed(dir).join("UnityModManager")
}

/// What makes the game start UMM.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Hook {
    None,
    /// winhttp.dll next to the game (UMM's DoorstopProxy method, and what Modnip sets up).
    Proxy,
    /// UMM's installer changed one of the game's own files (its Assembly method).
    Assembly,
    /// winhttp.dll belongs to something else, such as BepInEx.
    Other,
}

fn hook(dir: &Path) -> Hook {
    if fs::read(managed(dir).join("UnityEngine.CoreModule.dll")).is_ok_and(|b| contains(&b, b"UnityModManagerStarter")) {
        return Hook::Assembly;
    }
    if !dir.join(PROXY).is_file() {
        return Hook::None;
    }
    let ini = fs::read_to_string(dir.join(PROXY_SETTINGS)).unwrap_or_default().to_lowercase();
    // Older versions of the proxy spell it targetAssembly.
    let value = |key: &str| {
        ini.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim().replace('_', "") == key).map(|(_, v)| v.trim().to_string())
    };
    match value("targetassembly") {
        Some(target) if target.contains("unitymodmanager.dll") => {
            if value("enabled").as_deref() == Some("false") { Hook::None } else { Hook::Proxy }
        }
        _ => Hook::Other,
    }
}

fn contains(bytes: &[u8], what: &[u8]) -> bool {
    bytes.windows(what.len()).any(|w| w == what)
}

/// Mods in the game's folder that only Railloader can load: a Definition.json and no Info.json.
fn railloader_mods(mods: &Path) -> Vec<String> {
    let has = |dir: &Path, name: &str| {
        fs::read_dir(dir).is_ok_and(|entries| entries.flatten().any(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name)))
    };
    let mut names: Vec<String> = fs::read_dir(mods)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| has(&e.path(), "Definition.json") && !has(&e.path(), "Info.json"))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// What Railroader needs for mods, in the order to do it. `mods` is the folder mods are turned on in.
pub fn checklist(dir: &Path, mods: &Path) -> Vec<Step> {
    let step = |id, title, ok, optional, detail: String| Step { id, title, ok, optional, detail };
    if !dir.join(EXE).is_file() || !managed(dir).is_dir() {
        return vec![step("game", "Railroader installed", false, false,
            "Railroader.exe and its Railroader_Data folder aren't both in this folder. Choose the folder Railroader is installed in, or let Steam finish installing it.".into())];
    }
    let mut steps = vec![step("game", "Railroader installed", true, false, "Found Railroader.exe.".into())];

    let writable = crate::access::writable(dir);
    steps.push(step("folder", "Game folder can be written to", writable, false, if writable {
        "Modnip can add Unity Mod Manager and mods.".into()
    } else {
        "Windows stops Modnip changing this folder. Allow writing here once (Windows asks for admin).".into()
    }));

    let dll = umm_dir(dir).join("UnityModManager.dll");
    let installed = dll.is_file();
    let version = file_version(&dll).map(|v| format!("Version {v}")).unwrap_or_else(|| "Installed".into());
    let hook = hook(dir);
    let starts = matches!(hook, Hook::Proxy | Hook::Assembly);
    steps.push(step("umm", "Unity Mod Manager set up", installed && starts, false, match (installed, hook) {
        (true, Hook::Proxy | Hook::Assembly) => format!("{version}. It starts with the game."),
        (_, Hook::Other) => "Another mod loader's winhttp.dll is in the game's folder, so Unity Mod Manager can't start with the game. Remove that loader first.".into(),
        (true, Hook::None) => format!("{version}, but the game doesn't start it. A game update or Steam's file check can cause this. Setting it up again fixes it."),
        (false, _) => "Loads the mods when the game starts. Modnip can set it up for you.".into(),
    }));

    if installed && starts {
        // UMM writes its log as the game starts, so one newer than its files means it has run.
        let changed = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
        let since = if hook == Hook::Proxy { changed(&dir.join(PROXY_SETTINGS)) } else { changed(&dll) };
        let ran = changed(&umm_dir(dir).join("Log.txt")).is_some_and(|log| since.is_none_or(|s| log >= s));
        steps.push(step("run", "Unity Mod Manager has run in the game", ran, true, if ran {
            "It wrote its log the last time the game started. Ctrl+F10 opens its window in the game.".into()
        } else {
            "Start the game once to check. Unity Mod Manager's window lists your mods, and Ctrl+F10 opens it.".into()
        }));
    }

    let other = railloader_mods(mods);
    if !other.is_empty() {
        steps.push(step("railloader", "Mods made for Railloader", dir.join("Railloader.exe").is_file(), true, format!(
            "Unity Mod Manager can't load {}. {} for Railloader, a different mod loader. Railloader's website has been offline, so look for a Unity Mod Manager version on the mod's page.",
            other.join(", "), if other.len() == 1 { "It's made" } else { "They're made" })));
    }
    steps
}

/// The settings UMM keeps next to its files for this game, taken from its own list of games.
/// The list has one entry for the game now and one for 0.5 and older: they differ in the game
/// file UMM starts from, so the right one is the one whose file is there.
fn game_config(list: &str, managed: &Path) -> Option<String> {
    let mut rest = list;
    while let Some(start) = rest.find("<GameInfo ") {
        let entry = &rest[start..];
        let end = entry.find("</GameInfo>")?;
        let block = &entry[..end];
        rest = &entry[end + "</GameInfo>".len()..];
        if !block.contains("<Folder>Railroader</Folder>") {
            continue;
        }
        let file = block.split_once("<StartingPoint>[").and_then(|(_, r)| r.split_once(']')).map(|(f, _)| f);
        if file.is_some_and(|f| managed.join(f).is_file()) {
            let body = block.strip_prefix("<GameInfo")?;
            return Some(format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<Config{body}</Config>\r\n"));
        }
    }
    None
}

/// Is this .exe 64-bit? Read from its header; Railroader is, so that's the answer when unsure.
fn is_64_bit(exe: &Path) -> bool {
    use io::{Read, Seek, SeekFrom};
    let machine = || -> io::Result<u16> {
        let mut file = fs::File::open(exe)?;
        let mut at = [0u8; 4];
        file.seek(SeekFrom::Start(0x3C))?;
        file.read_exact(&mut at)?;
        file.seek(SeekFrom::Start(u64::from(u32::from_le_bytes(at)) + 4))?;
        let mut machine = [0u8; 2];
        file.read_exact(&mut machine)?;
        Ok(u16::from_le_bytes(machine))
    };
    !matches!(machine(), Ok(0x014C))
}

/// The folder inside UMM's zip that holds its files ("UnityModManagerInstaller/").
fn zip_root(zip_bytes: &[u8]) -> Option<String> {
    let archive = zip::ZipArchive::new(io::Cursor::new(zip_bytes)).ok()?;
    let root = archive.file_names().find_map(|n| {
        let n = n.ok()?.replace('\\', "/");
        n.strip_suffix(CONFIG).filter(|root| root.is_empty() || root.ends_with('/')).map(str::to_string)
    });
    root
}

/// Set UMM up in the game's folder from its zip. Its settings and the mods are left alone, and
/// a newer UMM that's already there keeps its files. Returns the version the game now has.
pub fn install_umm(zip_bytes: &[u8], dir: &Path) -> Result<String, String> {
    let managed = managed(dir);
    if !dir.join(EXE).is_file() || !managed.is_dir() {
        return Err("Railroader wasn't found in its folder.".into());
    }
    match hook(dir) {
        Hook::Assembly => return Err("Unity Mod Manager was installed here with its Assembly method, which changes the game's own files. Update it with Unity Mod Manager itself.".into()),
        Hook::Other => return Err("Another mod loader's winhttp.dll is in the game's folder. Remove that loader first.".into()),
        Hook::None | Hook::Proxy => {}
    }
    let root = zip_root(zip_bytes).ok_or("That isn't Unity Mod Manager's zip.")?;
    let entry = |name: &str| crate::loaders::zip_entry(zip_bytes, &format!("{root}{name}")).ok_or_else(|| format!("Unity Mod Manager's zip has no {name} in it."));
    let list = String::from_utf8_lossy(&entry(CONFIG)?).into_owned();
    let config = game_config(&list, &managed).ok_or("This Unity Mod Manager doesn't know this version of Railroader.")?;

    // Everything is written beside its final name first, so a failure changes nothing. The two
    // files that make the game start UMM come last.
    let target = umm_dir(dir);
    let mut files: Vec<(PathBuf, Vec<u8>)> = Vec::new();
    for name in LIBRARIES {
        files.push((target.join(name), entry(name)?));
    }
    if !managed.join("System.Xml.dll").is_file() {
        files.push((target.join("System.Xml.dll"), entry("System.Xml.dll")?));
    }
    files.push((target.join("Config.xml"), config.into_bytes()));
    files.push((dir.join(PROXY_SETTINGS), b"[General]\r\nenabled = true\r\ntarget_assembly = Railroader_Data\\Managed\\UnityModManager\\UnityModManager.dll".to_vec()));
    files.push((dir.join(PROXY), entry(if is_64_bit(&dir.join(EXE)) { "winhttp_x64.dll" } else { "winhttp_x86.dll" })?));

    let explain = |e: io::Error| crate::access::explain(e, dir);
    fs::create_dir_all(&target).map_err(explain)?;
    fs::create_dir_all(dir.join("Mods")).map_err(explain)?;
    let staged = |p: &Path| PathBuf::from(format!("{}.modnip-new", p.display()));
    let result = (|| {
        for (path, bytes) in &files {
            fs::write(staged(path), bytes)?;
        }
        let dll = target.join("UnityModManager.dll");
        let keep = match (file_version(&dll), file_version(&staged(&dll))) {
            (Some(have), Some(new)) => crate::modinfo::is_newer(&have, &new),
            _ => false,
        };
        for (path, _) in &files {
            if keep && path.parent() == Some(target.as_path()) && path.is_file() {
                continue;
            }
            fs::rename(staged(path), path)?;
        }
        Ok(())
    })();
    for (path, _) in &files {
        let _ = fs::remove_file(staged(path));
    }
    result.map_err(explain)?;
    Ok(file_version(&target.join("UnityModManager.dll")).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const LIST: &str = "<Config>\n<GameInfo Name=\"Other\">\n<Folder>Other</Folder>\n<StartingPoint>[Railroader.dll]A.B:Before</StartingPoint>\n</GameInfo>\n\
        <GameInfo Name=\"Railroader\">\n<Folder>Railroader</Folder>\n<StartingPoint>[Railroader.dll]Game.Awake:Before</StartingPoint>\n</GameInfo>\n\
        <GameInfo Name=\"Railroader v0.5\">\n<Folder>Railroader</Folder>\n<StartingPoint>[Assembly-CSharp.dll]Game.Awake:Before</StartingPoint>\n</GameInfo>\n</Config>";

    /// A stand-in for a Windows file's version block.
    fn versioned(major: u16, minor: u16) -> Vec<u8> {
        let mut b = vec![0xBD, 0x04, 0xEF, 0xFE, 0, 0, 1, 0];
        b.extend(((u32::from(major) << 16) | u32::from(minor)).to_le_bytes());
        b.extend([0; 4]);
        b
    }

    fn umm_zip(minor: u16) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        let dll = versioned(0, minor);
        for (name, bytes) in [
            (CONFIG, LIST.as_bytes()), ("UnityModManager.dll", &dll), ("UnityModManager.xml", b"xml"), ("dnlib.dll", b"dnlib"),
            ("0Harmony.dll", b"harmony"), ("Harmony/2.2/0Harmony.dll", b"old harmony"), ("System.Xml.dll", b"system xml"),
            ("winhttp_x64.dll", b"x64"), ("winhttp_x86.dll", b"x86"),
        ] {
            zip.start_file(format!("UnityModManagerInstaller/{name}"), zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn game() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(managed(tmp.path())).unwrap();
        fs::write(tmp.path().join(EXE), b"exe").unwrap();
        fs::write(managed(tmp.path()).join("Railroader.dll"), b"game").unwrap();
        tmp
    }

    fn umm_step(dir: &Path) -> Step {
        checklist(dir, &dir.join("Mods")).into_iter().find(|s| s.id == "umm").unwrap()
    }

    #[test]
    fn sets_umm_up_like_its_installer() {
        let tmp = game();
        let dir = tmp.path();
        assert!(!umm_step(dir).ok);
        install_umm(&umm_zip(34), dir).unwrap();
        assert_eq!(fs::read(dir.join(PROXY)).unwrap(), b"x64");
        assert_eq!(fs::read(umm_dir(dir).join("0Harmony.dll")).unwrap(), b"harmony", "the main Harmony, not the 2.2 one");
        assert!(umm_dir(dir).join("System.Xml.dll").is_file(), "added when the game has none");
        assert!(dir.join("Mods").is_dir());
        let config = fs::read_to_string(umm_dir(dir).join("Config.xml")).unwrap();
        assert!(config.contains("<Config Name=\"Railroader\">") && config.contains("</Config>") && !config.contains("GameInfo"));
        assert_eq!(hook(dir), Hook::Proxy);
        assert!(umm_step(dir).ok);
        let left: Vec<_> = fs::read_dir(umm_dir(dir)).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with("modnip-new")).collect();
        assert!(left.is_empty());
    }

    #[test]
    fn older_game_gets_its_own_settings() {
        let tmp = game();
        fs::rename(managed(tmp.path()).join("Railroader.dll"), managed(tmp.path()).join("Assembly-CSharp.dll")).unwrap();
        assert!(game_config(LIST, &managed(tmp.path())).unwrap().contains("Railroader v0.5"));
    }

    #[test]
    fn notices_when_the_game_stops_starting_umm() {
        let tmp = game();
        let dir = tmp.path();
        install_umm(&umm_zip(34), dir).unwrap();
        fs::write(umm_dir(dir).join("Params.xml"), b"mine").unwrap();
        fs::remove_file(dir.join(PROXY)).unwrap();
        let step = umm_step(dir);
        assert!(!step.ok && step.detail.contains("doesn't start it"));
        // Setting it up again from an older zip keeps the newer files and the settings.
        install_umm(&umm_zip(33), dir).unwrap();
        assert!(umm_step(dir).ok);
        // Windows reads no version from the stand-in DLL, so there's nothing to compare there.
        #[cfg(not(windows))]
        assert_eq!(fs::read(umm_dir(dir).join("UnityModManager.dll")).unwrap(), versioned(0, 34));
        assert_eq!(fs::read(umm_dir(dir).join("Params.xml")).unwrap(), b"mine");
    }

    #[test]
    fn leaves_other_setups_alone() {
        let tmp = game();
        let dir = tmp.path();
        fs::write(dir.join(PROXY), b"bepinex").unwrap();
        fs::write(dir.join(PROXY_SETTINGS), "[General]\nenabled = true\ntarget_assembly=BepInEx\\core\\BepInEx.Preloader.dll\n").unwrap();
        assert_eq!(hook(dir), Hook::Other);
        assert!(install_umm(&umm_zip(34), dir).is_err());
        assert_eq!(fs::read(dir.join(PROXY)).unwrap(), b"bepinex");
        fs::write(managed(dir).join("UnityEngine.CoreModule.dll"), b"..UnityModManagerStarter..").unwrap();
        assert_eq!(hook(dir), Hook::Assembly);
        assert!(install_umm(&umm_zip(34), dir).is_err());
        assert!(!umm_dir(dir).exists());
    }

    #[test]
    fn refuses_other_zips() {
        let tmp = game();
        assert!(install_umm(b"not a zip", tmp.path()).is_err());
        assert!(!tmp.path().join(PROXY).exists());
    }

    #[test]
    fn names_railloader_mods() {
        let tmp = game();
        let mods = tmp.path().join("Mods");
        for (name, file) in [("ForUmm", "Info.json"), ("ForRailloader", "Definition.json")] {
            fs::create_dir_all(mods.join(name)).unwrap();
            fs::write(mods.join(name).join(file), b"{}").unwrap();
        }
        assert_eq!(railloader_mods(&mods), ["ForRailloader"]);
        let steps = checklist(tmp.path(), &mods);
        assert!(steps.iter().any(|s| s.id == "railloader" && s.optional && !s.ok));
    }

    /// With the real zip: `MODNIP_UMM_ZIP=path cargo test real_umm_zip -- --ignored`.
    #[test]
    #[ignore = "needs Unity Mod Manager's zip"]
    fn real_umm_zip() {
        let tmp = game();
        let zip = fs::read(std::env::var("MODNIP_UMM_ZIP").unwrap()).unwrap();
        let version = install_umm(&zip, tmp.path()).unwrap();
        assert!(!version.is_empty());
        assert!(umm_step(tmp.path()).ok);
        println!("{version}\n{}", fs::read_to_string(umm_dir(tmp.path()).join("Config.xml")).unwrap());
    }
}
