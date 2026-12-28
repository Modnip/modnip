//! Sharing loadouts: a loadout's mods as a short code, opened with a link
//! (modnip://loadout#<code>, or the web page at SHARE_PAGE#<code>) or saved as a file.
//!
//! Only each mod's site and id travel, never files, so the person opening it downloads
//! the mods from their sites, the same way as creator loadouts.

use serde::{Deserialize, Serialize};

use crate::creator::ModLink;

/// The web page a shared link opens: it shows the loadout and offers "Open in Modnip".
pub const SHARE_PAGE: &str = "https://modnip.app/share/";
/// Where shared loadouts were shown before they moved to modnip.app: old links still open.
pub const OLD_SHARE_PAGE: &str = "https://modnip.github.io/creator-loadouts/share/";
/// The link scheme Modnip handles.
pub const SCHEME: &str = "modnip://";

/// What a shared loadout holds. Kept small, since it travels inside a link.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shared {
    /// Format version.
    pub v: u32,
    /// Loadout name.
    pub n: String,
    /// Modnip's game key.
    pub g: String,
    /// Mods: [site, site's game, id, name].
    pub m: Vec<[String; 4]>,
    /// Who shared it: the display name from Settings → Profile, when one is set.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub c: String,
    /// The loadout's description.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub d: String,
    /// The game's icon as Modnip shows it (a small PNG data URL). Only sent to modnip.app for
    /// short links: a long link would get too long.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub i: String,
    /// The sharer's avatar, when it's one of Modnip's tiny built-in ones (short links only).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub a: String,
    /// The name of the sharer's public profile (modnip.app/u/<name>), when it's on. Only modnip.app
    /// says so: it's never read from a link's own code or a file.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub u: String,
    /// The short link's id, in the code behind the share page's Open in Modnip button.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub l: String,
}

impl Shared {
    pub fn links(&self) -> Vec<ModLink> {
        self.m
            .iter()
            .map(|[site, site_game, id, name]| ModLink {
                url: page_url(site, site_game, id),
                site: site.clone(),
                site_game: site_game.clone(),
                id: id.clone(),
                label: name.clone(),
                group: String::new(),
                note: String::new(),
            })
            .collect()
    }

    pub fn code(&self) -> String {
        b64_encode(serde_json::to_string(self).unwrap_or_default().as_bytes())
    }

    pub fn link(&self) -> String {
        let small = Shared { i: String::new(), a: String::new(), ..self.clone() };
        format!("{SHARE_PAGE}#{}", small.code())
    }
}

/// A mod's page from its site and id (CurseForge ids are numbers here, which its
/// /projects/ address accepts).
pub fn page_url(site: &str, site_game: &str, id: &str) -> String {
    match site {
        "nexus" => format!("https://www.nexusmods.com/{site_game}/mods/{id}"),
        "thunderstore" => match id.split_once('-') {
            Some((owner, name)) if !site_game.is_empty() => format!("https://thunderstore.io/c/{site_game}/p/{owner}/{name}/"),
            Some((owner, name)) => format!("https://thunderstore.io/package/{owner}/{name}/"),
            None => String::new(),
        },
        "beatsaver" => crate::beatsaver::page_url(id),
        "modrinth" => format!("https://modrinth.com/mod/{id}"),
        _ if id.chars().all(|c| c.is_ascii_digit()) => format!("https://www.curseforge.com/projects/{id}"),
        _ => format!("https://www.curseforge.com/{site_game}/addons/{id}"),
    }
}

/// Short links (modnip.app/l/<id>): the loadout is kept on modnip.app, so the link is short and
/// Discord, iMessage and the like can show a preview of it.
pub const SHORT_PAGE: &str = "https://modnip.app/l/";
const SHARE_API: &str = "https://modnip.app/api/share";

/// The id in a short link, like "EgswHD7y" from "https://modnip.app/l/EgswHD7y".
pub fn short_id(input: &str) -> Option<String> {
    let input = input.trim();
    let rest = ["https://modnip.app/l/", "http://modnip.app/l/", "https://www.modnip.app/l/", "modnip.app/l/"]
        .iter()
        .find_map(|p| input.strip_prefix(p))?;
    let id: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    (id.len() == 8 && rest[id.len()..].trim_start_matches('/').split(['?', '#']).next() == Some("")).then_some(id)
}

