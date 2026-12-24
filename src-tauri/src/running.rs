//! Whether a game is running right now, so mods aren't updated under it.
//!
//! A game counts as running when any process's program file is inside the game's folder.
//! On Linux, Proton games run inside Wine, so the command line is checked too.

use std::path::Path;

pub fn game_running(install_dir: &Path) -> bool {
    let dir = install_dir.to_string_lossy().to_lowercase().replace('\\', "/");
    let dir = dir.trim_end_matches('/');
    if dir.len() < 4 {
        return false;
    }
    let inside = |p: &str| {
        let p = p.to_lowercase().replace('\\', "/");
        p.starts_with(&format!("{dir}/")) || p.contains(&format!("{dir}/"))
    };
    processes().iter().any(|p| inside(p))
}

/// A program with one of these file names is running (case doesn't matter).
pub fn named(names: &[&str]) -> bool {
    let names: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    processes().iter().any(|p| {
        let p = p.to_lowercase().replace('\\', "/");
        names.iter().any(|n| file_name_matches(&p, n))
    })
}

/// The program at `path` is called `name`. A path can hold spaces (`C:/Program Files/...`), so the
/// whole path is checked first; on Linux the list also holds command lines, so the first word is
/// checked too.
fn file_name_matches(path: &str, name: &str) -> bool {
    let base = |s: &str| s.rsplit('/').next().unwrap_or_default().to_string();
    base(path) == name || base(path.split(' ').next().unwrap_or_default()) == name
}

/// Program paths (Windows) or program paths and command lines (Linux) of running processes.
#[cfg(windows)]
fn processes() -> Vec<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::EnumProcesses;
    use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut ids = vec![0u32; 4096];
    let mut needed = 0u32;
    // SAFETY: the buffer is as large as we say; Windows fills at most that many bytes.
    if unsafe { EnumProcesses(ids.as_mut_ptr(), (ids.len() * 4) as u32, &mut needed) } == 0 {
        return Vec::new();
    }
    ids.truncate(needed as usize / 4);
    let mut out = Vec::new();
    for id in ids.into_iter().filter(|&i| i != 0) {
        // SAFETY: a handle we open, read with a sized buffer, and close.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
            if h.is_null() {
                continue;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) != 0 {
                out.push(String::from_utf16_lossy(&buf[..len as usize]));
            }
            CloseHandle(h);
        }
    }
    out
}

#[cfg(not(windows))]
fn processes() -> Vec<String> {
    let mut out = Vec::new();
    for e in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let p = e.path();
        if !e.file_name().to_string_lossy().chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        if let Ok(exe) = std::fs::read_link(p.join("exe")) {
            out.push(exe.to_string_lossy().into_owned());
        }
        if let Ok(cmd) = std::fs::read(p.join("cmdline")) {
            out.push(String::from_utf8_lossy(&cmd).replace('\0', " "));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_names_with_spaces_in_their_path() {
        assert!(file_name_matches("c:/program files/windowsapps/microsoft.4297127d64ec6_2.6.2.0_x64__8wekyb3d8bbwe/minecraft.exe", "minecraft.exe"));
        assert!(file_name_matches("/usr/bin/minecraft-launcher --workDir /home/a b", "minecraft-launcher"));
        assert!(!file_name_matches("c:/program files/minecraft.exe.bak", "minecraft.exe"));
    }

    #[test]
    fn sees_this_test_running_in_its_own_folder() {
        let exe = std::env::current_exe().unwrap();
        assert!(game_running(exe.parent().unwrap()));
        assert!(!game_running(Path::new("/definitely/not/a/game/folder")));
    }
}
