//! Creator loadouts: mod lists taken from a YouTube video's description (or any pasted text),
//! and the shared catalogue at github.com/Modnip/creator-loadouts.
//!
//! Only the mod links are kept, with the creator credited and their video linked; the
//! description text itself is never stored or shared.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::platforms::{client, err, s};

/// The shared catalogue. Read from GitHub, so new loadouts appear without an app update.
pub const CATALOGUE_URL: &str = "https://raw.githubusercontent.com/Modnip/creator-loadouts/main/loadouts.json";

/// One mod link found in a description.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModLink {
    pub url: String,
    /// "nexus", "curseforge" or "thunderstore".
    pub site: String,
    /// The site's name for the game: a Nexus domain, a Thunderstore community, or
    /// CurseForge's game part of the address ("wow").
    pub site_game: String,
    /// Nexus mod number, CurseForge slug, or Thunderstore "Owner-Name".
    pub id: String,
    /// The text before the link ("Baganator").
    #[serde(default)]
    pub label: String,
    /// The heading it sits under ("Bags, auctions and chat").
    #[serde(default)]
    pub group: String,
    /// Words in brackets after the label ("required by Baganator").
    #[serde(default)]
    pub note: String,
}

/// Work out which mod a link points at. None for anything that isn't a mod page.
pub fn parse_url(url: &str) -> Option<ModLink> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let rest = rest.split(['?', '#']).next()?;
    let mut parts = rest.split('/').filter(|p| !p.is_empty());
    let host = parts.next()?.to_lowercase();
    let path: Vec<&str> = parts.collect();
    let link = |site: &str, game: &str, id: String| ModLink {
        url: url.to_string(),
        site: site.into(),
        site_game: game.to_lowercase(),
        id,
        label: String::new(),
        group: String::new(),
        note: String::new(),
    };
    if host.ends_with("nexusmods.com") {
        // nexusmods.com/<domain>/mods/<id>, or the newer nexusmods.com/games/<domain>/mods/<id>
        let path = if path.first() == Some(&"games") { &path[1..] } else { &path[..] };
        if path.len() >= 3 && path[1] == "mods" && path[2].chars().all(|c| c.is_ascii_digit()) {
            return Some(link("nexus", path[0], path[2].to_string()));
        }
    } else if host.ends_with("curseforge.com") {
        // curseforge.com/<game>/<kind>/<slug>, like curseforge.com/wow/addons/baganator
        if path.len() >= 3 && !matches!(path[0], "api" | "members" | "download" | "linkout") {
            return Some(link("curseforge", path[0], path[2].to_lowercase()));
        }
    } else if host.ends_with("thunderstore.io") {
        // thunderstore.io/c/<community>/p/<owner>/<name>/ or thunderstore.io/package/<owner>/<name>/
        if path.len() >= 5 && path[0] == "c" && path[2] == "p" {
            return Some(link("thunderstore", path[1], format!("{}-{}", path[3], path[4])));
        }
        if path.len() >= 3 && path[0] == "package" {
            return Some(link("thunderstore", "", format!("{}-{}", path[1], path[2])));
        }
    } else if host.ends_with("modrinth.com") {
        // modrinth.com/mod/<slug> (Minecraft mods; resource packs and the like are other kinds)
        if path.len() >= 2 && path[0] == "mod" {
            return Some(link("modrinth", "minecraft", path[1].to_lowercase()));
        }
    } else if host == "beatsaver.com" || host == "www.beatsaver.com" {
        // beatsaver.com/maps/<id>
        if path.len() >= 2 && path[0] == "maps" && crate::beatsaver::is_id(path[1]) {
            return Some(link("beatsaver", "beat-saber", path[1].to_lowercase()));
        }
    }
    None
}

