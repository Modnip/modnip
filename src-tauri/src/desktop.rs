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

#[cfg(not(windows))]
pub fn open_at_login() -> bool { false }

#[cfg(not(windows))]
pub fn set_open_at_login(_: bool) -> Result<(), String> {
    Err("Open at login is only on Windows for now.".into())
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
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

pub fn remove_tray(app: &tauri::AppHandle) {
    let _ = app.remove_tray_by_id(TRAY_ID);
}
