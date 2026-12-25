//! Your own artwork for a game: its icon, hero image (the banner) and logo, from your own
//! picture or from SteamGridDB.
//!
//! The pictures are kept in the app's data folder (`art\<game>-<slot>-<hash>.<ext>`), and
//! which one a game uses in state.json. A new picture always gets a new name, so a sync never
//! has to work out which of two files with one name is right: the newest choice wins.

use std::collections::BTreeMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};

use image::imageops::FilterType;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::state::State;

pub const SLOTS: [&str; 3] = ["icon", "hero", "logo"];
/// The biggest picture taken, from disk or from SteamGridDB.
pub const MAX_BYTES: usize = 20 * 1024 * 1024;
/// The biggest picture kept as it is instead of being resized (WebP and animated ones).
const MAX_RAW: usize = 8 * 1024 * 1024;

/// The picture chosen for one slot. An empty file means "back to the usual one", kept so that
/// choice reaches other PCs too.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pick {
    pub file: String,
    /// When it was chosen (seconds since 1970), so the newest wins when syncing.
    pub updated: u64,
}

/// Slot to pick, for one game.
pub type Picks = BTreeMap<String, Pick>;
/// Game key to picks: `.modnip\artwork.json` in the backup folder.
pub type Index = BTreeMap<String, Picks>;

pub fn slot_ok(slot: &str) -> bool {
    SLOTS.contains(&slot)
}

/// Names Modnip makes: nothing that could point outside the artwork folder, since the index
/// can come from a shared backup folder.
pub fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 160
        && !name.starts_with('.')
        && !name.contains("..")
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

pub fn mime(file: &str) -> &'static str {
    match file.rsplit('.').next().unwrap_or("") {
        "jpg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => "image/png",
    }
}

/// Get a picture ready to keep: its bytes and extension.
fn prepare(slot: &str, bytes: &[u8]) -> Result<(Vec<u8>, &'static str), String> {
    if bytes.len() > MAX_BYTES {
        return Err("That picture is too big: choose one under 20 MB.".into());
    }
    let webp = bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP";
    let gif = bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a");
    if webp || gif {
        if slot == "icon" {
            return Err("Icons are made into pixel art, which needs a PNG, JPG or ICO picture.".into());
        }
        if bytes.len() > MAX_RAW {
            return Err("That picture is too big: keep WebP and GIF ones under 8 MB.".into());
        }
        return Ok((bytes.to_vec(), if webp { "webp" } else { "gif" }));
    }
    let bad = |_| "That isn't a picture Modnip can use. Choose a PNG, JPG, WebP or GIF (or ICO, for icons).".to_string();
    let img = image::load_from_memory(bytes).map_err(bad)?;
    let (w, h) = match slot {
        "icon" => (256, 256),
        "hero" => (1920, 1920),
        _ => (800, 400),
    };
    let img = if img.width() > w || img.height() > h { img.resize(w, h, FilterType::Lanczos3) } else { img };
    let mut out = io::Cursor::new(Vec::new());
    // Heroes fill the banner, so see-through parts don't matter unless there are some.
    let opaque = slot == "hero" && (!img.color().has_alpha() || img.to_rgba8().pixels().all(|p| p[3] == 255));
    if opaque {
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90).encode_image(&img.to_rgb8()).map_err(|e| e.to_string())?;
        Ok((out.into_inner(), "jpg"))
    } else {
        image::DynamicImage::ImageRgba8(img.to_rgba8()).write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
        Ok((out.into_inner(), "png"))
    }
}

/// Save a picture in the artwork folder; returns its file name.
pub fn store(dir: &Path, key: &str, slot: &str, bytes: &[u8]) -> Result<String, String> {
    if !slot_ok(slot) {
        return Err("Unknown kind of artwork.".into());
    }
    let (data, ext) = prepare(slot, bytes)?;
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut hash);
    let key: String = key.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let name = format!("{key}-{slot}-{:016x}.{ext}", hash.finish());
    if !safe_name(&name) {
        return Err("That game's artwork can't be saved.".into());
    }
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    write_whole(&dir.join(&name), &data).map_err(|e| format!("Couldn't save the picture: {e}"))?;
    Ok(name)
}

/// Write to a temporary name first, so a half-written picture is never used.
fn write_whole(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data)?;
    fs::rename(tmp, path)
}

