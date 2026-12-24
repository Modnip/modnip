//! Remembers the window's size, position and maximized state between sessions,
//! kept in the app's data folder as window.json.

use serde::{Deserialize, Serialize};
use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

fn file() -> std::path::PathBuf {
    crate::state::app_dir().join("window.json")
}

fn load() -> Option<Saved> {
    serde_json::from_str(&std::fs::read_to_string(file()).ok()?).ok()
}

/// True if enough of the window's title bar would be on one of these screens to grab it.
pub fn on_screen(saved: &Saved, screens: &[(i32, i32, u32, u32)]) -> bool {
    saved.width >= 400 && saved.height >= 300 && screens.iter().any(|&(x, y, w, h)| {
        let (right, bottom) = (x + w as i32, y + h as i32);
        saved.y >= y && saved.y + 20 <= bottom && saved.x + saved.width as i32 - 80 >= x && saved.x + 80 <= right
    })
}

/// Put the window back where it was last time, if that's still on a connected screen.
pub fn restore(window: &WebviewWindow) {
    let Some(saved) = load() else { return };
    let screens: Vec<_> = window.available_monitors().unwrap_or_default().iter()
        .map(|m| { let a = m.work_area(); (a.position.x, a.position.y, a.size.width, a.size.height) }).collect();
    if on_screen(&saved, &screens) {
        // Never bigger than the screen it's on (older versions let the size creep up).
        let (width, height) = screens.iter().find(|&&(x, y, w, h)| saved.x >= x && saved.x < x + w as i32 && saved.y >= y && saved.y < y + h as i32)
            .map(|&(x, y, w, h)| {
                // The saved size is the inside of the window; leave room for its frame and title bar.
                let (fw, fh) = match (window.outer_size(), window.inner_size()) {
                    (Ok(o), Ok(i)) => (o.width.saturating_sub(i.width), o.height.saturating_sub(i.height)),
                    _ => (0, 0),
                };
                let room_w = (w as i32 - (saved.x - x) - fw as i32).max(400) as u32;
                let room_h = (h as i32 - (saved.y - y) - fh as i32).max(300) as u32;
                (saved.width.min(room_w), saved.height.min(room_h))
            })
            .unwrap_or((saved.width, saved.height));
        let _ = window.set_size(PhysicalSize::new(width, height));
        let _ = window.set_position(PhysicalPosition::new(saved.x, saved.y));
    }
    if saved.maximized {
        let _ = window.maximize();
    }
}

/// Note the window's size and place; while maximized or minimized, keep the last normal size.
pub fn save(window: &WebviewWindow) {
    let maximized = window.is_maximized().unwrap_or(false);
    let minimized = window.is_minimized().unwrap_or(false);
    let saved = match (load(), maximized || minimized) {
        (Some(old), true) => Saved { maximized, ..old },
        (None, true) if minimized => return,
        _ => {
            // Inner size, because set_size sets the inner size: saving the outer size made the
            // window grow by its frame every time Modnip opened.
            let (Ok(pos), Ok(size)) = (window.outer_position(), window.inner_size()) else { return };
            Saved { x: pos.x, y: pos.y, width: size.width, height: size.height, maximized }
        }
    };
    if let Ok(text) = serde_json::to_string(&saved) {
        let _ = std::fs::write(file(), text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_windows_that_are_on_a_screen() {
        let screens = [(0, 0, 2560, 1440), (2560, 0, 1920, 1080)];
        let at = |x, y| Saved { x, y, width: 1200, height: 800, maximized: false };
        assert!(on_screen(&at(100, 100), &screens));
        assert!(on_screen(&at(3000, 50), &screens));
        assert!(!on_screen(&at(100, -400), &screens), "title bar above every screen");
        assert!(!on_screen(&at(5000, 100), &screens), "a screen that was unplugged");
        assert!(!on_screen(&Saved { width: 100, ..at(100, 100) }, &screens), "too small");
    }
}