/// Every mod link in a block of text, with the label before it and the heading above it.
pub fn parse(text: &str) -> Vec<ModLink> {
    let mut found: Vec<ModLink> = Vec::new();
    let mut group = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let urls: Vec<(usize, &str)> = line
            .match_indices("http")
            .map(|(i, _)| (i, line[i..].split_whitespace().next().unwrap_or("")))
            .map(|(i, u)| (i, u.trim_end_matches(|c: char| matches!(c, ')' | ']' | ',' | '.' | ';' | '!' | '"' | '\''))))
            .collect();
        if urls.is_empty() {
            // A short line without a link is a heading for the links under it. Long lines and
            // sentences are prose, which ends the group, as do chapter times ("10:52 Bags…").
            let is_time = line.split_whitespace().next().is_some_and(|w| w.contains(':') && w.chars().all(|c| c.is_ascii_digit() || c == ':'));
            group = if line.chars().count() <= 60 && !line.ends_with(['.', '!', '?']) && !is_time { line.to_string() } else { String::new() };
            continue;
        }
        let first = urls[0].0;
        let (label, note) = split_label(&line[..first]);
        for (i, (_, url)) in urls.iter().enumerate() {
            let Some(mut l) = parse_url(url) else { continue };
            if found.iter().any(|f| f.site == l.site && f.id.eq_ignore_ascii_case(&l.id)) {
                continue;
            }
            // Only the first link on a line gets its label: later ones are usually "also on…".
            if i == 0 {
                l.label = label.clone();
                l.note = note.clone();
            }
            l.group = group.clone();
            found.push(l);
        }
    }
    found
}

/// "Syndicator (required by Baganator): " → ("Syndicator", "required by Baganator"). Brackets
/// that start with a capital are part of the name ("DialogKey (Numy Edition)").
fn split_label(text: &str) -> (String, String) {
    let text = text.trim().trim_end_matches([':', '-', '–', '—', '|', '→']).trim();
    let text = text.trim_start_matches(['-', '•', '*', '–', '—']).trim();
    if let (Some(open), true) = (text.find('('), text.ends_with(')')) {
        if text[open + 1..].starts_with(|c: char| c.is_uppercase()) {
            return (text.to_string(), String::new());
        }
        return (text[..open].trim().to_string(), text[open + 1..text.len() - 1].trim().to_string());
    }
    (text.to_string(), String::new())
}

