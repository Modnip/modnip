//! Backup folders on a network share (SMB), signed in to by Modnip itself.
//!
//! Windows lets a program sign in to `\\server\share` without a drive letter (WNetAddConnection2
//! with no local name), after which the share's paths work like any other folder for that
//! Windows account. The username and password are kept in Windows Credential Manager under a
//! "Modnip:" name, never in Modnip's own settings file or backups.

/// The `\\server\share` part of a network path, or None for a local path.
pub fn share_root(path: &str) -> Option<String> {
    let p = path.trim().replace('/', "\\");
    let rest = p.strip_prefix("\\\\")?;
    // \\?\ and \\.\ are Windows device paths, not shares.
    if rest.starts_with("?\\") || rest.starts_with(".\\") {
        return None;
    }
    let mut parts = rest.split('\\').filter(|s| !s.is_empty());
    let server = parts.next()?;
    let share = parts.next()?;
    Some(format!("\\\\{server}\\{share}"))
}

fn target(root: &str) -> String {
    format!("Modnip:{}", root.to_lowercase())
}

#[cfg(windows)]
mod imp {
    use super::target;
    use std::ffi::c_void;
    use windows_sys::Win32::NetworkManagement::WNet::{WNetAddConnection2W, WNetCancelConnection2W, NETRESOURCEW, RESOURCETYPE_DISK};
    use windows_sys::Win32::Security::Credentials::{CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// Sign in to the share for this Windows session. Nothing is shown in This PC.
    pub fn connect(root: &str, user: &str, password: &str) -> Result<(), String> {
        let mut remote = wide(root);
        let user_w = wide(user);
        let pass_w = wide(password);
        let mut res: NETRESOURCEW = unsafe { std::mem::zeroed() };
        res.dwType = RESOURCETYPE_DISK;
        res.lpRemoteName = remote.as_mut_ptr();
        let user_ptr = if user.is_empty() { std::ptr::null() } else { user_w.as_ptr() };
        let code = unsafe { WNetAddConnection2W(&res, pass_w.as_ptr(), user_ptr, 0) };
        match code {
            0 => Ok(()),
            // Already signed in as someone else on this server.
            1219 => Err(format!(
                "Windows is already signed in to {root}'s server as a different user (for example from File Explorer). Windows only allows one sign-in per server, so sign out there first (or restart Windows), then try again."
            )),
            86 | 1326 => Err("The server didn't accept that username and password.".into()),
            53 | 67 | 1231 | 1222 => Err(format!("Couldn't reach {root}. Check the address and that the server is on.")),
            1909 => Err("That account is locked on the server.".into()),
            5 => Err(format!("That account isn't allowed to open {root}.")),
            other => Err(format!("Couldn't sign in to {root} (Windows error {other}).")),
        }
    }

    pub fn disconnect(root: &str) {
        let name = wide(root);
        unsafe { WNetCancelConnection2W(name.as_ptr(), 0, 1) };
    }

    pub fn save(root: &str, user: &str, password: &str) -> Result<(), String> {
        let mut name = wide(&target(root));
        let mut user_w = wide(user);
        let mut blob: Vec<u8> = password.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let mut cred: CREDENTIALW = unsafe { std::mem::zeroed() };
        cred.Type = CRED_TYPE_GENERIC;
        cred.TargetName = name.as_mut_ptr();
        cred.UserName = user_w.as_mut_ptr();
        cred.CredentialBlobSize = blob.len() as u32;
        cred.CredentialBlob = blob.as_mut_ptr();
        cred.Persist = CRED_PERSIST_LOCAL_MACHINE;
        let ok = unsafe { CredWriteW(&cred, 0) } != 0;
        blob.iter_mut().for_each(|b| *b = 0);
        if ok { Ok(()) } else { Err("Couldn't save the sign-in to Windows Credential Manager.".into()) }
    }

    /// The saved username and password for a share, if any.
    pub fn load(root: &str) -> Option<(String, String)> {
        let name = wide(&target(root));
        let mut p: *mut CREDENTIALW = std::ptr::null_mut();
        if unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) } == 0 || p.is_null() {
            return None;
        }
        let out = unsafe {
            let c = &*p;
            let user = if c.UserName.is_null() {
                String::new()
            } else {
                let mut n = 0;
                while *c.UserName.add(n) != 0 { n += 1; }
                String::from_utf16_lossy(std::slice::from_raw_parts(c.UserName, n))
            };
            let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
            let units: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
            (user, String::from_utf16_lossy(&units))
        };
        unsafe { CredFree(p as *const c_void) };
        Some(out)
    }

    pub fn forget(root: &str) {
        let name = wide(&target(root));
        unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) };
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn connect(_: &str, _: &str, _: &str) -> Result<(), String> { Err("Network shares are only supported on Windows for now.".into()) }
    pub fn disconnect(_: &str) {}
    pub fn save(_: &str, _: &str, _: &str) -> Result<(), String> { Err("Network shares are only supported on Windows for now.".into()) }
    pub fn load(_: &str) -> Option<(String, String)> { None }
    pub fn forget(_: &str) {}
}

