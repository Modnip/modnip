//! Open at login and the system tray icon.
//!
//! - Open at login is Windows' own list of programs that start when you sign in
//!   (HKCU\...\Run), so it shows in Task Manager's Startup apps too. Modnip starts there
//!   with --background: in the tray when Close to the tray is on, or minimized.
//! - With Close to the tray on, closing the window hides it; Modnip keeps running in the
//!   tray (for automatic mod updates) until you choose Quit there.

pub const BACKGROUND_ARG: &str = "--background";
#[cfg(windows)]
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const RUN_NAME: &str = "Modnip";
pub const TRAY_ID: &str = "modnip";

#[cfg(windows)]
pub fn open_at_login() -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN_KEY)
        .and_then(|k| k.get_value::<String, _>(RUN_NAME)).is_ok()
}

#[cfg(windows)]
pub fn set_open_at_login(on: bool) -> Result<(), String> {
    use winreg::{enums::{HKEY_CURRENT_USER, KEY_SET_VALUE}, RegKey};
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)
        .map_err(|e| format!("Couldn't change Windows' startup list: {e}"))?;
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        key.set_value(RUN_NAME, &format!("\"{}\" {BACKGROUND_ARG}", exe.display()))
            .map_err(|e| format!("Couldn't change Windows' startup list: {e}"))
    } else {
        match key.delete_value(RUN_NAME) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Couldn't change Windows' startup list: {e}")),
        }
    }
}

/// On Linux: a desktop file in ~/.config/autostart, which GNOME, KDE (and the Steam Deck's
/// desktop mode) and most other desktops start at sign-in.
#[cfg(target_os = "linux")]
pub fn open_at_login() -> bool {
    crate::xdg::autostart_path().is_ok_and(|p| p.is_file())
}

#[cfg(target_os = "linux")]
pub fn set_open_at_login(on: bool) -> Result<(), String> {
    let path = crate::xdg::autostart_path().map_err(|e| e.to_string())?;
    let fail = |e: std::io::Error| format!("Couldn't change the list of apps that start at sign-in: {e}");
    if on {
        let program = crate::xdg::program().map_err(fail)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(fail)?;
        }
        std::fs::write(&path, crate::xdg::autostart_desktop_file(&program, BACKGROUND_ARG)).map_err(fail)
    } else {
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(fail(e)),
            _ => Ok(()),
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn open_at_login() -> bool { false }

#[cfg(not(any(windows, target_os = "linux")))]
pub fn set_open_at_login(_: bool) -> Result<(), String> {
    Err("Open at login isn't available on this system yet.".into())
}

/// Shows the window again from the tray or a second launch.
pub fn show_window(app: &tauri::AppHandle) {
    use tauri::Manager;
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Puts Modnip's icon in the tray, with Open and Quit. Does nothing if it's already there.
pub fn add_tray(app: &tauri::AppHandle) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    if app.tray_by_id(TRAY_ID).is_some() {
        return Ok(());
    }
    let open = MenuItem::with_id(app, "open", "Open Modnip", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Modnip", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let mut tray = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Modnip")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_window(app),
            "quit" => crate::quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_window(tray.app_handle());
            }
        });
    let scale = app.primary_monitor().ok().flatten().map_or(1.0, |m| m.scale_factor());
    if let Some(icon) = tray_image(scale).or_else(|| app.default_window_icon().cloned()) {
        tray = tray.icon(icon);
    }
    tray.build(app)?;
    Ok(())
}

pub fn remove_tray(app: &tauri::AppHandle) {
    let _ = app.remove_tray_by_id(TRAY_ID);
}

/// Every size of the app icon, drawn one by one by scripts/make-icons.mjs.
const ICON: &[u8] = include_bytes!("../icons/icon.ico");

/// The PNG in the app icon for this size in pixels, or the next larger one. An .ico starts
/// with a 6-byte header, then 16 bytes per image: width first (0 means 256), its length at 8
/// and its position at 12.
fn icon_png(size: u32) -> Option<&'static [u8]> {
    let count = u16::from_le_bytes(ICON.get(4..6)?.try_into().ok()?) as usize;
    let width = |e: &[u8]| if e[0] == 0 { 256 } else { e[0] as u32 };
    let entries = ICON.get(6..6 + count * 16)?.chunks_exact(16);
    let entry = entries.clone().filter(|e| width(e) >= size).min_by_key(|e| width(e)).or_else(|| entries.max_by_key(|e| width(e)))?;
    let len = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
    let at = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
    ICON.get(at..at + len)
}

/// The tray icon at the size this display scale needs (16 px at 100%).
fn tray_image(scale: f64) -> Option<tauri::image::Image<'static>> {
    let rgba = image::load_from_memory(icon_png((16.0 * scale).round() as u32)?).ok()?.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(tauri::image::Image::new_owned(rgba.into_raw(), width, height))
}

/// Gives the window its title bar (16 px) and taskbar (24 px) icons at exactly the size this
/// display scale needs. Tauri only sets the 256 px one, which Windows shrinks roughly, so the
/// icon looked soft on a 4K monitor. Call it again when the scale changes.
#[cfg(windows)]
pub fn set_window_icons(window: &tauri::Window, scale: f64) {
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateIconFromResourceEx, DestroyIcon, SendMessageW, ICON_BIG, ICON_SMALL, LR_DEFAULTCOLOR, WM_SETICON};
    // The icons made here last time, to free once they're replaced.
    static OURS: [AtomicIsize; 2] = [AtomicIsize::new(0), AtomicIsize::new(0)];
    let Ok(hwnd) = window.hwnd() else { return };
    for (kind, base, ours) in [(ICON_SMALL, 16.0, &OURS[0]), (ICON_BIG, 24.0, &OURS[1])] {
        let size = (base * scale).round() as u32;
        let Some(png) = icon_png(size) else { continue };
        unsafe {
            let icon = CreateIconFromResourceEx(png.as_ptr(), png.len() as u32, 1, 0x0003_0000, size as i32, size as i32, LR_DEFAULTCOLOR);
            if icon.is_null() { continue; }
            SendMessageW(hwnd.0 as _, WM_SETICON, kind as usize, icon as isize);
            let old = ours.swap(icon as isize, Ordering::Relaxed);
            if old != 0 { DestroyIcon(old as _); }
        }
    }
}

#[cfg(not(windows))]
pub fn set_window_icons(_: &tauri::Window, _: f64) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_has_every_windows_size() {
        // Title bar and tray (16 px) and taskbar (24 px), at each common display scale.
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0] {
            for base in [16.0, 24.0] {
                let size = (base * scale) as u32;
                let img = image::load_from_memory(icon_png(size).unwrap()).unwrap();
                assert_eq!((img.width(), img.height()), (size, size), "{base} px at {scale}");
            }
        }
        assert_eq!(image::load_from_memory(icon_png(999).unwrap()).unwrap().width(), 256);
    }
}