/// Use `file` for a slot ("" for the usual picture), and remove the picture it replaces.
pub fn choose(state: &mut State, dir: &Path, key: &str, slot: &str, file: String, now: u64) {
    let art = &mut state.game(key).art;
    let old = art.get(slot).cloned().unwrap_or_default();
    // Always later than the last choice, even on a PC whose clock is behind.
    art.insert(slot.into(), Pick { file, updated: now.max(old.updated + 1) });
    tidy(state, dir, &old.file);
}

/// Remove a picture no game uses any more.
fn tidy(state: &State, dir: &Path, file: &str) {
    let used = state.games.values().flat_map(|g| g.art.values()).any(|p| p.file == file);
    if safe_name(file) && !used {
        let _ = fs::remove_file(dir.join(file));
    }
}

/// The pictures in use for a game, by slot, leaving out any whose file is missing.
pub fn in_use(state: &State, dir: &Path, key: &str) -> BTreeMap<String, String> {
    state
        .game_ref(key)
        .map(|g| {
            g.art
                .iter()
                .filter(|(slot, p)| slot_ok(slot) && safe_name(&p.file) && dir.join(&p.file).is_file())
                .map(|(slot, p)| (slot.clone(), p.file.clone()))
                .collect()
        })
        .unwrap_or_default()
}

// Backup folder

fn local_index(state: &State) -> Index {
    state.games.iter().filter(|(_, g)| !g.art.is_empty()).map(|(k, g)| (k.clone(), g.art.clone())).collect()
}

/// The index in the backup folder, without anything that isn't a pick Modnip could have made.
fn read_index(path: &Path) -> Index {
    let mut index: Index = fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    for picks in index.values_mut() {
        picks.retain(|slot, p| slot_ok(slot) && (p.file.is_empty() || safe_name(&p.file)));
    }
    index
}

/// Picks in `from` that are newer than the ones in `than`.
fn newer(from: &Index, than: &Index) -> Vec<(String, String, Pick)> {
    from.iter()
        .flat_map(|(key, picks)| picks.iter().map(move |(slot, p)| (key, slot, p)))
        .filter(|(key, slot, p)| than.get(*key).and_then(|g| g.get(*slot)).is_none_or(|o| p.updated > o.updated))
        .map(|(key, slot, p)| (key.clone(), slot.clone(), p.clone()))
        .collect()
}

/// How many choices are newer in the backup folder, and how many are newer here.
pub fn waiting(state: &State, meta: &Path) -> (usize, usize) {
    let (here, there) = (local_index(state), read_index(&index_path(meta)));
    (newer(&there, &here).len(), newer(&here, &there).len())
}

pub fn index_path(meta: &Path) -> PathBuf {
    meta.join("artwork.json")
}

fn copy_missing(name: &str, from: &Path, to: &Path) -> io::Result<bool> {
    if to.join(name).is_file() {
        return Ok(false);
    }
    fs::create_dir_all(to)?;
    let tmp = to.join(format!("{name}.tmp"));
    fs::copy(from.join(name), &tmp)?;
    fs::rename(tmp, to.join(name))?;
    Ok(true)
}

#[derive(Debug, Default)]
pub struct Synced {
    pub copied: usize,
    /// Newer choices from the backup folder whose pictures are now on this PC.
    pub came_in: Vec<(String, String, Pick)>,
    pub errors: Vec<String>,
}

/// Copy the pictures in use both ways and write the newest choices to the backup folder.
/// `came_in` still has to be put into the saved settings with `adopt`.
pub fn sync(state: &State, dir: &Path, meta: &Path) -> Synced {
    let remote_dir = meta.join("art");
    let (here, mut there) = (local_index(state), read_index(&index_path(meta)));
    let mut out = Synced::default();
    let mut copy = |name: &str, from: &Path, to: &Path, errors: &mut Vec<String>| match copy_missing(name, from, to) {
        Ok(copied) => {
            out.copied += copied as usize;
            true
        }
        Err(e) => {
            errors.push(format!("Artwork {name}: {e}"));
            false
        }
    };
    let mut errors = Vec::new();
    for (key, slot, pick) in newer(&there, &here) {
        if pick.file.is_empty() || copy(&pick.file, &remote_dir, dir, &mut errors) {
            out.came_in.push((key, slot, pick));
        }
    }
    let mut changed = false;
    for (key, slot, pick) in newer(&here, &there) {
        // A choice only goes to the backup folder once its picture is there.
        if pick.file.is_empty() || copy(&pick.file, dir, &remote_dir, &mut errors) {
            there.entry(key).or_default().insert(slot, pick);
            changed = true;
        }
    }
    if changed {
        let written = serde_json::to_vec_pretty(&there)
            .map_err(io::Error::from)
            .and_then(|json| fs::create_dir_all(meta).and_then(|_| write_whole(&index_path(meta), &json)));
        if let Err(e) = written {
            errors.push(format!("Artwork: {e}"));
        }
    }
    out.errors = errors;
    out
}