/// Sign in to the share holding `path` and keep the sign-in in Credential Manager.
pub fn connect_and_save(path: &str, user: &str, password: &str) -> Result<(), String> {
    let root = share_root(path).ok_or("Enter the share's address, like \\\\server\\share or \\\\server\\share\\Modnip.")?;
    imp::connect(&root, user.trim(), password)?;
    imp::save(&root, user.trim(), password)
}

/// The username Modnip signs in to this path's share with, if it keeps one.
pub fn saved_user(path: &str) -> Option<String> {
    imp::load(&share_root(path)?).map(|(u, _)| u)
}

/// Before using a backup folder on a share Modnip keeps a sign-in for: sign in if the folder
/// can't be reached yet. Errors say why, so a sync can stop instead of failing file by file.
pub fn ensure(path: &str) -> Result<(), String> {
    let Some(root) = share_root(path) else { return Ok(()) };
    if std::fs::metadata(path).is_ok() {
        return Ok(());
    }
    let Some((user, password)) = imp::load(&root) else { return Ok(()) };
    imp::connect(&root, &user, &password)
}

/// Sign out of the share and remove the saved sign-in.
pub fn forget(path: &str) {
    if let Some(root) = share_root(path) {
        imp::disconnect(&root);
        imp::forget(&root);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_share_in_a_path() {
        assert_eq!(share_root(r"\\nas\backups").as_deref(), Some(r"\\nas\backups"));
        assert_eq!(share_root(r"\\nas\backups\Modnip\pc").as_deref(), Some(r"\\nas\backups"));
        assert_eq!(share_root("//nas/backups/Modnip").as_deref(), Some(r"\\nas\backups"));
        assert_eq!(share_root(r"  \\nas\backups\  ").as_deref(), Some(r"\\nas\backups"));
        assert_eq!(share_root(r"\\nas"), None);
        assert_eq!(share_root(r"C:\Backups"), None);
        assert_eq!(share_root(r"\\?\C:\Backups"), None);
        assert_eq!(share_root(r"\\.\pipe\x"), None);
    }

    #[test]
    fn credential_names_ignore_case() {
        assert_eq!(target(r"\\NAS\Backups"), target(r"\\nas\backups"));
    }
}

#[cfg(all(test, windows))]
mod live {
    /// Signing in to a server that doesn't exist explains that it couldn't be reached. Saves nothing.
    #[test]
    #[ignore]
    fn unreachable_server_says_so() {
        let e = super::imp::connect(r"\\modnip-no-such-server-7731\backups", "someone", "not-a-password").unwrap_err();
        println!("{e}");
        assert!(e.contains("Couldn't reach") || e.contains("Windows error"), "{e}");
    }
}
