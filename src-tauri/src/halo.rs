//! Getting Halo: Combat Evolved (2003 PC) ready for HaloCEVR: a checklist of what the mod
//! needs, and installing Chimera (the optional bug-fix mod) with the settings VR needs.

use serde::Serialize;
use std::fs;
use std::io;
use std::path::Path;

pub const CHIMERA_REPO: &str = "SnowyMouse/chimera";
pub const STEAMVR_APPID: u32 = 250820;

/// The settings HaloCEVR's guide recommends with Chimera. The first one fixes weapons
/// looking broken in VR; the rest sharpen distant detail.
const PREFERENCES: &str = "chimera_lock_fp_model_fov false\r\nchimera_model_detail 8\r\nchimera_af true\r\n";
const PREFERENCES_FILE: &str = "chimera_preferences.txt";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub id: &'static str,
    pub title: &'static str,
    pub ok: bool,
    pub optional: bool,
    pub detail: String,
}

fn step(id: &'static str, title: &'static str, ok: bool, optional: bool, detail: impl Into<String>) -> Step {
    Step { id, title, ok, optional, detail: detail.into() }
}

/// Is this folder inside Program Files? HaloCEVR can't write its settings there.
pub fn in_program_files(dir: &Path) -> bool {
    let lower = dir.to_string_lossy().to_lowercase().replace('/', "\\");
    lower.contains("\\program files\\") || lower.ends_with("\\program files") || lower.contains("\\program files (x86)")
}

/// Chimera's files are in place and its font override is off (it breaks HaloCEVR's menus).
pub fn chimera_ready(dir: &Path) -> (bool, bool) {
    let installed = dir.join("strings.dll").is_file() && dir.join("chimera.ini").is_file();
    let ini = fs::read_to_string(dir.join("chimera.ini")).unwrap_or_default();
    (installed, installed && ini_value(&ini, "font_override", "enabled").as_deref() == Some("0"))
}

/// Everything HaloCEVR needs, in the order to do it. `cevr` is HaloCEVR's version when it's installed.
pub fn checklist(dir: &Path, cevr: Option<&str>, steamvr: bool) -> Vec<Step> {
    let exe = dir.join("halo.exe");
    let mut steps = Vec::new();
    if !exe.is_file() {
        let detail = if dir.join("haloce.exe").is_file() {
            "This is Halo Custom Edition. HaloCEVR needs the original Halo: Combat Evolved for PC, installed from its disc with its product key."
        } else {
            "halo.exe isn't in this folder. Choose the folder Halo is installed in."
        };
        steps.push(step("game", "Halo PC installed", false, false, detail));
        return steps;
    }
    steps.push(step("game", "Halo PC installed", true, false, "Found halo.exe."));

    let version = crate::fileinfo::file_version(&exe).unwrap_or_default();
    let patched = version.starts_with("1.0.10");
    steps.push(step("patch", "1.0.10 patch", patched, false, if patched {
        format!("Version {version}.")
    } else if version.is_empty() {
        "Couldn't read halo.exe's version. HaloCEVR needs the 1.0.10 patch for Halo PC (not the Custom Edition patch).".into()
    } else {
        format!("Version {version}. HaloCEVR needs the 1.0.10 patch for Halo PC (not the Custom Edition patch).")
    }));

    let outside = !in_program_files(dir);
    let writable = crate::access::writable(dir);
    steps.push(step("folder", "Game folder can be written to", writable, false, if outside {
        "Halo is installed outside Program Files, so HaloCEVR can save its settings."
    } else if writable {
        "Halo is in Program Files, but your account is allowed to change its folder, so HaloCEVR can save its settings."
    } else {
        "Halo is in Program Files, where Windows stops Modnip installing HaloCEVR and stops HaloCEVR saving its settings. Allow writing here once (Windows asks for admin), or reinstall Halo in a folder like C:\\Games\\Halo."
    }));

    steps.push(step("steamvr", "SteamVR installed", steamvr, false, if steamvr {
        "HaloCEVR runs through SteamVR."
    } else {
        "HaloCEVR runs through SteamVR, which is free on Steam."
    }));

    steps.push(step("cevr", "HaloCEVR installed", cevr.is_some(), false, match cevr {
        Some(v) if v != "installed" => format!("Version {v}."),
        Some(_) => "Installed.".into(),
        None => "The VR mod itself. Modnip can install it for you.".into(),
    }));

    let (installed, ready) = chimera_ready(dir);
    steps.push(step("chimera", "Chimera (optional)", ready, true, if ready {
        "Installed and set up for VR."
    } else if installed {
        "Installed, but its font override is on, which breaks HaloCEVR's menus. Modnip can fix its settings."
    } else {
        "Fixes bugs like vehicles moving at 30 fps, and sharpens distant detail. Recommended by HaloCEVR."
    }));
    steps
}

