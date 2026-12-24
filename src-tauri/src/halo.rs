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
    let version = chimera_version(dir).map(|v| format!("Version {v}. ")).unwrap_or_default();
    steps.push(step("chimera", "Chimera (optional)", ready, true, if ready {
        format!("{version}Installed and set up for VR.")
    } else if installed {
        format!("{version}Installed, but its font override is on, which breaks HaloCEVR's menus. Modnip can fix its settings.")
    } else {
        "Fixes bugs like vehicles moving at 30 fps, and sharpens distant detail. Recommended by HaloCEVR.".into()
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
    // Chimera replaces Halo's own Strings.dll. Its README says to keep the original as
    // strings-old.dll, which is how Chimera is uninstalled (rename it back).
    let existing = dir.join("strings.dll");
    let backup = dir.join("strings-old.dll");
    if existing.is_file() && !backup.exists() && !is_chimera_dll(&existing) {
        fs::rename(&existing, &backup)?;
    }
    fs::copy(&dll, &existing)?;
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

/// Bungie's official 1.0.10 patch, as kept by the Internet Archive. Checked against this SHA-1
/// before it runs, so only that exact (Bungie-signed) file is ever started.
pub const PATCH_URL: &str = "https://archive.org/download/halopc-patch-1.0.10/halopc-patch-1.0.10.exe";
pub const PATCH_SHA1: &str = "ef9c88123c637af91d9e0d5780d6141c4bee10d3";

/// SHA-1 as lowercase hex. Only used to recognise a known download, not for security secrets.
pub fn sha1_hex(data: &[u8]) -> String {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend_from_slice(&bits.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 { w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]); }
        for i in 16..80 { w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1); }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*wi);
            e = d; d = c; c = b.rotate_left(30); b = a; a = t;
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) { *x = x.wrapping_add(y); }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

/// Run the patch with Windows' admin prompt and wait for its window to close.
#[cfg(windows)]
pub fn run_patch(exe: &std::path::Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let script = r#"try { $p = Start-Process -FilePath $env:MODNIP_PATCH -Verb RunAs -Wait -PassThru; exit $p.ExitCode } catch { exit 1223 }"#;
    let status = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("MODNIP_PATCH", exe)
        .creation_flags(0x0800_0000)
        .status()
        .map_err(|e| e.to_string())?;
    match status.code() {
        Some(1223) => Err("The patch didn't run: Windows' admin prompt was cancelled.".into()),
        _ => Ok(()),
    }
}

#[cfg(not(windows))]
pub fn run_patch(_exe: &std::path::Path) -> Result<(), String> {
    Err("The patch only runs on Windows.".into())
}

#[cfg(test)]
mod sha_tests {
    #[test]
    fn sha1_matches_known_values() {
        assert_eq!(super::sha1_hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(super::sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(super::sha1_hex(&[b'a'; 1000]), "291e9a6c66994949b57ba5e650361e98fc36b1ba");
    }
}

/// Chimera's version as its releases name it ("1.0.0r1326"), read from strings.dll
/// (whose file version is "1.0.0.r1326.f8859e0").
pub fn chimera_version(dir: &Path) -> Option<String> {
    let raw = crate::fileinfo::file_version(&dir.join("strings.dll"))?;
    chimera_tag(&raw)
}

fn chimera_tag(raw: &str) -> Option<String> {
    let mut parts = raw.split('.');
    let nums: Vec<&str> = parts.by_ref().take(3).collect();
    let rev = parts.next().filter(|r| r.starts_with('r'))?;
    (nums.len() == 3).then(|| format!("{}{rev}", nums.join(".")))
}

/// The build number in a Chimera tag ("1.0.0r1326" gives 1326), which only goes up.
pub fn chimera_build(tag: &str) -> Option<u32> {
    tag.rsplit_once('r')?.1.parse().ok()
}

/// Copy a game folder to `to` (which must not exist yet or be empty), leaving out the
/// top-level entries named in `skip` (Modnip's own links). Returns the number of files.
pub fn copy_game(from: &Path, to: &Path, skip: &[String]) -> std::io::Result<u64> {
    fn walk(from: &Path, to: &Path, skip: &[String], top: bool, count: &mut u64) -> std::io::Result<()> {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let name = entry.file_name();
            if top && skip.iter().any(|s| std::ffi::OsStr::new(s) == name) {
                continue;
            }
            let kind = entry.file_type()?;
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                walk(&entry.path(), &to.join(&name), skip, false, count)?;
            } else {
                fs::copy(entry.path(), to.join(&name))?;
                *count += 1;
            }
        }
        Ok(())
    }
    let mut count = 0;
    walk(from, to, skip, true, &mut count)?;
    Ok(count)
}

