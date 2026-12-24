//! API keys.
//!
//! - Windows: keys.dat in the app's data folder, encrypted with Windows' own per-user
//!   encryption (DPAPI), so only this Windows user can read it. "Delete the application data"
//!   during uninstall removes it too.
//! - Linux: the system keyring (GNOME Keyring, KWallet), as one entry for "app.modnip". When no
//!   keyring is running, keys.dat is used instead, readable only by the user (permissions 600).
//!   A keys.dat left from before, or from a time without a keyring, is moved into the keyring.
//! - macOS: keys.dat, readable only by the user.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

pub type Keys = BTreeMap<String, String>;

#[cfg(windows)]
fn protect(data: &[u8], encrypt: bool) -> io::Result<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    let ok = unsafe {
        if encrypt {
            CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        } else {
            CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN, &mut output)
        }
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let bytes = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
    unsafe { LocalFree(output.pbData as _) };
    Ok(bytes)
}

#[cfg(not(windows))]
fn protect(data: &[u8], _encrypt: bool) -> io::Result<Vec<u8>> {
    Ok(data.to_vec())
}

/// The system keyring on Linux. `get` gives Err when there's no keyring to ask.
#[cfg(all(target_os = "linux", not(test)))]
mod ring {
    const SERVICE: &str = "app.modnip";
    const USER: &str = "api-keys";

    fn entry() -> Result<keyring::Entry, ()> {
        keyring::Entry::new(SERVICE, USER).map_err(|_| ())
    }

    pub fn get() -> Result<Option<String>, ()> {
        match entry()?.get_password() {
            Ok(s) => Ok(Some(s)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(()),
        }
    }

    pub fn set(value: &str) -> bool {
        entry().is_ok_and(|e| e.set_password(value).is_ok())
    }

    pub fn delete() {
        if let Ok(e) = entry() {
            let _ = e.delete_credential();
        }
    }
}

/// Tests never touch the real keyring: they act as if none is running.
#[cfg(all(target_os = "linux", test))]
mod ring {
    pub fn get() -> Result<Option<String>, ()> { Err(()) }
    pub fn set(_: &str) -> bool { false }
    pub fn delete() {}
}

fn load_file(path: &Path) -> Option<Keys> {
    let bytes = fs::read(path).ok()?;
    protect(&bytes, false).ok().and_then(|plain| serde_json::from_slice(&plain).ok())
}

pub fn load(path: &Path) -> Keys {
    #[cfg(target_os = "linux")]
    {
        // keys.dat only exists when the keyring couldn't take the keys, so it's the newest copy.
        if let Some(keys) = load_file(path) {
            if !keys.is_empty() && serde_json::to_string(&keys).is_ok_and(|j| ring::set(&j)) {
                let _ = fs::remove_file(path);
            }
            return keys;
        }
        if let Ok(Some(json)) = ring::get() {
            return serde_json::from_str(&json).unwrap_or_default();
        }
        return Keys::new();
    }
    #[allow(unreachable_code)]
    load_file(path).unwrap_or_default()
}

pub fn save(keys: &Keys, path: &Path) -> io::Result<()> {
    if keys.is_empty() {
        #[cfg(target_os = "linux")]
        ring::delete();
        let _ = fs::remove_file(path);
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    if ring::set(&serde_json::to_string(keys)?) {
        let _ = fs::remove_file(path);
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let data = protect(&serde_json::to_vec(keys)?, true)?;
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut file = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
        // An older file may have been created with wider permissions.
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        return file.write_all(&data);
    }
    #[cfg(not(unix))]
    fs::write(path, data)
}

/// "••••a1b2", so the window can show which key is saved without ever holding it.
pub fn hint(key: &str) -> String {
    let tail: String = key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("••••{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip_and_are_not_plain_text() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("keys.dat");
        let keys = Keys::from([("nexus".to_string(), "secret-key-1234".to_string())]);
        save(&keys, &path).unwrap();
        let raw = fs::read(&path).unwrap();
        #[cfg(windows)]
        assert!(!String::from_utf8_lossy(&raw).contains("secret-key-1234"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600, "only the user can read it");
            let _ = raw;
        }
        assert_eq!(load(&path), keys);
        save(&Keys::new(), &path).unwrap();
        assert!(!path.exists(), "removing the last key deletes the file");
        assert_eq!(hint("secret-key-1234"), "••••1234");
    }
}
