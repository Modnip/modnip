//! Other mod managers (the CurseForge app and Vortex), so Modnip can offer to uninstall
//! them once their mods are imported. Modnip only starts the app's own uninstaller, the
//! same one Windows Settings → Apps uses; it never deletes their files itself.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherManager {
    /// "curseforge" or "vortex".
    pub id: String,
    pub name: String,
}

/// The installed ones, with their uninstall command.
#[cfg(windows)]
fn find() -> Vec<(OtherManager, String)> {
    use winreg::{enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE}, RegKey};
    const UNINSTALL: [&str; 2] = [r"Software\Microsoft\Windows\CurrentVersion\Uninstall", r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"];
    let mut out: Vec<(OtherManager, String)> = Vec::new();
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for path in UNINSTALL {
            let Ok(list) = RegKey::predef(hive).open_subkey(path) else { continue };
            for sub in list.enum_keys().flatten() {
                let Ok(k) = list.open_subkey(&sub) else { continue };
                let name: String = k.get_value("DisplayName").unwrap_or_default();
                let publisher: String = k.get_value("Publisher").unwrap_or_default();
                let command: String = k.get_value("UninstallString").unwrap_or_default();
                let id = match () {
                    _ if name == "Vortex" && publisher.contains("Black Tree") => "vortex",
                    _ if name.starts_with("CurseForge") && publisher.contains("Overwolf") => "curseforge",
                    _ => continue,
                };
                if command.is_empty() || out.iter().any(|(m, _)| m.id == id) {
                    continue;
                }
                let label = if id == "vortex" { "Vortex" } else { "the CurseForge app" };
                out.push((OtherManager { id: id.into(), name: label.into() }, command));
            }
        }
    }
    out
}

#[cfg(windows)]
pub fn installed() -> Vec<OtherManager> {
    find().into_iter().map(|(m, _)| m).collect()
}

/// The folder an app is installed in: the one its uninstaller is in.
#[cfg(windows)]
pub fn folder(id: &str) -> Option<std::path::PathBuf> {
    let (_, command) = find().into_iter().find(|(m, _)| m.id == id)?;
    std::path::Path::new(&split_command(&command).0).parent().map(|p| p.to_path_buf())
}

/// Starts the app's own uninstaller. Windows asks for permission if it needs it.
#[cfg(windows)]
pub fn uninstall(id: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let (_, command) = find().into_iter().find(|(m, _)| m.id == id).ok_or("That app isn't installed anymore.")?;
    let (exe, args) = split_command(&command);
    if !exe.to_lowercase().ends_with(".exe") || !std::path::Path::new(&exe).exists() {
        return Err("Couldn't find that app's uninstaller. Uninstall it from Windows Settings → Apps instead.".into());
    }
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (op, file, params) = (wide("open"), wide(&exe), wide(&args));
    // SAFETY: null-terminated UTF-16 strings that live for the call.
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), file.as_ptr(), params.as_ptr(), std::ptr::null(), SW_SHOWNORMAL) };
    if (r as isize) <= 32 {
        return Err("The uninstaller didn't start. Uninstall it from Windows Settings → Apps instead.".into());
    }
    crate::applog::info("import", &format!("Started the uninstaller for {id}"));
    Ok(())
}

/// "\"C:\\Program Files\\Vortex\\Uninstall Vortex.exe\" /allusers" → (exe, "/allusers").
fn split_command(command: &str) -> (String, String) {
    let c = command.trim();
    if let Some(rest) = c.strip_prefix('"') {
        if let Some((exe, args)) = rest.split_once('"') {
            return (exe.to_string(), args.trim().to_string());
        }
    }
    match c.to_lowercase().find(".exe") {
        Some(i) => (c[..i + 4].to_string(), c[i + 4..].trim().to_string()),
        None => (c.to_string(), String::new()),
    }
}

#[cfg(not(windows))]
pub fn installed() -> Vec<OtherManager> { Vec::new() }

#[cfg(not(windows))]
pub fn uninstall(_: &str) -> Result<(), String> { Err("Only on Windows.".into()) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_uninstall_commands() {
        assert_eq!(split_command(r#""C:\Program Files\Vortex\Uninstall Vortex.exe" /allusers"#), (r"C:\Program Files\Vortex\Uninstall Vortex.exe".into(), "/allusers".into()));
        assert_eq!(split_command(r"C:\Apps\CurseForge\Uninstall CurseForge.exe /S"), (r"C:\Apps\CurseForge\Uninstall CurseForge.exe".into(), "/S".into()));
    }
}