/// After Halo's files are copied: with one admin prompt, point Halo's registry entry and its
/// Start menu and desktop shortcuts at the new folder, then delete the old one.
/// Ok(false) when everything moved but some of the old folder couldn't be deleted.
#[cfg(windows)]
pub fn finish_move(from: &Path, to: &Path) -> Result<bool, String> {
    use std::os::windows::process::CommandExt;
    let inner = move_script(from, to).ok_or("Modnip couldn't read the folder paths, so Halo wasn't moved.")?;
    // The admin part runs in its own PowerShell, given the script as an encoded command.
    // (An elevated process doesn't inherit this one's environment, so the paths are in the script.)
    let encoded = {
        let utf16: Vec<u8> = inner.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        base64_encode(&utf16)
    };
    let outer = format!("try {{ $p = Start-Process -FilePath powershell.exe -ArgumentList '-NoProfile','-NonInteractive','-WindowStyle','Hidden','-EncodedCommand','{encoded}' -Verb RunAs -Wait -PassThru -WindowStyle Hidden; exit $p.ExitCode }} catch {{ exit 1223 }}");
    let status = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &outer])
        .creation_flags(0x0800_0000)
        .status()
        .map_err(|e| e.to_string())?;
    match status.code() {
        Some(0) => Ok(true),
        Some(3) => Ok(false),
        Some(1223) => Err("Windows' admin prompt was cancelled, so Halo wasn't moved.".into()),
        code => Err(format!("Windows didn't let Modnip finish the move (code {}). Halo is still in its old folder.", code.unwrap_or(-1))),
    }
}

/// The admin script for a move, with both paths written in as PowerShell literals.
/// None if a path is empty or isn't a full path, so nothing runs with a blank value.
fn move_script(from: &Path, to: &Path) -> Option<String> {
    let quote = |p: &Path| -> Option<String> {
        let s = p.to_str()?.trim_end_matches('\\');
        (p.is_absolute() && s.len() > 3).then(|| format!("'{}'", s.replace('\'', "''")))
    };
    let (f, t) = (quote(from)?, quote(to)?);
    Some(format!("$ErrorActionPreference = 'Stop'\n$from = {f}; $to = {t}\n{MOVE_BODY}"))
}

const MOVE_BODY: &str = r#"if (-not $from -or -not $to -or -not (Test-Path -LiteralPath (Join-Path $to 'halo.exe'))) { exit 2 }
foreach ($k in 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Microsoft Games\Halo','HKLM:\SOFTWARE\Microsoft\Microsoft Games\Halo') {
  if (Test-Path $k) { Set-ItemProperty -LiteralPath $k -Name 'EXE Path' -Value $to }
}
$sh = New-Object -ComObject WScript.Shell
$places = @([Environment]::GetFolderPath('CommonStartMenu'), [Environment]::GetFolderPath('StartMenu'), [Environment]::GetFolderPath('CommonDesktopDirectory'), [Environment]::GetFolderPath('Desktop'))
foreach ($p in $places) {
  if (-not $p -or -not (Test-Path $p)) { continue }
  Get-ChildItem -LiteralPath $p -Filter *.lnk -Recurse -ErrorAction SilentlyContinue | ForEach-Object {
    $l = $sh.CreateShortcut($_.FullName)
    if ($l.TargetPath -and $l.TargetPath.StartsWith($from + '\', 'OrdinalIgnoreCase')) {
      $l.TargetPath = $to + $l.TargetPath.Substring($from.Length)
      if ($l.WorkingDirectory -and $l.WorkingDirectory.StartsWith($from, 'OrdinalIgnoreCase')) { $l.WorkingDirectory = $to + $l.WorkingDirectory.Substring($from.Length) }
      if ($l.IconLocation -and $l.IconLocation.StartsWith($from, 'OrdinalIgnoreCase')) { $l.IconLocation = $to + $l.IconLocation.Substring($from.Length) }
      $l.Save()
    }
  }
}
Remove-Item -LiteralPath $from -Recurse -Force -ErrorAction SilentlyContinue
if (Test-Path -LiteralPath $from) { exit 3 }
exit 0
"#;

#[cfg(not(windows))]
pub fn finish_move(_from: &Path, _to: &Path) -> Result<bool, String> {
    Err("Moving Halo only works on Windows.".into())
}

fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() { out.push(T[(n >> (18 - 6 * i)) as usize & 63] as char) } else { out.push('=') }
        }
    }
    out
}

#[cfg(all(test, windows))]
mod move_tests {
    use super::*;

    #[test]
    fn reads_chimera_versions() {
        assert_eq!(chimera_tag("1.0.0.r1326.f8859e0").as_deref(), Some("1.0.0r1326"));
        assert_eq!(chimera_tag("1.0.0.0"), None);
        assert_eq!(chimera_build("1.0.0r1326"), Some(1326));
        assert!(chimera_build("1.0.0r1400") > chimera_build("1.0.0r1326"));
    }

