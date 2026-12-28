//! Sidebar icons. An installed game gets the icon built into its .exe, at full size;
//! other Steam games get Steam's small community icon. Extracted icons are cached
//! in the app's data folder, so "Delete the application data" removes them too.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Helper programs that ship next to a game's main .exe.
const NOT_THE_GAME: &[&str] =
    &["crash", "unins", "setup", "redist", "vc_", "vcredist", "dotnet", "dxsetup", "helper", "report", "updater", "easyanticheat", "be_service"];

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() >= 3)
        .map(str::to_string)
        .collect()
}

fn exes_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")))
        .filter(|p| {
            let stem = p.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
            !NOT_THE_GAME.iter().any(|bad| stem.contains(bad))
        })
        .collect()
}

/// Pick the game's main .exe: the one whose name shares the most words with the game's
/// name, then the biggest. Looks in the install folder, then one level down.
pub fn find_exe(install_dir: &Path, game_name: &str) -> Option<PathBuf> {
    let wanted = words(game_name);
    let mut candidates = exes_in(install_dir);
    if candidates.is_empty() {
        if let Ok(entries) = fs::read_dir(install_dir) {
            for e in entries.flatten().filter(|e| e.path().is_dir()) {
                candidates.extend(exes_in(&e.path()));
            }
        }
    }
    let score = |p: &PathBuf| {
        let stem = p.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
        let joined: String = stem.chars().filter(|c| c.is_alphanumeric()).collect();
        let matched = wanted.iter().filter(|w| joined.contains(w.as_str())).count();
        // Fewer extra characters means a closer name ("Stardew Valley" over "StardewModdingAPI").
        let extra = joined.len().saturating_sub(wanted.iter().map(String::len).sum());
        (matched, std::cmp::Reverse(extra), fs::metadata(p).map_or(0, |m| m.len()))
    };
    candidates.into_iter().max_by_key(score)
}

/// The .exe's icon as a PNG, at up to `size` pixels.
#[cfg(windows)]
pub fn exe_icon_png(exe: &Path, size: u32) -> Option<Vec<u8>> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits,
        GetObjectW,
    };
    use windows_sys::Win32::UI::Shell::SHDefExtractIconW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

    let wide: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut icon: HICON = std::ptr::null_mut();
    // SAFETY: valid null-terminated path; only the large icon is requested.
    let hr = unsafe { SHDefExtractIconW(wide.as_ptr(), 0, 0, &mut icon, std::ptr::null_mut(), size & 0xFFFF) };
    if hr != 0 || icon.is_null() {
        return None;
    }
    let mut info: ICONINFO = unsafe { std::mem::zeroed() };
    // SAFETY: icon is a valid handle from above; the bitmaps it gives us are freed below.
    let ok = unsafe { GetIconInfo(icon, &mut info) } != 0;
    let result = (|| {
        if !ok || info.hbmColor.is_null() {
            return None;
        }
        let mut bmp: BITMAP = unsafe { std::mem::zeroed() };
        if unsafe { GetObjectW(info.hbmColor, std::mem::size_of::<BITMAP>() as i32, (&mut bmp as *mut BITMAP).cast()) } == 0 {
            return None;
        }
        let (w, h) = (bmp.bmWidth, bmp.bmHeight);
        if w <= 0 || h <= 0 {
            return None;
        }
        let mut header: BITMAPINFO = unsafe { std::mem::zeroed() };
        header.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down rows
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..unsafe { std::mem::zeroed() }
        };
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let dc = unsafe { CreateCompatibleDC(std::ptr::null_mut()) };
        let lines = unsafe { GetDIBits(dc, info.hbmColor, 0, h as u32, pixels.as_mut_ptr().cast(), &mut header, DIB_RGB_COLORS) };
        unsafe { DeleteDC(dc) };
        if lines == 0 {
            return None;
        }
        // Old icons have no alpha channel at all: treat them as fully opaque.
        let has_alpha = pixels.chunks_exact(4).any(|p| p[3] != 0);
        for p in pixels.chunks_exact_mut(4) {
            p.swap(0, 2); // BGRA -> RGBA
            if !has_alpha {
                p[3] = 255;
            }
        }
        encode_png(&pixels, w as u32, h as u32)
    })();
    unsafe {
        if !info.hbmColor.is_null() {
            DeleteObject(info.hbmColor);
        }
        if !info.hbmMask.is_null() {
            DeleteObject(info.hbmMask);
        }
        DestroyIcon(icon);
    }
    result
}

