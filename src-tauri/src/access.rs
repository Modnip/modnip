//! Folders under Program Files that Windows doesn't let normal apps write to, and asking
//! Windows (with one admin prompt) to let the signed-in user change them.

use std::fs;
use std::path::Path;

/// Program Files (and its x86 twin), where writing needs admin rights unless allowed.
pub fn protected(dir: &Path) -> bool {
    let lower = dir.to_string_lossy().to_lowercase().replace('/', "\\");
    lower.contains(":\\program files\\") || lower.contains(":\\program files (x86)\\") || lower.ends_with(":\\program files") || lower.ends_with(":\\program files (x86)")
}

/// `dir`, or the nearest folder above it that exists. Never Program Files itself.
fn existing(dir: &Path) -> Option<&Path> {
    let found = dir.ancestors().find(|d| d.is_dir())?;
    let is_root = found.file_name().is_none_or(|n| {
        let n = n.to_string_lossy().to_lowercase();
        n == "program files" || n == "program files (x86)"
    });
    (!is_root).then_some(found)
}

/// Can this app create files in `dir`? Only actually tried for protected folders, so
/// ordinary mods folders aren't touched on every refresh.
pub fn writable(dir: &Path) -> bool {
    if !protected(dir) {
        return true;
    }
    // A folder that isn't there yet can be made if the nearest one above it can be written to.
    let Some(dir) = existing(dir) else { return false };
    let probe = dir.join(format!(".modnip-write-test-{}", std::process::id()));
    match fs::write(&probe, b"") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Ask Windows, through its admin prompt, to give the signed-in user permission to change
/// `dir` and everything in it. Returns once the prompt is answered.
#[cfg(windows)]
pub fn allow_writing(dir: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let dir = existing(dir).ok_or("That folder doesn't exist.")?;
    // The folder goes in through an environment variable, never into the script text.
    let script = r#"$ErrorActionPreference = 'Stop'
$who = "$env:USERDOMAIN\$env:USERNAME"
$p = Start-Process -FilePath "$env:SystemRoot\System32\icacls.exe" -ArgumentList @(('"' + $env:MODNIP_DIR + '"'), '/grant', ($who + ':(OI)(CI)M')) -Verb RunAs -Wait -PassThru -WindowStyle Hidden
exit $p.ExitCode"#;
    let status = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("MODNIP_DIR", dir)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("Windows didn't allow it (the admin prompt was declined or failed).".into());
    }
    if !writable(dir) {
        return Err("Windows said yes, but the folder still can't be written to.".into());
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn allow_writing(_dir: &Path) -> Result<(), String> {
    Err("Only needed on Windows.".into())
}

/// A clearer message for "access denied" errors in protected folders.
pub fn explain(e: std::io::Error, dir: &Path) -> String {
    if e.kind() == std::io::ErrorKind::PermissionDenied && protected(dir) {
        "Windows won't let Modnip write to this game's folder because it's in Program Files. Use \"Allow Modnip to write here\" on the game's page, or reinstall the game outside Program Files.".into()
    } else {
        e.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spots_program_files() {
        assert!(protected(Path::new(r"C:\Program Files (x86)\Microsoft Games\Halo")));
        assert!(protected(Path::new(r"C:\Program Files\Freelancer Mod Manager\mods")));
        assert!(!protected(Path::new(r"C:\Games\Halo")));
        assert!(!protected(Path::new(r"D:\Program Files Backup\Halo")));
        let tmp = tempfile::tempdir().unwrap();
        assert!(writable(tmp.path()));
    }

    #[test]
    fn uses_the_nearest_folder_there_is() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("Program Files (x86)").join("Game");
        fs::create_dir_all(&game).unwrap();
        assert_eq!(existing(&game.join("Data").join("CustomLevels")), Some(game.as_path()), "a mods folder that isn't made yet");
        assert_eq!(existing(&game), Some(game.as_path()));
        assert_eq!(existing(&tmp.path().join("Program Files (x86)").join("Gone").join("Mods")), None, "never all of Program Files");
    }
}