    #[test]
    fn move_script_has_both_paths() {
        let s = move_script(Path::new(r"C:\Program Files (x86)\Microsoft Games\Halo"), Path::new(r"C:\Games\Bob's Halo\")).unwrap();
        assert!(s.contains(r"$from = 'C:\Program Files (x86)\Microsoft Games\Halo'; $to = 'C:\Games\Bob''s Halo'"));
        assert!(s.contains("exit 2"));
        assert!(move_script(Path::new(""), Path::new(r"C:\Games\Halo")).is_none());
        assert!(move_script(Path::new(r"C:\"), Path::new(r"C:\Games\Halo")).is_none());
    }

    #[test]
    fn base64_matches() {
        assert_eq!(base64_encode(b"Man"), "TWFu");
        assert_eq!(base64_encode(b"Ma"), "TWE=");
        assert_eq!(base64_encode(b"M"), "TQ==");
    }

    #[test]
    fn copies_a_game_without_links() {
        let root = std::env::temp_dir().join(format!("modnip-move-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let from = root.join("from");
        fs::create_dir_all(from.join("maps")).unwrap();
        fs::write(from.join("halo.exe"), b"x").unwrap();
        fs::write(from.join("maps").join("a.map"), b"y").unwrap();
        fs::create_dir_all(from.join("SomeMod")).unwrap();
        fs::write(from.join("SomeMod").join("m.dll"), b"z").unwrap();
        let n = copy_game(&from, &root.join("to"), &["SomeMod".into()]).unwrap();
        assert_eq!(n, 2);
        assert!(root.join("to").join("maps").join("a.map").is_file());
        assert!(!root.join("to").join("SomeMod").exists());
        fs::remove_dir_all(&root).unwrap();
    }
}

#[cfg(test)]
mod script_dump {
    /// Writes the move script to MOVE_SCRIPT_OUT, to check it parses in PowerShell.
    #[test]
    #[ignore]
    fn dump_move_script() {
        let s = super::move_script(std::path::Path::new(r"C:\Program Files (x86)\Microsoft Games\Halo"), std::path::Path::new(r"C:\Games\Halo")).unwrap();
        std::fs::write(std::env::var("MOVE_SCRIPT_OUT").unwrap(), s).unwrap();
    }
}

/// HaloCEVR's d3d9.dll while VR is switched off (renamed, as HaloCEVR's guide suggests).
pub const VR_OFF_FILE: &str = "d3d9.dll.modnip-off";

/// Switch HaloCEVR on or off for the next start, by renaming its d3d9.dll.
pub fn set_vr(dir: &Path, on: bool) -> std::io::Result<()> {
    let live = dir.join("d3d9.dll");
    let off = dir.join(VR_OFF_FILE);
    if on {
        if !live.exists() && off.exists() {
            fs::rename(&off, &live)?;
        } else if live.exists() && off.exists() {
            fs::remove_file(&off)?; // a newer d3d9.dll was installed while VR was off
        }
    } else if live.exists() {
        if off.exists() {
            fs::remove_file(&off)?;
        }
        fs::rename(&live, &off)?;
    }
    Ok(())
}

#[cfg(test)]
mod vr_tests {
    #[test]
    fn switches_vr_off_and_on() {
        let dir = std::env::temp_dir().join(format!("modnip-vr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("d3d9.dll"), b"cevr").unwrap();
        super::set_vr(&dir, false).unwrap();
        assert!(!dir.join("d3d9.dll").exists() && dir.join(super::VR_OFF_FILE).exists());
        super::set_vr(&dir, false).unwrap();
        assert!(dir.join(super::VR_OFF_FILE).exists());
        super::set_vr(&dir, true).unwrap();
        assert_eq!(std::fs::read(dir.join("d3d9.dll")).unwrap(), b"cevr");
        assert!(!dir.join(super::VR_OFF_FILE).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// Whether a strings.dll is Chimera's (its version has a build like "r1326") rather than Halo's.
fn is_chimera_dll(path: &Path) -> bool {
    crate::fileinfo::file_version(path).is_some_and(|v| chimera_tag(&v).is_some())
        || fs::read(path).is_ok_and(|b| b.windows(7).any(|w| w == b"chimera"))
}

#[cfg(all(test, windows))]
mod backup_tests {
    #[test]
    fn keeps_halos_own_strings_dll() {
        let root = std::env::temp_dir().join(format!("modnip-strings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (game, new) = (root.join("game"), root.join("new"));
        std::fs::create_dir_all(&game).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(game.join("halo.exe"), b"x").unwrap();
        std::fs::write(game.join("Strings.dll"), b"halo text").unwrap();
        std::fs::write(new.join("strings.dll"), b"chimera build").unwrap();
        std::fs::write(new.join("chimera.ini"), b"[font_override]\nenabled=1\n").unwrap();
        super::install_chimera(&new, &game).unwrap();
        assert_eq!(std::fs::read(game.join("strings-old.dll")).unwrap(), b"halo text");
        // Installing again (an update) keeps the original backup, not Chimera's file.
        super::install_chimera(&new, &game).unwrap();
        assert_eq!(std::fs::read(game.join("strings-old.dll")).unwrap(), b"halo text");
        std::fs::remove_dir_all(&root).unwrap();
    }
}

/// What Modnip can tell about a VR headset before starting a VR game.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Headset {
    /// A headset that plugs in by USB was found (Rift, Quest by cable, Index, Vive, Pico).
    pub found: bool,
    /// It's a Meta (Oculus) headset, which needs the Meta app's service running.
    pub meta: bool,
    /// The Meta app's service (OVRService) is running.
    pub meta_running: bool,
}

/// USB vendor ids of VR headsets: Meta/Oculus, Valve, HTC, Pico.
const HEADSET_VENDORS: [&str; 4] = ["VID_2833", "VID_28DE", "VID_0BB4", "VID_2D40"];

/// Look for a connected headset (by its USB vendor id) and Meta's runtime.
/// Wireless links (Air Link, Virtual Desktop) don't show up as USB devices.
#[cfg(windows)]
pub fn headset() -> Headset {
    use std::os::windows::process::CommandExt;
    let script = "Get-PnpDevice -PresentOnly -ErrorAction SilentlyContinue | ForEach-Object { $_.InstanceId }; '---'; (Get-Service OVRService -ErrorAction SilentlyContinue).Status";
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(0x0800_0000)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_uppercase())
        .unwrap_or_default();
    let (devices, service) = out.split_once("---").unwrap_or((&out, ""));
    read_headset(devices, service)
}

#[cfg(not(windows))]
pub fn headset() -> Headset {
    Headset { found: true, meta: false, meta_running: false }
}

fn read_headset(devices: &str, service: &str) -> Headset {
    // USB devices only: HID entries alone can be other gear from the same makers.
    let usb = |vid: &str| devices.lines().any(|l| l.starts_with("USB\\") && l.contains(vid));
    let meta = usb("VID_2833");
    Headset { found: HEADSET_VENDORS.iter().any(|v| usb(v)), meta, meta_running: service.contains("RUNNING") }
}

#[cfg(test)]
mod headset_tests {
    #[test]
    fn reads_a_rift_s() {
        let h = super::read_headset("USB\\VID_2833&PID_0051\\1234\nPCI\\VEN_10DE\n", "RUNNING");
        assert!(h.found && h.meta && h.meta_running);
        let none = super::read_headset("PCI\\VEN_10DE\nHID\\VID_2833&PID_0051\n", "");
        assert!(!none.found && !none.meta);
    }
}

#[cfg(test)]
mod headset_live {
    /// Prints what Modnip sees on this PC (run by hand with a headset plugged in).
    #[test]
    #[ignore]
    fn headset_on_this_pc() {
        println!("{:?}", super::headset());
    }
}

/// HaloCEVR's menus only take input while Halo's own window is the active one on the desktop,
/// and SteamVR's windows often take focus as VR starts. Once Halo's window shows up, bring it to
/// the front (twice, a few seconds apart, only if something else has taken focus).
#[cfg(windows)]
pub fn focus_when_ready(pid: u32) {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP, VK_MENU};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible, SetForegroundWindow, ShowWindow, SW_RESTORE,
    };
    struct Find { pid: u32, hwnd: HWND }
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> i32 {
        let find = unsafe { &mut *(data as *mut Find) };
        let mut owner = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut owner) };
        if owner == find.pid && unsafe { IsWindowVisible(hwnd) } != 0 {
            find.hwnd = hwnd;
            return 0;
        }
        1
    }
    std::thread::spawn(move || {
        let mut found: HWND = std::ptr::null_mut();
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let mut f = Find { pid, hwnd: std::ptr::null_mut() };
            unsafe { EnumWindows(Some(each), &mut f as *mut Find as LPARAM) };
            if !f.hwnd.is_null() {
                found = f.hwnd;
                break;
            }
        }
        if found.is_null() {
            return;
        }
        for wait in [5, 10] {
            std::thread::sleep(std::time::Duration::from_secs(wait));
            unsafe {
                if GetForegroundWindow() == found {
                    continue;
                }
                // Windows only lets the active app hand over focus; a tap of Alt lifts that lock.
                keybd_event(VK_MENU as u8, 0, 0, 0);
                keybd_event(VK_MENU as u8, 0, KEYEVENTF_KEYUP, 0);
                ShowWindow(found, SW_RESTORE);
                SetForegroundWindow(found);
            }
        }
    });
}

#[cfg(not(windows))]
pub fn focus_when_ready(_pid: u32) {}