#[cfg(not(windows))]
pub fn exe_icon_png(_exe: &Path, _size: u32) -> Option<Vec<u8>> {
    None
}

fn encode_png(rgba: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().ok()?.write_image_data(rgba).ok()?;
    }
    Some(out)
}

/// Cached PNG of a game's .exe icon, made again when the .exe changes.
pub fn cached_exe_icon(cache_dir: &Path, key: &str, install_dir: &Path, game_name: &str) -> Option<Vec<u8>> {
    let exe = find_exe(install_dir, game_name)?;
    let cache = cache_dir.join(format!("{key}.png"));
    let exe_time = fs::metadata(&exe).and_then(|m| m.modified()).ok();
    let cache_time = fs::metadata(&cache).and_then(|m| m.modified()).ok();
    if let (Some(e), Some(c)) = (exe_time, cache_time) {
        if c >= e {
            if let Ok(bytes) = fs::read(&cache) {
                return Some(bytes);
            }
        }
    }
    let png = exe_icon_png(&exe, 256)?;
    let _ = fs::create_dir_all(cache_dir);
    let _ = fs::write(&cache, &png);
    Some(png)
}

pub fn data_url(png: &[u8]) -> String {
    format!("data:image/png;base64,{}", base64(png))
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Download a small file, like an icon.
pub async fn download(url: &str) -> Option<Vec<u8>> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(15)).build().ok()?;
    let resp = client.get(url).send().await.ok()?.error_for_status().ok()?;
    Some(resp.bytes().await.ok()?.to_vec())
}

/// A bigger download (like a mod loader), with a longer timeout.
pub async fn download_large(url: &str) -> Option<Vec<u8>> {
    download_within(url, 180).await
}

/// The same with its own time limit in seconds, for files of 100 MB or more.
pub async fn download_within(url: &str, seconds: u64) -> Option<Vec<u8>> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(seconds)).user_agent(concat!("Modnip/", env!("CARGO_PKG_VERSION"))).build().ok()?;
    let resp = client.get(url).send().await.ok()?.error_for_status().ok()?;
    Some(resp.bytes().await.ok()?.to_vec())
}

/// Steam's community icon for each app (32 px), from Steam's public app list.
pub async fn steam_icon_urls(appids: &[u32]) -> HashMap<u32, String> {
    let query: String = appids.iter().enumerate().map(|(i, id)| format!("&appids%5B{i}%5D={id}")).collect();
    let url = format!("https://api.steampowered.com/ICommunityService/GetApps/v1/?{}", query.trim_start_matches('&'));
    let Ok(client) = reqwest::Client::builder().timeout(Duration::from_secs(15)).build() else { return HashMap::new() };
    let Ok(resp) = client.get(url).send().await else { return HashMap::new() };
    let Ok(v) = resp.json::<serde_json::Value>().await else { return HashMap::new() };
    v["response"]["apps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let id = a["appid"].as_u64()? as u32;
            let hash = a["icon"].as_str().filter(|h| !h.is_empty())?;
            Some((id, format!("https://cdn.cloudflare.steamstatic.com/steamcommunity/public/images/apps/{id}/{hash}.jpg")))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_game_exe() {
        let tmp = tempfile::tempdir().unwrap();
        for (name, size) in [("Stardew Valley.exe", 10), ("StardewModdingAPI.exe", 50), ("UnityCrashHandler64.exe", 99)] {
            fs::write(tmp.path().join(name), vec![0u8; size]).unwrap();
        }
        assert_eq!(find_exe(tmp.path(), "Stardew Valley").unwrap().file_name().unwrap(), "Stardew Valley.exe");
    }

    #[test]
    fn looks_one_folder_down() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("x64")).unwrap();
        fs::write(tmp.path().join("x64").join("FarmingSimulator2022Game.exe"), b"x").unwrap();
        assert!(find_exe(tmp.path(), "Farming Simulator 22").is_some());
    }

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
    }

    #[cfg(windows)]
    #[test]
    fn extracts_a_real_icon() {
        let exe = PathBuf::from(std::env::var("SystemRoot").unwrap()).join("explorer.exe");
        let png = exe_icon_png(&exe, 256).expect("explorer.exe has an icon");
        assert_eq!(&png[1..4], b"PNG");
    }
}