/// A YouTube video's id from its address, for watch, short, shorts, live and embed links.
pub fn youtube_id(url: &str) -> Option<String> {
    let rest = url.trim().strip_prefix("https://").or_else(|| url.trim().strip_prefix("http://")).unwrap_or(url.trim());
    let rest = rest.strip_prefix("www.").or_else(|| rest.strip_prefix("m.")).unwrap_or(rest);
    let id = if let Some(r) = rest.strip_prefix("youtu.be/") {
        r.split(['?', '&', '#', '/']).next()?
    } else if let Some(r) = rest.strip_prefix("youtube.com/") {
        if let Some(q) = r.strip_prefix("watch?").or_else(|| r.split_once("watch?").map(|(_, q)| q)) {
            q.split('&').find_map(|p| p.strip_prefix("v="))?.split('#').next()?
        } else {
            let mut p = r.split('/');
            match p.next()? {
                "shorts" | "live" | "embed" => p.next()?.split(['?', '&', '#']).next()?,
                _ => return None,
            }
        }
    } else {
        return None;
    };
    (id.len() == 11 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')).then(|| id.to_string())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Video {
    pub id: String,
    pub url: String,
    pub title: String,
    pub channel: String,
    pub channel_url: String,
    pub thumbnail: String,
    /// Only used to find the mod links; never saved.
    #[serde(skip)]
    pub description: String,
}

/// A video's title and channel (from YouTube's public oEmbed address) and its description
/// (read from the video's page, which YouTube can change at any time, so pasting the
/// description is the fallback).
pub async fn fetch_video(id: &str) -> Result<Video, String> {
    let url = format!("https://www.youtube.com/watch?v={id}");
    let info: Value = client()
        .get(format!("https://www.youtube.com/oembed?format=json&url={}", url.replace(':', "%3A").replace('/', "%2F").replace('?', "%3F").replace('=', "%3D")))
        .send()
        .await
        .map_err(err)?
        .error_for_status()
        .map_err(|_| "YouTube couldn't find that video. Check the link, or paste the description instead.".to_string())?
        .json()
        .await
        .map_err(err)?;
    let page = client()
        .get(&url)
        .header("Accept-Language", "en-US,en;q=0.8")
        .send()
        .await
        .map_err(err)?
        .text()
        .await
        .map_err(err)?;
    let description = json_string_after(&page, "\"shortDescription\":").ok_or(
        "Modnip couldn't read that video's description. Open the video, copy its description, and paste it here instead.",
    )?;
    Ok(Video {
        id: id.into(),
        url,
        title: s(&info["title"]),
        channel: s(&info["author_name"]),
        channel_url: s(&info["author_url"]),
        thumbnail: format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"),
        description,
    })
}

/// The JSON string value that follows `key` in a page.
fn json_string_after(page: &str, key: &str) -> Option<String> {
    let start = page.find(key)? + key.len();
    serde_json::Deserializer::from_str(&page[start..]).into_iter::<String>().next()?.ok()
}

/// A creator in the shared catalogue.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Creator {
    pub id: String,
    pub name: String,
    /// Their main channel.
    #[serde(default)]
    pub url: String,
    /// A sentence or two, in the list's own words.
    #[serde(default)]
    pub bio: String,
    #[serde(default)]
    pub avatar: String,
    #[serde(default)]
    pub links: Vec<CreatorLink>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatorLink {
    pub label: String,
    pub url: String,
}

/// One loadout in the shared catalogue.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub name: String,
    /// Modnip's key for the game ("wow-forever").
    pub game: String,
    pub creator: String,
    /// The creator's entry in the list, when it has one.
    #[serde(default)]
    pub creator_id: String,
    #[serde(default)]
    pub creator_url: String,
    #[serde(default)]
    pub video_url: String,
    #[serde(default)]
    pub thumbnail: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub added: String,
    /// For Minecraft: the version and loader the mods are for, like "1.7.10-forge".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub minecraft: String,
    pub mods: Vec<EntryMod>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryMod {
    pub url: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub note: String,
}

impl EntryMod {
    pub fn link(&self) -> Option<ModLink> {
        let mut l = parse_url(&self.url)?;
        l.label = self.name.clone();
        l.group = self.group.clone();
        l.note = self.note.clone();
        Some(l)
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Catalogue {
    pub creators: Vec<Creator>,
    pub loadouts: Vec<Entry>,
}

static CATALOGUE: Mutex<Option<(Instant, Catalogue)>> = Mutex::new(None);

/// The shared catalogue, kept for ten minutes.
pub async fn catalogue(force: bool) -> Result<Catalogue, String> {
    if !force {
        if let Some((at, list)) = CATALOGUE.lock().unwrap().as_ref() {
            if at.elapsed() < Duration::from_secs(600) {
                return Ok(list.clone());
            }
        }
    }
    let resp = client().get(CATALOGUE_URL).send().await.map_err(|e| format!("Couldn't reach the Creator Loadouts list: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("The Creator Loadouts list didn't load (HTTP {}).", resp.status().as_u16()));
    }
    let v: Value = resp.json().await.map_err(|e| format!("The Creator Loadouts list couldn't be read: {e}"))?;
    // Skip any entry this version can't read, rather than failing the whole list.
    fn read<T: serde::de::DeserializeOwned>(v: &Value) -> Vec<T> {
        v.as_array().into_iter().flatten().filter_map(|e| serde_json::from_value(e.clone()).ok()).collect()
    }
    let list = Catalogue { creators: read(&v["creators"]), loadouts: read(&v["loadouts"]) };
    *CATALOGUE.lock().unwrap() = Some((Instant::now(), list.clone()));
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESCRIPTION: &str = "Click this link https://boot.dev/?promo=X and use my code.\n\n\
        You don't need to spend launch day configuring addons. Here's what we're using.\n\n\
        For our settings: https://youtu.be/D7LQdqi8JEU\n\n\
        00:00 Addons Have Changed\n10:52 Bags, Quests and the Features Worth Adding\n\n\
        Addon downloads\n\nDialogue and UI\n\
        DialogKey (Numy Edition): https://www.curseforge.com/wow/addons/dialogkey-numy-edition\n\
        Dialogue UI: https://www.curseforge.com/wow/addons/dialogueui\n\n\
        Bags, auctions and chat\n\
        Baganator: https://www.curseforge.com/wow/addons/baganator\n\
        Syndicator (required by Baganator): https://www.curseforge.com/wow/addons/syndicator\n\
        Baganator again: https://www.curseforge.com/wow/addons/baganator\n";

    #[test]
    fn reads_mod_links_with_labels_groups_and_notes() {
        let links = parse(DESCRIPTION);
        let ids: Vec<&str> = links.iter().map(|l| l.id.as_str()).collect();
        assert_eq!(ids, ["dialogkey-numy-edition", "dialogueui", "baganator", "syndicator"], "sponsor, video and repeat links skipped");
        assert_eq!(links[0].label, "DialogKey (Numy Edition)");
        assert_eq!(links[0].note, "");
        assert_eq!(links[0].group, "Dialogue and UI");
        assert_eq!(links[3].label, "Syndicator");
        assert_eq!(links[3].note, "required by Baganator");
        assert_eq!(links[3].group, "Bags, auctions and chat");
        assert!(links.iter().all(|l| l.site == "curseforge" && l.site_game == "wow"));
    }

    #[test]
    fn understands_each_mod_site() {
        let n = parse_url("https://www.nexusmods.com/stardewvalley/mods/2400?tab=files").unwrap();
        assert_eq!((n.site.as_str(), n.site_game.as_str(), n.id.as_str()), ("nexus", "stardewvalley", "2400"));
        let n = parse_url("https://www.nexusmods.com/games/valheim/mods/387").unwrap();
        assert_eq!((n.site_game.as_str(), n.id.as_str()), ("valheim", "387"));
        let t = parse_url("https://thunderstore.io/c/valheim/p/denikson/BepInExPack_Valheim/").unwrap();
        assert_eq!((t.site.as_str(), t.site_game.as_str(), t.id.as_str()), ("thunderstore", "valheim", "denikson-BepInExPack_Valheim"));
        let m = parse_url("https://modrinth.com/mod/sodium/versions").unwrap();
        assert_eq!((m.site.as_str(), m.site_game.as_str(), m.id.as_str()), ("modrinth", "minecraft", "sodium"));
        assert!(parse_url("https://modrinth.com/user/someone").is_none());
        let m = parse_url("https://beatsaver.com/maps/25F?x=1").unwrap();
        assert_eq!((m.site.as_str(), m.id.as_str()), ("beatsaver", "25f"));
        assert!(parse_url("https://beatsaver.com/profile/58338").is_none());
        assert!(parse_url("https://www.nexusmods.com/stardewvalley/users/123").is_none());
        assert!(parse_url("https://www.curseforge.com/members/someone").is_none());
        assert!(parse_url("https://boot.dev/?promo=X").is_none());
    }

    #[test]
    fn finds_youtube_ids() {
        for url in [
            "https://www.youtube.com/watch?v=1GEmk7Fci2E",
            "https://youtube.com/watch?feature=share&v=1GEmk7Fci2E",
            "https://youtu.be/1GEmk7Fci2E?si=abc",
            "https://www.youtube.com/shorts/1GEmk7Fci2E",
            "youtube.com/live/1GEmk7Fci2E",
        ] {
            assert_eq!(youtube_id(url).as_deref(), Some("1GEmk7Fci2E"), "{url}");
        }
        assert!(youtube_id("https://www.youtube.com/@bellular").is_none());
        assert!(youtube_id("Baganator: https://www.curseforge.com/wow/addons/baganator").is_none());
    }

    #[test]
    fn reads_a_json_string_from_a_page() {
        let page = r#"x"shortDescription":"Line one\nBaganator: https://a.b/c \"quoted\"","isCrawlable":true"#;
        assert_eq!(json_string_after(page, "\"shortDescription\":").unwrap(), "Line one\nBaganator: https://a.b/c \"quoted\"");
    }

    #[tokio::test]
    #[ignore = "uses the internet"]
    async fn reads_a_real_video() {
        let v = fetch_video("1GEmk7Fci2E").await.unwrap();
        assert!(!v.title.is_empty() && !v.channel.is_empty());
        let links = parse(&v.description);
        assert!(links.len() >= 10, "found {}", links.len());
        assert!(links.iter().any(|l| l.id == "baganator"));
    }
}
