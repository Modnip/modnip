//! Beat Saber songs from BeatSaver (beatsaver.com), through its public API.
//!
//! The game itself plays custom songs: each is a folder with an Info.dat inside
//! `Beat Saber_Data\CustomLevels`, so no mods are needed. Some maps do need mods
//! (Noodle Extensions, Mapping Extensions, Vivify), and those say so.

use std::collections::HashMap;

use serde_json::Value;

use crate::platforms::{SearchResult, client, err, s, url_encode};

pub const KEY: &str = "beat-saber";
const API: &str = "https://api.beatsaver.com";
/// The most songs BeatSaver gives at once.
const PAGE: usize = 100;

async fn get(path: &str) -> Result<Value, String> {
    let resp = client().get(format!("{API}{path}")).send().await.map_err(err)?;
    match resp.status().as_u16() {
        200 => resp.json().await.map_err(err),
        404 => Err("BeatSaver doesn't have that song.".into()),
        429 => Err("BeatSaver is limiting requests right now. Try again in a minute.".into()),
        code => Err(format!("BeatSaver answered {code}.")),
    }
}

/// BeatSaver numbers its maps in hexadecimal ("25f").
pub fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 8 && id.chars().all(|c| c.is_ascii_hexdigit())
}

/// The version players get: a map's versions can include ones that aren't published.
fn published(map: &Value) -> Option<&Value> {
    let versions = map["versions"].as_array()?;
    versions.iter().find(|v| v["state"].as_str() == Some("Published")).or(versions.first())
}

/// Maps have no version numbers, so the day the published version was made stands in for one.
fn version_of(map: &Value) -> String {
    published(map).and_then(|v| v["createdAt"].as_str()).and_then(|d| d.get(..10)).unwrap_or_default().to_string()
}

/// Mods a map can't be played without. Chroma and Cinema only add to the looks.
fn needs(map: &Value) -> Vec<&'static str> {
    let diffs = published(map).and_then(|v| v["diffs"].as_array()).cloned().unwrap_or_default();
    [("ne", "Noodle Extensions"), ("me", "Mapping Extensions"), ("vivify", "Vivify")]
        .into_iter()
        .filter(|(flag, _)| diffs.iter().any(|d| d[*flag].as_bool() == Some(true)))
        .map(|(_, name)| name)
        .collect()
}

fn needs_note(map: &Value) -> Option<String> {
    let mods = needs(map);
    let list = match mods.as_slice() {
        [] => return None,
        [one] => format!("the {one} mod"),
        [most @ .., last] => format!("the {} and {last} mods", most.join(", ")),
    };
    Some(format!("Some or all of its difficulties need {list}, which Modnip doesn't install yet."))
}

/// Difficulties, as BeatSaver and the game call them.
const LEVELS: [(&str, &str); 5] = [("Easy", "Easy"), ("Normal", "Normal"), ("Hard", "Hard"), ("Expert", "Expert"), ("ExpertPlus", "Expert+")];

fn has_level(map: &Value, id: &str) -> bool {
    published(map).and_then(|v| v["diffs"].as_array()).is_some_and(|diffs| diffs.iter().any(|d| d["difficulty"].as_str() == Some(id)))
}

/// Whether a map has any of these difficulties; none chosen means any will do.
fn fits(map: &Value, levels: &[String]) -> bool {
    levels.is_empty() || levels.iter().any(|l| has_level(map, l))
}

/// On BeatSaver's own servers (r2cdn.beatsaver.com and the like).
fn on_beatsaver(url: &str) -> bool {
    let host = url.strip_prefix("https://").and_then(|r| r.split('/').next()).unwrap_or("");
    host == "beatsaver.com" || host.ends_with(".beatsaver.com")
}

/// "Artist · 3:25 · 128 BPM · Easy to Expert+"
fn about(map: &Value) -> String {
    let meta = &map["metadata"];
    let mut parts = vec![s(&meta["songAuthorName"]).trim().to_string()];
    if let Some(secs) = meta["duration"].as_u64().filter(|d| *d > 0) {
        parts.push(format!("{}:{:02}", secs / 60, secs % 60));
    }
    if let Some(bpm) = meta["bpm"].as_f64().filter(|b| *b > 0.0) {
        parts.push(format!("{} BPM", bpm.round()));
    }
    let has: Vec<&str> = LEVELS.iter().filter(|(id, _)| has_level(map, id)).map(|(_, n)| *n).collect();
    match has.as_slice() {
        [] => {}
        [one] => parts.push((*one).to_string()),
        [first, .., last] => parts.push(format!("{first} to {last}")),
    }
    parts.retain(|p| !p.is_empty());
    parts.join(" · ")
}