/// The value of `key` in `[section]` of an ini file, ignoring comments.
fn ini_value(ini: &str, section: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for line in ini.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line.trim_matches(|c| c == '[' || c == ']').eq_ignore_ascii_case(section);
        } else if inside && !line.starts_with(';') {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim().eq_ignore_ascii_case(key) {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}

/// Set `key=value` in `[section]`: replaces the key (or a commented-out ";key=" line) in
/// that section, or adds it right after the section header.
fn set_ini_value(ini: &str, section: &str, key: &str, value: &str) -> String {
    let lines: Vec<&str> = ini.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 1);
    let mut inside = false;
    let mut header_at: Option<usize> = None;
    let mut done = false;
    let mut commented_at: Option<usize> = None;
    for line in &lines {
        let t = line.trim();
        if t.starts_with('[') {
            if inside && !done {
                break_section(&mut out, &mut done, commented_at, header_at, key, value);
            }
            inside = t.trim_matches(|c| c == '[' || c == ']').eq_ignore_ascii_case(section);
            out.push(line.to_string());
            if inside {
                header_at = Some(out.len() - 1);
            }
            continue;
        }
        if inside && !done {
            let bare = t.trim_start_matches(';').trim();
            if let Some((k, _)) = bare.split_once('=') {
                if k.trim().eq_ignore_ascii_case(key) {
                    if t.starts_with(';') {
                        commented_at.get_or_insert(out.len());
                    } else {
                        out.push(format!("{key}={value}"));
                        done = true;
                        continue;
                    }
                }
            }
        }
        out.push(line.to_string());
    }
    if inside && !done {
        break_section(&mut out, &mut done, commented_at, header_at, key, value);
    }
    if !done {
        out.push(format!("[{section}]"));
        out.push(format!("{key}={value}"));
    }
    let mut text = out.join("\r\n");
    if ini.ends_with('\n') {
        text.push_str("\r\n");
    }
    text
}

fn break_section(out: &mut Vec<String>, done: &mut bool, commented_at: Option<usize>, header_at: Option<usize>, key: &str, value: &str) {
    if let Some(i) = commented_at.or(header_at) {
        out.insert(i + 1, format!("{key}={value}"));
        *done = true;
    }
}

/// Install Chimera from its unpacked release into the game folder and set it up for HaloCEVR:
/// font override off, and the recommended settings in chimera_preferences.txt, run on start.
/// An existing chimera.ini and preferences file are kept and only changed where needed.
pub fn install_chimera(unpacked: &Path, dir: &Path) -> io::Result<usize> {
    if !dir.join("halo.exe").is_file() {
        return Err(io::Error::other("halo.exe wasn't found in the game's folder."));
    }
    let mut written = 0;
    let dll = unpacked.join("strings.dll");
    if !dll.is_file() {
        return Err(io::Error::other("The Chimera download didn't have strings.dll in it."));
    }
    fs::copy(&dll, dir.join("strings.dll"))?;
    written += 1;
    if !dir.join("chimera.ini").is_file() {
        fs::copy(unpacked.join("chimera.ini"), dir.join("chimera.ini"))?;
        written += 1;
    }
    let fonts = unpacked.join("fonts");
    if fonts.is_dir() {
        fs::create_dir_all(dir.join("fonts"))?;
        for entry in fs::read_dir(&fonts)? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                fs::copy(entry.path(), dir.join("fonts").join(entry.file_name()))?;
                written += 1;
            }
        }
    }
    set_up_chimera(dir)?;
    Ok(written)
}