/// Use the choices that came in, unless a newer one was made here meanwhile.
pub fn adopt(state: &mut State, dir: &Path, came_in: Vec<(String, String, Pick)>) {
    for (key, slot, pick) in came_in {
        let art = &mut state.game(&key).art;
        let old = art.get(&slot).cloned().unwrap_or_default();
        if pick.updated > old.updated {
            art.insert(slot, pick);
            tidy(state, dir, &old.file);
        }
    }
}

// SteamGridDB (https://www.steamgriddb.com/api/v2), with the user's own key

const API: &str = "https://www.steamgriddb.com/api/v2";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GridGame {
    pub id: u64,
    pub name: String,
    /// The year it came out, to tell games with one name apart.
    pub year: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GridImage {
    pub url: String,
    pub thumb: String,
    pub width: u64,
    pub height: u64,
    pub author: String,
}

#[derive(Debug, Default, Serialize)]
pub struct GridImages {
    pub items: Vec<GridImage>,
    /// There's another page after this one.
    pub more: bool,
}

/// Only SteamGridDB's own servers.
pub fn from_steamgriddb(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| {
        u.scheme() == "https" && u.host_str().is_some_and(|h| h == "steamgriddb.com" || h.ends_with(".steamgriddb.com"))
    })
}

/// GET from the API. None when SteamGridDB doesn't have it (404).
async fn api(url: reqwest::Url, key: &str) -> Result<Option<Value>, String> {
    let resp = crate::platforms::client().get(url).bearer_auth(key).send().await
        .map_err(|_| "SteamGridDB couldn't be reached. Check your connection and try again.".to_string())?;
    match resp.status().as_u16() {
        200..=299 => resp.json().await.map(Some).map_err(|_| "SteamGridDB sent something Modnip couldn't read.".into()),
        404 => Ok(None),
        401 | 403 => Err("SteamGridDB didn't accept your API key. Check it in Settings → Mod sites.".into()),
        429 => Err("SteamGridDB is getting too many requests. Wait a minute and try again.".into()),
        code => Err(format!("SteamGridDB had a problem (error {code}). Try again later.")),
    }
}

fn search_url(query: &str) -> reqwest::Url {
    let mut url = reqwest::Url::parse(API).unwrap();
    url.path_segments_mut().unwrap().extend(["search", "autocomplete", query]);
    url
}

pub async fn search(query: &str, key: &str) -> Result<Vec<GridGame>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    Ok(api(search_url(query), key).await?.map(|v| read_games(&v)).unwrap_or_default())
}

pub async fn validate(key: &str) -> Result<(), String> {
    api(search_url("portal"), key).await.map(|_| ()).map_err(|e| {
        if e.contains("didn't accept") { "SteamGridDB didn't accept that key.".into() } else { e }
    })
}

/// SteamGridDB's entry for a Steam game.
pub async fn steam_game(appid: u32, key: &str) -> Result<Option<GridGame>, String> {
    let url = reqwest::Url::parse(&format!("{API}/games/steam/{appid}")).unwrap();
    Ok(api(url, key).await?.and_then(|v| read_game(&v["data"])))
}

fn read_game(v: &Value) -> Option<GridGame> {
    // Seconds since 1970, to a year: close enough for telling games apart.
    let year = v["release_date"].as_i64().map(|t| 1970 + t.div_euclid(31_556_952));
    Some(GridGame { id: v["id"].as_u64()?, name: v["name"].as_str()?.to_string(), year })
}

fn read_games(v: &Value) -> Vec<GridGame> {
    v["data"].as_array().into_iter().flatten().filter_map(read_game).collect()
}

fn images_url(slot: &str, game: u64, page: u32) -> reqwest::Url {
    let (path, mimes) = match slot {
        "icon" => ("icons", "image/png,image/vnd.microsoft.icon"),
        "hero" => ("heroes", "image/png,image/jpeg,image/webp"),
        _ => ("logos", "image/png,image/webp"),
    };
    let mut url = reqwest::Url::parse(&format!("{API}/{path}/game/{game}")).unwrap();
    url.query_pairs_mut()
        .append_pair("types", "static")
        .append_pair("mimes", mimes)
        .append_pair("nsfw", "false")
        .append_pair("epilepsy", "false")
        .append_pair("page", &page.to_string());
    url
}