fn title(map: &Value) -> String {
    [s(&map["name"]), s(&map["metadata"]["songName"])].into_iter().map(|n| n.trim().to_string()).find(|n| !n.is_empty())
        .unwrap_or_else(|| format!("Song {}", s(&map["id"])))
}

fn mapper(map: &Value) -> String {
    [s(&map["metadata"]["levelAuthorName"]), s(&map["uploader"]["name"])].into_iter().map(|n| n.trim().to_string()).find(|n| !n.is_empty()).unwrap_or_default()
}

pub fn page_url(id: &str) -> String {
    format!("https://beatsaver.com/maps/{id}")
}

fn result(map: &Value) -> SearchResult {
    let id = s(&map["id"]).to_lowercase();
    let version = published(map);
    let can_install = version.is_some_and(|v| v["downloadURL"].is_string());
    SearchResult {
        source: "beatsaver".into(),
        page_url: page_url(&id),
        id,
        name: title(map),
        author: mapper(map),
        summary: about(map),
        downloads: map["stats"]["downloads"].as_u64().unwrap_or(0),
        image: version.and_then(|v| v["coverURL"].as_str()).map(str::to_string),
        version: version_of(map),
        can_install,
        install_note: if can_install { needs_note(map) } else { Some("BeatSaver has no download for this song.".into()) },
        side: None,
        kind: None,
        likes: map["stats"]["upvotes"].as_u64().filter(|n| *n > 0),
        updated: Some(version_of(map)).filter(|v| !v.is_empty()),
        tags: map["tags"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).take(6).collect(),
        preview: version.and_then(|v| v["previewURL"].as_str()).filter(|u| on_beatsaver(u)).map(str::to_string),
    }
}

/// Songs matching a search, or the best rated ones that need no mods when it's empty, with any
/// of the difficulties in `levels` (all songs when there are none).
pub async fn search(query: &str, levels: &[String]) -> Result<Vec<SearchResult>, String> {
    let query = query.trim();
    // A song's address, or its code as shared in chat ("!bsr 25f").
    let code = crate::creator::parse_url(query).filter(|l| l.site == "beatsaver").map(|l| l.id)
        .or_else(|| query.strip_prefix("!bsr ").map(|c| c.trim().to_lowercase()).filter(|c| is_id(c)));
    if let Some(id) = code {
        return Ok(maps(&[id]).await?.values().map(result).collect());
    }
    if !query.is_empty() && levels.is_empty() {
        return Ok(page_of(&format!("/search/text/0?sortOrder=Relevance&q={}", url_encode(query))).await?.iter().map(result).collect());
    }
    // BeatSaver can't search by difficulty, and can only list maps that do need mods, not leave
    // them out, so both are done here, over a few bigger pages.
    let order = if query.is_empty() { "sortOrder=Rating".to_string() } else { format!("sortOrder=Relevance&q={}", url_encode(query)) };
    let mut found = Vec::new();
    for page in 0..3 {
        let maps = page_of(&format!("/search/text/{page}?pageSize={PAGE}&{order}")).await?;
        found.extend(maps.iter().filter(|m| fits(m, levels) && (!query.is_empty() || needs(m).is_empty())).map(result));
        if found.len() >= 25 || maps.len() < PAGE { break; }
    }
    found.truncate(25);
    Ok(found)
}

async fn page_of(path: &str) -> Result<Vec<Value>, String> {
    let v = get(path).await?;
    v["docs"].as_array().cloned().ok_or_else(|| "BeatSaver didn't answer as expected.".into())
}

/// Maps by id. Ones BeatSaver no longer has are left out.
pub async fn maps(ids: &[String]) -> Result<HashMap<String, Value>, String> {
    let ids: Vec<String> = ids.iter().map(|i| i.to_lowercase()).filter(|i| is_id(i)).collect();
    let mut found = HashMap::new();
    // BeatSaver takes up to 50 at a time.
    for some in ids.chunks(50) {
        let v = get(&format!("/maps/ids/{}", some.join(","))).await?;
        for map in v.as_object().into_iter().flat_map(|o| o.values()) {
            if map["id"].is_string() {
                found.insert(s(&map["id"]).to_lowercase(), map.clone());
            }
        }
    }
    Ok(found)
}

pub async fn lookup(refs: &[String]) -> Result<HashMap<String, SearchResult>, String> {
    let found = maps(refs).await?;
    Ok(refs.iter().filter_map(|r| Some((r.clone(), result(found.get(&r.to_lowercase())?)))).collect())
}

/// A song ready to download.
pub struct Song {
    pub url: String,
    /// What to call its folder.
    pub folder: String,
    pub version: String,
}

pub async fn song(id: &str) -> Result<Song, String> {
    let found = maps(&[id.to_string()]).await?;
    song_of(found.get(&id.to_lowercase()).ok_or("BeatSaver doesn't have that song any more.")?)
}

