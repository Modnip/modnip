//! Nexus Mods' "Mod Manager Download" button opens an `nxm://` link such as
//! `nxm://stardewvalley/mods/1915/files/12345?key=…&expires=…&user_id=…`.
//! The key and expiry are a one-time pass that lets free accounts download through an app.
//!
//! This module reads those links and makes Windows send them to Modnip. Only one app can
//! own `nxm://` links (Vortex and Mod Organizer 2 want them too), so taking them over
//! remembers the previous handler, and giving them back restores it.

use crate::games::{self, Game, Source};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The game's Nexus domain, such as "stardewvalley".
    pub domain: String,
    pub mod_id: String,
    pub file_id: String,
    pub key: String,
    pub expires: u64,
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit())
}

/// A Nexus collection link from "Add collection" or Vortex:
/// `nxm://stardewvalley/collections/tckf0m/revisions/114`. Returns (domain, slug, revision).
pub fn parse_collection(url: &str) -> Option<(String, String, Option<u64>)> {
    let parsed = reqwest::Url::parse(url.trim()).ok()?;
    if parsed.scheme() != "nxm" {
        return None;
    }
    let domain = parsed.host_str()?.to_ascii_lowercase();
    if domain.is_empty() || !domain.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) {
        return None;
    }
    let parts: Vec<&str> = parsed.path().trim_matches('/').split('/').collect();
    match parts.as_slice() {
        ["collections", slug, rest @ ..] if !slug.is_empty() && slug.len() <= 32 && slug.bytes().all(|b| b.is_ascii_alphanumeric()) => {
            let revision = match rest {
                ["revisions", r, ..] => r.parse().ok(),
                _ => None,
            };
            Some((domain, slug.to_string(), revision))
        }
        _ => None,
    }
}

/// Reads an `nxm://` mod file link. Collection links and anything malformed are refused.
pub fn parse(url: &str) -> Result<Link, String> {
    let bad = || "That isn't a Nexus Mods download link Modnip understands.".to_string();
    let parsed = reqwest::Url::parse(url.trim()).map_err(|_| bad())?;
    if parsed.scheme() != "nxm" {
        return Err(bad());
    }
    let domain = parsed.host_str().ok_or_else(bad)?.to_ascii_lowercase();
    if domain.is_empty() || !domain.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) {
        return Err(bad());
    }
    let parts: Vec<&str> = parsed.path().trim_matches('/').split('/').collect();
    if parts.first() == Some(&"collections") {
        return Err("Collections can't be installed from a Nexus link yet. Open the game's Collections tab in Modnip instead.".into());
    }
    let [ "mods", mod_id, "files", file_id ] = parts.as_slice() else { return Err(bad()) };
    if !digits(mod_id) || !digits(file_id) {
        return Err(bad());
    }
    let mut key = None;
    let mut expires = None;
    for (name, value) in parsed.query_pairs() {
        match name.as_ref() {
            "key" => key = Some(value.to_string()),
            "expires" => expires = value.parse::<u64>().ok(),
            _ => {}
        }
    }
    let key = key
        .filter(|k| !k.is_empty() && k.len() <= 256 && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
        .ok_or_else(bad)?;
    Ok(Link { domain, mod_id: mod_id.to_string(), file_id: file_id.to_string(), key, expires: expires.ok_or_else(bad)? })
}

/// The game a Nexus domain belongs to.
pub fn game_for(domain: &str) -> Option<&'static Game> {
    games::all().into_iter().find(|g| g.sources.iter().any(|s| matches!(s, Source::Nexus(d) if *d == domain)))
}

/// The first `nxm://` (Nexus download) or `modnip://` (shared loadout) link among a
/// program's arguments.
pub fn link_in_args<I: IntoIterator<Item = String>>(args: I) -> Option<String> {
    args.into_iter().find(|a| {
        let a = a.trim_start().to_ascii_lowercase();
        a.starts_with("nxm://") || a.starts_with(crate::share::SCHEME)
    })
}

