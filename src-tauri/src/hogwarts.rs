//! Hogwarts Legacy in VR, and what its mods folder can load.
//!
//! VR comes from UEVR, which has to be injected into the game while it runs. jbusfield's
//! first-person VR mod comes with its own launcher that does all of it: it starts the game
//! through Steam, puts the mod's UEVR profile in place and injects UEVR once the game is up.
//! Modnip keeps that launcher in its own data folder and starts it for Play in VR, so nothing
//! goes into the game's folder and Play on monitor is just the normal game.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::halo::Step;

pub const KEY: &str = "hogwarts-legacy";
pub const REPO: &str = "jbusfield/HL_UEVR";
pub const LAUNCHER: &str = "Launch Hogwarts Legacy VR.exe";

/// Everything the launcher can't work without. Antivirus programs often remove UEVR's files,
/// because injecting into a game is also what some malware does.
const NEEDED: [&str; 8] = [
    LAUNCHER,
    "game.json",
    "profile/config.txt",
    "uevr/UEVRBackend.dll",
    "uevr/UEVRPluginNullifier.dll",
    "uevr/LuaVR.dll",
    "uevr/openxr_loader.dll",
    "uevr/openvr_api.dll",
];

/// The launcher's download in a release, by its lowercase name.
pub fn is_launcher_zip(name: &str) -> bool {
    name.contains("onesteplauncher") && name.ends_with(".zip")
}

/// Where Modnip keeps the VR mod and its launcher.
pub fn vr_dir() -> PathBuf {
    crate::state::app_dir().join("tools").join("hogwarts-legacy-vr")
}

/// The installed VR mod's version, from the launcher's own game.json.
pub fn version(dir: &Path) -> Option<String> {
    let json: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("game.json")).ok()?).ok()?;
    json["packageVersion"].as_str().map(str::to_string)
}

/// The first needed file that's missing, if any.
fn missing(dir: &Path) -> Option<&'static str> {
    NEEDED.into_iter().find(|f| !dir.join(f).is_file())
}

/// Unpack the launcher's zip in place of the one that's there. The old one stays until the new
/// one is complete.
pub fn install(zip: &[u8], dir: &Path) -> io::Result<()> {
    let beside = |suffix: &str| dir.with_file_name(format!("{}{suffix}", dir.file_name().unwrap_or_default().to_string_lossy()));
    let (new, old) = (beside(".new"), beside(".old"));
    let _ = fs::remove_dir_all(&new);
    let _ = fs::remove_dir_all(&old);
    fs::create_dir_all(&new)?;
    let result = (|| {
        zip::ZipArchive::new(io::Cursor::new(zip)).map_err(io::Error::other)?.extract(&new).map_err(io::Error::other)?;
        if let Some(file) = missing(&new) {
            return Err(io::Error::other(format!("{file} is missing from the VR mod. Your antivirus may have removed it, as it often does with UEVR.")));
        }
        if dir.exists() {
            fs::rename(dir, &old).map_err(|e| io::Error::other(format!("Couldn't replace the old version. Close Hogwarts Legacy and its VR launcher first. ({e})")))?;
        }
        fs::rename(&new, dir).inspect_err(|_| { let _ = fs::rename(&old, dir); })
    })();
    let _ = fs::remove_dir_all(&new);
    if result.is_ok() {
        let _ = fs::remove_dir_all(&old);
    }
    result
}

/// Start the game in VR through the mod's launcher.
pub fn play_vr(dir: &Path) -> Result<(), String> {
    if let Some(file) = missing(dir) {
        return Err(format!("The VR mod is missing {file}. Install it again from the checklist on this page."));
    }
    std::process::Command::new(dir.join(LAUNCHER)).current_dir(dir).spawn().map(|_| ()).map_err(|e| format!("Couldn't start the VR launcher: {e}"))
}

/// The program that runs VR on this PC (the active OpenXR runtime), by the name people know.
#[cfg(windows)]
pub fn openxr_runtime() -> Option<String> {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Khronos\OpenXR\1").ok()?;
    let file: String = key.get_value("ActiveRuntime").ok()?;
    Path::new(&file).is_file().then(|| runtime_name(&file))
}

#[cfg(not(windows))]
pub fn openxr_runtime() -> Option<String> {
    None
}

#[cfg_attr(not(windows), allow(dead_code))]
fn runtime_name(file: &str) -> String {
    let lower = file.to_lowercase();
    for (part, name) in [("steamxr", "SteamVR"), ("oculus", "Meta Quest Link"), ("virtualdesktop", "Virtual Desktop"), ("virtual desktop", "Virtual Desktop")] {
        if lower.contains(part) {
            return name.into();
        }
    }
    file.rsplit(['\\', '/']).next().unwrap_or(file).to_string()
}

/// What Hogwarts Legacy still needs for VR, in the order to do it.
pub fn checklist(dir: &Path, runtime: Option<&str>, steamvr: bool) -> Vec<Step> {
    let have = version(dir);
    let gone = missing(dir);
    let runtime_detail = match (runtime, steamvr) {
        (Some(name), _) => format!("{name} is set as this PC's OpenXR runtime, so games start in VR through it. Change it in your headset's own app if you use another."),
        (None, true) => "SteamVR is installed.".into(),
        (None, false) => "Your headset's own app (Meta Quest Link or Virtual Desktop, for example) or SteamVR, set as the OpenXR runtime in its settings. SteamVR is free on Steam and works with most headsets.".into(),
    };
    vec![
        Step { id: "runtime", title: "VR software for your headset", ok: runtime.is_some() || steamvr, optional: false, detail: runtime_detail },
        Step {
            id: "vrmod",
            title: "First-person VR mod installed",
            ok: gone.is_none(),
            optional: false,
            detail: match (gone, have) {
                (None, v) => format!("Version {}, with UEVR.", v.as_deref().unwrap_or("unknown")),
                (Some(file), _) if dir.is_dir() => format!("{file} is missing. Antivirus programs often remove UEVR's files, because it works by adding itself to the running game. Allow it there if you trust it, then install the mod again."),
                _ => "jbusfield's VR mod, with motion controls, and UEVR, which runs it. Modnip can install both for you.".into(),
            },
        },
    ]
}