fn song_of(map: &Value) -> Result<Song, String> {
    let url = published(map).and_then(|v| v["downloadURL"].as_str()).ok_or("BeatSaver has no download for this song.")?;
    if !on_beatsaver(url) {
        return Err("BeatSaver gave a download link that isn't on BeatSaver.".into());
    }
    Ok(Song { url: url.to_string(), folder: folder_name(map), version: version_of(map) })
}

/// "Song - Mapper (25f)". The id keeps different maps of the same song apart.
fn folder_name(map: &Value) -> String {
    let safe = |text: String| -> String {
        let kept: String = text.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c }).collect();
        let kept = kept.split_whitespace().collect::<Vec<_>>().join(" ");
        // Windows allows 260 characters for a whole path unless told otherwise.
        kept.trim_start_matches('.').chars().take(50).collect::<String>().trim().to_string()
    };
    let (song, by, id) = (safe(title(map)), safe(mapper(map)), s(&map["id"]).to_lowercase());
    let song = if song.is_empty() { "Song".to_string() } else { song };
    if by.is_empty() { format!("{song} ({id})") } else { format!("{song} - {by} ({id})") }
}

/// The BeatSaver id in a song folder's name: "25f (Song - Mapper)", as BeatSaver and other
/// apps name them, or Modnip's own "Song - Mapper (25f)".
pub fn id_in_folder(folder: &str) -> Option<String> {
    let first = folder.split_once(" (").map(|(id, _)| id).filter(|id| folder.ends_with(')') && !id.contains(|c: char| c.is_ascii_uppercase()));
    let last = folder.strip_suffix(')').and_then(|f| f.rsplit_once(" (")).map(|(_, id)| id).filter(|_| folder.contains(" - "));
    [first, last].into_iter().flatten().find(|id| is_id(id)).map(str::to_lowercase)
}

/// What BeatSaver says about installed songs.
pub async fn check(mine: &[(&String, &crate::state::Origin)]) -> Result<Vec<crate::modinfo::ModSiteInfo>, String> {
    let ids: Vec<String> = mine.iter().map(|(_, o)| o.id.clone()).collect();
    let found = maps(&ids).await?;
    Ok(mine.iter().filter_map(|(name, o)| Some(info(name, o, found.get(&o.id.to_lowercase())?))).collect())
}

