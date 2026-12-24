//! Read a Windows file's version number (for example SMAPI's).

use std::path::Path;

#[cfg(windows)]
pub fn file_version(path: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
    };

    if !path.exists() {
        return None;
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let size = GetFileVersionInfoSizeW(wide.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        let mut buffer = vec![0u8; size as usize];
        if GetFileVersionInfoW(wide.as_ptr(), 0, size, buffer.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let root: Vec<u16> = "\\".encode_utf16().chain(Some(0)).collect();
        let mut info: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut len: u32 = 0;
        if VerQueryValueW(buffer.as_ptr().cast(), root.as_ptr(), &mut info, &mut len) == 0
            || info.is_null()
            || (len as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let fixed = &*(info as *const VS_FIXEDFILEINFO);
        let ms = fixed.dwFileVersionMS;
        let ls = fixed.dwFileVersionLS;
        Some(format!("{}.{}.{}", ms >> 16, ms & 0xFFFF, ls >> 16))
    }
}

/// Elsewhere, read the version straight from the file: Windows .exe and .dll files keep a
/// VS_FIXEDFILEINFO block that starts with the signature 0xFEEF04BD.
#[cfg(not(windows))]
pub fn file_version(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let sig = [0xBD, 0x04, 0xEF, 0xFE];
    let at = bytes.windows(4).position(|w| w == sig)?;
    let word = |o: usize| -> Option<u32> { Some(u32::from_le_bytes(bytes.get(at + o..at + o + 4)?.try_into().ok()?)) };
    let (ms, ls) = (word(8)?, word(12)?);
    if ms == 0 && ls == 0 {
        return None;
    }
    Some(format!("{}.{}.{}.{}", ms >> 16, ms & 0xffff, ls >> 16, ls & 0xffff))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn reads_a_system_dll_version() {
        let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let version = file_version(&Path::new(&system).join("System32").join("kernel32.dll"));
        assert!(version.is_some_and(|v| v.split('.').count() == 3));
    }

    #[test]
    fn missing_file_has_no_version() {
        assert_eq!(file_version(Path::new(r"C:\definitely\not\here.dll")), None);
    }
}