/// Save a loadout on modnip.app and get its short link.
/// Signed in with Discord (`session`), modnip.app puts your Discord name and picture on it.
pub async fn shorten(shared: &Shared, session: Option<&str>) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Made { url: Option<String>, error: Option<String> }
    let mut req = crate::platforms::client().post(SHARE_API).timeout(std::time::Duration::from_secs(10)).json(shared);
    if let Some(token) = session { req = req.bearer_auth(token); }
    let res = req.send().await.map_err(|e| e.to_string())?;
    let made: Made = res.json().await.map_err(|e| e.to_string())?;
    match (made.url, made.error) {
        (Some(url), _) if url.starts_with(SHORT_PAGE) => Ok(url),
        (_, Some(e)) => Err(e),
        _ => Err("modnip.app didn't make a link.".into()),
    }
}

/// The loadout behind a short link.
pub async fn fetch_short(id: &str) -> Result<Shared, String> {
    let res = crate::platforms::client().get(format!("{SHARE_API}/{id}")).timeout(std::time::Duration::from_secs(15)).send().await
        .map_err(|_| "Couldn't reach modnip.app to open that loadout link. Check your internet connection.".to_string())?;
    if res.status() == reqwest::StatusCode::NOT_FOUND {
        return Err("That loadout link doesn't exist. It may have been copied wrong.".into());
    }
    let s: Shared = res.json().await.map_err(|_| "modnip.app sent something that isn't a loadout.".to_string())?;
    if s.v == 1 { Ok(s) } else { Err("That loadout was made by a newer Modnip.".into()) }
}

/// The loadout behind any kind of link, code or file text; None when it isn't a loadout's.
/// From the share page's button, modnip.app is asked first, since it knows who shared it.
pub async fn open(input: &str) -> Option<Result<Shared, String>> {
    if let Some(id) = short_id(input) { return Some(fetch_short(&id).await); }
    let shared = read(input)?;
    if let Some(id) = short_id(&format!("{SHORT_PAGE}{}", shared.l)) {
        if let Ok(s) = fetch_short(&id).await { return Some(Ok(s)); }
    }
    Some(Ok(shared))
}

/// The address of a public profile, from its name; empty when it isn't one.
pub fn profile_page(name: &str) -> String {
    let ok = !name.is_empty() && name.len() <= 40 && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.');
    if ok { format!("{PROFILE_PAGE}{name}") } else { String::new() }
}

/// Public profiles: modnip.app/u/<name>.
pub const PROFILE_PAGE: &str = "https://modnip.app/u/";

/// Read a shared loadout from a link (web page or modnip://), a bare code, or a file's text.
pub fn read(input: &str) -> Option<Shared> {
    let input = input.trim();
    if input.starts_with('{') {
        return serde_json::from_str(input).ok().map(|s| Shared { u: String::new(), ..s });
    }
    let is_link = input.starts_with(SCHEME) || input.starts_with(SHARE_PAGE) || input.starts_with(OLD_SHARE_PAGE) || input.contains("/share/#");
    let code = match input.split_once('#') {
        Some((_, code)) if is_link => code,
        None if !input.contains(char::is_whitespace) && !input.contains("://") && input.len() > 20 => input,
        _ => return None,
    };
    let bytes = b64_decode(code.trim())?;
    let s: Shared = serde_json::from_slice(&bytes).ok()?;
    (s.v == 1).then_some(Shared { u: String::new(), ..s })
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// URL-safe base64 without padding.
fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() * 4 / 3 + 3);
    for chunk in data.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..chunk.len() + 1 {
            out.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn b64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut buf, mut bits) = (0u32, 0);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            b'=' => break,
            _ => return None,
        } as u32;
        buf = buf << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits & 0xff) as u8);
        }
    }
    Some(out)
}

/// Make modnip:// links open this copy of Modnip. Per user, and only rewritten when it
/// points somewhere else, so it's cheap to call at every start.
#[cfg(windows)]
pub fn register_scheme() -> std::io::Result<()> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let exe = std::env::current_exe()?;
    let command = format!("\"{}\" \"%1\"", exe.display());
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let current = hkcu.open_subkey(r"Software\Classes\modnip\shell\open\command").and_then(|k| k.get_value::<String, _>(""));
    if current.is_ok_and(|c| c.eq_ignore_ascii_case(&command)) {
        return Ok(());
    }
    let (key, _) = hkcu.create_subkey(r"Software\Classes\modnip")?;
    key.set_value("", &"URL:Modnip loadout")?;
    key.set_value("URL Protocol", &"")?;
    let (icon, _) = key.create_subkey("DefaultIcon")?;
    icon.set_value("", &format!("\"{}\",0", exe.display()))?;
    let (cmd, _) = key.create_subkey(r"shell\open\command")?;
    cmd.set_value("", &command)
}

/// Remove the modnip:// entry (when uninstalling), if it's this copy's.
#[cfg(windows)]
pub fn unregister_scheme() {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(r"Software\Classes\modnip");
}