fn read_images(v: &Value) -> GridImages {
    let list = v["data"].as_array();
    let items = list
        .into_iter()
        .flatten()
        .filter(|i| i["nsfw"].as_bool() != Some(true))
        .filter_map(|i| {
            let url = i["url"].as_str().filter(|u| from_steamgriddb(u))?;
            Some(GridImage {
                url: url.into(),
                thumb: i["thumb"].as_str().filter(|u| from_steamgriddb(u)).unwrap_or(url).into(),
                width: i["width"].as_u64().unwrap_or(0),
                height: i["height"].as_u64().unwrap_or(0),
                author: i["author"]["name"].as_str().unwrap_or("").into(),
            })
        })
        .collect();
    let (page, limit) = (v["page"].as_u64().unwrap_or(0), v["limit"].as_u64().unwrap_or(0));
    GridImages { items, more: v["total"].as_u64().is_some_and(|t| limit > 0 && (page + 1) * limit < t) }
}

pub async fn images(slot: &str, game: u64, page: u32, key: &str) -> Result<GridImages, String> {
    if !slot_ok(slot) {
        return Err("Unknown kind of artwork.".into());
    }
    Ok(api(images_url(slot, game, page), key).await?.map(|v| read_images(&v)).unwrap_or_default())
}

/// Download one picture from SteamGridDB's servers.
pub async fn download(url: &str) -> Result<Vec<u8>, String> {
    if !from_steamgriddb(url) {
        return Err("That picture isn't on SteamGridDB.".into());
    }
    let failed = |_| "The picture didn't download. Check your connection and try again.".to_string();
    let mut resp = crate::platforms::client().get(url).send().await.and_then(|r| r.error_for_status()).map_err(failed)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(failed)? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > MAX_BYTES {
            return Err("That picture is too big: choose one under 20 MB.".into());
        }
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32, alpha: u8) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([200, 40, 90, alpha]));
        let mut out = io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    struct Pc {
        _tmp: tempfile::TempDir,
        state: State,
        dir: PathBuf,
    }

    fn pc() -> Pc {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("art");
        Pc { _tmp: tmp, state: State::default(), dir }
    }

    fn pick(pc: &mut Pc, slot: &str, bytes: &[u8], now: u64) -> String {
        let file = store(&pc.dir, "stardew", slot, bytes).unwrap();
        choose(&mut pc.state, &pc.dir, "stardew", slot, file.clone(), now);
        file
    }

    fn sync_pc(pc: &mut Pc, meta: &Path) -> usize {
        let r = sync(&pc.state, &pc.dir, meta);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        adopt(&mut pc.state, &pc.dir, r.came_in);
        r.copied
    }

    #[test]
    fn pictures_are_resized_and_kept_in_a_fitting_format() {
        let pc = pc();
        let hero = store(&pc.dir, "stardew", "hero", &png(3840, 1240, 255)).unwrap();
        assert!(hero.ends_with(".jpg"));
        assert_eq!(image::open(pc.dir.join(&hero)).unwrap().width(), 1920);
        let logo = store(&pc.dir, "stardew", "logo", &png(1600, 400, 120)).unwrap();
        assert!(logo.ends_with(".png"));
        assert_eq!(image::open(pc.dir.join(&logo)).unwrap().width(), 800);
        let icon = store(&pc.dir, "stardew", "icon", &png(64, 64, 255)).unwrap();
        assert_eq!(image::open(pc.dir.join(&icon)).unwrap().width(), 64, "small pictures aren't blown up");
        assert!(store(&pc.dir, "stardew", "hero", b"not a picture").is_err());
        assert!(store(&pc.dir, "stardew", "icon", b"RIFF0000WEBPVP8 ").is_err());
        assert!(store(&pc.dir, "stardew", "cover", &png(8, 8, 255)).is_err());
    }

    #[test]
    fn choosing_again_removes_the_old_picture() {
        let mut pc = pc();
        let first = pick(&mut pc, "hero", &png(20, 10, 255), 5);
        let second = pick(&mut pc, "hero", &png(30, 10, 255), 5);
        assert!(!pc.dir.join(first).exists());
        assert_eq!(in_use(&pc.state, &pc.dir, "stardew")["hero"], second);
        assert_eq!(pc.state.games["stardew"].art["hero"].updated, 6, "always later than the last choice");
        // The same picture again keeps its file.
        assert_eq!(pick(&mut pc, "hero", &png(30, 10, 255), 9), second);
        assert!(pc.dir.join(&second).exists());
        choose(&mut pc.state, &pc.dir, "stardew", "hero", String::new(), 10);
        assert!(!pc.dir.join(second).exists());
        assert!(in_use(&pc.state, &pc.dir, "stardew").is_empty());
    }

    #[test]
    fn changes_and_resets_reach_another_pc() {
        let backup = tempfile::tempdir().unwrap();
        let meta = backup.path().join(".modnip");
        let (mut a, mut b) = (pc(), pc());
        let first = pick(&mut a, "hero", &png(20, 10, 255), 10);
        assert_eq!(waiting(&a.state, &meta), (0, 1));
        assert_eq!(sync_pc(&mut a, &meta), 1);
        assert_eq!(waiting(&b.state, &meta), (1, 0));
        assert_eq!(sync_pc(&mut b, &meta), 1);
        assert_eq!(in_use(&b.state, &b.dir, "stardew")["hero"], first);

        // A newer choice on the second PC replaces the first one's.
        let second = pick(&mut b, "hero", &png(40, 10, 255), 20);
        sync_pc(&mut b, &meta);
        sync_pc(&mut a, &meta);
        assert_eq!(in_use(&a.state, &a.dir, "stardew")["hero"], second);
        assert!(!a.dir.join(first).exists());

        // Going back to the usual picture syncs too, and nothing is left to do after.
        choose(&mut a.state, &a.dir, "stardew", "hero", String::new(), 30);
        sync_pc(&mut a, &meta);
        sync_pc(&mut b, &meta);
        assert!(in_use(&b.state, &b.dir, "stardew").is_empty());
        assert_eq!((waiting(&a.state, &meta), waiting(&b.state, &meta)), ((0, 0), (0, 0)));
        assert_eq!(sync_pc(&mut a, &meta), 0);
    }

    #[test]
    fn a_missing_picture_is_reported_and_not_used() {
        let backup = tempfile::tempdir().unwrap();
        let mut a = pc();
        fs::write(index_path(backup.path()), r#"{"stardew":{"hero":{"file":"gone.jpg","updated":5},"logo":{"file":"..\\..\\state.json","updated":5},"icon":{"file":"../x.png","updated":5}}}"#).unwrap();
        let r = sync(&a.state, &a.dir, backup.path());
        assert_eq!(r.errors.len(), 1, "names that point elsewhere are ignored: {:?}", r.errors);
        assert!(r.came_in.is_empty());
        adopt(&mut a.state, &a.dir, r.came_in);
        assert!(in_use(&a.state, &a.dir, "stardew").is_empty());
    }

    #[test]
    fn reads_steamgriddb_answers() {
        let v = serde_json::json!({ "success": true, "page": 0, "total": 60, "limit": 50, "data": [
            { "url": "https://cdn2.steamgriddb.com/hero/a.png", "thumb": "https://cdn2.steamgriddb.com/hero_thumb/a.jpg", "width": 1920, "height": 620, "author": { "name": "Someone" } },
            { "url": "https://example.com/b.png", "thumb": "https://example.com/b.png" },
            { "url": "https://cdn2.steamgriddb.com/hero/c.png", "nsfw": true },
        ]});
        let r = read_images(&v);
        assert!(r.more);
        assert_eq!(r.items.len(), 1);
        assert_eq!((r.items[0].author.as_str(), r.items[0].width), ("Someone", 1920));
        let games = read_games(&serde_json::json!({ "data": [{ "id": 2254, "name": "Half-Life 2", "release_date": 1100592000 }, { "id": 1, "name": "No date" }] }));
        assert_eq!((games[0].year, games[1].year), (Some(2004), None));
        assert_eq!(search_url("Half-Life 2/3?").as_str(), "https://www.steamgriddb.com/api/v2/search/autocomplete/Half-Life%202%2F3%3F");
        assert!(images_url("hero", 7, 1).as_str().starts_with("https://www.steamgriddb.com/api/v2/heroes/game/7?types=static&"));
        assert!(!from_steamgriddb("https://steamgriddb.com.example.com/a.png") && !from_steamgriddb("http://cdn2.steamgriddb.com/a.png"));
    }
}