/// Turn Chimera's font override off and have it run the VR-friendly preferences on start.
pub fn set_up_chimera(dir: &Path) -> io::Result<()> {
    let ini_path = dir.join("chimera.ini");
    let mut ini = fs::read_to_string(&ini_path)?;
    ini = set_ini_value(&ini, "font_override", "enabled", "0");
    if ini_value(&ini, "halo", "exec").is_none() {
        ini = set_ini_value(&ini, "halo", "exec", &format!("./{PREFERENCES_FILE}"));
    }
    fs::write(&ini_path, ini)?;
    let prefs = dir.join(PREFERENCES_FILE);
    let existing = fs::read_to_string(&prefs).unwrap_or_default();
    let mut text = existing.clone();
    for line in PREFERENCES.lines() {
        let name = line.split_whitespace().next().unwrap_or("");
        if !existing.lines().any(|l| l.split_whitespace().next() == Some(name)) {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push_str("\r\n");
            }
            text.push_str(line);
            text.push_str("\r\n");
        }
    }
    if text != existing {
        fs::write(&prefs, text)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const INI: &str = "[halo]\n; Set this to execute a given list of commands in an 8-bit text file.\n;exec=C:\\Users\\path\\to\\init.txt\nmain_menu_music=0\n\n[video_mode]\nenabled=1\n\n[font_override]\n; Enable overriding Chimera's fonts\nenabled=1\nsystem_font_override=1\n";

    #[test]
    fn spots_program_files() {
        assert!(in_program_files(Path::new(r"C:\Program Files (x86)\Microsoft Games\Halo")));
        assert!(in_program_files(Path::new(r"C:\Program Files\Microsoft Games\Halo")));
        assert!(!in_program_files(Path::new(r"C:\Games\Halo")));
        assert!(!in_program_files(Path::new(r"D:\Program Files Backup\Halo")));
    }

    #[test]
    fn sets_chimera_up_for_vr() {
        let fixed = set_ini_value(INI, "font_override", "enabled", "0");
        assert_eq!(ini_value(&fixed, "font_override", "enabled").as_deref(), Some("0"));
        // The other section's "enabled" is left alone.
        assert_eq!(ini_value(&fixed, "video_mode", "enabled").as_deref(), Some("1"));
        let fixed = set_ini_value(&fixed, "halo", "exec", "./chimera_preferences.txt");
        assert_eq!(ini_value(&fixed, "halo", "exec").as_deref(), Some("./chimera_preferences.txt"));
        assert!(fixed.contains(";exec=C:\\Users\\path\\to\\init.txt"), "the example comment stays");
        assert_eq!(fixed.matches("exec=./chimera_preferences.txt").count(), 1);
    }

    #[test]
    fn installs_chimera_and_keeps_existing_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let (src, game) = (tmp.path().join("src"), tmp.path().join("game"));
        fs::create_dir_all(src.join("fonts")).unwrap();
        fs::create_dir_all(&game).unwrap();
        fs::write(src.join("strings.dll"), b"dll").unwrap();
        fs::write(src.join("chimera.ini"), INI).unwrap();
        fs::write(src.join("fonts").join("Hack-Bold.ttf"), b"font").unwrap();
        assert!(install_chimera(&src, &game).is_err(), "refuses a folder without halo.exe");
        fs::write(game.join("halo.exe"), b"exe").unwrap();
        fs::write(game.join(PREFERENCES_FILE), "chimera_af false\r\n").unwrap();
        install_chimera(&src, &game).unwrap();
        assert!(game.join("fonts").join("Hack-Bold.ttf").is_file());
        assert_eq!(chimera_ready(&game), (true, true));
        let prefs = fs::read_to_string(game.join(PREFERENCES_FILE)).unwrap();
        assert!(prefs.contains("chimera_af false") && !prefs.contains("chimera_af true"), "the user's own choice is kept");
        assert!(prefs.contains("chimera_lock_fp_model_fov false"));
        // Running it again changes nothing more.
        install_chimera(&src, &game).unwrap();
        assert_eq!(fs::read_to_string(game.join(PREFERENCES_FILE)).unwrap(), prefs);
    }

    #[test]
    fn checklist_for_a_fresh_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let steps = checklist(tmp.path(), None, false);
        assert_eq!(steps.len(), 1);
        assert!(!steps[0].ok);
        fs::write(tmp.path().join("halo.exe"), b"exe").unwrap();
        let steps = checklist(tmp.path(), Some("1.4.0"), true);
        let ids: Vec<_> = steps.iter().map(|s| s.id).collect();
        assert_eq!(ids, ["game", "patch", "folder", "steamvr", "cevr", "chimera"]);
        assert!(!steps[1].ok, "a fake halo.exe has no version");
        assert!(steps[4].ok && steps[4].detail.contains("1.4.0"));
    }
}