/// Who opens `nxm://` links now.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Handler {
    /// Modnip handles them.
    pub ours: bool,
    /// The other app's name (from its .exe), when another app does.
    pub other: Option<String>,
}

#[cfg(windows)]
mod registry {
    use super::Handler;
    use std::io;
    use winreg::enums::{HKEY_CLASSES_ROOT, HKEY_CURRENT_USER};
    use winreg::RegKey;

    const KEY: &str = r"Software\Classes\nxm";
    const PREVIOUS: &str = "ModnipPrevious";

    fn our_command() -> io::Result<String> {
        let exe = std::env::current_exe()?;
        Ok(format!("\"{}\" \"%1\"", exe.display()))
    }

    /// The command Windows runs for nxm:// links (the per-user one wins over the machine's).
    fn current_command() -> Option<String> {
        RegKey::predef(HKEY_CLASSES_ROOT).open_subkey(r"nxm\shell\open\command").ok()?.get_value::<String, _>("").ok()
    }

    fn is_ours(command: &str) -> bool {
        our_command().is_ok_and(|c| c.eq_ignore_ascii_case(command))
    }

    /// The program in a command line such as `"C:\Program Files\Vortex\Vortex.exe" -d "%1"`.
    fn program_name(command: &str) -> Option<String> {
        let command = command.trim();
        let path = match command.strip_prefix('"') {
            Some(rest) => rest.split('"').next()?,
            None => command.split(' ').next()?,
        };
        std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().to_string())
    }

    pub fn handler() -> Handler {
        match current_command() {
            Some(c) if is_ours(&c) => Handler { ours: true, other: None },
            Some(c) => Handler { ours: false, other: program_name(&c) },
            None => Handler { ours: false, other: None },
        }
    }

    pub fn take_over() -> io::Result<()> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let previous = current_command().filter(|c| !is_ours(c));
        let (key, _) = hkcu.create_subkey(KEY)?;
        if let Some(previous) = previous {
            key.set_value(PREVIOUS, &previous)?;
        }
        key.set_value("", &"URL:Nexus Mods download")?;
        key.set_value("URL Protocol", &"")?;
        let exe = std::env::current_exe()?;
        let (icon, _) = key.create_subkey("DefaultIcon")?;
        icon.set_value("", &format!("\"{}\",0", exe.display()))?;
        let (command, _) = key.create_subkey(r"shell\open\command")?;
        command.set_value("", &our_command()?)
    }

    /// Give nxm:// links back to the app that had them, or remove Modnip's entry.
    /// Does nothing when another app has taken them since.
    pub fn give_back() -> io::Result<()> {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let Ok(key) = hkcu.open_subkey_with_flags(KEY, winreg::enums::KEY_ALL_ACCESS) else { return Ok(()) };
        let ours = key
            .open_subkey(r"shell\open\command")
            .and_then(|c| c.get_value::<String, _>(""))
            .is_ok_and(|c| is_ours(&c));
        if !ours {
            return Ok(());
        }
        match key.get_value::<String, _>(PREVIOUS) {
            Ok(previous) => {
                key.open_subkey_with_flags(r"shell\open\command", winreg::enums::KEY_SET_VALUE)?.set_value("", &previous)?;
                let _ = key.delete_subkey("DefaultIcon");
                key.delete_value(PREVIOUS)
            }
            Err(_) => hkcu.delete_subkey_all(KEY),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::program_name;

        #[test]
        fn names_the_handling_program() {
            assert_eq!(program_name(r#""C:\Program Files\Black Tree Gaming Ltd\Vortex\Vortex.exe" -d "%1""#).as_deref(), Some("Vortex"));
            assert_eq!(program_name(r#"C:\MO2\nxmhandler.exe "%1""#).as_deref(), Some("nxmhandler"));
        }
    }
}

#[cfg(windows)]
pub use registry::{give_back, handler, take_over};

/// On Linux: nxm:// links go to whichever desktop file mimeapps.list names. Taking them over
/// remembers the app that had them inside Modnip's own desktop file, to give them back later.
#[cfg(target_os = "linux")]
mod linux {
    use super::Handler;
    use crate::xdg;
    use std::io;

    pub fn handler() -> Handler {
        match xdg::default_for("nxm") {
            Some(d) if d == xdg::NXM_DESKTOP => Handler { ours: true, other: None },
            Some(d) => Handler { ours: false, other: Some(xdg::app_name(&d)) },
            None => Handler { ours: false, other: None },
        }
    }

    pub fn take_over() -> io::Result<()> {
        let previous = xdg::default_for("nxm")
            .filter(|d| d != xdg::NXM_DESKTOP)
            .or_else(|| xdg::desktop_value(xdg::NXM_DESKTOP, xdg::previous_key()));
        let file = xdg::link_desktop_file("Modnip (Nexus Mods downloads)", "nxm", &xdg::program()?, previous.as_deref());
        xdg::write_desktop(xdg::NXM_DESKTOP, &file)?;
        xdg::set_default("nxm", Some(xdg::NXM_DESKTOP))
    }

    /// Give nxm:// links back to the app that had them. Does nothing when another app has
    /// taken them since.
    pub fn give_back() -> io::Result<()> {
        if xdg::default_for("nxm").as_deref() != Some(xdg::NXM_DESKTOP) {
            return Ok(());
        }
        let previous = xdg::desktop_value(xdg::NXM_DESKTOP, xdg::previous_key());
        xdg::set_default("nxm", previous.as_deref())?;
        xdg::remove_desktop(xdg::NXM_DESKTOP);
        Ok(())
    }
}

#[cfg(target_os = "linux")]
pub use linux::{give_back, handler, take_over};

#[cfg(not(any(windows, target_os = "linux")))]
pub fn handler() -> Handler {
    Handler { ours: false, other: None }
}
#[cfg(not(any(windows, target_os = "linux")))]
pub fn take_over() -> std::io::Result<()> {
    Err(std::io::Error::other("Not available on this system yet."))
}
#[cfg(not(any(windows, target_os = "linux")))]
pub fn give_back() -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_mod_manager_download_link() {
        let link = parse("nxm://stardewvalley/mods/1915/files/12345?key=Ab-1_x&expires=1767225600&user_id=42").unwrap();
        assert_eq!(
            link,
            Link { domain: "stardewvalley".into(), mod_id: "1915".into(), file_id: "12345".into(), key: "Ab-1_x".into(), expires: 1767225600 }
        );
        assert_eq!(game_for(&link.domain).unwrap().key, "stardew");
    }

    #[test]
    fn refuses_odd_links() {
        for bad in [
            "https://www.nexusmods.com/stardewvalley/mods/1915",
            "nxm://stardewvalley/mods/1915/files/12345",
            "nxm://stardewvalley/mods/abc/files/12345?key=a&expires=1",
            "nxm://stardewvalley/mods/1/files/2?key=a%20b&expires=1",
            "nxm://stardew_valley/mods/1/files/2?key=a&expires=1",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert!(parse("nxm://stardewvalley/collections/tckf0m/revisions/3").unwrap_err().contains("Collections"));
        assert_eq!(parse_collection("nxm://stardewvalley/collections/tckf0m/revisions/114"), Some(("stardewvalley".into(), "tckf0m".into(), Some(114))));
        assert_eq!(parse_collection("nxm://stardewvalley/collections/tckf0m"), Some(("stardewvalley".into(), "tckf0m".into(), None)));
        assert_eq!(parse_collection("nxm://stardewvalley/mods/1915/files/2?key=a&expires=1"), None);
        assert_eq!(parse_collection("nxm://stardewvalley/collections/../x"), None);
    }

    #[test]
    fn finds_the_link_among_arguments() {
        let args = ["modnip.exe".to_string(), "NXM://valheim/mods/1/files/2?key=a&expires=1".to_string()];
        assert!(link_in_args(args).is_some());
        assert!(link_in_args(["modnip.exe".to_string()]).is_none());
        assert!(game_for("valheim").is_some());
        assert!(game_for("skyrimspecialedition").is_none());
    }
}