/// On Linux: a desktop file for modnip:// links, made the default in mimeapps.list.
#[cfg(target_os = "linux")]
pub fn register_scheme() -> std::io::Result<()> {
    use crate::xdg;
    let file = xdg::link_desktop_file("Modnip", "modnip", &xdg::program()?, None);
    xdg::write_desktop(xdg::LINKS_DESKTOP, &file)?;
    if xdg::default_for("modnip").as_deref() != Some(xdg::LINKS_DESKTOP) {
        xdg::set_default("modnip", Some(xdg::LINKS_DESKTOP))?;
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn unregister_scheme() {
    use crate::xdg;
    if xdg::default_for("modnip").as_deref() == Some(xdg::LINKS_DESKTOP) {
        let _ = xdg::set_default("modnip", None);
    }
    xdg::remove_desktop(xdg::LINKS_DESKTOP);
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn register_scheme() -> std::io::Result<()> {
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn unregister_scheme() {}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_short_link_ids() {
        assert_eq!(super::short_id("https://modnip.app/l/EgswHD7y").as_deref(), Some("EgswHD7y"));
        assert_eq!(super::short_id(" modnip.app/l/EgswHD7y/ ").as_deref(), Some("EgswHD7y"));
        assert_eq!(super::short_id("https://modnip.app/l/EgswHD7y?embed").as_deref(), Some("EgswHD7y"));
        assert!(super::short_id("https://modnip.app/l/short").is_none());
        assert!(super::short_id("https://evil.example/l/EgswHD7y").is_none());
        assert!(super::short_id("https://modnip.app/l/EgswHD7y/extra").is_none());
    }

    use super::*;

    fn sample() -> Shared {
        Shared {
            v: 1,
            n: "Cozy farm · 2 mods".into(),
            g: "stardew".into(),
            m: vec![
                ["nexus".into(), "stardewvalley".into(), "2400".into(), "SMAPI".into()],
                ["thunderstore".into(), "valheim".into(), "denikson-BepInExPack_Valheim".into(), "BepInEx".into()],
            ],
            c: String::new(),
            d: String::new(),
            i: String::new(),
            a: String::new(),
            u: String::new(),
            l: String::new(),
        }
    }

    #[test]
    fn codes_round_trip_through_every_link_form() {
        let s = sample();
        for input in [s.link(), format!("{SCHEME}loadout#{}", s.code()), s.code(), serde_json::to_string(&s).unwrap()] {
            assert_eq!(read(&input).as_ref(), Some(&s), "{input}");
        }
        assert!(!s.code().contains(['+', '/', '=']), "safe in links");
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(b64_encode(b"Man"), "TWFu");
        assert_eq!(b64_encode(b"Ma"), "TWE");
        assert_eq!(b64_encode(b"M"), "TQ");
        assert_eq!(b64_decode("TWE").unwrap(), b"Ma");
        assert_eq!(b64_decode("TWE=").unwrap(), b"Ma");
    }

    #[test]
    fn ignores_text_that_isnt_a_shared_loadout() {
        assert!(read("https://www.youtube.com/watch?v=1GEmk7Fci2E").is_none());
        assert!(read("Baganator: https://www.curseforge.com/wow/addons/baganator").is_none());
        assert!(read(&format!("{SHARE_PAGE}#not-a-code")).is_none());
    }

    #[test]
    fn a_profile_is_only_believed_from_modnip_app() {
        let forged = Shared { u: "ben".into(), l: "EgswHD7y".into(), ..sample() };
        let s = read(&forged.code()).unwrap();
        assert_eq!((s.u.as_str(), s.l.as_str()), ("", "EgswHD7y"));
        assert_eq!(read(&serde_json::to_string(&forged).unwrap()).unwrap().u, "");
        assert_eq!(profile_page("ann_b.c"), "https://modnip.app/u/ann_b.c");
        for bad in ["", "../l/x", "a/b", "Ann", "a?b"] { assert_eq!(profile_page(bad), "", "{bad}"); }
    }

    #[test]
    fn makes_page_links() {
        assert_eq!(page_url("modrinth", "minecraft", "AANobbMI"), "https://modrinth.com/mod/AANobbMI");
        assert_eq!(page_url("nexus", "stardewvalley", "2400"), "https://www.nexusmods.com/stardewvalley/mods/2400");
        assert_eq!(page_url("thunderstore", "valheim", "denikson-BepInExPack_Valheim"), "https://thunderstore.io/c/valheim/p/denikson/BepInExPack_Valheim/");
        assert_eq!(page_url("curseforge", "wow", "123"), "https://www.curseforge.com/projects/123");
    }
}