/// Folder names that are part of the game's own layout, so they say nothing about the mod.
pub fn is_layout_folder(name: &str) -> bool {
    ["~mods", "mods", "paks", "content", "phoenix", "hogwarts legacy", "logicmods", "binaries"].contains(&name.to_lowercase().as_str())
}

/// Why the game won't load a mod (or all of it) from its ~mods folder, if there's a reason:
/// it only reads .pak files there, with the .ucas and .utoc files beside them.
pub fn mod_problem(name: &str, dir: &Path) -> Option<String> {
    let (mut pak, mut script, mut movie) = (false, false, false);
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for e in fs::read_dir(folder).into_iter().flatten().flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                folders.push(e.path());
                continue;
            }
            let file = e.file_name().to_string_lossy().to_lowercase();
            pak |= file.ends_with(".pak");
            script |= file.ends_with(".lua") || file.ends_with("ue4sslogicmod.info") || file.ends_with(".ue4sslogicmod") || file.ends_with(".logicmod");
            movie |= file.ends_with(".bk2");
        }
    }
    if script {
        Some(format!("{name} is a UE4SS mod, which Modnip can't put in place for Hogwarts Legacy yet. Follow the steps on its page to install it by hand."))
    } else if movie {
        Some(format!("{name} replaces the game's movies, which Modnip can't do yet. Follow the steps on its page to install it by hand."))
    } else if !pak {
        Some(format!("{name} has no .pak file, so the game won't load anything from it. Check its page for how to install it."))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn launcher_zip(leave_out: &str) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        for f in NEEDED.iter().filter(|f| **f != leave_out) {
            zip.start_file(*f, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(if *f == "game.json" { br#"{"packageVersion":"2.1.1"}"# } else { b"x" }).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn installs_the_launcher_and_keeps_the_old_one_when_a_new_one_is_broken() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("tools").join("vr");
        assert!(checklist(&dir, None, false).iter().all(|s| !s.ok));
        assert!(play_vr(&dir).is_err());
        install(&launcher_zip(""), &dir).unwrap();
        assert_eq!(version(&dir).as_deref(), Some("2.1.1"));
        assert!(checklist(&dir, Some("SteamVR"), false).iter().all(|s| s.ok));

        fs::write(dir.join("mine.txt"), "x").unwrap();
        assert!(install(&launcher_zip("uevr/UEVRBackend.dll"), &dir).is_err());
        assert!(dir.join("mine.txt").exists(), "the working one is left alone");
        install(&launcher_zip(""), &dir).unwrap();
        assert!(!dir.join("mine.txt").exists());
        assert_eq!(fs::read_dir(dir.parent().unwrap()).unwrap().count(), 1, "nothing is left beside it");

        // An antivirus took a file.
        fs::remove_file(dir.join("uevr/UEVRBackend.dll")).unwrap();
        let steps = checklist(&dir, None, true);
        assert!(steps[0].ok && !steps[1].ok && steps[1].detail.contains("UEVRBackend.dll"));
    }

    #[test]
    fn names_the_openxr_runtime() {
        assert_eq!(runtime_name(r"C:\Program Files (x86)\Steam\steamapps\common\SteamVR\steamxr_win64.json"), "SteamVR");
        assert_eq!(runtime_name(r"C:\Program Files\Oculus\Support\oculus-runtime\oculus_openxr_64.json"), "Meta Quest Link");
        assert_eq!(runtime_name(r"C:\Program Files\Other\other.json"), "other.json");
    }

    #[test]
    fn spots_mods_the_game_wont_load() {
        let tmp = tempfile::tempdir().unwrap();
        let inner = tmp.path().join("Phoenix/Content/Paks/~mods");
        fs::create_dir_all(&inner).unwrap();
        assert!(mod_problem("Empty", tmp.path()).unwrap().contains("no .pak"));
        fs::write(inner.join("zRobes_P.pak"), "x").unwrap();
        assert_eq!(mod_problem("Robes", tmp.path()), None);
        fs::create_dir_all(tmp.path().join("Mod/Scripts")).unwrap();
        fs::write(tmp.path().join("Mod/Scripts/main.lua"), "x").unwrap();
        assert!(mod_problem("Lua", tmp.path()).unwrap().contains("UE4SS"));
    }

    #[test]
    fn picks_the_launcher_from_a_release() {
        assert!(is_launcher_zip("hogwartslegacy_onesteplauncher.zip"));
        assert!(!is_launcher_zip("hogwartslegacy.zip"));
    }

    /// Downloads the real VR mod and checks Modnip still understands it.
    #[tokio::test]
    #[ignore]
    async fn installs_the_real_vr_mod() {
        // GitHub's API may be out of reach, so use the address the newest release always has.
        let url = format!("https://github.com/{REPO}/releases/latest/download/HogwartsLegacy_OneStepLauncher.zip");
        let bytes = crate::icons::download_within(&url, 900).await.unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("vr");
        install(&bytes, &dir).unwrap();
        println!("{:?}", version(&dir));
        assert!(version(&dir).is_some() && missing(&dir).is_none());
    }
}