fn info(name: &str, origin: &crate::state::Origin, map: &Value) -> crate::modinfo::ModSiteInfo {
    let r = result(map);
    let update = r.can_install && crate::modinfo::is_newer(&r.version, &origin.version);
    let description: String = s(&map["description"]).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(600).collect();
    let summary = [r.summary, r.install_note.unwrap_or_default(), description].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" — ");
    crate::modinfo::ModSiteInfo {
        mod_name: name.to_string(),
        source: "beatsaver".into(),
        title: r.name,
        author: r.author,
        summary,
        files_url: r.page_url.clone(),
        page_url: r.page_url,
        image: r.image,
        installed_version: origin.version.clone(),
        latest_version: r.version,
        update,
        update_id: update.then_some(r.id),
        update_note: None,
        dependencies: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn map() -> Value {
        json!({
            "id": "25F", "name": "Made: Up / Song", "description": "Line one\nline two",
            "uploader": { "name": "Uploader" },
            "metadata": { "bpm": 127.6, "duration": 205, "songName": "Made Up", "songAuthorName": "Artist", "levelAuthorName": "Mapper" },
            "stats": { "downloads": 0, "upvotes": 12 },
            "tags": ["pop"],
            "versions": [
                { "state": "Testplay", "createdAt": "2026-03-01T00:00:00Z", "downloadURL": "https://r2cdn.beatsaver.com/test.zip", "diffs": [] },
                { "state": "Published", "createdAt": "2026-01-02T03:04:05Z", "downloadURL": "https://r2cdn.beatsaver.com/abc.zip", "coverURL": "https://cdn.beatsaver.com/abc.jpg", "previewURL": "https://cdn.beatsaver.com/abc.mp3",
                  "diffs": [{ "difficulty": "ExpertPlus", "ne": true, "me": false }, { "difficulty": "Hard", "ne": false, "me": false, "chroma": true }] }
            ]
        })
    }

    #[test]
    fn describes_a_song() {
        let r = result(&map());
        assert_eq!((r.id.as_str(), r.author.as_str(), r.version.as_str()), ("25f", "Mapper", "2026-01-02"));
        assert_eq!(r.summary, "Artist · 3:25 · 128 BPM · Hard to Expert+");
        assert!(r.can_install && r.install_note.unwrap().contains("the Noodle Extensions mod"), "installs, but says what it needs");
        assert_eq!((r.likes, r.page_url.as_str()), (Some(12), "https://beatsaver.com/maps/25f"));
        assert_eq!(r.preview.as_deref(), Some("https://cdn.beatsaver.com/abc.mp3"));
        let mut plain = map();
        plain["versions"][1]["previewURL"] = json!("https://example.org/abc.mp3");
        assert!(result(&plain).preview.is_none(), "only clips from BeatSaver");
        plain["versions"][1]["diffs"][0]["ne"] = json!(false);
        assert!(result(&plain).install_note.is_none(), "Chroma is only looks");
        plain["versions"][1]["diffs"][0]["me"] = json!(true);
        plain["versions"][1]["diffs"][0]["vivify"] = json!(true);
        assert!(result(&plain).install_note.unwrap().contains("the Mapping Extensions and Vivify mods"));
    }

    #[test]
    fn filters_by_difficulty() {
        let levels = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(fits(&map(), &[]));
        assert!(fits(&map(), &levels(&["Easy", "Hard"])), "any of them is enough");
        assert!(!fits(&map(), &levels(&["Expert"])), "Expert+ isn't Expert");
    }

    #[test]
    fn names_song_folders() {
        assert_eq!(folder_name(&map()), "Made Up Song - Mapper (25f)");
        let odd = json!({ "id": "1a", "name": "...\u{7}???", "metadata": {}, "versions": [] });
        assert_eq!(folder_name(&odd), "Song (1a)");
        let long = json!({ "id": "1a", "name": "é".repeat(300), "uploader": { "name": "x".repeat(300) }, "versions": [] });
        assert!(folder_name(&long).chars().count() < 115);
    }

    #[test]
    fn reads_ids_from_folder_names() {
        assert_eq!(id_in_folder("25f (Song - Mapper)").as_deref(), Some("25f"));
        assert_eq!(id_in_folder("Song - Mapper (25f)").as_deref(), Some("25f"));
        assert_eq!(id_in_folder(&folder_name(&map())).as_deref(), Some("25f"));
        assert_eq!(id_in_folder("My Song"), None);
        assert_eq!(id_in_folder("Bad (Live)"), None, "a word, not an id");
        assert_eq!(id_in_folder("Song (live)"), None);
        assert_eq!(id_in_folder("Song (2020)"), None, "a year isn't an id without a mapper");
    }

    #[test]
    fn only_downloads_from_beatsaver() {
        assert_eq!(song_of(&map()).unwrap().url, "https://r2cdn.beatsaver.com/abc.zip");
        for bad in ["http://r2cdn.beatsaver.com/a.zip", "https://evilbeatsaver.com/a.zip", "https://beatsaver.com.example.org/a.zip"] {
            let mut m = map();
            m["versions"][1]["downloadURL"] = json!(bad);
            assert!(song_of(&m).is_err(), "{bad}");
        }
    }

    #[test]
    fn spots_newer_versions_of_songs() {
        let origin = |v: &str| crate::state::Origin { source: "beatsaver".into(), id: "25f".into(), version: v.into(), ..Default::default() };
        assert!(info("Song", &origin("2025-12-31"), &map()).update);
        assert!(!info("Song", &origin("2026-01-02"), &map()).update);
        assert!(!info("Song", &origin(""), &map()).update, "imported songs have no known version");
    }

    /// Searches BeatSaver, looks a song up and downloads it. Run with: cargo test -- --ignored
    #[tokio::test]
    #[ignore = "reaches BeatSaver"]
    async fn beatsaver_live() {
        let top = search("", &[]).await.unwrap();
        assert!(top.len() >= 10 && top.iter().all(|r| r.can_install && r.install_note.is_none()), "best rated, no mods needed");
        let found = search("camellia", &[]).await.unwrap();
        assert!(!found.is_empty());
        let easy = vec!["Easy".to_string()];
        for q in ["", "camellia"] {
            let some = search(q, &easy).await.unwrap();
            println!("{} easy songs for {q:?}", some.len());
            assert!(!some.is_empty() && some.iter().all(|r| r.summary.contains(" · Easy")), "{q:?}");
        }
        let id = top[0].id.clone();
        assert_eq!(search(&page_url(&id), &[]).await.unwrap()[0].id, id);
        let song = song(&id).await.unwrap();
        println!("{} {} {}", song.folder, song.version, song.url);
        let tmp = tempfile::tempdir().unwrap();
        let zip = tmp.path().join("song.zip");
        crate::platforms::download(&song.url, &zip).await.unwrap();
        crate::service::unpack(&zip, &tmp.path().join("song")).unwrap();
        let has_info = std::fs::read_dir(tmp.path().join("song")).unwrap().flatten().any(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case("info.dat"));
        assert!(has_info, "the song's files are at the top of the zip");
    }
}
