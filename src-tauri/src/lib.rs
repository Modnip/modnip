// Some helpers (Battle.net, Halo, Windows APIs) are only used on Windows.
#![cfg_attr(not(windows), allow(dead_code, unused_mut))]

mod account;
mod applog;
mod artwork;
mod battlenet;
mod bg3;
mod fileinfo;
mod access;
mod flres;
mod flscript;
mod freelancer;
mod games;
mod halo;
mod hogwarts;
mod icons;
mod import;
mod pixel;
mod othermgr;
mod creator;
mod downloads;
mod share;
#[cfg(target_os = "linux")]
mod xdg;
mod desktop;
mod discord;
mod railroader;
mod running;
mod winstate;
mod netshare;
mod keys;
mod linker;
mod mcinstances;
mod mcvr;
mod minecraft;
mod beatsaver;
mod community;
mod loaders;
mod local;
mod modinfo;
mod nxm;
mod platforms;
mod service;
mod peer;
mod session;
mod session_app;
mod state;
mod steam;
mod sync;
mod vdf;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use tauri::State as TauriState;
use tauri_plugin_opener::OpenerExt;

use games::Source;
use service::{GameDetail, GameStatus};
use state::State;

struct AppState {
    path: PathBuf,
    keys_path: PathBuf,
    data: Mutex<State>,
    keys: Mutex<keys::Keys>,
    /// Cached from the last key check, so searches know whether downloads are allowed.
    nexus_premium: Mutex<bool>,
    /// A backup-folder sync is running.
    syncing: std::sync::atomic::AtomicBool,
    /// An nxm:// link Modnip was started with, until the window picks it up.
    pending_link: Mutex<Option<String>>,
    /// A downloaded app update waiting to be installed.
    pending_update: Mutex<Option<(tauri_plugin_updater::Update, Vec<u8>)>>,
}

type CmdResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn game_or_err(key: &str) -> CmdResult<&'static games::Game> {
    games::by_key(key).ok_or_else(|| format!("Unknown game: {key}"))
}

fn current_status(key: &str, data: &State) -> CmdResult<GameStatus> {
    Ok(service::status_for(game_or_err(key)?, data, &steam::find_installed()))
}

fn save(app: &AppState, data: &State) -> CmdResult<()> {
    state::save(data, &app.path).map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Changed {
    detail: GameDetail,
    warnings: Vec<String>,
    /// Good news to show, like other mods installed because this one needs them.
    notes: Vec<String>,
}

/// Apply links if the game is installed, save, and return the new detail.
fn finish(app: &AppState, data: &mut State, key: &str, mut warnings: Vec<String>) -> CmdResult<Changed> {
    if minecraft::is_minecraft(key) && mcinstances::settle(data) {
        warnings.push("Your Minecraft instance is gone, so Modnip switched to another.".into());
    }
    let status = current_status(key, data)?;
    if status.found {
        match service::apply(data, &status) {
            Ok(more) => warnings.extend(more),
            // Keep what was added or changed: it goes in the game once Windows allows it.
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && !status.target_writable => {
                applog::error("mods folder", &e.to_string());
                warnings.push("Windows blocked the change to this game's folder. Use \"Allow Modnip to write here\" on the Installed tab.".into());
            }
            Err(e) => return Err(err(e)),
        }
    }
    save(app, data)?;
    Ok(Changed { detail: service::detail(data, key), warnings, notes: Vec::new() })
}

// Games and mods

#[tauri::command]
fn get_games(app: TauriState<AppState>) -> Vec<GameStatus> {
    let mut data = app.data.lock().unwrap();
    if mcinstances::settle(&mut data) {
        let _ = save(&app, &data);
    }
    service::detect_games(&data, &steam::find_installed())
}

#[tauri::command]
fn get_detail(key: String, app: TauriState<AppState>) -> GameDetail {
    service::detail(&app.data.lock().unwrap(), &key)
}

/// Turn a mod on or off; it's linked or unlinked straight away when the game is installed.
#[tauri::command]
fn set_mod_enabled(key: String, name: String, enabled: bool, app: TauriState<AppState>) -> CmdResult<Changed> {
    let mut data = app.data.lock().unwrap();
    service::set_enabled(&mut data, &key, &name, enabled);
    finish(&app, &mut data, &key, Vec::new())
}

/// Turn all of a game's mods on or off at once.
#[tauri::command]
fn set_all_mods_enabled(key: String, enabled: bool, app: TauriState<AppState>) -> CmdResult<Changed> {
    let mut data = app.data.lock().unwrap();
    service::set_all_enabled(&mut data, &key, enabled);
    finish(&app, &mut data, &key, Vec::new())
}

#[tauri::command]
fn add_mod(key: String, path: String, app: TauriState<AppState>) -> CmdResult<String> {
    game_or_err(&key)?;
    let data = app.data.lock().unwrap();
    let path = Path::new(&path);
    let is_archive = service::can_add(&key, path);
    if path.is_file() && !is_archive {
        return Err("Modnip can only add .zip and .7z files. Unpack it first, then add the folder.".into());
    }
    if is_archive { service::add_mod_zip(&data, &key, path, None) } else { service::add_mod_folder(&data, &key, path) }
        .map_err(err)
}

#[tauri::command]
fn remove_mod(key: String, name: String, app: TauriState<AppState>) -> CmdResult<Changed> {
    let mut data = app.data.lock().unwrap();
    service::remove_mod(&mut data, &key, &name).map_err(err)?;
    note_removed(&mut data, &key, &name);
    finish(&app, &mut data, &key, Vec::new())
}

/// With a backup folder, remember that a mod was removed, so a copy there doesn't come back by itself.
fn note_removed(data: &mut State, key: &str, name: &str) {
    if data.sync_dir.is_empty() { return; }
    let removed = &mut data.game(key).removed;
    if !removed.iter().any(|n| n == name) { removed.push(name.into()); }
}

/// Sidebar icons by game key: the .exe's icon for installed games (as a data URL),
/// else Steam's community icon. An icon you chose comes first, unless `usual` asks for the
/// game's own (for loadouts you share, since your artwork stays yours).
#[tauri::command]
async fn get_icons(usual: Option<bool>, app: TauriState<'_, AppState>) -> CmdResult<std::collections::HashMap<String, String>> {
    let statuses = {
        let data = app.data.lock().unwrap();
        service::detect_games(&data, &steam::find_installed())
    };
    let usual = usual.unwrap_or(false);
    let cache = state::app_dir().join("icons");
    // Steam's icon for games that aren't installed, saved so it's only downloaded once.
    let need: Vec<(String, u32)> = statuses
        .iter()
        .filter(|s| s.install_dir.is_none() || icons::find_exe(Path::new(s.install_dir.as_deref().unwrap_or("")), &s.name).is_none())
        .filter(|s| !cache.join(format!("{}-steam.jpg", s.key)).exists())
        .filter_map(|s| Some((s.key.clone(), s.steam_appid?)))
        .collect();
    if !need.is_empty() {
        let urls = icons::steam_icon_urls(&need.iter().map(|(_, id)| *id).collect::<Vec<_>>()).await;
        let _ = std::fs::create_dir_all(&cache);
        for (key, id) in need {
            if let Some(bytes) = match urls.get(&id) {
                Some(url) => icons::download(url).await,
                None => None,
            } {
                let _ = std::fs::write(cache.join(format!("{key}-steam.jpg")), bytes);
            }
        }
    }
    let games: Vec<(String, Option<String>, String, Option<String>)> = statuses
        .iter()
        .map(|s| (s.key.clone(), s.install_dir.clone(), s.name.clone(), s.art.get("icon").filter(|_| !usual).cloned()))
        .collect();
    let icons = tauri::async_runtime::spawn_blocking(move || {
        games
            .into_iter()
            .filter_map(|(key, dir, name, own)| {
                let own = own.and_then(|f| std::fs::read(sync::art_dir().join(f)).ok());
                let source = if own.is_some() {
                    own
                } else if key.starts_with("wow-") {
                    Some(WOW_ICON.to_vec())
                } else if minecraft::is_minecraft(&key) {
                    Some(MINECRAFT_ICON.to_vec())
                } else {
                    dir.and_then(|d| icons::cached_exe_icon(&cache, &key, Path::new(&d), &name))
                        .or_else(|| std::fs::read(cache.join(format!("{key}-steam.jpg"))).ok())
                }?;
                Some((key, icons::data_url(&pixel::pixelate(&source)?)))
            })
            .collect::<std::collections::HashMap<_, _>>()
    })
    .await
    .map_err(err)?;
    Ok(icons)
}

/// Blizzard's World of Warcraft icon, used for both WoW games.
const WOW_ICON: &[u8] = include_bytes!("../../public/art/wow-retail-icon.png");

/// Modnip's own pixel pickaxe for Minecraft, which has no program icon to use.
const MINECRAFT_ICON: &[u8] = include_bytes!("../../public/art/minecraft-icon.png");

/// Remove several mods at once.
#[tauri::command]
fn remove_mods(key: String, names: Vec<String>, app: TauriState<AppState>) -> CmdResult<Changed> {
    let mut data = app.data.lock().unwrap();
    let mut warnings = Vec::new();
    for name in &names {
        if let Err(e) = service::remove_mod(&mut data, &key, name) {
            warnings.push(format!("Couldn't remove {name}: {e}"));
        } else {
            note_removed(&mut data, &key, name);
        }
    }
    finish(&app, &mut data, &key, warnings)
}

#[tauri::command]
fn set_install_folder(key: String, path: String, app: TauriState<AppState>) -> CmdResult<()> {
    let mut data = app.data.lock().unwrap();
    if minecraft::is_minecraft(&key) {
        mcinstances::switch_place(&mut data, &path, "", None, minecraft::find_minecraft().as_deref());
    } else {
        data.game(&key).install_dir = path;
    }
    finish(&app, &mut data, &key, Vec::new()).map(|_| ())
}

#[tauri::command]
fn set_mods_folder(key: String, path: Option<String>, app: TauriState<AppState>) -> CmdResult<Changed> {
    let mut data = app.data.lock().unwrap();
    let status = current_status(&key, &data)?;
    let new_dir = path.map(PathBuf::from).unwrap_or_else(|| data.default_dir(&key));
    service::move_mods_dir(&mut data, &status, &new_dir).map_err(err)?;
    finish(&app, &mut data, &key, Vec::new())
}

#[tauri::command]
fn open_mods_folder(key: String, app_handle: tauri::AppHandle, app: TauriState<AppState>) -> CmdResult<()> {
    let folder = app.data.lock().unwrap().central_dir(&key);
    std::fs::create_dir_all(&folder).map_err(err)?;
    app_handle.opener().open_path(folder.to_string_lossy(), None::<&str>).map_err(err)
}

/// Open one mod's own folder.
#[tauri::command]
fn open_mod_folder(key: String, name: String, app_handle: tauri::AppHandle, app: TauriState<AppState>) -> CmdResult<()> {
    if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
        return Err("Unknown mod.".into());
    }
    let folder = app.data.lock().unwrap().central_dir(&key).join(&name);
    if !folder.is_dir() {
        return Err("That mod's folder is gone.".into());
    }
    app_handle.opener().open_path(folder.to_string_lossy(), None::<&str>).map_err(err)
}

/// Open the game's own install folder (to put a loader in by hand).
#[tauri::command]
fn open_game_folder(key: String, app_handle: tauri::AppHandle, app: TauriState<AppState>) -> CmdResult<()> {
    let status = current_status(&key, &app.data.lock().unwrap())?;
    let dir = status.install_dir.ok_or("The game isn't installed.")?;
    app_handle.opener().open_path(dir, None::<&str>).map_err(err)
}

/// Open the game's mod site, the loader's site or its store page, or launch it through Steam.
#[tauri::command]
fn open_link(key: String, kind: String, app_handle: tauri::AppHandle, app: TauriState<AppState>) -> CmdResult<()> {
    let game = game_or_err(&key)?;
    if kind == "flmm" {
        let status = current_status(&key, &app.data.lock().unwrap())?;
        let exe = service::flmm_exe_for(&app.data.lock().unwrap(), status.install_dir.as_deref().map(Path::new))
            .ok_or("Freelancer Mod Manager wasn't found.")?;
        let folder = exe.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        std::process::Command::new(&exe).current_dir(folder).spawn().map_err(|e| format!("Couldn't open Freelancer Mod Manager: {e}"))?;
        return Ok(());
    }
    if kind == "play" && bg3::is_bg3(&key) {
        // Changes made while the game ran go in now, and mods the game dropped from its list go back.
        let mut data = app.data.lock().unwrap();
        if let Err(e) = finish(&app, &mut data, &key, Vec::new()) {
            applog::error("bg3", &format!("couldn't put the mods in place before starting: {e}"));
        }
    }
    let vr = match kind.as_str() { "play-vr" => Some(true), "play-flat" => Some(false), _ => None };
    if (kind == "play" || vr.is_some()) && minecraft::is_minecraft(&key) {
        let default = minecraft::find_minecraft();
        let dir = mcinstances::current_dir(&app.data.lock().unwrap(), default.as_deref());
        if let Some(on) = vr {
            mcvr::set_vr(dir.as_deref().ok_or("Minecraft's folder wasn't found.")?, on)?;
        }
        let found = mcinstances::find(&mcinstances::Roots::here());
        return mcinstances::current(&found, dir.as_deref()).map_or_else(minecraft::open_launcher, mcinstances::play);
    }
    if (kind == "play" || vr.is_some()) && game.steam_appid.is_none() && game.battlenet.is_none() {
        let exe = game.exe.ok_or("Modnip doesn't know this game's .exe. Set it in the game's settings.")?;
        let status = current_status(&key, &app.data.lock().unwrap())?;
        let dir = std::path::PathBuf::from(status.install_dir.ok_or("The game isn't installed.")?);
        if let Some(on) = vr {
            if running("halo.exe") {
                return Err("Close Halo first to switch between VR and the monitor.".into());
            }
            halo::set_vr(&dir, on).map_err(|e| format!("Couldn't switch HaloCEVR {}: {e}", if on { "on" } else { "off" }))?;
        }
        let exe = dir.join(exe);
        if !exe.is_file() || !exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
            return Err(format!("{} wasn't found.", exe.display()));
        }
        let folder = exe.parent().map(|p| p.to_path_buf()).unwrap_or(dir);
        let child = std::process::Command::new(&exe).current_dir(folder).spawn().map_err(|e| format!("Couldn't start the game: {e}"))?;
        if vr == Some(true) {
            halo::focus_when_ready(child.id());
        }
        return Ok(());
    }
    if vr == Some(true) && key == hogwarts::KEY {
        return hogwarts::play_vr(&hogwarts::vr_dir());
    }
    let url = match kind.as_str() {
        "mods" => game.mod_site.to_string(),
        site if site.starts_with("site:") => {
            let index: usize = site[5..].parse().map_err(err)?;
            games::mod_sites(game).get(index).map(|(_, url)| url.clone()).unwrap_or_default()
        }
        "loader" => game.loader.as_ref().map(|l| l.url.to_string()).unwrap_or_default(),
        "play" | "play-flat" => match (game.steam_appid, game.battlenet) {
            (Some(id), _) => format!("steam://rungameid/{id}"),
            (None, Some(product)) => battlenet::launch_uri(product),
            _ => String::new(),
        },
        "store" => match (game.steam_appid, games::store(game)) {
            (Some(id), _) => format!("https://store.steampowered.com/app/{id}"),
            (None, "Battle.net") => "https://shop.battle.net/".into(),
            (None, "Minecraft Launcher") => "https://www.minecraft.net/".into(),
            _ => String::new(),
        },
        _ => String::new(),
    };
    if url.is_empty() {
        return Err("There's no link for that.".into());
    }
    app_handle.opener().open_url(url, None::<&str>).map_err(err)
}

/// Install the game's mod loader (BepInEx) into its folder from Thunderstore.
/// These files stay when Modnip is uninstalled; the window says so first.
/// What HaloCEVR still needs: the checklist on Halo's page.
#[tauri::command]
fn halo_setup(key: String, app: TauriState<'_, AppState>) -> CmdResult<Vec<halo::Step>> {
    let status = current_status(&key, &app.data.lock().unwrap())?;
    let Some(dir) = status.install_dir else { return Ok(Vec::new()) };
    let cevr = status.loader.as_ref().and_then(|l| l.version.clone());
    let steamvr = steam::find_installed().contains_key(&halo::STEAMVR_APPID);
    Ok(halo::checklist(std::path::Path::new(&dir), cevr.as_deref(), steamvr))
}

/// What Railroader still needs for mods: the checklist on its page.
#[tauri::command]
fn railroader_setup(app: TauriState<'_, AppState>) -> CmdResult<Vec<halo::Step>> {
    let status = current_status(railroader::KEY, &app.data.lock().unwrap())?;
    let Some(dir) = status.install_dir else { return Ok(Vec::new()) };
    let dir = std::path::Path::new(&dir);
    let mods = status.target_dir.map(std::path::PathBuf::from).unwrap_or_else(|| dir.join("Mods"));
    Ok(railroader::checklist(dir, &mods))
}

/// Set Unity Mod Manager up in Railroader, from its author's download or a zip the user chose.
#[tauri::command]
async fn install_umm(zip: Option<String>, app: TauriState<'_, AppState>) -> CmdResult<String> {
    let status = current_status(railroader::KEY, &app.data.lock().unwrap())?;
    let dir = std::path::PathBuf::from(status.install_dir.ok_or("The game isn't installed.")?);
    let bytes = match zip {
        Some(path) => std::fs::read(&path).map_err(err)?,
        None => icons::download_large(railroader::UMM_ZIP).await
            .ok_or("Unity Mod Manager's download didn't finish. Try again, or get its zip from Nexus Mods and choose it here.")?,
    };
    tauri::async_runtime::spawn_blocking(move || {
        if running::game_running(&dir) {
            return Err("Railroader is running. Close it first.".to_string());
        }
        railroader::install_umm(&bytes, &dir)
    })
    .await
    .map_err(err)?
}

/// Download Chimera's newest release and install it next to halo.exe, set up for HaloCEVR.
/// When Chimera is already there, only its settings are fixed.
#[tauri::command]
async fn install_chimera(key: String, update: Option<bool>, app: TauriState<'_, AppState>) -> CmdResult<String> {
    let status = current_status(&key, &app.data.lock().unwrap())?;
    let dir = std::path::PathBuf::from(status.install_dir.ok_or("The game isn't installed.")?);
    if halo::chimera_ready(&dir).0 && !update.unwrap_or(false) {
        halo::set_up_chimera(&dir).map_err(err)?;
        return Ok("Chimera's settings are fixed for VR".into());
    }
    let (tag, url) = loaders::github_latest_asset(halo::CHIMERA_REPO, |n| n.ends_with(".7z") && !n.contains("windowsxp")).await?;
    let bytes = icons::download_large(&url).await.ok_or("The download didn't finish. Check your connection and try again.")?;
    let work = state::app_dir().join("downloads").join(format!("chimera-{}", std::process::id()));
    let shown = dir.clone();
    let count = tauri::async_runtime::spawn_blocking(move || {
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(work.join("files"))?;
        let archive = work.join("chimera.7z");
        std::fs::write(&archive, &bytes)?;
        let result = service::unpack(&archive, &work.join("files")).and_then(|_| halo::install_chimera(&work.join("files"), &dir));
        let _ = std::fs::remove_dir_all(&work);
        result
    })
    .await
    .map_err(err)?
    .map_err(|e| access::explain(e, &shown))?;
    Ok(format!("Chimera {tag} installed ({count} files)"))
}

/// What Hogwarts Legacy still needs for VR: the checklist on its page. Empty where its VR mod can't run.
#[tauri::command]
async fn hogwarts_vr_setup() -> CmdResult<Vec<halo::Step>> {
    if !cfg!(windows) {
        return Ok(Vec::new());
    }
    tauri::async_runtime::spawn_blocking(|| {
        let steamvr = steam::find_installed().contains_key(&halo::STEAMVR_APPID);
        hogwarts::checklist(&hogwarts::vr_dir(), hogwarts::openxr_runtime().as_deref(), steamvr)
    })
    .await
    .map_err(err)
}

/// Download the newest Hogwarts Legacy VR mod, with its launcher and UEVR, into Modnip's data folder.
#[tauri::command]
async fn install_hogwarts_vr() -> CmdResult<String> {
    let (tag, url) = loaders::github_latest_asset(hogwarts::REPO, hogwarts::is_launcher_zip).await?;
    let bytes = icons::download_within(&url, 900).await.ok_or("The download didn't finish. Check your connection and try again.")?;
    tauri::async_runtime::spawn_blocking(move || hogwarts::install(&bytes, &hogwarts::vr_dir())).await.map_err(err)?.map_err(err)?;
    Ok(format!("Hogwarts Legacy VR {tag} installed"))
}

/// A newer Hogwarts Legacy VR mod than the installed one, if there is one.
#[tauri::command]
async fn check_hogwarts_vr_update() -> CmdResult<Option<String>> {
    let Some(have) = hogwarts::version(&hogwarts::vr_dir()) else { return Ok(None) };
    let (latest, _) = loaders::github_latest_asset(hogwarts::REPO, hogwarts::is_launcher_zip).await?;
    Ok((version_key(&latest) > version_key(&have)).then_some(latest))
}

/// Whether a VR headset looks ready, checked just before Play in VR.
#[tauri::command]
async fn vr_headset() -> CmdResult<halo::Headset> {
    tauri::async_runtime::spawn_blocking(halo::headset).await.map_err(err)
}

/// A newer Chimera release than the one next to halo.exe, if there is one.
#[tauri::command]
async fn check_chimera_update(key: String, app: TauriState<'_, AppState>) -> CmdResult<Option<String>> {
    let status = current_status(&key, &app.data.lock().unwrap())?;
    let Some(dir) = status.install_dir else { return Ok(None) };
    let Some(have) = halo::chimera_version(std::path::Path::new(&dir)) else { return Ok(None) };
    let (latest, _) = loaders::github_latest_asset(halo::CHIMERA_REPO, |n| n.ends_with(".7z") && !n.contains("windowsxp")).await?;
    Ok((halo::chimera_build(&latest) > halo::chimera_build(&have)).then_some(latest))
}

/// Move Halo out of Program Files: copy it to `dest`, then (one admin prompt) point its
/// registry entry and shortcuts there and delete the old folder. Modnip's links move too.
#[tauri::command]
async fn move_game(key: String, dest: String, app: TauriState<'_, AppState>) -> CmdResult<Changed> {
    if key != "halo-ce" {
        return Err("Only Halo can be moved for now.".into());
    }
    let (from, skip) = {
        let data = app.data.lock().unwrap();
        let status = current_status(&key, &data)?;
        let from = std::path::PathBuf::from(status.install_dir.ok_or("The game isn't installed.")?);
        (from, data.game_ref(&key).map(|g| g.links.clone()).unwrap_or_default())
    };
    let to = std::path::PathBuf::from(dest.trim());
    if !to.is_absolute() || to.parent().is_none() {
        return Err("Choose a full folder path, like C:\\Games\\Halo.".into());
    }
    if access::protected(&to) {
        return Err("Choose a folder outside Program Files.".into());
    }
    if to.starts_with(&from) || from.starts_with(&to) {
        return Err("The new folder can't be inside the old one, or the other way round.".into());
    }
    if to.read_dir().is_ok_and(|mut d| d.next().is_some()) {
        return Err(format!("{} already has files in it. Choose an empty or new folder.", to.display()));
    }
    if !skip.is_empty() {
        return Err("Turn off all of Halo's mods first, then move it.".into());
    }
    if running("halo.exe") {
        return Err("Close Halo first.".into());
    }
    let (f, t) = (from.clone(), to.clone());
    let result = tauri::async_runtime::spawn_blocking(move || {
        halo::copy_game(&f, &t, &skip).map_err(|e| format!("Copying Halo failed: {e}"))?;
        halo::finish_move(&f, &t)
    })
    .await
    .map_err(err)?;
    let removed = match result {
        Ok(removed) => removed,
        Err(e) => {
            // Nothing was repointed, so the copy goes and Halo stays where it was.
            let _ = std::fs::remove_dir_all(&to);
            return Err(e);
        }
    };
    let mut data = app.data.lock().unwrap();
    data.game(&key).install_dir = to.to_string_lossy().into();
    let mut warnings = Vec::new();
    if !removed {
        warnings.push(format!("Halo moved, but some files in {} couldn't be deleted. Delete that folder yourself later.", from.display()));
    }
    finish(&app, &mut data, &key, warnings)
}

/// Whether a program with this .exe name is running.
fn running(exe: &str) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("tasklist")
            .args(["/FI", &format!("IMAGENAME eq {exe}"), "/NH"])
            .creation_flags(0x0800_0000)
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains(&exe.to_lowercase()))
    }
    #[cfg(not(windows))]
    { let _ = exe; false }
}

/// Download Bungie's 1.0.10 patch, check it's the exact file, and run it (one admin prompt).
/// The patch finds Halo itself and shows its own window; the file is deleted afterwards.
#[tauri::command]
async fn install_halo_patch(key: String, app: TauriState<'_, AppState>) -> CmdResult<String> {
    let status = current_status(&key, &app.data.lock().unwrap())?;
    let dir = std::path::PathBuf::from(status.install_dir.ok_or("The game isn't installed.")?);
    let bytes = icons::download_large(halo::PATCH_URL).await.ok_or("The download didn't finish. Check your connection and try again.")?;
    if halo::sha1_hex(&bytes) != halo::PATCH_SHA1 {
        return Err("The downloaded patch isn't the expected file, so Modnip didn't run it.".into());
    }
    let exe = state::app_dir().join("downloads").join("halopc-patch-1.0.10.exe");
    let run = exe.clone();
    tauri::async_runtime::spawn_blocking(move || {
        std::fs::create_dir_all(run.parent().unwrap()).map_err(err)?;
        std::fs::write(&run, &bytes).map_err(err)?;
        let result = halo::run_patch(&run);
        let _ = std::fs::remove_file(&run);
        result
    })
    .await
    .map_err(err)??;
    let _ = exe;
    let version = fileinfo::file_version(&dir.join("halo.exe")).unwrap_or_default();
    Ok(if version.starts_with("1.0.10") { "Halo is patched to 1.0.10".into() } else { "Patch closed. If Halo still shows the old version, run it again.".into() })
}

/// Ask Windows (one admin prompt) to let this account change the game's mods folder, when it's
/// in Program Files. Mods that are on get linked in afterwards.
#[tauri::command]
async fn allow_writing(key: String, app: TauriState<'_, AppState>) -> CmdResult<Changed> {
    let status = current_status(&key, &app.data.lock().unwrap())?;
    let dir = std::path::PathBuf::from(status.target_dir.ok_or("The game's mods folder wasn't found.")?);
    tauri::async_runtime::spawn_blocking(move || access::allow_writing(&dir)).await.map_err(err)??;
    let mut data = app.data.lock().unwrap();
    finish(&app, &mut data, &key, Vec::new())
}

/// Choose the folder a game loads mods from (None goes back to the one Modnip finds).
/// Existing links move to the new folder.
#[tauri::command]
fn set_mods_target(key: String, path: Option<String>, app: TauriState<'_, AppState>) -> CmdResult<Changed> {
    game_or_err(&key)?;
    let mut data = app.data.lock().unwrap();
    let chosen = match path.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => {
            let dir = std::path::PathBuf::from(p);
            if !dir.is_absolute() || dir.parent().is_none() {
                return Err("Choose a folder, not a whole drive.".into());
            }
            if !dir.is_dir() {
                return Err("That folder doesn't exist.".into());
            }
            if data.central_dir("x").parent().is_some_and(|root| dir.starts_with(root)) {
                return Err("That's Modnip's own folder. Choose the one the game loads mods from.".into());
            }
            dir.to_string_lossy().to_string()
        }
        None => String::new(),
    };
    if minecraft::is_minecraft(&key) {
        // Each folder Minecraft is played from keeps its own mods on.
        let dir = data.game(&key).install_dir.clone();
        mcinstances::switch_place(&mut data, &dir, &chosen, None, minecraft::find_minecraft().as_deref());
    } else {
        data.game(&key).mods_target = chosen;
    }
    finish(&app, &mut data, &key, Vec::new())
}

#[tauri::command]
async fn install_loader(key: String, app: TauriState<'_, AppState>) -> CmdResult<String> {
    let game = game_or_err(&key)?;
    let loader = game.loader.as_ref().ok_or("This game has no mod loader.")?;
    let status = current_status(&key, &app.data.lock().unwrap())?;
    let dir = status.install_dir.ok_or("The game isn't installed.")?;
    if let Some(repo) = loader.github {
        let (tag, url) = loaders::github_latest_zip(repo).await?;
        let bytes = icons::download_large(&url).await.ok_or("The download didn't finish. Check your connection and try again.")?;
        let target = std::path::PathBuf::from(&dir);
        if bg3::is_bg3(&key) {
            bg3::install_extender(&bytes, &target).map_err(|e| access::explain(e, &target))?;
            return Ok("1 file".into());
        }
        let count = tauri::async_runtime::spawn_blocking({
            let target = target.clone();
            move || loaders::install_zip(&bytes, &target)
        })
        .await
        .map_err(err)?
        .map_err(|e| access::explain(e, &target))?;
        if key == "halo-ce" {
            let _ = std::fs::remove_file(target.join(halo::VR_OFF_FILE));
        }
        let mut data = app.data.lock().unwrap();
        let size = std::fs::metadata(games::rel(&target, loader.version_file)).map(|m| m.len()).unwrap_or_default();
        let saved = data.game(&key);
        saved.loader_version = tag;
        saved.loader_size = size;
        finish(&app, &mut data, &key, Vec::new())?;
        return Ok(format!("{count} files"));
    }
    let pack = loader.pack.ok_or("Modnip can't install this game's loader.")?;
    let url = loaders::latest_download_url(pack).await?;
    let bytes = icons::download_large(&url).await.ok_or("The download didn't finish. Check your connection and try again.")?;
    let count = tauri::async_runtime::spawn_blocking(move || loaders::install_pack(&bytes, std::path::Path::new(&dir)))
        .await
        .map_err(err)?
        .map_err(err)?;
    let mut data = app.data.lock().unwrap();
    finish(&app, &mut data, &key, Vec::new())?;
    Ok(format!("{count} files"))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LoaderUpdate {
    latest: String,
}

/// A newer version of the game's loader (SMAPI, BepInEx, Unity Mod Manager), if there is one.
#[tauri::command]
async fn check_loader_update(key: String, app: TauriState<'_, AppState>) -> CmdResult<Option<LoaderUpdate>> {
    let game = game_or_err(&key)?;
    let Some(loader) = game.loader.as_ref() else { return Ok(None) };
    if bg3::is_bg3(&key) { return Ok(None); } // the Script Extender updates itself when the game starts
    let status = current_status(&key, &app.data.lock().unwrap())?;
    let Some(installed) = status.loader.and_then(|l| l.version) else { return Ok(None) };
    if installed == "installed" {
        // A loader whose files carry no version, installed by hand (like HaloCEVR): it's the
        // newest one if its main file matches the newest release's.
        let (Some(repo), Some(dir)) = (loader.github, status.install_dir) else { return Ok(None) };
        let (tag, url) = loaders::github_latest_zip(repo).await?;
        let bytes = icons::download_large(&url).await.ok_or("The download didn't finish.")?;
        let mut path = games::rel(std::path::Path::new(&dir), loader.version_file);
        if !path.exists() && key == "halo-ce" {
            path = std::path::Path::new(&dir).join(halo::VR_OFF_FILE);
        }
        let same = loaders::zip_entry(&bytes, loader.version_file).is_some_and(|b| std::fs::read(&path).is_ok_and(|have| have == b));
        if !same {
            return Ok(Some(LoaderUpdate { latest: tag }));
        }
        let mut data = app.data.lock().unwrap();
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or_default();
        let saved = data.game(&key);
        saved.loader_version = tag;
        saved.loader_size = size;
        save(&app, &data)?;
        return Ok(None);
    }
    let latest = loaders::latest_version(loader).await?;
    Ok(modinfo::is_newer(&latest, &installed).then_some(LoaderUpdate { latest }))
}

// Custom games

#[tauri::command]
fn add_custom_game(name: String, install_dir: String, mods_dir: String, exe: String, link_children: bool, app: TauriState<AppState>) -> CmdResult<String> {
    let name = name.trim().to_string();
    if name.is_empty() || name.chars().count() > 60 {
        return Err("Give the game a name (up to 60 characters).".into());
    }
    let install = std::path::Path::new(install_dir.trim());
    if !install.is_dir() {
        return Err("The game's folder wasn't found.".into());
    }
    let mods = std::path::Path::new(mods_dir.trim());
    if mods.parent().is_none() || !mods.is_absolute() {
        return Err("Choose a folder for the mods (not a whole drive).".into());
    }
    if !mods.is_dir() {
        std::fs::create_dir_all(mods).map_err(|e| format!("Couldn't create the mods folder: {e}"))?;
    }
    let exe = exe.trim().to_string();
    if !exe.is_empty() {
        let path = std::path::Path::new(&exe);
        if !path.is_file() || !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
            return Err("That .exe wasn't found.".into());
        }
    }
    let mut data = app.data.lock().unwrap();
    if data.central_dir("x").parent().is_some_and(|root| mods.starts_with(root)) {
        return Err("The mods folder can't be inside Modnip's own mods folder.".into());
    }
    let taken: Vec<String> = data.custom_games.iter().map(|g| g.key.clone()).collect();
    let key = games::custom_key(&name, &taken);
    data.custom_games.push(state::CustomGame {
        key: key.clone(),
        name,
        install_dir: install.to_string_lossy().into(),
        mods_dir: mods.to_string_lossy().into(),
        exe,
        link_children,
    });
    data.game(&key).install_dir = install.to_string_lossy().into();
    games::set_custom(&data.custom_games);
    save(&app, &data)?;
    Ok(key)
}

// Freelancer

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FreelancerInfo {
    /// Freelancer Mod Manager has mods on in the game, so Modnip can't change it.
    flmm_active: bool,
    /// The mods that are on, in the order they go into the game.
    mods: Vec<freelancer::ModInfo>,
}

fn freelancer_or_err(key: &str) -> CmdResult<()> {
    if freelancer::is(key) { Ok(()) } else { Err("That's only for Freelancer.".into()) }
}

#[tauri::command]
async fn freelancer_info(key: String, app: TauriState<'_, AppState>) -> CmdResult<FreelancerInfo> {
    freelancer_or_err(&key)?;
    let (dir, mods) = {
        let data = app.data.lock().unwrap();
        let on = data.game_ref(&key).map(|g| g.enabled.clone()).unwrap_or_default();
        (current_status(&key, &data)?.install_dir, service::freelancer_mods(&data, &key, &on))
    };
    tauri::async_runtime::spawn_blocking(move || FreelancerInfo {
        flmm_active: dir.is_some_and(|d| freelancer::flmm_active(Path::new(&d))),
        mods: mods.iter().filter(|m| m.dir.is_dir()).map(freelancer::describe).collect(),
    }).await.map_err(err)
}

/// Choose an item in one of a Freelancer mod's options.
#[tauri::command]
fn set_freelancer_option(key: String, name: String, option: i64, item: i64, app: TauriState<AppState>) -> CmdResult<Changed> {
    freelancer_or_err(&key)?;
    let mut data = app.data.lock().unwrap();
    data.game(&key).mod_options.entry(name).or_default().insert(option, item);
    finish(&app, &mut data, &key, Vec::new())
}

/// Change the order Freelancer's mods go into the game: `names` are the ones that are on.
#[tauri::command]
fn set_freelancer_order(key: String, names: Vec<String>, app: TauriState<AppState>) -> CmdResult<Changed> {
    freelancer_or_err(&key)?;
    let mut data = app.data.lock().unwrap();
    let place = |n: &String| names.iter().position(|x| x == n).unwrap_or(names.len());
    data.game(&key).enabled.sort_by_key(place);
    finish(&app, &mut data, &key, Vec::new())
}

/// Use Freelancer Mod Manager for Freelancer's mods, or put them in the game directly.
#[tauri::command]
fn set_freelancer_flmm(on: bool, app: TauriState<AppState>) -> CmdResult<Changed> {
    let mut data = app.data.lock().unwrap();
    let status = current_status(freelancer::KEY, &data)?;
    service::set_freelancer_flmm(&mut data, &status, on)?;
    finish(&app, &mut data, freelancer::KEY, Vec::new())
}

/// Add a separate copy of Freelancer, with its own mods: a new one made from the original files in
/// `folder` (`make`), or one that's already there, like a total conversion's.
#[tauri::command]
async fn add_freelancer_copy(name: String, folder: String, make: bool, app: TauriState<'_, AppState>) -> CmdResult<String> {
    let name = name.trim().to_string();
    if name.is_empty() || name.chars().count() > 60 {
        return Err("Give the copy a name (up to 60 characters).".into());
    }
    let folder = std::path::PathBuf::from(folder.trim());
    if !folder.is_dir() {
        return Err("That folder wasn't found.".into());
    }
    let in_use = |data: &State, dir: &Path| {
        let main = current_status(freelancer::KEY, data).ok().and_then(|s| s.install_dir);
        main.iter().chain(data.custom_games.iter().map(|g| &g.install_dir)).any(|d| Path::new(d) == dir)
    };
    let dir = if make {
        let (source, root) = {
            let data = app.data.lock().unwrap();
            (current_status(freelancer::KEY, &data)?.install_dir.ok_or("Freelancer isn't installed.")?, data.central_root.clone())
        };
        let dir = folder.join(clean_name(&name).trim_end_matches('.'));
        if dir == folder || dir.starts_with(&source) || dir.starts_with(&root) {
            return Err("Choose a folder outside Freelancer's own and Modnip's mods folder.".into());
        }
        if access::protected(&dir) {
            return Err("Choose a folder outside Program Files.".into());
        }
        if dir.exists() {
            return Err(format!("{} is already there. Choose another name or folder.", dir.display()));
        }
        let to = dir.clone();
        tauri::async_runtime::spawn_blocking(move || {
            std::fs::create_dir(&to).map_err(|e| format!("Couldn't make the folder: {e}"))?;
            // Only what this just made is taken away again.
            freelancer::copy_clean(Path::new(&source), &to).inspect_err(|_| { let _ = std::fs::remove_dir_all(&to); })
        }).await.map_err(err)??;
        dir
    } else {
        if !freelancer::is_install(&folder) {
            return Err("That isn't a Freelancer folder: it has no EXE\\Freelancer.exe in it.".into());
        }
        folder
    };
    let mut data = app.data.lock().unwrap();
    if in_use(&data, &dir) {
        return Err("That copy of Freelancer is already in Modnip.".into());
    }
    let taken: Vec<String> = data.custom_games.iter().map(|g| g.key.clone()).collect();
    let key = freelancer::copy_key(&name, &taken);
    let path = dir.to_string_lossy().to_string();
    data.custom_games.push(state::CustomGame {
        key: key.clone(),
        name,
        install_dir: path.clone(),
        mods_dir: path.clone(),
        exe: dir.join("EXE").join("Freelancer.exe").to_string_lossy().into(),
        link_children: false,
    });
    data.game(&key).install_dir = path;
    games::set_custom(&data.custom_games);
    save(&app, &data)?;
    Ok(key)
}

/// Remove a game added by hand. Its mods are turned off (their links removed) but
/// their files stay in Modnip's mods folder.
#[tauri::command]
fn remove_custom_game(key: String, app: TauriState<AppState>) -> CmdResult<String> {
    if !games::is_custom(&key) {
        return Err("Only games you added can be removed.".into());
    }
    let mut data = app.data.lock().unwrap();
    service::set_all_enabled(&mut data, &key, false);
    let changed = finish(&app, &mut data, &key, Vec::new())?;
    if !changed.warnings.is_empty() {
        return Err(changed.warnings.join(" "));
    }
    let kept = data.central_dir(&key);
    data.custom_games.retain(|g| g.key != key);
    data.games.remove(&key);
    games::set_custom(&data.custom_games);
    save(&app, &data)?;
    Ok(kept.to_string_lossy().into())
}

// Importing from other mod managers

#[tauri::command]
fn scan_imports(key: String, app: TauriState<AppState>) -> CmdResult<import::ImportScan> {
    let game = game_or_err(&key)?;
    let data = app.data.lock().unwrap();
    let status = current_status(&key, &data)?;
    let existing = service::mod_names(&data, &key);
    let mut scan = import::ImportScan::default();
    if let Some(dir) = import::vortex_staging(game) {
        scan.vortex = import::scan_vortex(&dir, &existing);
        scan.vortex_dir = Some(dir.to_string_lossy().into());
    }
    if minecraft::is_minecraft(&key) {
        let origins = data.game_ref(&key).map(|g| g.origins.clone()).unwrap_or_default();
        scan.curseforge = import::curseforge_profiles(&mcinstances::find(&mcinstances::Roots::here()), &data.central_dir(&key), &origins);
    }
    if service::freelancer_direct(&data, &key) {
        // Nothing to find in the game's own folder, but there may be mods in Freelancer Mod Manager.
        if let Some(dir) = status.install_dir.as_deref().and_then(|d| games::find_flmm_mods(Path::new(d))) {
            scan.game_folder = import::scan_game_folder(game, &dir, &[], &existing);
            scan.game_dir = Some(dir.to_string_lossy().into());
        }
    } else if let (Some(install), Some(target)) = (&status.install_dir, &status.target_dir) {
        let (install, target) = (std::path::Path::new(install), std::path::Path::new(target));
        scan.vortex_deployed = import::vortex_deployed(&[install, target]);
        // Games whose mods sit next to the .exe have no separate mods folder to look in.
        if target != install {
            let links = data.game_ref(&key).map(|g| g.links.clone()).unwrap_or_default();
            scan.game_folder = import::scan_game_folder(game, target, &links, &existing);
            scan.game_dir = Some(target.to_string_lossy().into());
        }
    }
    Ok(scan)
}

/// Copy mods from one of the CurseForge app's Minecraft profiles. The profile isn't changed, and
/// the mods start turned off, since they may be for another version than the one being played.
#[tauri::command]
fn import_curseforge_profile(key: String, dir: String, names: Vec<String>, app: TauriState<AppState>) -> CmdResult<Imported> {
    if !minecraft::is_minecraft(&key) { return Err("Only for Minecraft.".into()); }
    let mut data = app.data.lock().unwrap();
    let origins = data.game_ref(&key).map(|g| g.origins.clone()).unwrap_or_default();
    // Read again here, so only files that are in the profile can be copied.
    let profile = import::curseforge_profiles(&mcinstances::find(&mcinstances::Roots::here()), &data.central_dir(&key), &origins)
        .into_iter().find(|p| p.dir == dir).ok_or("That CurseForge profile isn't there any more.")?;
    let (count, warnings) = import::import_profile(&mut data, &key, &profile, &names);
    let changed = finish(&app, &mut data, &key, warnings)?;
    Ok(Imported { detail: changed.detail, warnings: changed.warnings, count, backup: None })
}

/// List the mods in a Vortex staging folder chosen by hand.
#[tauri::command]
fn scan_vortex_folder(key: String, path: String, app: TauriState<AppState>) -> CmdResult<Vec<import::ImportItem>> {
    let dir = std::path::Path::new(&path);
    if !dir.is_dir() {
        return Err("That folder wasn't found.".into());
    }
    let existing = service::mod_names(&app.data.lock().unwrap(), &key);
    Ok(import::scan_vortex(dir, &existing))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Imported {
    detail: GameDetail,
    warnings: Vec<String>,
    count: usize,
    /// Where the game folder's originals were moved, if any were.
    backup: Option<String>,
}

/// Bring mods in from Vortex's staging folder (copied, Vortex isn't changed) or from the
/// game's own mods folder (moved into Modnip, kept in a backup folder, then linked back).
#[tauri::command]
fn import_mods(key: String, from: String, dir: String, items: Vec<import::ImportItem>, app: TauriState<AppState>) -> CmdResult<Imported> {
    let game = game_or_err(&key)?;
    let mut data = app.data.lock().unwrap();
    let source = std::path::PathBuf::from(&dir);
    let from_game = match from.as_str() {
        "game" => {
            let status = current_status(&key, &data)?;
            if status.target_dir.as_deref() != Some(dir.as_str()) {
                return Err("That isn't this game's mods folder.".into());
            }
            true
        }
        // Copied like Vortex's, and FLMM keeps its own.
        "vortex" | "flmm" => false,
        _ => return Err("Unknown place to import from.".into()),
    };
    let plain = |s: &str| !s.is_empty() && !s.starts_with('.') && !s.contains(['/', '\\', ':']) && s != "..";
    let existing = service::mod_names(&data, &key);
    let backup = import::backup_dir(&key);
    let (mut warnings, mut count, mut moved_any) = (Vec::new(), 0, false);
    for item in items {
        let name = item.name.trim().to_string();
        if !plain(&name) || item.folders.is_empty() || !item.folders.iter().all(|f| plain(f)) {
            warnings.push(format!("Skipped {name}: its name can't be used as a folder."));
            continue;
        }
        if existing.iter().any(|e| e.eq_ignore_ascii_case(&name)) {
            warnings.push(format!("Skipped {name}: a mod with that name is already in Modnip."));
            continue;
        }
        let staging = data.central_dir(&key).join(format!(".incoming-{name}"));
        let _ = std::fs::remove_dir_all(&staging);
        let copied = if game.link_children {
            item.folders.iter().try_for_each(|f| service::copy_dir(&source.join(f), &staging.join(f)))
        } else {
            service::copy_dir(&source.join(&item.folders[0]), &staging)
        };
        if let Err(e) = copied.and_then(|_| service::install_folder(&data, &key, &staging, &name).map(|_| ())) {
            let _ = std::fs::remove_dir_all(&staging);
            warnings.push(format!("Couldn't import {name}: {e}"));
            continue;
        }
        if let Some(origin) = item.origin.clone() {
            data.game(&key).origins.insert(name.clone(), origin);
        }
        count += 1;
        if !from_game {
            continue;
        }
        // Take the originals out of the game folder so Modnip's link can go in their place.
        let mut all_moved = true;
        let mut moved: Vec<&String> = Vec::new();
        for folder in &item.folders {
            if let Err(e) = import::move_folder(&source.join(folder), &backup.join(folder)) {
                warnings.push(format!("Couldn't move {folder} out of the game folder ({e}). It's still there, so {name} was left off in Modnip."));
                all_moved = false;
                // Put back the ones already moved, so the game keeps the whole addon.
                for done in moved.drain(..) {
                    let _ = import::move_folder(&backup.join(done), &source.join(done));
                }
                break;
            }
            moved.push(folder);
        }
        moved_any |= !moved.is_empty();
        if all_moved {
            let saved = data.game(&key);
            if !saved.enabled.contains(&name) {
                saved.enabled.push(name.clone());
            }
        }
    }
    let changed = finish(&app, &mut data, &key, warnings)?;
    Ok(Imported { detail: changed.detail, warnings: changed.warnings, count, backup: moved_any.then(|| backup.to_string_lossy().into()) })
}

/// Bring Discord up, if the Discord app is installed (it registers discord:// links). False otherwise.
#[tauri::command]
fn open_discord(app_handle: tauri::AppHandle) -> bool {
    #[cfg(windows)]
    let installed = {
        use winreg::{enums::HKEY_CURRENT_USER, RegKey};
        RegKey::predef(HKEY_CURRENT_USER).open_subkey("Software\\Classes\\discord").is_ok()
    };
    #[cfg(not(windows))]
    let installed = std::process::Command::new("xdg-mime").args(["query", "default", "x-scheme-handler/discord"]).output()
        .is_ok_and(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty());
    installed && app_handle.opener().open_url("discord://-/channels/@me", None::<&str>).is_ok()
}

/// Pages Modnip opens in the browser.
const KNOWN_PAGES: &[&str] = &[
    "https://www.nexusmods.com/", "https://next.nexusmods.com/", "https://www.curseforge.com/", "https://console.curseforge.com/",
    "https://thunderstore.io/", "https://modrinth.com/", "https://beatsaver.com/", "https://www.steamgriddb.com/",
    "https://ko-fi.com/", "https://modnip.app/", "https://github.com/Modnip/",
    // Creators' videos and channels.
    "https://www.youtube.com/", "https://youtu.be/",
    // Minecraft's mod loaders, to install by hand.
    "https://fabricmc.net/", "https://quiltmc.org/", "https://neoforged.net/", "https://files.minecraftforge.net/", "https://www.minecraft.net/",
    // Halo: Combat Evolved's and Hogwarts Legacy's VR setup, and Freelancer's mod sites.
    "https://archive.org/details/halopc-patch-1.0.10", "https://store.steampowered.com/app/250820/", "https://github.com/SnowyMouse/chimera",
    "https://github.com/LivingFray/HaloCEVR", "https://github.com/jbusfield/HL_UEVR", "https://the-starport.com/", "https://www.moddb.com/games/freelancer/",
];

/// Whether a page is on one of those sites. A site's own address counts with or without its last slash.
fn known_page(url: &str) -> bool {
    KNOWN_PAGES.iter().any(|p| url.starts_with(p) || p.strip_suffix('/') == Some(url))
}

/// Open a web page. Only https pages on known sites, or ones in the Creator Loadouts list, are allowed.
#[tauri::command]
async fn open_page(url: String, app_handle: tauri::AppHandle) -> CmdResult<()> {
    let allowed = known_page(&url) || url.starts_with("https://") && creator::catalogue(false).await.is_ok_and(|c| {
        c.creators.iter().any(|c| c.url == url || c.links.iter().any(|l| l.url == url))
    }) || url.starts_with("https://") && community::list().await.is_ok_and(|l| l.mods.iter().any(|m| m.page == url || m.link == url));
    if !allowed {
        return Err("That link isn't on a known mod site.".into());
    }
    app_handle.opener().open_url(url, None::<&str>).map_err(err)
}

// Presets

#[tauri::command]
fn save_preset(key: String, name: String, app: TauriState<AppState>) -> CmdResult<Changed> {
    let mut data = app.data.lock().unwrap();
    service::save_preset(&mut data, &key, &name)?;
    finish(&app, &mut data, &key, Vec::new())
}

/// Turn on exactly these mods and save them as a preset (used after installing a collection).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn save_preset_of(key: String, name: String, mods: Vec<String>, creator: Option<String>, shared: Option<bool>, description: Option<String>, by: Option<String>, by_profile: Option<String>, app: TauriState<AppState>) -> CmdResult<Changed> {
    let mut data = app.data.lock().unwrap();
    let available: std::collections::BTreeSet<String> = service::list_mods(&data, &key).into_iter().map(|m| m.name).collect();
    data.game(&key).enabled = mods.into_iter().filter(|m| available.contains(m)).collect();
    service::save_preset(&mut data, &key, &name)?;
    {
        let trimmed = name.trim();
        if let Some(p) = data.game(&key).presets.iter_mut().find(|p| p.name == trimmed) {
            if let Some(d) = description.filter(|d| !d.trim().is_empty()) { p.description = clean_text(&d, 300); }
            if let Some(b) = by.filter(|b| !b.trim().is_empty()) { p.by = clean_text(&b, 40); }
            if let Some(u) = by_profile.filter(|u| !share::profile_page(u).is_empty()) { p.by_profile = u; }
        }
    }
    if let Some(c) = creator.filter(|c| !c.trim().is_empty()) {
        let name = name.trim();
        if let Some(p) = data.game(&key).presets.iter_mut().find(|p| p.name == name) {
            p.creator = c.trim().to_string();
        }
    } else if shared == Some(true) {
        let name = name.trim();
        if let Some(p) = data.game(&key).presets.iter_mut().find(|p| p.name == name) {
            p.shared = true;
        }
    }
    finish(&app, &mut data, &key, Vec::new())
}

/// Text from people: no control characters, trimmed, and at most `max` characters.
fn clean_text(text: &str, max: usize) -> String {
    text.trim().chars().map(|c| if c == '\n' { ' ' } else { c }).filter(|c| !c.is_control()).take(max).collect()
}

/// A loadout's description, shown with it and sent when it's shared.
#[tauri::command]
fn set_preset_description(key: String, name: String, description: String, app: TauriState<AppState>) -> CmdResult<Changed> {
    let mut data = app.data.lock().unwrap();
    let p = data.game(&key).presets.iter_mut().find(|p| p.name == name).ok_or("That loadout wasn't found.")?;
    p.description = clean_text(&description, 300);
    p.updated = service::now();
    finish(&app, &mut data, &key, Vec::new())
}

/// A loadout's own icon: a picture from this PC, made into pixel art like the game icons, or one
/// of Modnip's avatars (a PNG the window sends). Neither goes back to the game's icon.
#[tauri::command]
fn set_preset_icon(key: String, name: String, path: Option<String>, data: Option<Vec<u8>>, app: TauriState<AppState>) -> CmdResult<Changed> {
    let png = match (path, data) {
        (Some(path), _) => {
            let bytes = read_picture_file(&path, 5 * 1024 * 1024)?;
            Some(pixel::pixelate(&bytes).ok_or("That isn't a picture Modnip can use. Choose a PNG, JPG or ICO.")?)
        }
        (None, Some(bytes)) => {
            if bytes.len() > 64 * 1024 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") { return Err("That picture can't be used as an icon.".into()); }
            Some(bytes)
        }
        (None, None) => None,
    };
    let mut data = app.data.lock().unwrap();
    let p = data.game(&key).presets.iter_mut().find(|p| p.name == name).ok_or("That loadout wasn't found.")?;
    p.icon = png.map(|b| format!("{}{}", state::ICON_PREFIX, base64_std(&b))).unwrap_or_default();
    p.updated = service::now();
    finish(&app, &mut data, &key, Vec::new())
}

#[tauri::command]
fn use_preset(key: String, name: String, app: TauriState<AppState>) -> CmdResult<Changed> {
    let mut data = app.data.lock().unwrap();
    let missing = service::use_preset(&mut data, &key, &name)?;
    let warnings = missing.iter().map(|m| format!("{m} is in this loadout but no longer installed.")).collect();
    finish(&app, &mut data, &key, warnings)
}

// Sign in with Discord

fn session_token(app: &AppState) -> Option<String> {
    app.keys.lock().unwrap().get(account::SESSION_KEY).cloned()
}

/// Forget the session and who it was, here.
fn forget_account(app: &AppState) -> CmdResult<()> {
    {
        let mut keys = app.keys.lock().unwrap();
        keys.remove(account::SESSION_KEY);
        keys::save(&keys, &app.keys_path).map_err(err)?;
    }
    let mut data = app.data.lock().unwrap();
    data.discord = None;
    state::save(&data, &app.path).map_err(err)
}

/// Open modnip.app's Sign in with Discord in the browser.
#[tauri::command]
fn start_discord_signin(app_handle: tauri::AppHandle) -> CmdResult<()> {
    app_handle.opener().open_url(account::start_url(), None::<&str>).map_err(err)
}

/// Finish signing in from the modnip://signin link the browser hands back.
#[tauri::command]
async fn finish_discord_signin(code: String, value: String, app: TauriState<'_, AppState>) -> CmdResult<account::Account> {
    account::take_pending(&value)?;
    let (token, user) = account::exchange(&code, &value).await?;
    applog::add_secret(&token);
    {
        let mut keys = app.keys.lock().unwrap();
        keys.insert(account::SESSION_KEY.into(), token);
        keys::save(&keys, &app.keys_path).map_err(err)?;
    }
    let mut data = app.data.lock().unwrap();
    data.discord = Some(user.clone());
    state::save(&data, &app.path).map_err(err)?;
    applog::info("account", "signed in with Discord");
    Ok(user)
}

#[tauri::command]
fn get_discord_account(app: TauriState<AppState>) -> Option<account::Account> {
    app.data.lock().unwrap().discord.clone()
}

/// Your Discord name and picture as they are now; forgets the sign-in if the session ended.
#[tauri::command]
async fn refresh_discord_account(app: TauriState<'_, AppState>) -> CmdResult<Option<account::Account>> {
    let Some(token) = session_token(&app) else { return Ok(None) };
    match account::me(&token).await {
        Ok(Some(user)) => {
            let mut data = app.data.lock().unwrap();
            if data.discord.as_ref() != Some(&user) {
                data.discord = Some(user.clone());
                state::save(&data, &app.path).map_err(err)?;
            }
            Ok(Some(user))
        }
        Ok(None) => { forget_account(&app)?; Ok(None) }
        // Offline: keep what's known.
        Err(_) => Ok(app.data.lock().unwrap().discord.clone()),
    }
}

#[tauri::command]
async fn sign_out_discord(app: TauriState<'_, AppState>) -> CmdResult<()> {
    if let Some(token) = session_token(&app) { account::sign_out(&token).await; }
    forget_account(&app)?;
    applog::info("account", "signed out");
    Ok(())
}

/// Delete the account on modnip.app, then sign out here.
#[tauri::command]
async fn delete_discord_account(app: TauriState<'_, AppState>) -> CmdResult<()> {
    let token = session_token(&app).ok_or("You're not signed in.")?;
    account::delete(&token).await?;
    forget_account(&app)?;
    applog::info("account", "deleted the modnip.app account");
    Ok(())
}

/// Stop using a loadout: every installed mod shows, and which ones are on stays the same.
#[tauri::command]
fn leave_preset(key: String, app: TauriState<AppState>) -> CmdResult<Changed> {
    let mut data = app.data.lock().unwrap();
    data.game(&key).active_preset.clear();
    finish(&app, &mut data, &key, Vec::new())
}

#[tauri::command]
fn edit_preset(key: String, old: String, name: String, mods: Vec<String>, app: TauriState<AppState>) -> CmdResult<Changed> {
    let mut data = app.data.lock().unwrap();
    service::edit_preset(&mut data, &key, &old, &name, mods)?;
    finish(&app, &mut data, &key, Vec::new())
}

/// Add an installed mod to a loadout (from the browser extension's menu). If that loadout
/// is the one in use, the mod is turned on too.
#[tauri::command]
fn add_mod_to_loadout(key: String, loadout: String, name: String, app: TauriState<AppState>) -> CmdResult<Changed> {
    let mut data = app.data.lock().unwrap();
    if !data.game_ref(&key).is_some_and(|g| g.presets.iter().any(|p| p.name == loadout)) {
        return Err(format!("There's no loadout called \"{loadout}\" any more."));
    }
    add_to_loadout(&mut data, &key, &loadout, &name);
    if data.game_ref(&key).is_some_and(|g| g.active_preset == loadout) {
        service::use_preset(&mut data, &key, &loadout)?;
    }
    finish(&app, &mut data, &key, Vec::new())
}

#[tauri::command]
fn delete_preset(key: String, name: String, app: TauriState<AppState>) -> CmdResult<Changed> {
    let mut data = app.data.lock().unwrap();
    service::delete_preset(&mut data, &key, &name);
    finish(&app, &mut data, &key, Vec::new())
}

// First run and settings

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppSettings {
    setup_done: bool,
    mods_root: String,
    default_mods_root: String,
    /// Mods currently in that folder, so the window knows whether to offer moving them.
    mods_in_root: usize,
    hidden_games: Vec<String>,
    sync_dir: String,
    /// The username Modnip signs in to the backup folder's network share with, if it keeps one.
    sync_share_user: Option<String>,
    last_sync: u64,
    open_at_login: bool,
    close_to_tray: bool,
}

#[tauri::command]
fn get_settings(app: TauriState<AppState>) -> AppSettings {
    let data = app.data.lock().unwrap();
    AppSettings {
        setup_done: data.setup_done,
        mods_root: data.central_root.clone(),
        default_mods_root: state::default_mods_root().to_string_lossy().into(),
        mods_in_root: service::mods_in_root(&data),
        hidden_games: data.hidden_games.clone(),
        sync_dir: data.sync_dir.clone(),
        sync_share_user: netshare::saved_user(&data.sync_dir),
        last_sync: data.last_sync,
        open_at_login: desktop::open_at_login(),
        close_to_tray: data.close_to_tray,
    }
}

#[tauri::command]
fn set_open_at_login(on: bool) -> CmdResult<()> {
    desktop::set_open_at_login(on)
}

#[tauri::command]
fn set_close_to_tray(on: bool, app_handle: tauri::AppHandle, app: TauriState<AppState>) -> CmdResult<()> {
    let mut data = app.data.lock().unwrap();
    data.close_to_tray = on;
    state::save(&data, &app.path).map_err(err)?;
    if on { desktop::add_tray(&app_handle).map_err(err)?; } else { desktop::remove_tray(&app_handle); }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ExtensionStatus {
    /// The service the extension talks to is on.
    enabled: bool,
    /// It's listening (off if another copy of Modnip has the port).
    listening: bool,
    /// The extension's version, when Modnip has heard from it since starting.
    version: Option<String>,
    /// Seconds since Modnip last heard from it.
    seen_ago: Option<u64>,
    /// The newest extension version this Modnip knows of.
    latest: String,
}

#[tauri::command]
fn extension_status() -> ExtensionStatus {
    let s = local::status();
    ExtensionStatus { enabled: s.enabled, listening: s.listening, version: s.seen.as_ref().map(|(v, _)| v.clone()), seen_ago: s.seen.map(|(_, a)| a), latest: local::extension_latest() }
}

#[tauri::command]
fn set_extension_service(on: bool, app: TauriState<AppState>) -> CmdResult<()> {
    let mut data = app.data.lock().unwrap();
    data.extension_off = !on;
    state::save(&data, &app.path).map_err(err)?;
    local::set_enabled(on);
    Ok(())
}

/// Quits for real (from the tray), installing a downloaded update first.
pub(crate) fn quit(app: &tauri::AppHandle) {
    use tauri::Manager;
    if let Some(w) = app.get_webview_window("main") {
        winstate::save(&w);
    }
    let state = app.state::<AppState>();
    let pending = state.pending_update.lock().unwrap().take();
    if let Some((update, bytes)) = pending {
        // A switch to an older version is only installed when asked for, not here.
        if is_newer(&update.version, &app.package_info().version) {
            applog::info("update", &format!("Installing Modnip {} on quit", update.version));
            let _ = update.install(&bytes);
        }
    }
    app.exit(0);
}

#[tauri::command]
fn set_game_hidden(key: String, hidden: bool, app: TauriState<AppState>) -> CmdResult<()> {
    game_or_err(&key)?;
    let mut data = app.data.lock().unwrap();
    data.hidden_games.retain(|k| k != &key);
    if hidden {
        data.hidden_games.push(key);
    }
    save(&app, &data)
}

#[tauri::command]
fn set_mods_root(path: String, move_mods: bool, app: TauriState<AppState>) -> CmdResult<AppSettings> {
    {
        let mut data = app.data.lock().unwrap();
        let statuses = service::detect_games(&data, &steam::find_installed());
        service::change_mods_root(&mut data, Path::new(&path), &statuses, move_mods).map_err(err)?;
        save(&app, &data)?;
    }
    Ok(get_settings(app))
}

#[tauri::command]
fn finish_setup(mods_root: String, app: TauriState<AppState>) -> CmdResult<()> {
    let mut data = app.data.lock().unwrap();
    if !mods_root.trim().is_empty() {
        data.central_root = mods_root;
    }
    data.setup_done = true;
    save(&app, &data)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct KeyStatus {
    id: String,
    /// "••••a1b2" when saved.
    hint: Option<String>,
    /// Extra detail, like "Premium account".
    note: Option<String>,
}

fn key_status(app: &AppState) -> Vec<KeyStatus> {
    let keys = app.keys.lock().unwrap();
    let premium = *app.nexus_premium.lock().unwrap();
    ["nexus", "curseforge", "steamgriddb"]
        .into_iter()
        .map(|id| KeyStatus {
            id: id.into(),
            hint: keys.get(id).map(|k| keys::hint(k)),
            note: (id == "nexus" && keys.contains_key(id))
                .then(|| if premium { "Premium account: mods install right in the app." } else { "Free account: search works, downloads open on Nexus." }.into()),
        })
        .collect()
}

// App updates

const STABLE_FEED: &str = "https://github.com/Modnip/modnip/releases/latest/download/latest.json";
const NIGHTLY_FEED: &str = "https://github.com/Modnip/modnip/releases/download/nightly/latest.json";

#[derive(Serialize)]
struct AppUpdate {
    version: String,
}

/// Which kind of build this is: "stable", "nightly", or "test" for one built by hand. A test
/// build has the plain version number of a release that may not be out yet, so its number can't
/// say whether an update is newer. scripts/release.mjs sets MODNIP_RELEASE for real releases.
fn build_kind_of(version: &semver::Version, released: bool) -> &'static str {
    if version.pre.starts_with("nightly") { "nightly" } else if released { "stable" } else { "test" }
}

#[tauri::command]
fn build_kind(app_handle: tauri::AppHandle) -> &'static str {
    // The package info has the full version, like 0.12.0-nightly.20261226. Cargo's own
    // (CARGO_PKG_VERSION) is only ever 0.12.0.
    build_kind_of(&app_handle.package_info().version, option_env!("MODNIP_RELEASE").is_some())
}

/// Whether the channel's version should be offered. By itself Modnip only moves to newer
/// versions, and leaves test builds alone. When the user picks a channel, any other version
/// counts: an older stable one, or the release a test build shares its number with.
fn offer_update(current: &semver::Version, remote: &semver::Version, kind: &str, switching: bool) -> bool {
    match (switching, kind) {
        (true, "test") => true,
        (true, _) => remote != current,
        (false, "test") => false,
        (false, _) => remote > current,
    }
}

fn is_newer(version: &str, current: &semver::Version) -> bool {
    semver::Version::parse(version).is_ok_and(|v| v > *current)
}

/// Looks for a version to install on the chosen channel. `switching`: the user picked this
/// channel, so an older version is offered too. `download`: get it ready to install; without
/// it, this only says which version it would be, so the window can ask first.
#[tauri::command]
async fn check_app_update(channel: String, switching: bool, download: bool, app_handle: tauri::AppHandle, app: TauriState<'_, AppState>) -> CmdResult<Option<AppUpdate>> {
    use tauri_plugin_updater::UpdaterExt;
    let feed = if channel == "stable" { STABLE_FEED } else { NIGHTLY_FEED };
    let kind = build_kind(app_handle.clone());
    let updater = app_handle.updater_builder()
        .endpoints(vec![tauri::Url::parse(feed).map_err(err)?]).map_err(err)?
        .version_comparator(move |current, remote| offer_update(&current, &remote.version, kind, switching))
        .build().map_err(err)?;
    let Some(update) = updater.check().await.map_err(err)? else { return Ok(None) };
    let version = update.version.clone();
    let ready = app.pending_update.lock().unwrap().as_ref().is_some_and(|(have, _)| have.version == version);
    if download && !ready {
        let bytes = update.download(|_, _| {}, || {}).await.map_err(err)?;
        applog::info("update", &format!("Downloaded Modnip {version} ({channel} channel)"));
        *app.pending_update.lock().unwrap() = Some((update, bytes));
    }
    Ok(Some(AppUpdate { version }))
}

/// Installs the downloaded update. On Windows the installer closes Modnip; the window
/// restarts it after.
#[tauri::command]
fn install_app_update(app: TauriState<'_, AppState>) -> CmdResult<()> {
    let pending = app.pending_update.lock().unwrap().take().ok_or("No update is downloaded yet.")?;
    applog::info("update", &format!("Installing Modnip {}", pending.0.version));
    pending.0.install(&pending.1).map_err(err)
}

// Troubleshooting

/// Writes a line to the log from the window. Errors get a code like E-7F3A, which is returned
/// so the message can show it.
#[tauri::command]
fn log_event(level: String, area: String, message: String) -> String {
    match level.as_str() {
        "ERROR" => applog::error(&area, &message),
        "WARN" => { applog::write("WARN", &area, &message); String::new() }
        _ => { applog::info(&area, &message); String::new() }
    }
}

/// A plain-text summary for bug reports: versions, games and loaders, which keys are set (never
/// the keys), and the newest errors. `extra` is added by the window (theme, update channel).
#[tauri::command]
fn diagnostics(extra: Vec<String>, app_handle: tauri::AppHandle, app: TauriState<'_, AppState>) -> String {
    let data = app.data.lock().unwrap().clone();
    let mut out = vec![format!("Modnip {} on {} {}", app_handle.package_info().version, os_name(), std::env::consts::ARCH)];
    out.extend(extra);
    out.push(String::new());
    out.push("Games found:".into());
    for g in service::detect_games(&data, &steam::find_installed()).iter().filter(|g| g.found) {
        let mods = service::list_mods(&data, &g.key);
        let on = mods.iter().filter(|m| m.enabled).count();
        let loader = g.loader.as_ref().map(|l| format!(", {} {}", l.name, l.version.as_deref().unwrap_or("not found"))).unwrap_or_default();
        out.push(format!("- {} ({}): {} mods, {} on{}", g.name, g.store, mods.len(), on, loader));
    }
    let keys = app.keys.lock().unwrap();
    let premium = *app.nexus_premium.lock().unwrap();
    out.push(String::new());
    out.push(format!("Nexus key: {}", if keys.contains_key("nexus") { if premium { "set (Premium)" } else { "set (free)" } } else { "not set" }));
    out.push(format!("CurseForge key: {}", if keys.contains_key("curseforge") { "set" } else { "not set (uses modnip.app)" }));
    drop(keys);
    out.push(format!("Backup folder: {}", if data.sync_dir.is_empty() { "not set" } else if data.sync_dir.starts_with("\\\\") { "network share" } else { "folder" }));
    out.push(String::new());
    let problems = applog::recent_problems(20);
    out.push(if problems.is_empty() { "Recent errors: none".into() } else { "Recent errors:".into() });
    out.extend(problems);
    applog::redact(&out.join("\n"))
}

fn os_name() -> String {
    #[cfg(windows)]
    {
        use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};
        if let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion") {
            let build: String = k.get_value("CurrentBuildNumber").unwrap_or_default();
            let name = if build.parse::<u32>().unwrap_or(0) >= 22000 { "Windows 11" } else { "Windows 10" };
            let display: String = k.get_value("DisplayVersion").unwrap_or_default();
            return format!("{name} {display} (build {build})").replace("  ", " ");
        }
        "Windows".into()
    }
    #[cfg(not(windows))]
    {
        std::fs::read_to_string("/etc/os-release").ok()
            .and_then(|t| t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string())))
            .unwrap_or_else(|| std::env::consts::OS.into())
    }
}

/// Saves the diagnostics to a text file in Downloads and shows it in the file manager.
#[tauri::command]
fn save_diagnostics(extra: Vec<String>, app_handle: tauri::AppHandle, app: TauriState<'_, AppState>) -> CmdResult<String> {
    let text = diagnostics(extra, app_handle.clone(), app);
    let folder = dirs::download_dir().or_else(dirs::desktop_dir).ok_or("Couldn't find your Downloads folder.")?;
    let stamp = applog::timestamp().replace([':', ' '], "-");
    let path = folder.join(format!("Modnip-diagnostics-{stamp}.txt"));
    std::fs::write(&path, text).map_err(|e| format!("Couldn't save the file: {e}"))?;
    let _ = app_handle.opener().reveal_item_in_dir(&path);
    Ok(applog::redact(&path.to_string_lossy()))
}

#[tauri::command]
fn open_log_folder(app_handle: tauri::AppHandle) -> CmdResult<()> {
    let dir = applog::dir();
    std::fs::create_dir_all(&dir).map_err(err)?;
    app_handle.opener().open_path(dir.to_string_lossy(), None::<&str>).map_err(err)
}

#[tauri::command]
fn get_api_keys(app: TauriState<'_, AppState>) -> Vec<KeyStatus> {
    key_status(&app)
}

/// Check a key with the site, then save it encrypted.
#[tauri::command]
async fn set_api_key(id: String, value: String, app: TauriState<'_, AppState>) -> CmdResult<Vec<KeyStatus>> {
    let value = value.trim().to_string();
    applog::add_secret(&value);
    match id.as_str() {
        "nexus" => {
            let (_, premium) = platforms::nexus_validate(&value).await?;
            *app.nexus_premium.lock().unwrap() = premium;
        }
        "curseforge" => platforms::curseforge_validate(&value).await?,
        "steamgriddb" => artwork::validate(&value).await?,
        _ => return Err("Unknown key.".into()),
    }
    let mut keys = app.keys.lock().unwrap();
    keys.insert(id, value);
    keys::save(&keys, &app.keys_path).map_err(err)?;
    drop(keys);
    Ok(key_status(&app))
}

#[tauri::command]
fn delete_api_key(id: String, app: TauriState<AppState>) -> CmdResult<Vec<KeyStatus>> {
    let mut keys = app.keys.lock().unwrap();
    keys.remove(&id);
    keys::save(&keys, &app.keys_path).map_err(err)?;
    drop(keys);
    Ok(key_status(&app))
}

// Search and install

fn source_for(key: &str, source: &str) -> CmdResult<Source> {
    game_or_err(key)?.sources.iter().copied().find(|s| s.id() == source).ok_or_else(|| "Can't search that site for this game.".into())
}

fn key_info(app: &AppState) -> platforms::KeyInfo {
    // Read before locking the keys, so the two locks are never held together.
    let minecraft = service::mc_target(&app.data.lock().unwrap(), minecraft::KEY);
    let keys = app.keys.lock().unwrap();
    platforms::KeyInfo {
        nexus: keys.get("nexus").cloned(),
        nexus_premium: *app.nexus_premium.lock().unwrap(),
        curseforge: keys.get("curseforge").cloned().unwrap_or_default(),
        minecraft,
        mc_kind: String::new(),
    }
}

/// A mod link from a creator's list, with what the mod site says about it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CreatorMod {
    link: creator::ModLink,
    /// The mod, when its site could be asked and it was found.
    result: Option<platforms::SearchResult>,
    /// Why it couldn't be looked up.
    problem: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CreatorDraft {
    video: Option<creator::Video>,
    /// A shared loadout's name.
    name: Option<String>,
    mods: Vec<CreatorMod>,
    /// Links to mod sites Modnip doesn't know, or that weren't mod pages.
    found_links: usize,
    /// A modpack's Minecraft version and loader ("1.20.1-fabric").
    #[serde(skip_serializing_if = "Option::is_none")]
    minecraft: Option<String>,
    /// A shared loadout's sender, when they set a display name.
    #[serde(skip_serializing_if = "Option::is_none")]
    by: Option<String>,
    /// A shared loadout's description.
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    /// A shared loadout's sender's avatar: one of Modnip's built-in ones, or their Discord picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    avatar: Option<String>,
    /// The name of the sender's public profile on modnip.app, when it's on.
    by_profile: String,
}

/// Does this mod link belong to one of the game's mod sites? Returns that site.
fn source_for_link(game: &games::Game, l: &creator::ModLink) -> Result<Source, String> {
    let site = match l.site.as_str() { "nexus" => "Nexus Mods", "curseforge" => "CurseForge", "modrinth" => "Modrinth", "beatsaver" => "BeatSaver", _ => "Thunderstore" };
    let mut same_site = game.sources.iter().copied().filter(|s| s.id() == l.site).peekable();
    if same_site.peek().is_none() {
        return Err(format!("Modnip doesn't get {} mods from {site}.", game.name));
    }
    same_site
        .find(|s| match s {
            Source::Nexus(domain) => domain.eq_ignore_ascii_case(&l.site_game),
            Source::Thunderstore(community) => l.site_game.is_empty() || community.eq_ignore_ascii_case(&l.site_game),
            Source::CurseForge { game_id, .. } => (*game_id == 1 && l.site_game == "wow") || (*game_id == platforms::CF_MINECRAFT && l.site_game == "minecraft"),
            Source::Modrinth => l.site_game.is_empty() || l.site_game == "minecraft",
            Source::BeatSaver => true,
        })
        .ok_or_else(|| format!("This link is for another game ({}).", l.site_game))
}

#[derive(Serialize)]
struct ModPage {
    /// Games it belongs to (WoW addons on CurseForge fit more than one).
    keys: Vec<String>,
    site: String,
    id: String,
}

/// Which mod a mod page is, and which games it belongs to.
#[tauri::command]
fn games_for_mod_page(url: String) -> Option<ModPage> {
    let link = creator::parse_url(url.trim())?;
    let keys = games::all().into_iter().filter(|g| source_for_link(g, &link).is_ok()).map(|g| g.key.to_string()).collect();
    Some(ModPage { keys, site: link.site, id: link.id })
}

/// A Nexus collection link from "Add collection" (nxm://…/collections/…): the game and the
/// collection to show. Mods download only with Premium, as for the Collections tab.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NxmCollection {
    key: String,
    domain: String,
    id: String,
    slug: String,
    revision: Option<u64>,
    can_install: bool,
}

#[tauri::command]
fn nxm_collection(url: String, app: TauriState<AppState>) -> CmdResult<NxmCollection> {
    let (domain, slug, revision) = nxm::parse_collection(&url).ok_or("That isn't a Nexus collection link Modnip understands.")?;
    let game = nxm::game_for(&domain).ok_or_else(|| format!("Modnip doesn't support this game yet (Nexus calls it \"{domain}\")."))?;
    let info = key_info(&app);
    let id = match revision { Some(r) => format!("{slug}/{r}"), None => slug.clone() };
    Ok(NxmCollection { key: game.key.into(), domain: domain.clone(), id, slug, revision, can_install: info.nexus.is_some() && info.nexus_premium })
}

/// Read a Nexus collection's recipe file (Vortex's collection_….7z, or collection.json).
#[tauri::command]
fn read_collection_file(key: String, path: String) -> CmdResult<import::CollectionRecipe> {
    let game = game_or_err(&key)?;
    let r = import::read_recipe(Path::new(&path))?;
    let ours = game.sources.iter().any(|s| matches!(s, Source::Nexus(d) if *d == r.domain));
    if !r.domain.is_empty() && !ours {
        return Err(format!("That collection is for another game (Nexus calls it \"{}\").", r.domain));
    }
    Ok(r)
}

/// The collections Vortex has for a game, to save as loadouts after importing.
#[tauri::command]
fn vortex_collections(key: String) -> CmdResult<Vec<import::CollectionRecipe>> {
    Ok(import::vortex_recipes(game_or_err(&key)?))
}

/// Can Modnip download Nexus collections (Premium)?
#[tauri::command]
fn nexus_can_install_collections(app: TauriState<AppState>) -> bool {
    let info = key_info(&app);
    info.nexus.is_some() && info.nexus_premium
}

/// Look up mod links again for another Minecraft version and loader (the review screen's version picker).
#[tauri::command]
async fn resolve_mod_links(key: String, links: Vec<creator::ModLink>, target: String, app: TauriState<'_, AppState>) -> CmdResult<Vec<CreatorMod>> {
    let target = minecraft::Target::parse(&target).ok_or("That Minecraft version couldn't be read.")?;
    resolve_links_for(&app, &key, links, Some(target)).await
}

/// A collection or modpack page: which games it's for and its id on the site.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CollectionPage {
    keys: Vec<String>,
    source: String,
    id: String,
    /// Nexus only lets other apps download collections for Premium accounts.
    can_install: bool,
}

/// Read a Nexus collection or Modrinth modpack address.
fn parse_collection_url(url: &str) -> Option<(String, String, String)> {
    let rest = url.trim().strip_prefix("https://").or_else(|| url.trim().strip_prefix("http://"))?;
    let rest = rest.split(['?', '#']).next()?;
    let mut parts = rest.split('/').filter(|p| !p.is_empty());
    let host = parts.next()?.to_lowercase();
    let path: Vec<&str> = parts.collect();
    if host.ends_with("nexusmods.com") {
        // nexusmods.com/games/<domain>/collections/<slug>, or nexusmods.com/<domain>/collections/<slug>
        let path = if path.first() == Some(&"games") { &path[1..] } else { &path[..] };
        if path.len() >= 3 && path[1] == "collections" && path[2].chars().all(|c| c.is_ascii_alphanumeric()) {
            return Some(("nexus".into(), path[0].to_lowercase(), path[2].to_string()));
        }
    } else if host.ends_with("modrinth.com") && path.len() >= 2 && path[0] == "modpack" {
        return Some(("modrinth".into(), "minecraft".into(), path[1].to_lowercase()));
    }
    None
}

#[tauri::command]
fn collection_for_page(url: String, app: TauriState<AppState>) -> Option<CollectionPage> {
    let (site, site_game, id) = parse_collection_url(&url)?;
    let probe = creator::ModLink { url: url.clone(), site: site.clone(), site_game, id: "1".into(), label: String::new(), group: String::new(), note: String::new() };
    let keys: Vec<String> = games::all().into_iter().filter(|g| source_for_link(g, &probe).is_ok()).map(|g| g.key.to_string()).collect();
    let info = key_info(&app);
    let can_install = site != "nexus" || (info.nexus.is_some() && info.nexus_premium);
    (!keys.is_empty()).then_some(CollectionPage { keys, source: site, id, can_install })
}

/// The mods in a Modrinth modpack's newest version, for the review screen.
#[tauri::command]
async fn modrinth_modpack(slug: String, app: TauriState<'_, AppState>) -> CmdResult<CreatorDraft> {
    let (name, files, target) = platforms::modrinth_modpack(&slug).await?;
    let found_links = files.len();
    let links: Vec<creator::ModLink> = files
        .into_iter()
        .map(|id| creator::ModLink { url: format!("https://modrinth.com/mod/{id}"), site: "modrinth".into(), site_game: "minecraft".into(), id, label: String::new(), group: String::new(), note: String::new() })
        .collect();
    let mods = resolve_links_for(&app, minecraft::KEY, links, Some(target.clone())).await?;
    Ok(CreatorDraft { video: None, name: Some(name), mods, found_links, minecraft: Some(target.id()), by: None, description: None, avatar: None, by_profile: String::new() })
}

/// A Minecraft mod to check versions for.
#[derive(serde::Deserialize)]
struct McModRef {
    source: String,
    id: String,
    name: String,
}

/// A Minecraft version and loader, and how many of the mods have files for it.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
struct VersionFit {
    /// "1.20.1-fabric"
    target: String,
    version: String,
    loader: String,
    count: usize,
    total: usize,
    /// Mods with no file for it.
    missing: Vec<String>,
}

fn version_key(v: &str) -> Vec<u64> {
    v.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// The best versions for a set of mods: most mods first, then the newest version.
fn best_fits(support: &[(String, std::collections::BTreeSet<(String, String)>)], loader: Option<&str>, limit: usize) -> Vec<VersionFit> {
    let mut candidates: std::collections::BTreeSet<(String, String)> = Default::default();
    for (_, s) in support {
        candidates.extend(s.iter().filter(|(_, l)| loader.is_none_or(|w| w == l)).cloned());
    }
    let mut fits: Vec<VersionFit> = candidates
        .into_iter()
        .map(|(version, loader)| {
            let missing: Vec<String> = support.iter().filter(|(_, s)| !s.contains(&(version.clone(), loader.clone()))).map(|(n, _)| n.clone()).collect();
            VersionFit { target: format!("{version}-{loader}"), count: support.len() - missing.len(), total: support.len(), missing, version, loader }
        })
        .collect();
    fits.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| version_key(&b.version).cmp(&version_key(&a.version))).then_with(|| a.loader.cmp(&b.loader)));
    fits.truncate(limit);
    fits
}

/// For Minecraft mods: which versions and loaders all (or most) of them have files for.
#[tauri::command]
async fn minecraft_versions_for(mods: Vec<McModRef>, loader: Option<String>, app: TauriState<'_, AppState>) -> CmdResult<serde_json::Value> {
    let cf = key_info(&app).curseforge;
    let mods: Vec<McModRef> = mods.into_iter().filter(|m| is_mc_source(&m.source)).take(400).collect();
    let mut support = Vec::new();
    let mut unchecked = Vec::new();
    // Eight at a time, so the sites aren't flooded.
    for chunk in mods.chunks(8) {
        let tasks: Vec<_> = chunk
            .iter()
            .map(|m| {
                let (source, id, name, cf) = (m.source.clone(), m.id.clone(), m.name.clone(), cf.clone());
                tauri::async_runtime::spawn(async move { (name, platforms::mc_support(&source, &id, &cf).await) })
            })
            .collect();
        for task in tasks {
            match task.await {
                Ok((name, Ok(s))) => support.push((name, s)),
                Ok((name, Err(_))) => unchecked.push(name),
                Err(_) => {}
            }
        }
    }
    support.sort_by(|a, b| a.0.cmp(&b.0));
    let fits = best_fits(&support, loader.as_deref().filter(|l| !l.is_empty()), 12);
    Ok(serde_json::json!({ "fits": fits, "unchecked": unchecked }))
}

/// One game a mod page belongs to, as the browser extension shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PageMatch {
    key: String,
    game: String,
    installed: bool,
    /// The installed mod's name in Modnip.
    #[serde(skip_serializing_if = "String::is_empty")]
    name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    version: String,
    update: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    latest: String,
    /// Every loadout of the game, and the ones this mod is in.
    loadouts: Vec<String>,
    in_loadouts: Vec<String>,
}

/// Which installed mod (if any) a mod page is, for one game.
fn installed_from_page(origins: &std::collections::BTreeMap<String, state::Origin>, names: &[String], link: &creator::ModLink) -> Option<String> {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    if let Some((n, _)) = origins.iter().find(|(_, o)| {
        o.source == link.site && (same(&modinfo::base_id(&o.source, &o.id), &link.id) || same(o.id.split(':').next().unwrap_or(""), &link.id))
    }) {
        return Some(n.clone());
    }
    // CurseForge and Modrinth pages name the mod by slug; Modnip keeps the site's number.
    if matches!(link.site.as_str(), "curseforge" | "modrinth") {
        let want = modinfo::squash(&link.id);
        return names.iter().find(|n| modinfo::squash(&modinfo::without_version(n)) == want).cloned();
    }
    None
}

/// For the browser extension: the games set up in Modnip, for sites you add yourself.
fn extension_games(handle: &tauri::AppHandle) -> serde_json::Value {
    use tauri::Manager;
    let app = handle.state::<AppState>();
    let found = {
        let data = app.data.lock().unwrap();
        service::detect_games(&data, &steam::find_installed())
    };
    // Games found on this PC, or set up in Modnip.
    let list: Vec<serde_json::Value> = found
        .into_iter()
        .filter(|g| g.found || app.data.lock().unwrap().game_ref(&g.key).is_some())
        .map(|g| serde_json::json!({ "key": g.key, "name": g.name }))
        .collect();
    serde_json::Value::Array(list)
}

/// For the browser extension: which games each mod page belongs to, and whether it's installed.
fn extension_lookup(handle: &tauri::AppHandle, urls: &[String]) -> serde_json::Value {
    use tauri::Manager;
    let app = handle.state::<AppState>();
    let mut out = serde_json::Map::new();
    let mut cache: std::collections::HashMap<&str, (std::collections::BTreeMap<String, state::Origin>, Vec<String>)> = Default::default();
    for url in urls {
        let Some(link) = creator::parse_url(url.trim()) else { continue };
        let mut found = Vec::new();
        for g in games::all().into_iter().filter(|g| source_for_link(g, &link).is_ok()) {
            let (presets, set_up) = {
                let data = app.data.lock().unwrap();
                match data.game_ref(g.key) {
                    Some(s) => (s.presets.clone(), true),
                    None => (Vec::new(), false),
                }
            };
            if !set_up {
                continue;
            }
            let (origins, names) = cache.entry(g.key).or_insert_with(|| origins_and_names(&app, g.key));
            let name = installed_from_page(origins, names, &link);
            let (update, latest) = name.as_deref().and_then(|n| local::update_of(g.key, n)).unwrap_or_default();
            let version = name.as_deref().and_then(|n| origins.get(n)).map(|o| o.version.clone()).unwrap_or_default();
            let in_loadouts = name.as_deref().map(|n| presets.iter().filter(|p| p.mods.iter().any(|m| m == n)).map(|p| p.name.clone()).collect()).unwrap_or_default();
            found.push(PageMatch {
                key: g.key.into(), game: g.name.into(), installed: name.is_some(), name: name.unwrap_or_default(),
                version, update, latest, loadouts: presets.iter().map(|p| p.name.clone()).collect(), in_loadouts,
            });
        }
        out.insert(url.clone(), serde_json::to_value(found).unwrap_or_default());
    }
    serde_json::Value::Object(out)
}

/// Look up one mod page for a game: what the browser extension's "Open in Modnip" shows.
#[tauri::command]
async fn look_up_mod_page(key: String, url: String, app: TauriState<'_, AppState>) -> CmdResult<CreatorMod> {
    let link = creator::parse_url(url.trim()).ok_or("That isn't a mod page Modnip knows.")?;
    resolve_links(&app, &key, vec![link]).await?.pop().ok_or_else(|| "The mod site didn't find this mod.".into())
}

/// Look up each link on its mod site, asking each site once.
async fn resolve_links(app: &AppState, key: &str, links: Vec<creator::ModLink>) -> CmdResult<Vec<CreatorMod>> {
    resolve_links_for(app, key, links, None).await
}

/// Like `resolve_links`, for a given Minecraft version and loader instead of the chosen one.
async fn resolve_links_for(app: &AppState, key: &str, links: Vec<creator::ModLink>, target: Option<minecraft::Target>) -> CmdResult<Vec<CreatorMod>> {
    let game = game_or_err(key)?;
    let mut keys = key_info(app);
    if target.is_some() {
        keys.minecraft = target;
    }
    let mut groups: Vec<(Source, Vec<String>)> = Vec::new();
    let mut problems: Vec<Option<String>> = Vec::new();
    for l in &links {
        match source_for_link(&game, l) {
            Ok(src) => {
                match groups.iter_mut().find(|(s, _)| *s == src) {
                    Some((_, ids)) => ids.push(l.id.clone()),
                    None => groups.push((src, vec![l.id.clone()])),
                }
                problems.push(None);
            }
            Err(e) => problems.push(Some(e)),
        }
    }
    let mut found: std::collections::HashMap<(String, String), platforms::SearchResult> = Default::default();
    let mut site_errors: std::collections::HashMap<String, String> = Default::default();
    for (src, ids) in groups {
        match platforms::lookup(src, &ids, &keys).await {
            Ok(map) => {
                for (id, r) in map { found.insert((src.id().to_string(), id.to_lowercase()), r); }
            }
            Err(e) => { site_errors.insert(src.id().to_string(), e); }
        }
    }
    Ok(links
        .into_iter()
        .zip(problems)
        .map(|(link, problem)| {
            let result = found.get(&(link.site.clone(), link.id.to_lowercase())).cloned();
            let problem = problem
                .or_else(|| site_errors.get(&link.site).cloned())
                .or_else(|| result.is_none().then(|| "The mod site didn't find this mod. It may have been removed.".to_string()));
            CreatorMod { link, result, problem }
        })
        .collect())
}

/// Read a YouTube link (or pasted description text) and look up the mods it links to.
#[tauri::command]
async fn read_creator_link(key: String, input: String, app: TauriState<'_, AppState>) -> CmdResult<CreatorDraft> {
    let input = input.trim();
    if input.is_empty() { return Err("Paste a YouTube link, or the video's description.".into()); }
    if let Some(shared) = share::open(input).await {
        return open_shared(&app, &key, shared?).await;
    }
    let (video, text) = match creator::youtube_id(input).filter(|_| !input.contains(char::is_whitespace)) {
        Some(id) => {
            let v = creator::fetch_video(&id).await?;
            let text = v.description.clone();
            (Some(v), text)
        }
        None => (None, input.to_string()),
    };
    let links = creator::parse(&text);
    let found_links = text.matches("http").count();
    if links.is_empty() {
        return Err(if video.is_some() {
            "No mod links in that video's description. Modnip reads links to Nexus Mods, CurseForge, Thunderstore, Modrinth and BeatSaver.".into()
        } else {
            "No mod links in that text. Modnip reads links to Nexus Mods, CurseForge, Thunderstore, Modrinth and BeatSaver.".into()
        });
    }
    let mods = resolve_links(&app, &key, links).await?;
    Ok(CreatorDraft { video, name: None, mods, found_links, minecraft: None, by: None, description: None, avatar: None, by_profile: String::new() })
}

async fn open_shared(app: &AppState, key: &str, shared: share::Shared) -> CmdResult<CreatorDraft> {
    if shared.g != key {
        let name = games::by_key(&shared.g).map(|g| g.name).unwrap_or("another game");
        return Err(format!("This loadout is for {name}. Open that game first, then try again."));
    }
    let links = shared.links();
    let found_links = links.len();
    let mods = resolve_links(app, key, links).await?;
    let by = Some(clean_text(&shared.c, 40)).filter(|c| !c.is_empty());
    let description = Some(clean_text(&shared.d, 300)).filter(|d| !d.is_empty());
    let avatar = Some(shared.a).filter(|a| (a.starts_with("data:image/png;base64,") || a.starts_with("https://cdn.discordapp.com/")) && a.len() <= 8000);
    Ok(CreatorDraft { video: None, name: Some(shared.n), mods, found_links, minecraft: None, by, description, avatar, by_profile: shared.u })
}

/// One of your loadouts with what its mods' sites say about them, to show like a collection.
#[tauri::command]
async fn view_loadout(key: String, name: String, app: TauriState<'_, AppState>) -> CmdResult<CreatorDraft> {
    let (shared, left_out) = shared_loadout(&app, &key, &name)?;
    let links = shared.links();
    let found_links = links.len();
    let mut mods = resolve_links(&app, &key, links).await?;
    // Mods added from a zip or folder have no site: list them by name.
    for n in left_out {
        mods.push(CreatorMod { link: creator::ModLink { url: String::new(), site: String::new(), site_game: String::new(), id: n.clone(), label: n, group: String::new(), note: "Added by hand".into() }, result: None, problem: None });
    }
    Ok(CreatorDraft { video: None, name: Some(name), mods, found_links, minecraft: None, by: None, description: None, avatar: None, by_profile: String::new() })
}

/// Settings → Profile: your display name, and your picture as a data URL.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    name: String,
    avatar: Option<String>,
    /// The profile card's cover; None for Modnip's grass field.
    cover: Option<String>,
    bio: String,
    /// The profile card was turned on by hand, so it shows without a Discord sign-in too.
    card: bool,
    /// The profile card was turned off. Otherwise it shows whenever you're signed in with Discord.
    card_hidden: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CardGame {
    key: String,
    mods: usize,
    loadouts: Vec<String>,
}

/// What the profile card shows, worked out on this PC: the games you mod, counts, and what's running.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProfileCard {
    games: Vec<CardGame>,
    shares: u32,
    /// The game running now (launched from Modnip or not), and its loadout in use.
    playing: Option<(String, Option<String>)>,
}

#[tauri::command]
fn profile_card(app: TauriState<AppState>) -> ProfileCard {
    let data = app.data.lock().unwrap();
    let statuses = service::detect_games(&data, &steam::find_installed());
    let mut games: Vec<CardGame> = statuses.iter().filter_map(|s| {
        let mods = service::list_mods(&data, &s.key).len();
        let loadouts = data.game_ref(&s.key).map(|g| g.presets.iter().map(|p| p.name.clone()).collect()).unwrap_or_default();
        (mods > 0).then(|| CardGame { key: s.key.clone(), mods, loadouts })
    }).collect();
    games.sort_by(|a, b| b.mods.cmp(&a.mods));
    let playing = statuses.iter()
        .filter(|s| games.iter().any(|g| g.key == s.key))
        .find(|s| s.install_dir.as_deref().is_some_and(|d| running::game_running(Path::new(d))))
        .map(|s| (s.key.clone(), data.game_ref(&s.key).map(|g| g.active_preset.clone()).filter(|p| !p.is_empty())));
    ProfileCard { games, shares: data.shares_made, playing }
}

#[tauri::command]
fn set_profile_bio(bio: String, app: TauriState<AppState>) -> CmdResult<()> {
    let mut data = app.data.lock().unwrap();
    data.profile_bio = clean_text(&bio, 120);
    state::save(&data, &app.path).map_err(err)
}

/// What kind of picture some bytes are, from how the file starts: (extension, MIME type, animated).
fn picture_kind(bytes: &[u8]) -> Option<(&'static str, &'static str, bool)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        // An animated PNG has an acTL chunk before its image data.
        let head = &bytes[..bytes.len().min(4096)];
        let animated = head.windows(4).any(|w| w == b"acTL");
        Some(("png", "image/png", animated))
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(("gif", "image/gif", true))
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(("jpg", "image/jpeg", false))
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(("webp", "image/webp", true))
    } else {
        None
    }
}

const PICTURE_EXTS: [&str; 4] = ["png", "gif", "jpg", "webp"];

/// The saved avatar or cover, whatever kind it is: its file and bytes.
fn stored_picture(base: &str) -> Option<(PathBuf, Vec<u8>)> {
    PICTURE_EXTS.iter().map(|e| state::app_dir().join(format!("{base}.{e}"))).find(|p| p.is_file())
        .and_then(|p| std::fs::read(&p).ok().map(|b| (p, b)))
}

fn remove_picture(base: &str) {
    for e in PICTURE_EXTS { let _ = std::fs::remove_file(state::app_dir().join(format!("{base}.{e}"))); }
}

fn picture_url(base: &str) -> Option<String> {
    let (_, bytes) = stored_picture(base)?;
    let (_, mime, _) = picture_kind(&bytes)?;
    Some(format!("data:{mime};base64,{}", base64_std(&bytes)))
}

/// Keep a picture: animated ones (GIF, animated PNG, WebP) exactly as they are, so they keep
/// moving; still ones resized with `fit` and saved as PNG (or JPG for a photo cover).
fn save_picture(base: &str, bytes: &[u8], max_bytes: usize, fit: impl Fn(image::DynamicImage) -> image::DynamicImage) -> CmdResult<()> {
    let (ext, _, animated) = picture_kind(bytes).ok_or("That isn't a picture Modnip can use. Choose a PNG, JPG, GIF or WebP.")?;
    std::fs::create_dir_all(state::app_dir()).map_err(err)?;
    if animated {
        if bytes.len() > max_bytes {
            return Err(format!("That picture is too big: keep animated ones under {} MB.", max_bytes / (1024 * 1024)));
        }
        remove_picture(base);
        return std::fs::write(state::app_dir().join(format!("{base}.{ext}")), bytes).map_err(err);
    }
    let img = image::load_from_memory(bytes).map_err(|_| "That picture couldn't be read.".to_string())?;
    let out = fit(img);
    remove_picture(base);
    let (format, ext) = if ext == "jpg" { (image::ImageFormat::Jpeg, "jpg") } else { (image::ImageFormat::Png, "png") };
    out.save_with_format(state::app_dir().join(format!("{base}.{ext}")), format).map_err(err)
}

fn read_picture_file(path: &str, max_bytes: usize) -> CmdResult<Vec<u8>> {
    let len = std::fs::metadata(path).map(|m| m.len() as usize).unwrap_or(0);
    if len > max_bytes * 4 { return Err("That picture is too big.".into()); }
    std::fs::read(path).map_err(|e| format!("Couldn't read that picture: {e}"))
}

/// The square middle of a picture, at `side` pixels.
fn square(img: image::DynamicImage, side: u32, filter: image::imageops::FilterType) -> image::DynamicImage {
    let s = img.width().min(img.height());
    img.crop_imm((img.width() - s) / 2, (img.height() - s) / 2, s, s).resize_exact(side, side, filter)
}

#[tauri::command]
fn get_profile(app: TauriState<AppState>) -> Profile {
    let (name, bio, card, card_hidden) = { let d = app.data.lock().unwrap(); (d.display_name.clone(), d.profile_bio.clone(), d.profile_card, d.profile_card_hidden) };
    Profile { name, avatar: picture_url("avatar"), cover: picture_url("cover"), bio, card, card_hidden }
}

#[tauri::command]
fn set_profile_card(on: bool, app: TauriState<AppState>) -> CmdResult<()> {
    let mut data = app.data.lock().unwrap();
    data.profile_card = on;
    data.profile_card_hidden = !on;
    state::save(&data, &app.path).map_err(err)
}

#[tauri::command]
fn set_display_name(name: String, app: TauriState<AppState>) -> CmdResult<()> {
    let clean: String = name.trim().chars().filter(|c| !c.is_control()).take(40).collect();
    let mut data = app.data.lock().unwrap();
    data.display_name = clean;
    state::save(&data, &app.path).map_err(err)
}

/// One of Modnip's own avatars (a PNG the window sends), kept like a chosen picture.
#[tauri::command]
fn set_avatar_png(data: Vec<u8>) -> CmdResult<()> {
    if data.len() > 512 * 1024 { return Err("That picture is too big.".into()); }
    save_picture("avatar", &data, 512 * 1024, |img| img.resize_exact(128, 128, image::imageops::FilterType::Nearest))
}

/// Your picture: a still one is cropped square and kept at 128 × 128; an animated one as it is
/// (up to 2 MB). None removes it.
#[tauri::command]
fn set_avatar(path: Option<String>) -> CmdResult<()> {
    let Some(path) = path else { remove_picture("avatar"); return Ok(()) };
    let bytes = read_picture_file(&path, 2 * 1024 * 1024)?;
    save_picture("avatar", &bytes, 2 * 1024 * 1024, |img| square(img, 128, image::imageops::FilterType::Lanczos3))
}

/// Your profile card's cover: a still one is kept at most 1200 px wide; an animated one as it is
/// (up to 6 MB). None removes it, back to Modnip's grass field.
#[tauri::command]
fn set_cover(path: Option<String>) -> CmdResult<()> {
    let Some(path) = path else { remove_picture("cover"); return Ok(()) };
    let bytes = read_picture_file(&path, 6 * 1024 * 1024)?;
    save_picture("cover", &bytes, 6 * 1024 * 1024, |img| if img.width() > 1200 { img.resize(1200, 1200, image::imageops::FilterType::Lanczos3) } else { img })
}

// Your own artwork for a game

/// The picture files are named after what's in them, so the window can keep each one it has loaded.
#[tauri::command]
async fn get_artwork(file: String) -> CmdResult<String> {
    if !artwork::safe_name(&file) { return Err("That picture isn't Modnip's.".into()); }
    let bytes = std::fs::read(sync::art_dir().join(&file)).map_err(|e| format!("Couldn't read that picture: {e}"))?;
    Ok(format!("data:{};base64,{}", artwork::mime(&file), base64_std(&bytes)))
}

async fn use_artwork(app: &AppState, key: String, slot: String, bytes: Vec<u8>) -> CmdResult<()> {
    let (k, s) = (key.clone(), slot.clone());
    // Resizing a big picture takes a moment, so it stays off the main thread.
    let file = tauri::async_runtime::spawn_blocking(move || artwork::store(&sync::art_dir(), &k, &s, &bytes)).await.map_err(err)??;
    let mut data = app.data.lock().unwrap();
    artwork::choose(&mut data, &sync::art_dir(), &key, &slot, file, service::now());
    save(app, &data)
}

/// Use a picture from this PC as a game's icon, hero image or logo.
#[tauri::command]
async fn set_artwork_file(key: String, slot: String, path: String, app: TauriState<'_, AppState>) -> CmdResult<()> {
    game_or_err(&key)?;
    if std::fs::metadata(&path).is_ok_and(|m| m.len() as usize > artwork::MAX_BYTES) {
        return Err("That picture is too big: choose one under 20 MB.".into());
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("Couldn't read that picture: {e}"))?;
    use_artwork(&app, key, slot, bytes).await
}

/// Use a picture from SteamGridDB.
#[tauri::command]
async fn set_artwork_url(key: String, slot: String, url: String, app: TauriState<'_, AppState>) -> CmdResult<()> {
    game_or_err(&key)?;
    let bytes = artwork::download(&url).await?;
    use_artwork(&app, key, slot, bytes).await
}

/// Back to the usual picture.
#[tauri::command]
fn clear_artwork(key: String, slot: String, app: TauriState<AppState>) -> CmdResult<()> {
    game_or_err(&key)?;
    if !artwork::slot_ok(&slot) { return Err("Unknown kind of artwork.".into()); }
    let mut data = app.data.lock().unwrap();
    artwork::choose(&mut data, &sync::art_dir(), &key, &slot, String::new(), service::now());
    save(&app, &data)
}

fn steamgriddb_key(app: &AppState) -> CmdResult<String> {
    app.keys.lock().unwrap().get("steamgriddb").cloned().ok_or_else(|| "Add your SteamGridDB API key in Settings → Mod sites first.".into())
}

/// SteamGridDB's games for a name; with none, the ones that fit this game, best first.
#[tauri::command]
async fn artwork_games(key: String, query: Option<String>, app: TauriState<'_, AppState>) -> CmdResult<Vec<artwork::GridGame>> {
    let game = game_or_err(&key)?;
    let api_key = steamgriddb_key(&app)?;
    if let Some(q) = query {
        return artwork::search(&q, &api_key).await;
    }
    if let Some(id) = game.steam_appid {
        if let Some(found) = artwork::steam_game(id, &api_key).await? {
            return Ok(vec![found]);
        }
    }
    artwork::search(game.name, &api_key).await
}

#[tauri::command]
async fn artwork_images(slot: String, game: u64, page: u32, app: TauriState<'_, AppState>) -> CmdResult<artwork::GridImages> {
    let api_key = steamgriddb_key(&app)?;
    artwork::images(&slot, game, page, &api_key).await
}

fn base64_std(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len() * 4 / 3 + 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// Which game a shared loadout link or file is for, so the window can switch to it.
#[tauri::command]
async fn shared_game(input: String) -> Option<String> {
    let text = if Path::new(input.trim()).is_file() { std::fs::read_to_string(input.trim()).ok()? } else { input };
    share::open(&text).await?.ok().map(|s| s.g)
}

/// Open a shared loadout file (.modnip-loadout).
#[tauri::command]
async fn open_loadout_file(key: String, path: String, app: TauriState<'_, AppState>) -> CmdResult<CreatorDraft> {
    let text = std::fs::read_to_string(&path).map_err(|e| format!("Couldn't read that file: {e}"))?;
    let shared = share::read(&text).ok_or("That file isn't a Modnip loadout.")?;
    open_shared(&app, &key, shared).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ShareInfo {
    link: String,
    /// A short modnip.app link; false when modnip.app couldn't be reached and the link holds the whole loadout.
    short: bool,
    included: usize,
    /// Mods added by hand (not from a mod site), which can't be shared.
    left_out: Vec<String>,
}

fn shared_loadout(app: &AppState, key: &str, name: &str) -> CmdResult<(share::Shared, Vec<String>)> {
    let game = game_or_err(key)?;
    let data = app.data.lock().unwrap();
    let g = data.game_ref(key).ok_or("This game has no loadouts.")?;
    let preset = g.presets.iter().find(|p| p.name == name).ok_or("That loadout wasn't found.")?;
    let mut mods = Vec::new();
    let mut left_out = Vec::new();
    for m in &preset.mods {
        let site_game = g.origins.get(m).and_then(|o| {
            game.sources.iter().find(|s| s.id() == o.source).map(|s| match s {
                Source::Nexus(d) => d.to_string(),
                Source::Thunderstore(c) => c.to_string(),
                Source::CurseForge { game_id: platforms::CF_MINECRAFT, .. } | Source::Modrinth => "minecraft".to_string(),
                Source::BeatSaver => beatsaver::KEY.to_string(),
                Source::CurseForge { .. } => "wow".to_string(),
            }).map(|sg| (o, sg))
        });
        match site_game {
            Some((o, sg)) => {
                let id = match o.source.as_str() {
                    "thunderstore" => o.id.splitn(3, '-').take(2).collect::<Vec<_>>().join("-"),
                    _ => o.id.split(':').next().unwrap_or(&o.id).to_string(),
                };
                mods.push([o.source.clone(), sg, id, m.clone()]);
            }
            None => left_out.push(m.clone()),
        }
    }
    let c = data.display_name.clone();
    let d = preset.description.clone();
    Ok((share::Shared { v: 1, n: name.to_string(), g: key.to_string(), m: mods, c, d, i: String::new(), a: String::new(), u: String::new(), l: String::new() }, left_out))
}

/// A link that opens one of your loadouts in someone else's Modnip: a short modnip.app link,
/// or, if modnip.app can't be reached, a long one that holds the whole loadout.
#[tauri::command]
async fn share_loadout(key: String, name: String, icon: Option<String>, app: TauriState<'_, AppState>) -> CmdResult<ShareInfo> {
    let (mut shared, left_out) = shared_loadout(&app, &key, &name)?;
    // The game's icon from the sidebar, for the share page's header (short links only).
    if let Some(i) = icon.filter(|i| i.starts_with("data:image/png;base64,") && i.len() <= 8000) { shared.i = i; }
    // Your avatar travels too when it's small (Modnip's own are about 330 bytes); a photo stays here.
    if let Some((_, bytes)) = stored_picture("avatar") {
        if bytes.len() <= 4096 && matches!(picture_kind(&bytes), Some(("png", _, false))) { shared.a = format!("data:image/png;base64,{}", base64_std(&bytes)); }
    }
    if shared.m.is_empty() {
        return Err("Nothing to share: mods added from a zip or folder can't be shared.".into());
    }
    let session = app.keys.lock().unwrap().get(account::SESSION_KEY).cloned();
    let (link, short) = match share::shorten(&shared, session.as_deref()).await {
        Ok(url) => (url, true),
        Err(e) => {
            applog::info("share", &format!("No short link, using the long one: {e}"));
            (shared.link(), false)
        }
    };
    {
        let mut data = app.data.lock().unwrap();
        data.shares_made = data.shares_made.saturating_add(1);
        let _ = state::save(&data, &app.path);
    }
    Ok(ShareInfo { link, short, included: shared.m.len(), left_out })
}

/// Settings → Discord channel: where loadouts are posted ("••••a1b2"), if a webhook is saved.
#[tauri::command]
fn get_discord_webhook(app: TauriState<AppState>) -> Option<String> {
    app.keys.lock().unwrap().get(discord::KEY).map(|w| keys::hint(w.split('?').next().unwrap_or(w)))
}

/// Check a channel's webhook with Discord, then save it with the API keys. Gives the webhook's name.
#[tauri::command]
async fn set_discord_webhook(url: String, app: TauriState<'_, AppState>) -> CmdResult<String> {
    let hook = discord::webhook(&url).ok_or("That isn't a Discord webhook. Its address starts with https://discord.com/api/webhooks/.")?;
    // The token on its own too, in case only that part ends up in a message.
    applog::add_secret(&hook);
    if let Some(token) = hook.split('?').next().and_then(|h| h.rsplit('/').next()) { applog::add_secret(token); }
    let name = discord::check(&hook).await?;
    let mut keys = app.keys.lock().unwrap();
    keys.insert(discord::KEY.into(), hook);
    keys::save(&keys, &app.keys_path).map_err(err)?;
    Ok(clean_text(&name, 80))
}

#[tauri::command]
fn delete_discord_webhook(app: TauriState<AppState>) -> CmdResult<()> {
    let mut keys = app.keys.lock().unwrap();
    keys.remove(discord::KEY);
    keys::save(&keys, &app.keys_path).map_err(err)
}

/// Post one of your loadouts to your Discord channel, as a card with its mods and its link.
#[tauri::command]
async fn post_loadout_to_discord(key: String, name: String, link: String, app: TauriState<'_, AppState>) -> CmdResult<()> {
    let hook = app.keys.lock().unwrap().get(discord::KEY).cloned().ok_or("Add your Discord channel's webhook in Settings → Discord channel first.")?;
    // A long link (made when modnip.app can't be reached) doesn't fit in a card.
    if share::short_id(&link).is_none() {
        return Err("Couldn't reach modnip.app. Try again in a minute.".into());
    }
    let (shared, _) = shared_loadout(&app, &key, &name)?;
    let account = app.data.lock().unwrap().discord.clone();
    let (by, picture) = account.map(|a| (a.name, a.avatar)).unwrap_or((shared.c.clone(), String::new()));
    discord::post(&hook, &shared, game_or_err(&key)?.name, &link, &by, &picture).await
}

/// The loadouts you've shared while signed in, from modnip.app.
#[tauri::command]
async fn shared_links(app: TauriState<'_, AppState>) -> CmdResult<Vec<account::SharedLink>> {
    account::shared_links(&session_token(&app).ok_or(NOT_SIGNED_IN)?).await
}

/// Change a shared loadout's name, description, or whether it's on your public profile. Its link stays.
/// With `mods_from` (a game and one of its loadouts), its mods become that loadout's.
#[tauri::command]
async fn change_shared_link(id: String, name: Option<String>, description: Option<String>, hidden: Option<bool>, mods_from: Option<(String, String)>, app: TauriState<'_, AppState>) -> CmdResult<account::SharedLink> {
    let token = session_token(&app).ok_or(NOT_SIGNED_IN)?;
    let mut change = serde_json::Map::new();
    if let Some(n) = name {
        let n = clean_text(&n, 80);
        if n.is_empty() { return Err("Give the loadout a name.".into()); }
        change.insert("n".into(), n.into());
    }
    if let Some(d) = description { change.insert("d".into(), clean_text(&d, 300).into()); }
    if let Some(h) = hidden { change.insert("hidden".into(), h.into()); }
    if let Some((key, loadout)) = mods_from {
        let (shared, _) = shared_loadout(&app, &key, &loadout)?;
        if shared.m.is_empty() { return Err("Mods added from a zip or folder can't be shared.".into()); }
        change.insert("m".into(), serde_json::to_value(&shared.m).map_err(err)?);
    }
    account::change_link(&token, &id, change.into()).await
}

#[tauri::command]
async fn delete_shared_link(id: String, app: TauriState<'_, AppState>) -> CmdResult<()> {
    account::delete_link(&session_token(&app).ok_or(NOT_SIGNED_IN)?, &id).await
}

const NOT_SIGNED_IN: &str = "Sign in with Discord in Settings → Profile first.";

/// Your public profile page on modnip.app: whether it's on, and its address.
#[tauri::command]
async fn get_public_profile(app: TauriState<'_, AppState>) -> CmdResult<account::PublicProfile> {
    account::public_profile(&session_token(&app).ok_or(NOT_SIGNED_IN)?).await
}

/// Turn your public profile on (or update what's on it) or off. `links` and `card` are the socials and the
/// parts of the profile card to show; left out, they stay as they are.
#[tauri::command]
async fn set_public_profile(on: bool, links: Option<serde_json::Value>, card: Option<serde_json::Value>, app: TauriState<'_, AppState>) -> CmdResult<account::PublicProfile> {
    let token = session_token(&app).ok_or(NOT_SIGNED_IN)?;
    let bio = app.data.lock().unwrap().profile_bio.clone();
    account::set_public_profile(&token, on, &bio, links, card).await
}

/// Whether you're a verified creator, and what you've sent in for approval.
#[tauri::command]
async fn creator_status(app: TauriState<'_, AppState>) -> CmdResult<serde_json::Value> {
    account::creator_status(&session_token(&app).ok_or(NOT_SIGNED_IN)?).await
}

/// Open the page at Discord that asks to share your linked YouTube and Twitch channels.
#[tauri::command]
async fn creator_connect(app: TauriState<'_, AppState>, app_handle: tauri::AppHandle) -> CmdResult<()> {
    let url = account::creator_connect_url(&session_token(&app).ok_or(NOT_SIGNED_IN)?).await?;
    app_handle.opener().open_url(url, None::<&str>).map_err(err)
}

#[tauri::command]
async fn creator_signup(about: String, channel: String, app: TauriState<'_, AppState>) -> CmdResult<serde_json::Value> {
    account::creator_signup(&session_token(&app).ok_or(NOT_SIGNED_IN)?, &about, &channel).await
}

#[tauri::command]
async fn creator_loadout(id: String, video: String, summary: String, minecraft: String, app: TauriState<'_, AppState>) -> CmdResult<serde_json::Value> {
    account::creator_loadout(&session_token(&app).ok_or(NOT_SIGNED_IN)?, &id, &video, &summary, &minecraft).await
}

#[tauri::command]
async fn withdraw_submission(id: String, app: TauriState<'_, AppState>) -> CmdResult<serde_json::Value> {
    account::withdraw_submission(&session_token(&app).ok_or(NOT_SIGNED_IN)?, &id).await
}

/// Save one of your loadouts as a file to send to someone.
#[tauri::command]
fn save_loadout_file(key: String, name: String, path: String, app: TauriState<AppState>) -> CmdResult<()> {
    let (shared, _) = shared_loadout(&app, &key, &name)?;
    std::fs::write(&path, serde_json::to_string_pretty(&shared).map_err(err)?).map_err(|e| format!("Couldn't save the file: {e}"))
}

/// Watch the Downloads folder for a mod being downloaded by hand, and add it when it's done.
#[tauri::command]
async fn watch_download(key: String, source: String, id: String, name: String, file: Option<String>, loadout: Option<String>, app_handle: tauri::AppHandle) -> CmdResult<String> {
    use tauri::Manager;
    let game = game_or_err(&key)?;
    let folder = downloads::folder().ok_or("Couldn't find your Downloads folder.")?;
    // Only a bare file name in the Downloads folder.
    let file = file.filter(|f| !f.is_empty() && !f.contains(['/', '\\']) && f != "." && f != "..");
    let loadout = loadout.filter(|l| !l.trim().is_empty());
    // CurseForge pages name the mod by slug. Its number is what finds the copy you have, and its updates.
    let mut slug = String::new();
    let mut id = id;
    if source == "curseforge" && !id.is_empty() && modinfo::base_id(&source, &id).parse::<u64>().is_err() {
        let cf_key = key_info(&app_handle.state::<AppState>()).curseforge;
        let game_id = game.sources.iter().find_map(|s| match s { Source::CurseForge { game_id, .. } => Some(*game_id), _ => None });
        slug = id.clone();
        if let Some(g) = game_id {
            match platforms::curseforge_id_for_slug(g, &slug, &cf_key).await {
                Ok(Some(n)) => id = n,
                Ok(None) => {}
                Err(e) => applog::info("downloads", &format!("Couldn't look up {slug} on CurseForge: {e}")),
            }
        }
    }
    if downloads::add(downloads::Watch { key, source, id, slug, name, file, loadout, since: std::time::SystemTime::now() }) {
        std::thread::spawn(move || downloads::run(|found| downloaded(&app_handle, found)));
    }
    Ok(folder.to_string_lossy().to_string())
}

/// The installed mod a finished download is a new copy of, if any. Going by the file's name
/// isn't enough: browsers save a second "Mod-1.zip" as "Mod-1 (1).zip".
fn installed_copy(data: &state::State, w: &downloads::Watch, file: &str) -> Option<String> {
    if w.source.is_empty() || w.id.is_empty() {
        return None;
    }
    let names = service::mod_names(data, &w.key);
    let origins = data.game_ref(&w.key).map(|g| g.origins.clone()).unwrap_or_default();
    let base = |id: &str| modinfo::base_id(&w.source, id).split(':').next().unwrap_or_default().to_lowercase();
    let same_mod = |n: &&String, id: &str| !id.is_empty() && origins.get(*n).is_some_and(|o| o.source == w.source && base(&o.id) == base(id));
    if w.source == "nexus" {
        // One Nexus page can have several files that are all kept (a main file and optional
        // ones), so the part of the file's name before the mod's number has to match too.
        let id = base(&w.id);
        let title = |n: &str| n.split_once(&format!("-{id}-")).map(|(t, _)| modinfo::squash(t)).filter(|t| !t.is_empty());
        let want = title(file)?;
        return names.iter().find(|n| same_mod(n, &w.id) && title(n).as_ref() == Some(&want)).cloned();
    }
    if let Some(n) = names.iter().find(|n| same_mod(n, &w.id)).or_else(|| names.iter().find(|n| same_mod(n, &w.slug))) {
        return Some(n.clone());
    }
    // A copy added by hand, with no record of where it came from: by name.
    let want = modinfo::squash(&w.slug);
    names.iter().find(|n| !want.is_empty() && !origins.contains_key(*n) && modinfo::squash(modinfo::without_version(n)) == want).cloned()
}

/// Add a finished archive to the game, in place of the copy already installed when there is
/// one (which keeps its name, loadouts and on/off state). Returns its name, and whether it
/// replaced a copy.
fn add_download(data: &mut state::State, w: &downloads::Watch, path: &Path) -> CmdResult<(String, bool)> {
    let file = downloads::original_name(&path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default());
    if let Some(slot) = session_app::slot_for_file(data, &w.key, &w.source, &w.id, &file) {
        let added = service::add_mod_zip(data, &w.key, path, Some(&slot.folder)).map_err(err)?;
        slot.fill(data, &w.key);
        return Ok((added, false));
    }
    let existing = installed_copy(data, w, &file);
    let had = service::mod_names(data, &w.key);
    let added = service::add_mod_zip(data, &w.key, path, existing.as_deref()).map_err(err)?;
    // From a site Modnip doesn't know (added in the extension), there's nothing to check for updates.
    if !w.source.is_empty() {
        // Which file of the mod it is isn't known, only its name, so don't keep a file number.
        let id = if w.source == "curseforge" { modinfo::base_id(&w.source, &w.id) } else { w.id.clone() };
        let version = if w.source == "curseforge" { file } else { String::new() };
        data.game(&w.key).origins.insert(added.clone(), state::Origin { source: w.source.clone(), id, version, ..Default::default() });
    }
    // The folder inside the archive can also be one that's already there.
    let updated = had.contains(&added);
    if !updated || w.loadout.is_some() {
        service::set_enabled(data, &w.key, &added, true);
    }
    Ok((added, updated))
}

/// Add a finished download, and tell the window.
fn downloaded(handle: &tauri::AppHandle, found: downloads::Found) {
    use tauri::{Emitter, Manager};
    let file = |p: &Path| p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    match found {
        downloads::Found::Matched(w, path) => {
            let app = handle.state::<AppState>();
            let added = {
                let mut data = app.data.lock().unwrap();
                let jar = minecraft::is_minecraft(&w.key) && file(&path).to_lowercase().ends_with(".jar");
                let added = if jar {
                    add_mc_jar(&mut data, &w, &path).map(|added| {
                        // The session's copy waits for the sync, so it isn't on beside your own.
                        if !session::borrowed(&data, &w.key).contains(&added) { service::set_enabled(&mut data, &w.key, &added, true); }
                        (added, false)
                    })
                } else {
                    add_download(&mut data, &w, &path)
                };
                added.and_then(|(added, updated)| {
                    if let Some(l) = &w.loadout { add_to_loadout(&mut data, &w.key, l, &added); }
                    finish(&app, &mut data, &w.key, Vec::new()).map(|_| (added, updated))
                })
            };
            match added {
                Ok((name, updated)) => {
                    applog::info("downloads", &format!("{} {name} from {}", if updated { "Updated" } else { "Added" }, file(&path)));
                    let _ = handle.emit("download-added", serde_json::json!({ "key": w.key, "name": name, "mod": w.name, "file": file(&path), "loadout": w.loadout, "updated": updated }));
                }
                Err(e) => {
                    applog::error("downloads", &e);
                    let _ = handle.emit("download-failed", serde_json::json!({ "key": w.key, "mod": w.name, "file": file(&path), "error": e }));
                }
            }
        }
        downloads::Found::NotArchive(w, path) => {
            let _ = handle.emit("download-failed", serde_json::json!({ "key": w.key, "mod": w.name, "file": file(&path),
                "error": "Modnip can only add .zip and .7z files. Unpack it and use Add folder." }));
        }
        downloads::Found::Unmatched(path) => {
            let _ = handle.emit("download-unmatched", serde_json::json!({ "file": file(&path) }));
        }
    }
}

/// The worlds in Minecraft's saves folder, for data packs.
#[tauri::command]
fn mc_worlds(key: String, app: TauriState<AppState>) -> Vec<String> {
    let data = app.data.lock().unwrap();
    current_status(&key, &data).ok().and_then(|s| s.install_dir).map(|d| minecraft::worlds(Path::new(&d))).unwrap_or_default()
}

/// What a file added by hand to Minecraft is: "mod", "resourcepack", "shader", "datapack", or None.
#[tauri::command]
fn inspect_mc_file(path: String) -> Option<String> {
    minecraft::detect_kind(Path::new(&path)).map(str::to_string)
}

/// Add a file to Minecraft by hand, kept as it is: a .jar mod for the chosen version, or a
/// resource pack, shader or data pack (.zip) for every version. Data packs go in `world`.
#[tauri::command]
fn add_mc_file(key: String, path: String, kind: String, world: Option<String>, app: TauriState<AppState>) -> CmdResult<String> {
    if !minecraft::is_minecraft(&key) { return Err("Only for Minecraft.".into()); }
    let path = Path::new(&path);
    let filename = path.file_name().map(|f| f.to_string_lossy().to_string()).ok_or("That isn't a file.")?;
    if !path.is_file() { return Err("That isn't a file. Zip a pack's folder first, then add the zip.".into()); }
    let kind = match kind.as_str() { "mod" | "resourcepack" | "shader" | "datapack" => kind, _ => return Err("Choose what it is.".into()) };
    if !minecraft::file_fits_kind(&kind, &filename) {
        return Err(if kind == "mod" { "Minecraft mods are .jar files.".into() } else { "Resource packs, shaders and data packs are added as .zip files.".into() });
    }
    let world = world.unwrap_or_default();
    if kind == "datapack" && !minecraft::valid_world(&world) { return Err("Choose the world the data pack goes in.".into()); }
    let mut data = app.data.lock().unwrap();
    let stem = filename.rsplit_once('.').map(|(s, _)| s).unwrap_or(&filename);
    let mut folder = clean_name(stem);
    if folder.is_empty() { folder = "Added by hand".into(); }
    let central = data.central_dir(&key);
    // Don't mix two different things into one folder.
    let base = folder.clone();
    let mut n = 2;
    while central.join(&folder).exists() && data.game_ref(&key).and_then(|g| g.origins.get(&folder)).is_none_or(|o| o.kind != if kind == "mod" { "" } else { kind.as_str() }) {
        folder = format!("{base} ({n})");
        n += 1;
    }
    // Mods are made for one version: keep it for the chosen one. Packs work across versions.
    let keep = if kind == "mod" {
        let target = service::mc_target(&data, &key).ok_or("Choose a Minecraft version first, at the top of the Minecraft page.")?;
        central.join(&folder).join(target.id())
    } else {
        central.join(&folder)
    };
    let _ = std::fs::remove_dir_all(&keep);
    std::fs::create_dir_all(&keep).map_err(err)?;
    std::fs::copy(path, keep.join(&filename)).map_err(err)?;
    let target_id = service::mc_target(&data, &key).map(|t| t.id());
    let origin = data.game(&key).origins.entry(folder.clone()).or_default();
    origin.version = stem.to_string();
    if kind == "mod" { if let Some(t) = target_id { origin.versions.insert(t, stem.to_string()); } }
    origin.kind = if kind == "mod" { String::new() } else { kind.clone() };
    if kind != "mod" { origin.side = "client".into(); }
    if kind == "datapack" { origin.world = world; origin.side = "server".into(); }
    state::save(&data, &app.path).map_err(err)?;
    applog::info("minecraft", &format!("added {folder} ({kind}) by hand"));
    Ok(folder)
}

/// Keep a Minecraft .jar from Downloads the way downloaded ones are: in
/// `<mod>/<version>-<loader>/`, for the chosen version.
fn add_mc_jar(data: &mut state::State, w: &downloads::Watch, path: &Path) -> CmdResult<String> {
    let target = service::mc_target(data, &w.key).ok_or("Choose a Minecraft version first, at the top of the Minecraft page.")?;
    let filename = path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    // For a mod session, beside your own version. It's turned on by the next sync.
    if let Some(slot) = session_app::slot_for_file(data, &w.key, &w.source, &w.id, &filename) {
        let keep = data.central_dir(&w.key).join(&slot.folder).join(target.id());
        let _ = std::fs::remove_dir_all(&keep);
        std::fs::create_dir_all(&keep).map_err(err)?;
        std::fs::copy(path, keep.join(downloads::original_name(&filename))).map_err(err)?;
        slot.fill(data, &w.key);
        return Ok(slot.folder);
    }
    let existing = data.game_ref(&w.key)
        .and_then(|g| g.origins.iter().find(|(_, o)| o.source == w.source && o.id == w.id).map(|(n, _)| n.clone()));
    let folder = existing.unwrap_or_else(|| {
        let clean = clean_name(&w.name);
        if clean.is_empty() { clean_name(filename.trim_end_matches(".jar")) } else { clean }
    });
    let keep = data.central_dir(&w.key).join(&folder).join(target.id());
    let _ = std::fs::remove_dir_all(&keep);
    std::fs::create_dir_all(&keep).map_err(err)?;
    std::fs::copy(path, keep.join(&filename)).map_err(err)?;
    let version = filename.trim_end_matches(".jar").to_string();
    let origin = data.game(&w.key).origins.entry(folder.clone()).or_default();
    origin.source = w.source.clone();
    origin.id = w.id.clone();
    origin.version = version.clone();
    origin.versions.insert(target.id(), version);
    Ok(folder)
}

/// Add a mod to a saved loadout, when that loadout exists.
fn add_to_loadout(data: &mut state::State, key: &str, loadout: &str, name: &str) {
    if let Some(p) = data.game(key).presets.iter_mut().find(|p| p.name == loadout) {
        if !p.mods.iter().any(|m| m == name) {
            p.mods.push(name.to_string());
            p.updated = service::now();
        }
    }
}

/// The shared Creator Loadouts for one game.
#[tauri::command]
async fn creator_catalogue(key: String, force: Option<bool>) -> CmdResult<creator::Catalogue> {
    let all = creator::catalogue(force.unwrap_or(false)).await?;
    let loadouts: Vec<creator::Entry> = all.loadouts.into_iter().filter(|e| e.game == key).collect();
    // Only the creators with loadouts for this game.
    let creators = all.creators.into_iter().filter(|c| loadouts.iter().any(|e| e.creator_id == c.id)).collect();
    Ok(creator::Catalogue { creators, loadouts })
}

/// Look up the mods of a catalogue loadout.
#[tauri::command]
async fn creator_entry_mods(key: String, id: String, app: TauriState<'_, AppState>) -> CmdResult<Vec<CreatorMod>> {
    let entry = creator::catalogue(false).await?.loadouts.into_iter().find(|e| e.id == id && e.game == key).ok_or("That loadout isn't in the list any more.")?;
    let target = minecraft::is_minecraft(&key).then(|| minecraft::Target::parse(&entry.minecraft)).flatten();
    resolve_links_for(&app, &key, entry.mods.iter().filter_map(creator::EntryMod::link).collect(), target).await
}

#[tauri::command]
async fn search_mods(key: String, source: String, query: String, kind: Option<String>, levels: Option<Vec<String>>, app: TauriState<'_, AppState>) -> CmdResult<Vec<platforms::SearchResult>> {
    let source = source_for(&key, &source)?;
    if source == Source::BeatSaver {
        return beatsaver::search(&query, &levels.unwrap_or_default()).await;
    }
    // Minecraft: mods, resource packs or shaders.
    let keys = platforms::KeyInfo { mc_kind: kind.unwrap_or_default(), ..key_info(&app) };
    platforms::search(source, query.trim(), &keys).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CollectionList {
    items: Vec<platforms::CollectionInfo>,
    /// Whether the app can download the mods in them.
    can_install: bool,
    install_note: Option<String>,
}

#[tauri::command]
async fn get_collections(key: String, source: String, app: TauriState<'_, AppState>) -> CmdResult<CollectionList> {
    let items = platforms::collections(source_for(&key, &source)?).await?;
    let keys = key_info(&app);
    let can_install = source != "nexus" || (keys.nexus.is_some() && keys.nexus_premium);
    let install_note = (!can_install).then(|| {
        "Installing collections needs Nexus Premium. You can still see their mods and open them on Nexus.".to_string()
    });
    Ok(CollectionList { items, can_install, install_note })
}

#[tauri::command]
async fn get_collection_mods(key: String, source: String, id: String) -> CmdResult<Vec<platforms::CollectionMod>> {
    platforms::collection_mods(source_for(&key, &source)?, &id).await
}

#[tauri::command]
async fn install_mod(
    key: String,
    source: String,
    id: String,
    name: String,
    version: String,
    world: Option<String>,
    kind: Option<String>,
    app: TauriState<'_, AppState>,
) -> CmdResult<Changed> {
    if key == minecraft::KEY && is_mc_source(&source) {
        return install_mc_in(&app, &key, &source, &id, &name, world.as_deref(), kind.as_deref()).await;
    }
    if source == community::SOURCE {
        return install_uploaded(&app, &key, &id, None).await;
    }
    let src = source_for(&key, &source)?;
    if src == Source::BeatSaver {
        return install_song(&app, &key, &id).await;
    }
    let url = platforms::download_url(src, &id, &key_info(&app)).await?;
    // Thunderstore packages are loose files, so name them after the package.
    let preferred = (source == "thunderstore").then(|| clean_name(&name));
    let added = download_and_add(&app, &key, &url, source == "thunderstore", preferred.as_deref()).await?;
    let mut data = app.data.lock().unwrap();
    service::set_enabled(&mut data, &key, &added, true);
    data.game(&key).origins.insert(added.clone(), state::Origin { source: source.clone(), id: id.clone(), version, ..Default::default() });
    finish(&app, &mut data, &key, Vec::new())
}

/// Install a mod someone uploaded to Modnip, or its newest version in place of the one called `have`.
/// Only the exact file that was approved is ever unpacked.
async fn install_uploaded(app: &AppState, key: &str, id: &str, have: Option<String>) -> CmdResult<Changed> {
    let m = community::find(id).await?;
    if m.game != key {
        return Err("That mod is for another game.".into());
    }
    let have = have.or_else(|| {
        let (origins, _) = origins_and_names(app, key);
        origins.into_iter().find(|(_, o)| o.source == community::SOURCE && o.id == id).map(|(n, _)| n)
    });
    let updating = have.is_some();
    let temp = state::app_dir().join("downloads").join(format!("{}.zip", m.id));
    platforms::download_with(&m.file.url, &temp, "", &|_, _| {}).await?;
    let added = community::verify(&temp, &m).and_then(|_| {
        let data = app.data.lock().unwrap();
        service::add_mod_zip(&data, key, &temp, Some(&have.unwrap_or_else(|| clean_name(&m.name)))).map_err(err)
    });
    let _ = std::fs::remove_file(&temp);
    let added = added?;
    let mut data = app.data.lock().unwrap();
    // An update stays on or off, as it was.
    if !updating { service::set_enabled(&mut data, key, &added, true); }
    data.game(key).origins.insert(added, state::Origin { source: community::SOURCE.into(), id: m.id, version: m.version, ..Default::default() });
    finish(app, &mut data, key, Vec::new())
}

/// Mods people uploaded to Modnip for a game, newest first.
#[tauri::command]
async fn uploaded_mods(key: String) -> CmdResult<Vec<community::Mod>> {
    let mut mods: Vec<_> = community::list().await?.mods.into_iter().filter(|m| m.game == key).collect();
    mods.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.name.cmp(&b.name)));
    Ok(mods)
}

/// What can be uploaded, and your published mods.
#[tauri::command]
async fn upload_status(app: TauriState<'_, AppState>) -> CmdResult<serde_json::Value> {
    account::mods(&session_token(&app).ok_or(NOT_SIGNED_IN)?).await
}

/// Send in a mod for approval.
#[tauri::command]
async fn upload_mod(path: String, about: serde_json::Value, app: TauriState<'_, AppState>) -> CmdResult<()> {
    community::upload(&session_token(&app).ok_or(NOT_SIGNED_IN)?, Path::new(&path), about).await
}

#[tauri::command]
async fn take_down_mod(id: String, app: TauriState<'_, AppState>) -> CmdResult<serde_json::Value> {
    account::take_down_mod(&session_token(&app).ok_or(NOT_SIGNED_IN)?, &id).await
}

#[tauri::command]
async fn report_mod(id: String, name: String, reason: String, app: TauriState<'_, AppState>) -> CmdResult<serde_json::Value> {
    account::report_mod(&session_token(&app).ok_or(NOT_SIGNED_IN)?, &id, &name, &reason).await
}

/// Download a Beat Saber song from BeatSaver and turn it on. One you already have is replaced
/// where it is, keeping its name and loadouts.
async fn install_song(app: &AppState, key: &str, id: &str) -> CmdResult<Changed> {
    let song = beatsaver::song(id).await?;
    let (origins, _) = origins_and_names(app, key);
    let have = origins.iter().find(|(_, o)| o.source == "beatsaver" && o.id.eq_ignore_ascii_case(id)).map(|(n, _)| n.clone());
    let added = download_and_add(app, key, &song.url, true, Some(&have.unwrap_or(song.folder))).await?;
    let mut data = app.data.lock().unwrap();
    service::set_enabled(&mut data, key, &added, true);
    data.game(key).origins.insert(added, state::Origin { source: "beatsaver".into(), id: id.to_lowercase(), version: song.version, ..Default::default() });
    finish(app, &mut data, key, Vec::new())
}

// Minecraft

/// Download a Minecraft mod's newest file for the chosen version and loader into
/// `<mod>/<version>-<loader>/`, turn it on, and do the same for the mods it needs.
/// Minecraft mods come from Modrinth or CurseForge, with files picked for the chosen version.
fn is_mc_source(source: &str) -> bool {
    source == "modrinth" || source == "curseforge"
}

#[cfg(test)]
async fn install_modrinth(app: &AppState, key: &str, project: &str, name: &str) -> CmdResult<Changed> {
    install_mc(app, key, "modrinth", project, name).await
}

async fn install_mc(app: &AppState, key: &str, source: &str, project: &str, name: &str) -> CmdResult<Changed> {
    install_mc_in(app, key, source, project, name, None, None).await
}

/// Like install_mc; `world` is the world a data pack goes in (it keeps its world when updated).
async fn install_mc_in(app: &AppState, key: &str, source: &str, project: &str, name: &str, world: Option<&str>, want: Option<&str>) -> CmdResult<Changed> {
    let target = service::mc_target(&app.data.lock().unwrap(), key).ok_or("Choose a Minecraft version first, at the top of the Minecraft page.")?;
    let cf_key = (source == "curseforge").then(|| key_info(app).curseforge);
    let site = if source == "curseforge" { "CurseForge" } else { "Modrinth" };
    let mut queue: Vec<(String, String, Option<String>)> = vec![(project.to_string(), name.to_string(), None)];
    let mut seen = std::collections::BTreeSet::new();
    let (mut notes, mut warnings) = (Vec::new(), Vec::new());
    let mut first = true;
    while let Some((id, title, needed_by)) = queue.pop() {
        if !seen.insert(id.clone()) || seen.len() > 40 {
            continue;
        }
        // A mod it needs that's already here with a file for this version is enough.
        let existing = {
            let data = app.data.lock().unwrap();
            let g = data.game_ref(key);
            g.and_then(|g| g.origins.iter().find(|(_, o)| o.source == source && o.id == id).map(|(n, _)| n.clone()))
        };
        if !first {
            if let Some(n) = &existing {
                let dir = app.data.lock().unwrap().central_dir(key).join(n);
                if !minecraft::files_for(&dir, Some(&target)).is_empty() {
                    service::set_enabled(&mut app.data.lock().unwrap(), key, n, true);
                    continue;
                }
            }
        }
        let file = match &cf_key {
            Some(k) => platforms::curseforge_mc_file(&id, &target, k).await?,
            // The first item as the kind picked in Browse (a data pack that's also a mod); what it needs as mods.
            None => match want.filter(|_| first) {
                Some(k) => platforms::modrinth_file_as(&id, &target, k).await?,
                None => platforms::modrinth_file(&id, &target).await?,
            },
        };
        let Some(file) = file else {
            let msg = format!("{title} has no version for Minecraft {} yet.", target.label());
            if first { return Err(msg); }
            warnings.push(match &needed_by { Some(by) => format!("{msg} {by} needs it, so it may not work."), None => msg });
            continue;
        };
        if file.url.is_empty() && cf_key.is_some() {
            let msg = format!("{title}'s author only allows downloads from CurseForge itself, so download it from its page. Modnip can add it from your Downloads folder.");
            if first { return Err(msg); }
            warnings.push(match &needed_by { Some(by) => format!("{msg} {by} needs it."), None => msg });
            continue;
        }
        if !file.url.starts_with("https://") || !minecraft::file_fits_kind(&file.kind, &file.filename) || file.filename.contains(['/', '\\']) {
            let msg = format!("{title}'s file on {site} isn't the type Minecraft expects (.jar for mods, .zip for packs and shaders), so it was skipped.");
            if first { return Err(msg); }
            warnings.push(msg);
            continue;
        }
        // A data pack goes in one world: the one chosen now, or the one it was in before.
        let pack_world = if file.kind == "datapack" {
            let before = existing.as_ref().and_then(|n| app.data.lock().unwrap().game_ref(key).and_then(|g| g.origins.get(n)).map(|o| o.world.clone()));
            let w = world.map(str::to_string).or(before).filter(|w| minecraft::valid_world(w));
            match w {
                Some(w) => w,
                None => {
                    let msg = format!("{title} is a data pack: choose the world it goes in.");
                    if first { return Err(msg); }
                    warnings.push(msg);
                    continue;
                }
            }
        } else { String::new() };
        let folder = existing.unwrap_or_else(|| {
            let clean = clean_name(&title);
            if clean.is_empty() { id.clone() } else { clean }
        });
        // CurseForge doesn't say whether a mod is for players or servers. Packs and shaders are for players.
        let side = if file.kind == "datapack" { "server".to_string() } else if file.kind != "mod" { "client".to_string() } else if cf_key.is_some() { String::new() } else {
            platforms::modrinth_projects(std::slice::from_ref(&id)).await.ok()
                .and_then(|v| v.first().map(platforms::modrinth_side)).unwrap_or_default()
        };
        let central = app.data.lock().unwrap().central_dir(key);
        // Downloaded beside where it's kept, so moving it into place is instant.
        let temp = central.join(format!(".incoming-{}", file.filename));
        platforms::download_with(&file.url, &temp, cf_key.as_deref().unwrap_or_default(), &|_, _| {}).await?;
        let keep = central.join(&folder).join(target.id());
        // Replace the file kept for this version (an older one), leaving other versions alone.
        let _ = std::fs::remove_dir_all(&keep);
        std::fs::create_dir_all(&keep).map_err(err)?;
        let moved = std::fs::rename(&temp, keep.join(&file.filename)).or_else(|_| std::fs::copy(&temp, keep.join(&file.filename)).map(|_| ()));
        let _ = std::fs::remove_file(&temp);
        moved.map_err(err)?;
        {
            let mut data = app.data.lock().unwrap();
            service::set_enabled(&mut data, key, &folder, true);
            let origin = data.game(key).origins.entry(folder.clone()).or_default();
            origin.source = source.into();
            origin.id = id.clone();
            origin.version = file.version.clone();
            origin.versions.insert(target.id(), file.version.clone());
            if !side.is_empty() { origin.side = side.clone(); }
            origin.kind = if file.kind == "mod" { String::new() } else { file.kind.clone() };
            if !pack_world.is_empty() { origin.world = pack_world.clone(); }
        }
        applog::info("minecraft", &format!("installed {folder} {} for {}", file.version, target.id()));
        if let Some(by) = &needed_by {
            notes.push(format!("Also installed {folder}, which {by} needs."));
        }
        if let Some(k) = &cf_key {
            for dep in &file.requires {
                let dep_title = platforms::curseforge_mod_name(dep, k).await.unwrap_or_else(|| dep.clone());
                queue.push((dep.clone(), dep_title, Some(folder.clone())));
            }
        } else {
            let names = platforms::modrinth_projects(&file.requires).await.unwrap_or_default();
            for dep in &file.requires {
                let dep_title = names.iter().find(|p| platforms::s(&p["id"]) == *dep).map(|p| platforms::s(&p["title"])).unwrap_or_else(|| dep.clone());
                queue.push((dep.clone(), dep_title, Some(folder.clone())));
            }
        }
        first = false;
    }
    let mut data = app.data.lock().unwrap();
    let mut changed = finish(app, &mut data, key, warnings)?;
    changed.notes = notes;
    Ok(changed)
}

/// Where Minecraft mods are needed, for mods installed before Modnip recorded it.
async fn fill_sides(app: &AppState) {
    let ids: Vec<String> = app.data.lock().unwrap().game_ref(minecraft::KEY)
        .map(|g| g.origins.values().filter(|o| o.source == "modrinth" && o.side.is_empty()).map(|o| o.id.clone()).collect())
        .unwrap_or_default();
    if ids.is_empty() { return; }
    let Ok(projects) = platforms::modrinth_projects(&ids).await else { return };
    let mut data = app.data.lock().unwrap();
    for o in data.game(minecraft::KEY).origins.values_mut().filter(|o| o.source == "modrinth" && o.side.is_empty()) {
        if let Some(p) = projects.iter().find(|p| platforms::s(&p["id"]) == o.id || platforms::s(&p["slug"]) == o.id) {
            o.side = platforms::modrinth_side(p);
        }
    }
    let _ = save(app, &data);
}

/// What the Minecraft page needs: the chosen version and loader, what the launcher has,
/// and which mods have no file for it yet.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MinecraftInfo {
    target: minecraft::Target,
    label: String,
    /// Minecraft releases to choose from, newest first.
    versions: Vec<String>,
    /// Loader versions installed in the launcher, like "Fabric 1.21.4".
    installed: Vec<minecraft::Profile>,
    /// The launcher version that plays the chosen one, if installed.
    profile: Option<String>,
    can_install_loader: bool,
    loader_page: String,
    /// Mods that are on but have no file for the chosen version here yet.
    missing: Vec<String>,
    /// Mods that are on and have no file for it on Modrinth either, so there's nothing to download.
    not_out: Vec<String>,
    /// The launchers' installations and instances to choose from.
    instances: Vec<mcinstances::Choice>,
    /// The one in use, when it has a folder of its own: its launcher sets its version.
    instance: Option<mcinstances::Instance>,
}

/// Choose a first version for Minecraft if none is, from what the launcher has.
fn ensure_mc_target(app: &AppState, dir: Option<&Path>, newest: Option<&str>) -> minecraft::Target {
    let mut data = app.data.lock().unwrap();
    if let Some(t) = service::mc_target(&data, minecraft::KEY) {
        return t;
    }
    let t = minecraft::default_target(dir)
        .or_else(|| newest.and_then(|v| minecraft::Target::new(v, "fabric")))
        .unwrap_or_else(|| minecraft::Target::new("1.21.4", "fabric").unwrap());
    data.game(minecraft::KEY).mc_target = t.id();
    let _ = save(app, &data);
    t
}

/// Of the mods without a file here, the ones Modrinth has none of for this version, then the rest.
/// Asked in one go; when it can't be asked, all of them are worth a try.
async fn split_not_out(app: &AppState, missing: Vec<String>, target: &minecraft::Target) -> (Vec<String>, Vec<String>) {
    let ids: Vec<(String, String)> = {
        let data = app.data.lock().unwrap();
        data.game_ref(minecraft::KEY).map(|g| missing.iter()
            .filter_map(|n| g.origins.get(n).map(|o| (n, o)))
            // Packs for another version still load, and data packs aren't tied to a loader.
            .filter(|(_, o)| o.source == "modrinth" && matches!(o.kind.as_str(), "" | "mod"))
            .map(|(n, o)| (n.clone(), o.id.clone())).collect()).unwrap_or_default()
    };
    if ids.is_empty() { return (Vec::new(), missing); }
    let wanted: Vec<String> = ids.iter().map(|(_, id)| id.clone()).collect();
    let projects = platforms::modrinth_projects(&wanted).await.unwrap_or_default();
    missing.into_iter().partition(|n| ids.iter().find(|(m, _)| m == n).is_some_and(|(_, id)| {
        projects.iter().find(|p| platforms::s(&p["id"]) == *id || platforms::s(&p["slug"]) == *id).is_some_and(|p| not_out_for(p, target))
    }))
}

/// A Modrinth project lists no file for this Minecraft version, or none for this loader.
fn not_out_for(project: &serde_json::Value, target: &minecraft::Target) -> bool {
    let lacks = |key: &str, want: &str| project[key].as_array().is_some_and(|l| !l.iter().any(|v| v.as_str() == Some(want)));
    lacks("game_versions", &target.version) || lacks("loaders", &target.loader)
}

#[tauri::command]
async fn minecraft_info(app: TauriState<'_, AppState>) -> CmdResult<MinecraftInfo> {
    let found = tauri::async_runtime::spawn_blocking(|| mcinstances::find(&mcinstances::Roots::here())).await.map_err(err)?;
    let default = minecraft::find_minecraft();
    let (dir, instance) = {
        let data = app.data.lock().unwrap();
        let dir = current_status(minecraft::KEY, &data)?.install_dir.map(PathBuf::from);
        let playing = mcinstances::current_dir(&data, default.as_deref());
        (dir.map(|d| minecraft::launcher_dir(&d)), mcinstances::current(&found, playing.as_deref()).cloned())
    };
    fill_sides(&app).await;
    let mut versions = minecraft::releases().await.unwrap_or_default();
    let installed: Vec<minecraft::Profile> = dir.as_deref().map(minecraft::installed_profiles).unwrap_or_default()
        .into_iter().filter(|p| p.loader != "vanilla").collect();
    let target = ensure_mc_target(&app, dir.as_deref(), versions.first().map(String::as_str));
    // Versions the launcher has (snapshots too) and the chosen one are always offered.
    for v in installed.iter().map(|p| p.version.clone()).chain([target.version.clone()]) {
        if !versions.contains(&v) {
            versions.insert(0, v);
        }
    }
    let (missing, mut instances) = {
        let data = app.data.lock().unwrap();
        let central = data.central_dir(minecraft::KEY);
        let instances = mcinstances::choices(&data, &found, default.as_deref());
        (data.game_ref(minecraft::KEY).map(|g| g.enabled.iter()
            .filter(|n| g.origins.get(*n).is_some_and(|o| is_mc_source(&o.source)))
            .filter(|n| minecraft::files_for(&central.join(n), Some(&target)).is_empty())
            .cloned().collect::<Vec<String>>()).unwrap_or_default(), instances)
    };
    if let Some(c) = instances.iter_mut().find(|c| c.current) {
        c.mods_on = c.mods_on.saturating_sub(missing.len());
    }
    let (not_out, missing) = split_not_out(&app, missing, &target).await;
    Ok(MinecraftInfo {
        label: target.label(),
        profile: match &instance {
            Some(i) => (i.target().as_ref() == Some(&target)).then(|| i.name.clone()),
            None => dir.as_deref().and_then(|d| minecraft::profile_for(d, &target)).map(|p| p.id),
        },
        can_install_loader: minecraft::can_install_loader(&target.loader),
        loader_page: minecraft::loader_page(&target.loader).into(),
        target,
        versions,
        installed,
        missing,
        not_out,
        instances,
        instance,
    })
}

/// What Vivecraft still needs: the "Minecraft in VR" checklist.
#[tauri::command]
async fn minecraft_vr_setup(app: TauriState<'_, AppState>) -> CmdResult<mcvr::Setup> {
    let support = mcvr::support().await.ok();
    let (found, steamvr) = tauri::async_runtime::spawn_blocking(|| {
        (mcinstances::find(&mcinstances::Roots::here()), steam::find_installed().contains_key(&halo::STEAMVR_APPID))
    }).await.map_err(err)?;
    let default = minecraft::find_minecraft();
    let data = app.data.lock().unwrap();
    let status = current_status(minecraft::KEY, &data)?;
    let target = service::mc_target(&data, minecraft::KEY).ok_or("Choose a Minecraft version first.")?;
    let game = mcinstances::current_dir(&data, default.as_deref()).ok_or("Minecraft's folder wasn't found.")?;
    let own = mcinstances::current(&found, Some(&game));
    let mods = status.target_dir.map_or_else(|| game.join("mods"), PathBuf::from);
    Ok(mcvr::checklist(&mcvr::Facts {
        loader: match own {
            Some(i) => i.target().as_ref() == Some(&target),
            None => minecraft::profile_for(&minecraft::launcher_dir(&game), &target).is_some(),
        },
        own: own.map(|i| match i.launcher.as_str() { "prism" => "Prism Launcher", "curseforge" => "the CurseForge app", _ => "the Minecraft Launcher" }),
        target: &target,
        support: support.as_ref(),
        game: &game,
        mods: &mods,
        steamvr,
    }))
}

// Minecraft server export

/// The mods a server gets from a loadout (or the mods that are on), with the version
/// and loader they're for.
fn server_source(data: &state::State, preset: Option<&str>) -> CmdResult<(String, minecraft::Target, Vec<(String, Option<state::Origin>)>)> {
    let g = data.game_ref(minecraft::KEY).ok_or("Add Minecraft first.")?;
    let current = service::mc_target(data, minecraft::KEY).ok_or("Choose a Minecraft version first, at the top of the Minecraft page.")?;
    let (title, names, target) = match preset {
        Some(p) => {
            let p = g.presets.iter().find(|x| x.name == p).ok_or("That loadout no longer exists.")?;
            (p.name.clone(), p.mods.clone(), minecraft::Target::parse(&p.target).unwrap_or(current))
        }
        None => ("Mods that are on".to_string(), g.enabled.clone(), current),
    };
    let central = data.central_dir(minecraft::KEY);
    let mods = names.into_iter().filter(|n| central.join(n).is_dir()).map(|n| { let o = g.origins.get(&n).cloned(); (n, o) }).collect();
    Ok((title, target, mods))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServerPlan {
    title: String,
    label: String,
    /// Mods the server gets, with where each is needed.
    server: Vec<(String, String)>,
    /// Only for the player's game, so left off the server.
    client_only: Vec<String>,
    /// Needed on the server and by every player.
    players_too: Vec<String>,
    /// From Modrinth, but not downloaded for this version yet (the Compose file still gets them).
    not_downloaded: Vec<String>,
    /// Added by hand, so only the folder and zip carry them.
    hand_added: Vec<String>,
    compose: String,
}

/// What exporting a loadout for a server gives: which mods go, and a Docker Compose file.
#[tauri::command]
async fn minecraft_server_plan(preset: Option<String>, app: TauriState<'_, AppState>) -> CmdResult<ServerPlan> {
    server_plan(&app, preset.as_deref()).await
}

async fn server_plan(app: &AppState, preset: Option<&str>) -> CmdResult<ServerPlan> {
    let (title, target, mods) = server_source(&app.data.lock().unwrap(), preset)?;
    let ids: Vec<String> = mods.iter().filter_map(|(_, o)| o.as_ref().filter(|o| o.source == "modrinth").map(|o| o.id.clone())).collect();
    // Fresh from Modrinth: where each mod is needed, and its short name for the Compose file.
    let projects = platforms::modrinth_projects(&ids).await.unwrap_or_default();
    let project = |id: &str| projects.iter().find(|p| platforms::s(&p["id"]) == id || platforms::s(&p["slug"]) == id);
    {
        let mut data = app.data.lock().unwrap();
        let g = data.game(minecraft::KEY);
        let mut changed = false;
        for o in g.origins.values_mut().filter(|o| o.source == "modrinth") {
            if let Some(side) = project(&o.id).map(platforms::modrinth_side).filter(|s| !s.is_empty() && *s != o.side) {
                o.side = side;
                changed = true;
            }
        }
        if changed { let _ = save(app, &data); }
    }
    let central = app.data.lock().unwrap().central_dir(minecraft::KEY);
    let mut plan = ServerPlan { title: title.clone(), label: target.label(), server: vec![], client_only: vec![], players_too: vec![], not_downloaded: vec![], hand_added: vec![], compose: String::new() };
    let mut entries = Vec::new();
    for (name, origin) in &mods {
        // Resource packs, shaders and data packs aren't server mods (data packs live in a world).
        if origin.as_ref().is_some_and(|o| !o.kind.is_empty()) { continue; }
        let modrinth = origin.as_ref().filter(|o| o.source == "modrinth");
        let side = modrinth.and_then(|o| project(&o.id).map(platforms::modrinth_side)).or_else(|| modrinth.map(|o| o.side.clone())).unwrap_or_default();
        if !minecraft::for_server(&side) {
            plan.client_only.push(name.clone());
            continue;
        }
        if side == "both" { plan.players_too.push(name.clone()); }
        match modrinth {
            Some(o) => {
                let short = project(&o.id).map(|p| platforms::s(&p["slug"])).filter(|s| !s.is_empty()).unwrap_or_else(|| o.id.clone());
                entries.push(match o.versions.get(&target.id()) { Some(v) if !v.is_empty() && !v.contains(':') => format!("{short}:{v}"), _ => short });
                if minecraft::files_for(&central.join(name), Some(&target)).is_empty() { plan.not_downloaded.push(name.clone()); }
            }
            None => plan.hand_added.push(name.clone()),
        }
        plan.server.push((name.clone(), side));
    }
    let hand_files: Vec<String> = plan.hand_added.iter()
        .flat_map(|n| minecraft::files_for(&central.join(n), Some(&target)))
        .filter_map(|p| p.file_name().map(|f| f.to_string_lossy().to_string())).collect();
    plan.compose = minecraft::compose(&title, &target, &entries, &hand_files);
    Ok(plan)
}

/// Save text (like a Docker Compose file) where the user chose in a save dialog.
#[tauri::command]
fn save_text_file(path: String, text: String) -> CmdResult<()> {
    std::fs::write(&path, text).map_err(err)
}

/// Copy a loadout's server mods into a folder (like a server's mods folder), or into a zip.
#[tauri::command]
fn minecraft_server_export(preset: Option<String>, dest: String, zip: bool, app: TauriState<AppState>) -> CmdResult<String> {
    server_export(&app, preset.as_deref(), &dest, zip)
}

fn server_export(app: &AppState, preset: Option<&str>, dest: &str, zip: bool) -> CmdResult<String> {
    let data = app.data.lock().unwrap();
    let (_, target, mods) = server_source(&data, preset)?;
    let central = data.central_dir(minecraft::KEY);
    drop(data);
    let mut files: Vec<PathBuf> = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    for (name, origin) in &mods {
        let side = origin.as_ref().map(|o| o.side.as_str()).unwrap_or("");
        if !minecraft::for_server(side) || origin.as_ref().is_some_and(|o| !o.kind.is_empty()) { continue; }
        for f in minecraft::files_for(&central.join(name), Some(&target)) {
            if let Some(n) = f.file_name().map(|n| n.to_string_lossy().to_string()) {
                if names.insert(n.to_lowercase()) { files.push(f); }
            }
        }
    }
    if files.is_empty() { return Err("None of these mods have files for this version yet. Download them first.".into()); }
    let dest = PathBuf::from(dest);
    if zip {
        let out = std::fs::File::create(&dest).map_err(err)?;
        let mut w = ::zip::ZipWriter::new(out);
        // Jars are already compressed.
        let opts = ::zip::write::SimpleFileOptions::default().compression_method(::zip::CompressionMethod::Stored);
        for f in &files {
            let name = f.file_name().unwrap().to_string_lossy().to_string();
            w.start_file(name, opts).map_err(err)?;
            std::io::copy(&mut std::fs::File::open(f).map_err(err)?, &mut w).map_err(err)?;
        }
        w.finish().map_err(err)?;
    } else {
        std::fs::create_dir_all(&dest).map_err(err)?;
        for f in &files {
            std::fs::copy(f, dest.join(f.file_name().unwrap())).map_err(err)?;
        }
    }
    applog::info("minecraft", &format!("exported {} server mods for {}", files.len(), target.id()));
    Ok(format!("{} {} {} {}.", if zip { "Saved" } else { "Copied" }, files.len(), if files.len() == 1 { "mod file" } else { "mod files" }, if zip { "in the zip" } else { "to the folder" }))
}

/// Switch Minecraft to another version and loader: its mods' files for it go into the game.
#[tauri::command]
fn set_minecraft_target(version: String, loader: String, app: TauriState<AppState>) -> CmdResult<Changed> {
    switch_mc_target(&app, &version, &loader)
}

/// Play another install or instance. Its launcher's files are read again, so it's really there
/// and its version is the one it has now.
#[tauri::command]
async fn set_minecraft_instance(id: String, app: TauriState<'_, AppState>) -> CmdResult<Changed> {
    let found = tauri::async_runtime::spawn_blocking(|| mcinstances::find(&mcinstances::Roots::here())).await.map_err(err)?;
    let default = minecraft::find_minecraft();
    let mut data = app.data.lock().unwrap();
    let choice = mcinstances::choices(&data, &found, default.as_deref()).into_iter().find(|c| c.instance.id == id)
        .ok_or("That instance isn't there anymore.")?;
    if !choice.usable {
        return Err("That instance has no mod loader, so it can't use mods. Add one in its launcher first.".into());
    }
    // An instance that was never started has no game folder yet; its launcher would make the same one.
    std::fs::create_dir_all(&choice.instance.dir).map_err(err)?;
    mcinstances::switch_place(&mut data, &choice.instance.dir, "", choice.instance.target(), default.as_deref());
    applog::info("minecraft", &format!("switched to a {} instance", choice.instance.launcher));
    finish(&app, &mut data, minecraft::KEY, Vec::new())
}

fn switch_mc_target(app: &AppState, version: &str, loader: &str) -> CmdResult<Changed> {
    let target = minecraft::Target::new(version, loader).ok_or("Choose a Minecraft version and a loader.")?;
    let mut data = app.data.lock().unwrap();
    data.game(minecraft::KEY).mc_target = target.id();
    applog::info("minecraft", &format!("now playing {}", target.id()));
    finish(app, &mut data, minecraft::KEY, Vec::new())
}

/// Install Fabric or Quilt for the chosen version in the Minecraft Launcher.
#[tauri::command]
async fn install_minecraft_loader(app: TauriState<'_, AppState>) -> CmdResult<String> {
    let (dir, target) = {
        let data = app.data.lock().unwrap();
        let dir = current_status(minecraft::KEY, &data)?.install_dir.map(PathBuf::from).ok_or("Minecraft's folder wasn't found.")?;
        let dir = minecraft::launcher_dir(&dir);
        (dir, service::mc_target(&data, minecraft::KEY).ok_or("Choose a Minecraft version first.")?)
    };
    let id = minecraft::install_loader(&dir, &target).await?;
    applog::info("minecraft", &format!("installed {id} in the launcher"));
    Ok(format!("{} {}", minecraft::loader_name(&target.loader), target.version))
}

/// Download the chosen version's files for every Modrinth mod that's on but doesn't have one yet.
#[tauri::command]
async fn minecraft_get_missing(app: TauriState<'_, AppState>) -> CmdResult<Changed> {
    get_missing_mc(&app).await
}

async fn get_missing_mc(app: &AppState) -> CmdResult<Changed> {
    let wanted: Vec<(String, String, String)> = {
        let data = app.data.lock().unwrap();
        let target = service::mc_target(&data, minecraft::KEY).ok_or("Choose a Minecraft version first.")?;
        let central = data.central_dir(minecraft::KEY);
        data.game_ref(minecraft::KEY).map(|g| g.enabled.iter()
            .filter_map(|n| g.origins.get(n).filter(|o| is_mc_source(&o.source)).map(|o| (n.clone(), o.source.clone(), o.id.clone())))
            .filter(|(n, _, _)| minecraft::files_for(&central.join(n), Some(&target)).is_empty())
            .collect()).unwrap_or_default()
    };
    let (mut got, mut warnings, mut notes) = (0, Vec::new(), Vec::new());
    for (name, source, id) in &wanted {
        // A mod another one needed may have come in already.
        let have = {
            let data = app.data.lock().unwrap();
            let target = service::mc_target(&data, minecraft::KEY);
            !minecraft::files_for(&data.central_dir(minecraft::KEY).join(name), target.as_ref()).is_empty()
        };
        if have {
            got += 1;
            continue;
        }
        match install_mc(app, minecraft::KEY, source, id, name).await {
            Ok(c) => {
                got += 1;
                warnings.extend(c.warnings);
                // Only mods that weren't here before are news.
                notes.extend(c.notes.into_iter().filter(|n| !wanted.iter().any(|(w, _, _)| n.contains(&format!("installed {w},")))));
            }
            Err(e) => warnings.push(e),
        }
    }
    let mut data = app.data.lock().unwrap();
    let mut changed = finish(app, &mut data, minecraft::KEY, warnings)?;
    if got > 0 {
        notes.insert(0, format!("Downloaded {got} mod{} for this version.", if got == 1 { "" } else { "s" }));
    }
    changed.notes = notes;
    Ok(changed)
}

/// What the mod sites say about one game's installed mods: details, dependencies, updates.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModCheck {
    mods: Vec<modinfo::ModSiteInfo>,
    problems: Vec<String>,
    /// Installed mods from Modnip that were taken down, and why.
    taken_down: Vec<(String, String)>,
}

fn origins_and_names(app: &AppState, key: &str) -> (std::collections::BTreeMap<String, state::Origin>, Vec<String>) {
    let data = app.data.lock().unwrap();
    // A mod session's copies stay in the host's version, so they aren't checked for updates.
    let borrowed = session::borrowed(&data, key);
    let names: Vec<String> = service::list_mods(&data, key).into_iter().map(|m| m.name).filter(|n| !borrowed.contains(n)).collect();
    let origins = data.game_ref(key).map(|g| g.origins.clone()).unwrap_or_default();
    // Only mods that are still installed.
    let origins = origins.into_iter().filter(|(n, _)| names.contains(n)).collect();
    // For games whose mods hold several folders (WoW addons), each folder counts as installed
    // too: a zip named "Syndicator-296-1-g7a8aa34" holds the addon "Syndicator".
    let mut all = names.clone();
    if games::by_key(key).is_some_and(|g| g.link_children) {
        let central = data.central_dir(key);
        for n in &names {
            for e in std::fs::read_dir(central.join(n)).into_iter().flatten().flatten() {
                if e.path().is_dir() {
                    all.push(e.file_name().to_string_lossy().into_owned());
                }
            }
        }
    }
    (origins, all)
}

#[tauri::command]
async fn check_mods(key: String, app: TauriState<'_, AppState>) -> CmdResult<ModCheck> {
    let game = game_or_err(&key)?;
    let (origins, names) = origins_and_names(&app, &key);
    let (mods, problems) = modinfo::check_game(game, &origins, &names, &key_info(&app)).await;
    local::remember_updates(&key, &mods);
    let taken_down = community::taken_down(&origins).await;
    Ok(ModCheck { mods, problems, taken_down })
}

/// Number of mods with a newer version, for every game that has mods from a site.
#[tauri::command]
async fn count_mod_updates(app: TauriState<'_, AppState>) -> CmdResult<std::collections::HashMap<String, usize>> {
    let mut counts = std::collections::HashMap::new();
    let keys = key_info(&app);
    for game in games::all() {
        let (origins, names) = origins_and_names(&app, game.key);
        if origins.is_empty() {
            continue;
        }
        let (mods, _) = modinfo::check_game(game, &origins, &names, &keys).await;
        local::remember_updates(game.key, &mods);
        counts.insert(game.key.to_string(), mods.iter().filter(|m| m.update).count());
    }
    Ok(counts)
}

/// Where a mod is on disk, when it was added, and how big it is.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LocalMod {
    path: String,
    added: Option<u64>,
    files: u64,
    bytes: u64,
}

#[tauri::command]
fn mod_local_info(key: String, name: String, app: TauriState<AppState>) -> CmdResult<LocalMod> {
    let dir = app.data.lock().unwrap().central_dir(&key).join(&name);
    let meta = std::fs::metadata(&dir).map_err(|e| format!("Can't read that mod's folder: {e}"))?;
    let added = meta.created().or_else(|_| meta.modified()).ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs());
    let (mut files, mut bytes) = (0u64, 0u64);
    let mut stack = vec![dir.clone()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() { stack.push(e.path()); } else if t.is_file() {
                files += 1;
                bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    Ok(LocalMod { path: dir.to_string_lossy().to_string(), added, files, bytes })
}

/// Details of a mod from a search, before it's installed: the site's description and what it needs.
#[tauri::command]
async fn site_details(key: String, source: String, id: String, name: String, app: TauriState<'_, AppState>) -> CmdResult<Option<modinfo::ModSiteInfo>> {
    let game = game_or_err(&key)?;
    let (_, names) = origins_and_names(&app, &key);
    let one = std::collections::BTreeMap::from([(name, state::Origin { source, id, ..Default::default() })]);
    let (mods, problems) = modinfo::check_game(game, &one, &names, &key_info(&app)).await;
    match mods.into_iter().next() {
        Some(info) => Ok(Some(info)),
        None if problems.is_empty() => Ok(None),
        None => Err(problems[0].clone()),
    }
}

/// Replace a mod with the newest version from its site, keeping its name and on/off state.
#[tauri::command]
async fn update_mod(key: String, name: String, app: TauriState<'_, AppState>) -> CmdResult<Changed> {
    update_one(&app, key, name).await
}

async fn update_one(app: &AppState, key: String, name: String) -> CmdResult<Changed> {
    let game = game_or_err(&key)?;
    let (origins, names) = origins_and_names(&app, &key);
    let origin = origins.get(&name).cloned().ok_or("Modnip doesn't know where this mod came from, so it can't update it.")?;
    if key == minecraft::KEY && is_mc_source(&origin.source) {
        // Gets the newest file for the chosen Minecraft version, in place of the one kept for it.
        return install_mc(&app, &key, &origin.source, &origin.id, &name).await;
    }
    if origin.source == community::SOURCE {
        return install_uploaded(app, &key, &origin.id, Some(name)).await;
    }
    let one = std::collections::BTreeMap::from([(name.clone(), origin.clone())]);
    let keys = key_info(&app);
    let (mods, problems) = modinfo::check_game(game, &one, &names, &keys).await;
    let info = mods.into_iter().next().ok_or_else(|| problems.first().cloned().unwrap_or_else(|| "The mod site didn't list this mod.".into()))?;
    if !info.update {
        return Err(format!("{name} is already the newest version."));
    }
    let id = info.update_id.clone().ok_or_else(|| info.update_note.clone().unwrap_or_else(|| "This update can't be downloaded from the app.".into()))?;
    let url = platforms::download_url(source_for(&key, &origin.source)?, &id, &keys).await?;
    let added = download_and_add(&app, &key, &url, origin.source == "thunderstore", Some(&name)).await?;
    let mut data = app.data.lock().unwrap();
    let new_id = if origin.source == "curseforge" { id } else { origin.id.split(':').next().unwrap_or(&origin.id).to_string() };
    applog::info("update", &format!("{key}: updated {name} to {}", info.latest_version));
    let new_id = if origin.source == "thunderstore" { info.update_id.clone().unwrap_or(new_id) } else { new_id };
    data.game(&key).origins.insert(added, state::Origin { source: origin.source.clone(), id: new_id, version: info.latest_version.clone(), ..Default::default() });
    finish(&app, &mut data, &key, Vec::new())
}

/// Turn automatic mod updates on or off for one game.
#[tauri::command]
fn set_auto_update(key: String, on: bool, app: TauriState<AppState>) -> CmdResult<()> {
    let mut data = app.data.lock().unwrap();
    data.game(&key).auto_update = on;
    state::save(&data, &app.path).map_err(err)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AutoUpdated {
    key: String,
    game: String,
    updated: Vec<String>,
    failed: Vec<String>,
}

/// Updates mods for games that have automatic updates on. A game that's running is
/// skipped, and checked again before each mod in case it was started meanwhile; it's
/// tried again next time, and so is one with a mod session on, which would stop matching. Mods that can only be downloaded on the site are left alone.
#[tauri::command]
async fn auto_update_mods(app: TauriState<'_, AppState>) -> CmdResult<Vec<AutoUpdated>> {
    let mut out = Vec::new();
    let keys = key_info(&app);
    let games: Vec<(&'static games::Game, Option<PathBuf>)> = {
        let data = app.data.lock().unwrap();
        let installed = steam::find_installed();
        service::detect_games(&data, &installed).into_iter()
            .filter(|s| s.found && data.game_ref(&s.key).is_some_and(|g| g.auto_update) && data.session.as_ref().is_none_or(|x| x.key != s.key))
            .filter_map(|s| Some((games::by_key(&s.key)?, s.install_dir.map(PathBuf::from))))
            .collect()
    };
    for (game, dir) in games {
        // Minecraft runs on Java from outside its folder, so any running Java counts.
        let mc = minecraft::is_minecraft(game.key);
        let running = || dir.as_deref().is_some_and(running::game_running) || (mc && running::named(&["javaw.exe", "java.exe", "java"]));
        if running() {
            applog::info("auto update", &format!("{}: skipped, the game is running", game.key));
            continue;
        }
        let (origins, names) = origins_and_names(&app, game.key);
        if origins.is_empty() {
            continue;
        }
        let (mods, _) = modinfo::check_game(game, &origins, &names, &keys).await;
        local::remember_updates(game.key, &mods);
        let mut done = AutoUpdated { key: game.key.into(), game: game.name.into(), updated: Vec::new(), failed: Vec::new() };
        for m in mods.into_iter().filter(|m| m.update && m.update_id.is_some()) {
            if running() {
                applog::info("auto update", &format!("{}: stopped, the game was started", game.key));
                break;
            }
            match update_one(&app, game.key.to_string(), m.mod_name.clone()).await {
                Ok(_) => done.updated.push(m.mod_name),
                Err(e) => { applog::error("auto update", &format!("{}: {}: {e}", game.key, m.mod_name)); done.failed.push(m.mod_name); }
            }
        }
        if !done.updated.is_empty() || !done.failed.is_empty() {
            out.push(done);
        }
    }
    Ok(out)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportBackup {
    path: String,
    bytes: u64,
    files: u64,
}

/// The originals kept after imports, if any.
#[tauri::command]
fn import_backup() -> Option<ImportBackup> {
    let (bytes, files) = import::backup_size();
    (files > 0).then(|| ImportBackup { path: import::backup_root().to_string_lossy().into(), bytes, files })
}

#[tauri::command]
fn delete_import_backup() -> CmdResult<()> {
    let root = import::backup_root();
    if root.exists() {
        std::fs::remove_dir_all(&root).map_err(|e| format!("Couldn't delete the backup: {e}"))?;
    }
    applog::info("import", "Deleted the import backup");
    Ok(())
}

#[tauri::command]
fn open_import_backup(app_handle: tauri::AppHandle) -> CmdResult<()> {
    app_handle.opener().open_path(import::backup_root().to_string_lossy(), None::<&str>).map_err(err)
}

/// The CurseForge app and Vortex, when installed.
#[tauri::command]
fn other_managers() -> Vec<othermgr::OtherManager> {
    othermgr::installed()
}

#[tauri::command]
fn uninstall_other_manager(id: String) -> CmdResult<()> {
    othermgr::uninstall(&id)
}

fn clean_name(n: &str) -> String {
    n.chars().filter(|c| !r#"<>:"/\|?*"#.contains(*c)).collect::<String>().trim().to_string()
}

/// Download a mod archive and unpack it into the game's mods folder. Returns the mod's
/// folder name. `any_zip` accepts a download whose name isn't .zip (Thunderstore's).
async fn download_and_add(app: &AppState, key: &str, url: &str, any_zip: bool, preferred: Option<&str>) -> CmdResult<String> {
    download_and_add_with(app, key, url, any_zip, preferred, &|_, _| {}).await
}

async fn download_and_add_with(app: &AppState, key: &str, url: &str, any_zip: bool, preferred: Option<&str>, progress: &(dyn Fn(u64, u64) + Sync)) -> CmdResult<String> {
    let file_name = url.split('?').next().unwrap_or_default().rsplit('/').next().unwrap_or("download.zip").to_string();
    let file_name = percent_decode(&file_name);
    let lower = file_name.to_lowercase();
    let archive = service::can_add(key, Path::new(&lower));
    if !archive && !any_zip {
        let ext = lower.rsplit('.').next().unwrap_or("?");
        return Err(format!("This mod is a .{ext} file, which can't be unpacked yet. Open it on the site instead."));
    }
    let temp = state::app_dir().join("downloads").join(if archive { file_name } else { "package.zip".into() });
    platforms::download_with(url, &temp, &key_info(app).curseforge, progress).await?;
    let added = {
        let data = app.data.lock().unwrap();
        service::add_mod_zip(&data, key, &temp, preferred)
    };
    let _ = std::fs::remove_file(&temp);
    let _ = std::fs::remove_dir(temp.parent().unwrap());
    added.map_err(err)
}

/// "Lookup%20Anything.7z" → "Lookup Anything.7z", keeping only characters safe in a file name.
fn percent_decode(name: &str) -> String {
    let bytes = name.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(b) = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    let decoded = clean_name(&String::from_utf8_lossy(&out));
    if decoded.is_empty() || decoded.starts_with('.') { "download.zip".into() } else { decoded }
}

// Nexus "Mod Manager Download" links

#[derive(Serialize)]
struct NxmInstalled {
    key: String,
    game: String,
    name: String,
    detail: GameDetail,
    warnings: Vec<String>,
    /// It's one of the files the mod session needs, so syncing turns it on.
    session: bool,
}

/// Download and install the mod file an nxm:// link points at, and turn it on.
#[tauri::command]
async fn handle_nxm(url: String, app: TauriState<'_, AppState>) -> CmdResult<NxmInstalled> {
    let link = nxm::parse(&url)?;
    let game = nxm::game_for(&link.domain)
        .ok_or_else(|| format!("Modnip doesn't support this game yet (Nexus calls it \"{}\").", link.domain))?;
    let api_key = app.keys.lock().unwrap().get("nexus").cloned().ok_or(
        "Add your Nexus API key in Settings → Mod sites first. Free accounts work with Mod Manager Download.",
    )?;
    let download = platforms::nexus_nxm(&link, &api_key).await?;
    let slot = session_app::slot(&app.data.lock().unwrap(), game.key, "nexus", &link.mod_id, |m| m.f == link.file_id);
    let added = download_and_add(&app, game.key, &download.url, false, slot.as_ref().map(|s| s.folder.as_str())).await?;
    let mut data = app.data.lock().unwrap();
    if let Some(slot) = &slot {
        slot.fill(&mut data, game.key);
    } else {
        service::set_enabled(&mut data, game.key, &added, true);
        data.game(game.key)
            .origins
            .insert(added.clone(), state::Origin { source: "nexus".into(), id: link.mod_id.clone(), version: download.version, file: link.file_id.clone(), ..Default::default() });
    }
    let changed = finish(&app, &mut data, game.key, Vec::new())?;
    Ok(NxmInstalled { key: game.key.into(), game: game.name.into(), name: download.mod_name, detail: changed.detail, warnings: changed.warnings, session: slot.is_some() })
}

/// The link Modnip was started with, if any (only returned once).
#[tauri::command]
fn take_pending_link(app: TauriState<AppState>) -> Option<String> {
    app.pending_link.lock().unwrap().take()
}

#[tauri::command]
fn get_nxm_handler() -> nxm::Handler {
    nxm::handler()
}

#[tauri::command]
fn set_nxm_handler(enabled: bool) -> CmdResult<nxm::Handler> {
    if enabled { nxm::take_over() } else { nxm::give_back() }.map_err(|e| format!("Couldn't change who opens Nexus links: {e}"))?;
    Ok(nxm::handler())
}

// Backup folder

#[tauri::command]
fn set_sync_dir(path: Option<String>, app: TauriState<AppState>) -> CmdResult<AppSettings> {
    if let Some(p) = path.as_deref().filter(|p| !p.trim().is_empty()) {
        netshare::ensure(p.trim())?;
        std::fs::create_dir_all(p.trim()).map_err(|e| format!("Can't use that folder: {e}"))?;
    }
    use_sync_dir(&app, path.unwrap_or_default().trim().to_string())?;
    Ok(get_settings(app))
}

/// Make `dir` the backup folder. A sign-in kept for the old folder's share is removed,
/// unless the new folder is on the same share.
fn use_sync_dir(app: &AppState, dir: String) -> CmdResult<()> {
    let mut data = app.data.lock().unwrap();
    if netshare::share_root(&data.sync_dir) != netshare::share_root(&dir) {
        netshare::forget(&data.sync_dir);
    }
    data.sync_dir = dir;
    save(app, &data)
}

/// Use a folder on a network share as the backup folder, signing in with a username and password
/// that are kept in Windows Credential Manager. The share isn't mapped to a drive.
#[tauri::command]
async fn connect_share(path: String, user: String, password: String, app: TauriState<'_, AppState>) -> CmdResult<AppSettings> {
    let dir = path.trim().replace('/', "\\").trim_end_matches('\\').to_string();
    let check = dir.clone();
    applog::add_secret(&user);
    applog::add_secret(&password);
    tauri::async_runtime::spawn_blocking(move || -> CmdResult<()> {
        netshare::connect_and_save(&check, &user, &password)?;
        std::fs::create_dir_all(&check).map_err(|e| format!("Signed in, but can't use that folder: {e}"))?;
        Ok(())
    })
    .await
    .map_err(err)??;
    use_sync_dir(&app, dir)?;
    Ok(get_settings(app))
}

/// Quick look at what differs between this PC and the backup folder. None when no folder is set.
#[tauri::command]
async fn sync_check(app: TauriState<'_, AppState>) -> CmdResult<Option<sync::Check>> {
    let data = app.data.lock().unwrap().clone();
    if data.sync_dir.is_empty() {
        return Ok(None);
    }
    let root = PathBuf::from(&data.sync_dir);
    tauri::async_runtime::spawn_blocking(move || netshare::ensure(&data.sync_dir).ok().map(|_| sync::check(&data, &root))).await.map_err(err)
}

/// Do something in the backup folder with the settings as they are now, away from the window's thread.
async fn in_backup<T: Send + 'static>(app: &AppState, key: &str, work: impl FnOnce(&State, &games::Game, &Path) -> CmdResult<T> + Send + 'static) -> CmdResult<Option<T>> {
    let game = game_or_err(key)?;
    let data = app.data.lock().unwrap().clone();
    if data.sync_dir.is_empty() {
        return Ok(None);
    }
    tauri::async_runtime::spawn_blocking(move || {
        netshare::ensure(&data.sync_dir)?;
        work(&data, game, Path::new(&data.sync_dir)).map(Some)
    }).await.map_err(err)?
}

/// Which of these mods have a copy in the backup folder.
#[tauri::command]
async fn backed_up(key: String, names: Vec<String>, app: TauriState<'_, AppState>) -> CmdResult<Vec<String>> {
    Ok(in_backup(&app, &key, move |_, game, root| sync::backed_up(game, root, &names)).await?.unwrap_or_default())
}

/// Mods removed from this PC that are still in the backup folder.
#[tauri::command]
async fn left_in_backup(key: String, app: TauriState<'_, AppState>) -> CmdResult<Vec<String>> {
    Ok(in_backup(&app, &key, sync::left_behind).await?.unwrap_or_default())
}

/// Delete the backup copies of mods that were removed from this PC.
#[tauri::command]
async fn delete_backup_copies(key: String, names: Vec<String>, app: TauriState<'_, AppState>) -> CmdResult<Vec<String>> {
    use std::sync::atomic::Ordering;
    if app.syncing.swap(true, Ordering::SeqCst) {
        return Err("A sync is running, so the backup copy is still there. You can delete it in Import when the sync is done.".into());
    }
    let result = in_backup(&app, &key, move |data, game, root| sync::delete_copies(data, game, root, &names)).await;
    app.syncing.store(false, Ordering::SeqCst);
    let errors = result?.unwrap_or_default();
    for e in &errors { applog::error("sync", e); }
    Ok(errors)
}

/// Copy mods that were removed from this PC back from the backup folder. They start turned off.
#[tauri::command]
async fn bring_back_mods(key: String, names: Vec<String>, app: TauriState<'_, AppState>) -> CmdResult<Changed> {
    use std::sync::atomic::Ordering;
    if app.syncing.swap(true, Ordering::SeqCst) {
        return Err("A sync is running. Try again when it's done.".into());
    }
    let result = in_backup(&app, &key, move |data, game, root| sync::bring_back(data, game, root, &names)).await;
    app.syncing.store(false, Ordering::SeqCst);
    let (back, errors) = result?.ok_or("Choose a backup folder in Settings first.")?;
    let mut data = app.data.lock().unwrap();
    data.game(&key).removed.retain(|n| !back.contains(n));
    finish(&app, &mut data, &key, errors)
}

/// Copy mods and artwork both ways and merge presets.
#[tauri::command]
async fn sync_now(app_handle: tauri::AppHandle, app: TauriState<'_, AppState>) -> CmdResult<sync::Report> {
    use std::sync::atomic::Ordering;
    if app.syncing.swap(true, Ordering::SeqCst) {
        return Err("A sync is already running.".into());
    }
    let result = run_sync(&app, app_handle).await;
    app.syncing.store(false, Ordering::SeqCst);
    result
}

async fn run_sync(app: &AppState, app_handle: tauri::AppHandle) -> CmdResult<sync::Report> {
    use tauri::Emitter;
    let snapshot = app.data.lock().unwrap().clone();
    if snapshot.sync_dir.is_empty() {
        return Err("Choose a backup folder in Settings first.".into());
    }
    let root = PathBuf::from(&snapshot.sync_dir);
    let files_root = root.clone();
    let mut report = tauri::async_runtime::spawn_blocking(move || {
        netshare::ensure(&snapshot.sync_dir)?;
        let mut last: Option<(bool, std::time::Instant)> = None;
        sync::sync_files(&snapshot, &files_root, &sync::art_dir(), |p| {
            // A few times a second is enough to look smooth; small mods go by faster than that.
            if last.is_some_and(|(copying, at)| copying == p.copying && at.elapsed().as_millis() < 100) { return; }
            last = Some((p.copying, std::time::Instant::now()));
            let _ = app_handle.emit("sync-progress", p);
        })
    })
        .await
        .map_err(err)??;
    let mut data = app.data.lock().unwrap();
    match sync::merge_presets(&mut data, &root) {
        Ok(n) => report.presets_in = n,
        Err(e) => report.errors.push(format!("Loadouts: {e}")),
    }
    artwork::adopt(&mut data, &sync::art_dir(), std::mem::take(&mut report.art_in));
    for e in &report.errors {
        applog::error("sync", e);
    }
    data.last_sync = service::now();
    save(app, &data)?;
    Ok(report)
}

/// Run by the uninstaller: remove every link this app made in game folders, then exit.
pub fn remove_links_and_exit() -> ! {
    let path = state::default_path();
    let mut data = state::load(&path);
    service::remove_all_links(&mut data);
    let _ = state::save(&data, &path);
    // Take Modnip out of Windows' startup list.
    let _ = desktop::set_open_at_login(false);
    // Give Nexus download links back to the app that had them before.
    let _ = nxm::give_back();
    share::unregister_scheme();
    std::process::exit(0)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if std::env::args().any(|a| a == "--remove-links") {
        remove_links_and_exit();
    }
    let path = state::default_path();
    let mut data = state::load_or_migrate(&path, &state::legacy_path());
    games::set_custom(&data.custom_games);
    // Put links back for enabled mods (for example after an update or reinstall).
    service::resync_all(&mut data, &steam::find_installed());
    let _ = state::save(&data, &path);
    let keys_path = state::app_dir().join("keys.dat");
    let keys = keys::load(&keys_path);
    let nexus_key = keys.get("nexus").cloned();
    // The log never holds keys or the backup share's sign-in name.
    applog::catch_panics();
    for v in keys.values() {
        applog::add_secret(v);
    }
    if let Some(token) = keys.get(discord::KEY).and_then(|w| w.split('?').next()?.rsplit('/').next()) {
        applog::add_secret(token);
    }
    if let Some(u) = netshare::saved_user(&data.sync_dir) {
        applog::add_secret(&u);
    }
    applog::info("app", &format!("Modnip {} started on {} {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH));

    let pending_link = nxm::link_in_args(std::env::args());
    if let Err(e) = share::register_scheme() { applog::error("app", &format!("Couldn't register modnip:// links: {e}")); }

    tauri::Builder::default()
        // Must come first: a second copy (started by an nxm:// link) hands its link to
        // the running window and exits.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            use tauri::Emitter;
            desktop::show_window(app);
            if let Some(link) = nxm::link_in_args(args) {
                let event = if link.trim_start().to_ascii_lowercase().starts_with(share::SCHEME) { "modnip-link" } else { "nxm-link" };
                let _ = app.emit(event, link);
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(AppState { path, keys_path, data: Mutex::new(data), keys: Mutex::new(keys), nexus_premium: Mutex::new(false), syncing: Default::default(), pending_link: Mutex::new(pending_link), pending_update: Mutex::new(None) })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::ScaleFactorChanged { scale_factor, .. } = event {
                desktop::set_window_icons(window, *scale_factor);
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                use tauri::Manager;
                if let Some(w) = window.app_handle().get_webview_window(window.label()) {
                    winstate::save(&w);
                }
                // Close to the tray: hide instead, and keep running.
                let app = window.app_handle();
                if app.state::<AppState>().data.lock().unwrap().close_to_tray && app.tray_by_id(desktop::TRAY_ID).is_some() {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .setup(move |app| {
            {
                let handle = app.handle().clone();
                let handle2 = handle.clone();
                let on = !tauri::Manager::state::<AppState>(app).inner().data.lock().unwrap().extension_off;
                local::start(
                    env!("CARGO_PKG_VERSION"),
                    std::sync::Arc::new(move |urls: &[String]| extension_lookup(&handle, urls)),
                    std::sync::Arc::new(move || extension_games(&handle2)),
                    on,
                );
            }
            {
                use tauri::Manager;
                if let Some(window) = app.get_webview_window("main") {
                    winstate::restore(&window);
                    desktop::set_window_icons(&window.as_ref().window(), window.scale_factor().unwrap_or(1.0));
                    let tray = app.state::<AppState>().data.lock().unwrap().close_to_tray;
                    if tray {
                        if let Err(e) = desktop::add_tray(app.handle()) {
                            applog::error("tray", &e.to_string());
                        }
                    }
                    // Started at login: stay in the tray, or minimized, until opened.
                    if std::env::args().any(|a| a == desktop::BACKGROUND_ARG) {
                        if tray && app.tray_by_id(desktop::TRAY_ID).is_some() { let _ = window.hide(); } else { let _ = window.minimize(); }
                    }
                }
            }
            // Check the Nexus account type in the background, so search knows if downloads work.
            if let Some(key) = nexus_key {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Ok((_, premium)) = platforms::nexus_validate(&key).await {
                        use tauri::Manager;
                        *handle.state::<AppState>().nexus_premium.lock().unwrap() = premium;
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            log_event,
            other_managers,
            uninstall_other_manager,
            set_open_at_login,
            set_close_to_tray,
            set_profile_card,
            leave_preset,
            start_discord_signin,
            finish_discord_signin,
            get_discord_account,
            refresh_discord_account,
            sign_out_discord,
            delete_discord_account,
            view_loadout,
            session_app::start_session,
            session_app::look_at_session,
            session_app::join_session,
            session_app::check_session,
            session_app::sync_session,
            session_app::leave_session,
            session_app::remove_from_session,
            session_app::share_session_files,
            session_app::keep_session_copies,
            set_avatar_png,
            set_cover,
            profile_card,
            set_profile_bio,
            set_preset_description,
            set_preset_icon,
            get_profile,
            set_display_name,
            set_avatar,
            mc_worlds,
            inspect_mc_file,
            add_mc_file,
            open_discord,
            extension_status,
            set_extension_service,
            import_backup,
            delete_import_backup,
            open_import_backup,
            set_auto_update,
            auto_update_mods,
            check_app_update,
            build_kind,
            install_app_update,
            diagnostics,
            save_diagnostics,
            open_log_folder,
            get_games,
            halo_setup,
            railroader_setup,
            install_umm,
            allow_writing,
            install_chimera,
            install_halo_patch,
            check_chimera_update,
            vr_headset,
            hogwarts_vr_setup,
            install_hogwarts_vr,
            check_hogwarts_vr_update,
            move_game,
            set_mods_target,
            add_custom_game,
            remove_custom_game,
            freelancer_info,
            set_freelancer_option,
            set_freelancer_order,
            set_freelancer_flmm,
            add_freelancer_copy,
            scan_imports,
            scan_vortex_folder,
            import_curseforge_profile,
            import_mods,
            get_detail,
            set_mod_enabled,
            set_all_mods_enabled,
            check_mods,
            count_mod_updates,
            mod_local_info,
            update_mod,
            site_details,
            open_mod_folder,
            check_loader_update,
            add_mod,
            remove_mod,
            remove_mods,
            get_icons,
            get_artwork,
            set_artwork_file,
            set_artwork_url,
            clear_artwork,
            artwork_games,
            artwork_images,
            set_install_folder,
            set_mods_folder,
            open_mods_folder,
            open_link,
            install_loader,
            open_game_folder,
            open_page,
            save_preset,
            save_preset_of,
            use_preset,
            edit_preset,
            delete_preset,
            add_mod_to_loadout,
            collection_for_page,
            modrinth_modpack,
            minecraft_versions_for,
            nxm_collection,
            read_collection_file,
            vortex_collections,
            nexus_can_install_collections,
            resolve_mod_links,
            get_settings,
            finish_setup,
            set_mods_root,
            set_game_hidden,
            set_sync_dir,
            sync_check,
            sync_now,
            backed_up,
            left_in_backup,
            delete_backup_copies,
            bring_back_mods,
            connect_share,
            get_api_keys,
            set_api_key,
            delete_api_key,
            search_mods,
            read_creator_link,
            shared_game,
            open_loadout_file,
            share_loadout,
            get_discord_webhook,
            set_discord_webhook,
            delete_discord_webhook,
            post_loadout_to_discord,
            shared_links,
            change_shared_link,
            delete_shared_link,
            get_public_profile,
            set_public_profile,
            uploaded_mods,
            upload_status,
            upload_mod,
            take_down_mod,
            report_mod,
            creator_status,
            creator_connect,
            creator_signup,
            creator_loadout,
            withdraw_submission,
            save_loadout_file,
            watch_download,
            creator_catalogue,
            creator_entry_mods,
            install_mod,
            minecraft_info,
            minecraft_vr_setup,
            set_minecraft_target,
            set_minecraft_instance,
            install_minecraft_loader,
            minecraft_server_plan,
            games_for_mod_page,
            look_up_mod_page,
            minecraft_server_export,
            save_text_file,
            minecraft_get_missing,
            get_collections,
            get_collection_mods,
            handle_nxm,
            take_pending_link,
            get_nxm_handler,
            set_nxm_handler,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Modnip");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_the_right_app_updates() {
        let v = |s: &str| semver::Version::parse(s).unwrap();
        let kind = |s: &str, released| build_kind_of(&v(s), released);
        let (old, new) = ("0.12.0-nightly.20261224.2", "0.12.0-nightly.20261226");
        assert_eq!((kind(new, true), kind(new, false), kind("0.11.0", true), kind("0.12.0", false)), ("nightly", "nightly", "stable", "test"));
        let auto = |cur: &str, to: &str| offer_update(&v(cur), &v(to), kind(cur, true), false);
        // Nightlies move on to newer nightlies, and to the stable version once it's out.
        assert!(auto(old, new) && auto(new, "0.12.0") && auto("0.11.0", "0.12.0"));
        assert!(!auto(new, old) && !auto(new, new) && !auto(new, "0.11.0"), "never older by itself");
        // Picking a channel offers its version, older or not.
        let pick = |cur: &str, to: &str| offer_update(&v(cur), &v(to), kind(cur, true), true);
        assert!(pick(new, "0.11.0") && pick("0.11.0", new) && !pick(new, new));
        // A test build only changes when asked, even for the same number.
        assert!(!offer_update(&v("0.12.0"), &v("0.13.0"), "test", false));
        assert!(["0.11.0", new, "0.12.0"].iter().all(|to| offer_update(&v("0.12.0"), &v(to), "test", true)));
        assert!(is_newer(new, &v(old)) && !is_newer("0.11.0", &v(new)));
    }

    #[test]
    fn knows_when_a_mod_isnt_out_for_a_version() {
        let p = serde_json::json!({ "game_versions": ["26.2", "26.3"], "loaders": ["fabric", "neoforge"] });
        let out = |t: &str| !not_out_for(&p, &minecraft::Target::parse(t).unwrap());
        assert!(out("26.3-fabric") && !out("26.4.1-fabric") && !out("26.3-forge"));
        assert!(!not_out_for(&serde_json::json!({}), &minecraft::Target::parse("26.3-fabric").unwrap()), "unknown is worth a try");
    }

    #[test]
    fn finds_the_version_most_mods_fit() {
        let set = |pairs: &[(&str, &str)]| pairs.iter().map(|(v, l)| (v.to_string(), l.to_string())).collect::<std::collections::BTreeSet<_>>();
        let support = vec![
            ("A".to_string(), set(&[("1.20.1", "fabric"), ("1.21.1", "fabric"), ("1.21.4", "fabric")])),
            ("B".to_string(), set(&[("1.20.1", "fabric"), ("1.21.1", "fabric")])),
            ("C".to_string(), set(&[("1.20.1", "fabric"), ("1.21.1", "fabric"), ("1.20.1", "forge")])),
        ];
        let fits = best_fits(&support, None, 5);
        assert_eq!(fits[0].target, "1.21.1-fabric");
        assert_eq!(fits[0].count, 3);
        assert_eq!(fits[1].target, "1.20.1-fabric");
        assert_eq!(fits[2].target, "1.21.4-fabric");
        assert_eq!(fits[2].missing, vec!["B".to_string(), "C".to_string()]);
        assert!(best_fits(&support, Some("forge"), 5).iter().all(|f| f.loader == "forge"));
        assert!(platforms::is_mc_release("26.4.1") && platforms::is_mc_release("1.20") && !platforms::is_mc_release("24w14a") && !platforms::is_mc_release("1.21-pre1"));
    }

    #[test]
    fn reads_collection_and_modpack_pages() {
        assert_eq!(parse_collection_url("https://www.nexusmods.com/games/stardewvalley/collections/tckf0m?tab=mods"), Some(("nexus".into(), "stardewvalley".into(), "tckf0m".into())));
        assert_eq!(parse_collection_url("https://next.nexusmods.com/skyrimspecialedition/collections/qdurkx"), Some(("nexus".into(), "skyrimspecialedition".into(), "qdurkx".into())));
        assert_eq!(parse_collection_url("https://modrinth.com/modpack/Fabulously-Optimized/versions"), Some(("modrinth".into(), "minecraft".into(), "fabulously-optimized".into())));
        assert_eq!(parse_collection_url("https://www.nexusmods.com/stardewvalley/mods/1915"), None);
        assert_eq!(parse_collection_url("https://modrinth.com/mod/sodium"), None);
    }

    #[test]
    fn a_downloaded_update_replaces_the_installed_copy() {
        use std::io::Write;
        let root = std::env::temp_dir().join(format!("modnip-replace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut data = state::State { central_root: root.join("mods").to_string_lossy().into(), ..Default::default() };
        let zip = |file: &str, inner: &str, text: &str| {
            let path = root.join(file);
            let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
            z.start_file(inner, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(text.as_bytes()).unwrap();
            z.finish().unwrap();
            path
        };
        let watch = |key: &str, source: &str, id: &str, slug: &str| downloads::Watch { key: key.into(), source: source.into(), id: id.into(), slug: slug.into(), name: "x".into(), file: None, loadout: None, since: std::time::SystemTime::now() };
        let mods = |data: &state::State, key: &str| service::mod_names(data, key);

        // Installed from Browse, turned off, then downloaded again by hand with the extension.
        let old = zip("Baganator-878.zip", "Baganator/a.toc", "old");
        assert_eq!(add_download(&mut data, &watch("wow-retail", "curseforge", "100:5", ""), &old).unwrap(), ("Baganator-878".into(), false));
        assert!(data.game("wow-retail").enabled.contains(&"Baganator-878".to_string()));
        service::set_enabled(&mut data, "wow-retail", "Baganator-878", false);
        let new = zip("Baganator-878 (1).zip", "Baganator/a.toc", "new");
        assert_eq!(add_download(&mut data, &watch("wow-retail", "curseforge", "100", "baganator"), &new).unwrap(), ("Baganator-878".into(), true));
        assert_eq!(mods(&data, "wow-retail"), ["Baganator-878"]);
        assert_eq!(std::fs::read_to_string(data.central_dir("wow-retail").join("Baganator-878/Baganator/a.toc")).unwrap(), "new");
        assert!(data.game("wow-retail").enabled.is_empty(), "stays off");
        let o = data.game("wow-retail").origins["Baganator-878"].clone();
        assert_eq!((o.id.as_str(), o.version.as_str()), ("100", "Baganator-878.zip"));

        // Another mod is added next to it, and a copy with no record is found by name.
        let other = zip("Syndicator-296.zip", "Syndicator/a.toc", "1");
        service::add_mod_zip(&data, "wow-retail", &other, None).unwrap();
        let other = zip("Syndicator-297.zip", "Syndicator/a.toc", "2");
        assert_eq!(add_download(&mut data, &watch("wow-retail", "curseforge", "200", "syndicator"), &other).unwrap(), ("Syndicator-296".into(), true));
        assert_eq!(mods(&data, "wow-retail").len(), 2);

        // Nexus: a newer version of a file replaces it; another file from the same page doesn't.
        let w = watch("stardew", "nexus", "42", "");
        for f in ["Big Farm-42-1-0-1700000000.zip", "Big Farm 4K-42-1-0-1700000001.zip"] {
            assert!(!add_download(&mut data, &w, &zip(f, "a.txt", "1")).unwrap().1, "{f}");
        }
        let (name, updated) = add_download(&mut data, &w, &zip("Big Farm-42-1-1-1700000002.zip", "a.txt", "2")).unwrap();
        assert_eq!((name.as_str(), updated), ("Big Farm-42-1-0-1700000000", true));
        assert_eq!(mods(&data, "stardew").len(), 2);

        // From a site Modnip doesn't know, same-named files stay separate.
        let w = watch("stardew", "", "", "");
        add_download(&mut data, &w, &zip("mod.zip", "a.txt", "1")).unwrap();
        assert!(!add_download(&mut data, &w, &zip("mod (1).zip", "a.txt", "2")).unwrap().1);
        assert_eq!(mods(&data, "stardew").len(), 4);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn matches_mod_pages_to_installed_mods() {
        let mut origins = std::collections::BTreeMap::new();
        origins.insert("Content Patcher".to_string(), state::Origin { source: "nexus".into(), id: "1915:12345".into(), ..Default::default() });
        origins.insert("ModMenu".to_string(), state::Origin { source: "thunderstore".into(), id: "Owner-ModMenu-1.2.0".into(), ..Default::default() });
        let names: Vec<String> = vec!["Content Patcher".into(), "ModMenu".into(), "Baganator-878".into()];
        let at = |u: &str| installed_from_page(&origins, &names, &creator::parse_url(u).unwrap());
        assert_eq!(at("https://www.nexusmods.com/stardewvalley/mods/1915").as_deref(), Some("Content Patcher"));
        assert_eq!(at("https://thunderstore.io/c/valheim/p/Owner/ModMenu/").as_deref(), Some("ModMenu"));
        assert_eq!(at("https://www.curseforge.com/wow/addons/baganator").as_deref(), Some("Baganator-878"));
        assert_eq!(at("https://www.nexusmods.com/stardewvalley/mods/2400"), None);
    }

    #[test]
    fn tells_pictures_apart() {
        let mut apng = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        apng.extend_from_slice(b"\0\0\0\x08acTL");
        assert_eq!(picture_kind(&apng), Some(("png", "image/png", true)));
        assert_eq!(picture_kind(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0IDAT"), Some(("png", "image/png", false)));
        assert_eq!(picture_kind(b"GIF89a.."), Some(("gif", "image/gif", true)));
        assert_eq!(picture_kind(&[0xFF, 0xD8, 0xFF, 0xE0]), Some(("jpg", "image/jpeg", false)));
        assert_eq!(picture_kind(b"RIFF\0\0\0\0WEBPVP8 "), Some(("webp", "image/webp", true)));
        assert_eq!(picture_kind(b"<svg"), None);
    }

    #[test]
    fn opens_only_known_pages() {
        for ok in ["https://modnip.app", "https://modnip.app/u/ann", "https://modrinth.com/mod/sodium", "https://beatsaver.com/maps/abc",
            "https://www.youtube.com/watch?v=1GEmk7Fci2E", "https://github.com/jbusfield/HL_UEVR#readme"] {
            assert!(known_page(ok), "{ok}");
        }
        for loader in ["fabric", "quilt", "neoforge", "forge", "vanilla"] {
            assert!(known_page(minecraft::loader_page(loader)), "{loader}");
        }
        assert!(known_page(&beatsaver::page_url("abc")));
        for no in ["https://modnip.app.example.com/", "http://modnip.app/", "https://example.com/", "file:///C:/x.exe", ""] {
            assert!(!known_page(no), "{no}");
        }
    }

    fn jars(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        v.sort();
        v
    }

    #[test]
    fn downloaded_minecraft_jars_join_their_loadout() {
        let tmp = tempfile::tempdir().unwrap();
        let mut data = State::default();
        data.central_root = tmp.path().join("store").to_string_lossy().into();
        data.game(minecraft::KEY).mc_target = "1.7.10-forge".into();
        data.game(minecraft::KEY).presets.push(state::Preset { name: "DogCraft".into(), mods: vec!["Chisel".into()], ..Default::default() });
        let jar = tmp.path().join("Decocraft-2.4.2_1.7.10.jar");
        std::fs::write(&jar, "jar").unwrap();
        let w = downloads::Watch { key: minecraft::KEY.into(), source: "curseforge".into(), id: "79616".into(), slug: String::new(), name: "Decocraft".into(), file: None, loadout: Some("DogCraft".into()), since: std::time::SystemTime::now() };
        let name = add_mc_jar(&mut data, &w, &jar).unwrap();
        assert_eq!(name, "Decocraft");
        assert!(data.central_dir(minecraft::KEY).join("Decocraft/1.7.10-forge/Decocraft-2.4.2_1.7.10.jar").is_file());
        let o = &data.game(minecraft::KEY).origins["Decocraft"];
        assert_eq!((o.source.as_str(), o.id.as_str()), ("curseforge", "79616"));
        assert_eq!(o.versions["1.7.10-forge"], "Decocraft-2.4.2_1.7.10");
        add_to_loadout(&mut data, minecraft::KEY, "DogCraft", &name);
        add_to_loadout(&mut data, minecraft::KEY, "DogCraft", &name);
        add_to_loadout(&mut data, minecraft::KEY, "Missing", &name);
        assert_eq!(data.game(minecraft::KEY).presets[0].mods, vec!["Chisel", "Decocraft"]);
    }

    /// Installs real Forge and NeoForge into practice launcher folders. Run by hand; the newer
    /// ones need the Java the Minecraft Launcher downloaded.
    #[tokio::test]
    #[ignore]
    async fn forge_installs_live() {
        let which = std::env::var("FORGE_TARGETS").unwrap_or_else(|_| "1.7.10-forge".into());
        for t in which.split(',') {
            let tmp = tempfile::tempdir().unwrap();
            let mc = tmp.path().join(".minecraft");
            std::fs::create_dir_all(&mc).unwrap();
            std::fs::write(mc.join("launcher_profiles.json"), r#"{"profiles":{}}"#).unwrap();
            let target = minecraft::Target::parse(t).unwrap();
            let started = std::time::Instant::now();
            let id = minecraft::install_loader(&mc, &target).await.unwrap_or_else(|e| panic!("{t}: {e}"));
            println!("{t}: {id} in {:?}", started.elapsed());
            assert_eq!(minecraft::profile_for(&mc, &target).map(|p| p.id), Some(id.clone()), "{t}");
            let profiles = std::fs::read_to_string(mc.join("launcher_profiles.json")).unwrap();
            assert!(profiles.contains(&id), "{t}");
            let doc: serde_json::Value = serde_json::from_str(&profiles).unwrap();
            assert_eq!(doc["profiles"].as_object().unwrap().len(), 1, "{t}: only Modnip's entry: {profiles}");
            let libs = walkdir_count(&mc.join("libraries"));
            println!("{t}: {libs} library files");
        }
    }

    fn walkdir_count(p: &Path) -> usize {
        std::fs::read_dir(p).map(|d| d.flatten().map(|e| if e.path().is_dir() { walkdir_count(&e.path()) } else { 1 }).sum()).unwrap_or(0)
    }

    /// Installs real 1.7.10 Forge mods from CurseForge with the saved key. Run by hand.
    #[tokio::test]
    #[ignore]
    async fn minecraft_curseforge_live() {
        let tmp = tempfile::tempdir().unwrap();
        let mc = tmp.path().join(".minecraft");
        std::fs::create_dir_all(mc.join("mods")).unwrap();
        std::fs::write(mc.join("launcher_profiles.json"), r#"{"profiles":{}}"#).unwrap();
        let mut data = State::default();
        data.central_root = tmp.path().join("store").to_string_lossy().into();
        data.game(minecraft::KEY).install_dir = mc.to_string_lossy().into();
        data.game(minecraft::KEY).mc_target = "1.7.10-forge".into();
        let keys = crate::keys::load(&state::app_dir().join("keys.dat"));
        let app = AppState {
            path: tmp.path().join("state.json"),
            keys_path: tmp.path().join("keys.dat"),
            data: Mutex::new(data),
            keys: Mutex::new(keys),
            nexus_premium: Mutex::new(false),
            syncing: std::sync::atomic::AtomicBool::new(false),
            pending_link: Mutex::new(None),
            pending_update: Mutex::new(None),
        };
        // NotEnoughItems needs CodeChickenCore, so both come in.
        let c = install_mc(&app, minecraft::KEY, "curseforge", "222211", "NotEnoughItems").await.unwrap();
        println!("notes: {:?} warnings: {:?}", c.notes, c.warnings);
        let store = app.data.lock().unwrap().central_dir(minecraft::KEY);
        for m in ["NotEnoughItems", "CodeChickenCore"] {
            let files = minecraft::files_for(&store.join(m), minecraft::Target::parse("1.7.10-forge").as_ref());
            println!("{m}: {:?}", files.iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect::<Vec<_>>());
            assert_eq!(files.len(), 1);
        }
        let jars: Vec<String> = std::fs::read_dir(mc.join("mods")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        println!("in game: {jars:?}");
        assert_eq!(jars.len(), 2);
        // Decocraft's author only allows CurseForge's own downloads.
        let e = install_mc(&app, minecraft::KEY, "curseforge", "79616", "Decocraft").await.err().expect("Decocraft should be refused");
        println!("decocraft: {e}");
        assert!(e.contains("only allows downloads from CurseForge"));
        let (origins, names) = origins_and_names(&app, minecraft::KEY);
        let (info, problems) = modinfo::check_game(game_or_err(minecraft::KEY).unwrap(), &origins, &names, &key_info(&app)).await;
        println!("updates: {:?} problems: {problems:?}", info.iter().map(|i| (i.mod_name.clone(), i.installed_version.clone(), i.latest_version.clone(), i.update)).collect::<Vec<_>>());
        assert!(info.iter().all(|i| !i.update));
    }

    /// Installs a real resource pack and shader from Modrinth into a practice .minecraft folder.
    #[tokio::test]
    #[ignore]
    async fn minecraft_packs_and_shaders_go_in_their_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let mc = tmp.path().join(".minecraft");
        std::fs::create_dir_all(mc.join("mods")).unwrap();
        std::fs::create_dir_all(mc.join("resourcepacks")).unwrap();
        std::fs::write(mc.join("resourcepacks/players-own.zip"), "mine").unwrap();
        let mut data = State::default();
        data.central_root = tmp.path().join("store").to_string_lossy().into();
        data.game(minecraft::KEY).install_dir = mc.to_string_lossy().into();
        data.game(minecraft::KEY).mc_target = "1.21.4-fabric".into();
        let app = AppState {
            path: tmp.path().join("state.json"),
            keys_path: tmp.path().join("keys.dat"),
            data: Mutex::new(data),
            keys: Mutex::new(Default::default()),
            nexus_premium: Mutex::new(false),
            syncing: std::sync::atomic::AtomicBool::new(false),
            pending_link: Mutex::new(None),
            pending_update: Mutex::new(None),
        };
        // Searching by kind finds packs and shaders, not mods.
        let keys = platforms::KeyInfo { mc_kind: "shader".into(), ..key_info(&app) };
        let found = platforms::search(Source::Modrinth, "complementary", &keys).await.unwrap();
        assert!(!found.is_empty() && found.iter().all(|r| r.kind.as_deref() == Some("shader")), "{:?}", found.iter().map(|r| (&r.name, &r.kind)).collect::<Vec<_>>());

        let c = install_modrinth(&app, minecraft::KEY, "faithful-32x", "Faithful 32x").await.unwrap();
        println!("pack: {:?} {:?}", c.notes, c.warnings);
        let c = install_modrinth(&app, minecraft::KEY, "complementary-reimagined", "Complementary Reimagined").await.unwrap();
        println!("shader: {:?} {:?}", c.notes, c.warnings);
        assert!(jars(&mc.join("mods")).is_empty(), "nothing in mods");
        let packs = jars(&mc.join("resourcepacks"));
        assert!(packs.iter().any(|p| p.to_lowercase().contains("faithful")) && packs.contains(&"players-own.zip".to_string()), "{packs:?}");
        assert!(jars(&mc.join("shaderpacks")).iter().any(|p| p.to_lowercase().contains("complementary")), "{:?}", jars(&mc.join("shaderpacks")));
        {
            let data = app.data.lock().unwrap();
            let g = data.game_ref(minecraft::KEY).unwrap();
            let kinds: Vec<&str> = g.origins.values().map(|o| o.kind.as_str()).collect();
            assert!(kinds.contains(&"resourcepack") && kinds.contains(&"shader"), "{kinds:?}");
            assert!(g.origins.values().filter(|o| o.kind != "datapack").all(|o| o.side == "client"));
        }
        // A data pack goes in the chosen world, as the data pack (Terralith is also a mod).
        std::fs::create_dir_all(mc.join("saves/Test World")).unwrap();
        std::fs::write(mc.join("saves/Test World/level.dat"), "x").unwrap();
        assert!(install_mc_in(&app, minecraft::KEY, "modrinth", "terralith", "Terralith", None, Some("datapack")).await.is_err(), "needs a world");
        install_mc_in(&app, minecraft::KEY, "modrinth", "terralith", "Terralith", Some("Test World"), Some("datapack")).await.unwrap();
        let dp = jars(&mc.join("saves/Test World/datapacks"));
        assert!(dp.iter().any(|p| p.to_lowercase().contains("terralith") && p.ends_with(".zip")), "{dp:?}");
        assert!(jars(&mc.join("mods")).is_empty(), "not as a mod");
        // A pack added by hand: told apart by what's inside.
        let hand = tmp.path().join("MyPack.zip");
        {
            let mut z = ::zip::ZipWriter::new(std::fs::File::create(&hand).unwrap());
            z.start_file("pack.mcmeta", ::zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut z, b"{}").unwrap();
            z.start_file("assets/minecraft/x.png", ::zip::write::SimpleFileOptions::default()).unwrap();
            z.finish().unwrap();
        }
        assert_eq!(minecraft::detect_kind(&hand), Some("resourcepack"));

        // Packs and shaders are only for players' games, never the server.
        let plan = server_plan(&app, None).await.unwrap();
        assert!(plan.server.is_empty(), "{:?}", plan.server);

        // Turning them off and removing them takes only Modnip's files out.
        {
            let mut data = app.data.lock().unwrap();
            let names: Vec<String> = data.game_ref(minecraft::KEY).unwrap().origins.iter().filter(|(_, o)| o.kind != "datapack").map(|(n, _)| n.clone()).collect();
            service::set_enabled(&mut data, minecraft::KEY, &names[0], false);
            finish(&app, &mut data, minecraft::KEY, Vec::new()).unwrap();
            for n in &names { service::remove_mod(&mut data, minecraft::KEY, n).unwrap(); }
            finish(&app, &mut data, minecraft::KEY, Vec::new()).unwrap();
        }
        assert_eq!(jars(&mc.join("resourcepacks")), vec!["players-own.zip"]);
        assert!(jars(&mc.join("shaderpacks")).is_empty());
    }

    /// Installs real Minecraft mods from Modrinth into a practice .minecraft folder.
    #[tokio::test]
    #[ignore]
    async fn minecraft_mods_follow_the_chosen_version() {
        let tmp = tempfile::tempdir().unwrap();
        let mc = tmp.path().join(".minecraft");
        std::fs::create_dir_all(mc.join("versions/1.21.4")).unwrap();
        std::fs::write(mc.join("versions/1.21.4/1.21.4.json"), r#"{"id":"1.21.4"}"#).unwrap();
        std::fs::write(mc.join("launcher_profiles.json"), r#"{"profiles":{}}"#).unwrap();
        std::fs::create_dir_all(mc.join("mods")).unwrap();
        std::fs::write(mc.join("mods/players-own.jar"), "mine").unwrap();
        let mut data = State::default();
        data.central_root = tmp.path().join("store").to_string_lossy().into();
        data.game(minecraft::KEY).install_dir = mc.to_string_lossy().into();
        data.game(minecraft::KEY).mc_target = "1.21.4-fabric".into();
        let app = AppState {
            path: tmp.path().join("state.json"),
            keys_path: tmp.path().join("keys.dat"),
            data: Mutex::new(data),
            keys: Mutex::new(Default::default()),
            nexus_premium: Mutex::new(false),
            syncing: std::sync::atomic::AtomicBool::new(false),
            pending_link: Mutex::new(None),
            pending_update: Mutex::new(None),
        };
        let mods = mc.join("mods");

        // Mod Menu needs Fabric API, so both come in and both are in the game.
        let c = install_modrinth(&app, minecraft::KEY, "modmenu", "Mod Menu").await.unwrap();
        assert!(c.notes.iter().any(|n| n.contains("Fabric API")), "{:?}", c.notes);
        let in_game = jars(&mods);
        assert!(in_game.iter().any(|j| j.starts_with("modmenu")) && in_game.iter().any(|j| j.starts_with("fabric-api")), "{in_game:?}");
        assert!(in_game.contains(&"players-own.jar".to_string()));
        let c = switch_mc_target(&app, "1.21.4", "fabric").unwrap();
        assert!(c.detail.mods.iter().all(|m| m.enabled && !m.unavailable));

        // Save it as a loadout, which remembers 1.21.4.
        service::save_preset(&mut app.data.lock().unwrap(), minecraft::KEY, "Fabric 1.21.4").unwrap();

        // Another version: the 1.21.4 files leave the game until 1.21.1 files are downloaded.
        let c = switch_mc_target(&app, "1.21.1", "fabric").unwrap();
        assert!(c.detail.mods.iter().all(|m| m.unavailable));
        assert_eq!(jars(&mods), vec!["players-own.jar"]);
        let c = get_missing_mc(&app).await.unwrap();
        // Mod Menu, and the Fabric API and Text Placeholder API it needs.
        assert!(c.notes.iter().any(|n| n.starts_with("Downloaded 3 mods")), "{:?} {:?}", c.notes, c.warnings);
        assert!(!c.notes.iter().any(|n| n.starts_with("Also installed")), "{:?}", c.notes);
        assert!(jars(&mods).iter().any(|j| j.starts_with("modmenu")));
        let store = app.data.lock().unwrap().central_dir(minecraft::KEY);
        let menu_dir = store.join(c.detail.mods.iter().find(|m| m.name.contains("Mod Menu")).unwrap().name.clone());
        assert_eq!(minecraft::targets_of(&menu_dir), vec!["1.21.1-fabric", "1.21.4-fabric"]);

        // The loadout brings 1.21.4 back, with no downloads.
        {
            let mut data = app.data.lock().unwrap();
            service::use_preset(&mut data, minecraft::KEY, "Fabric 1.21.4").unwrap();
            let c = finish(&app, &mut data, minecraft::KEY, Vec::new()).unwrap();
            assert_eq!(c.detail.mc_target.as_ref().map(|t| t.id()), Some("1.21.4-fabric".to_string()));
        }
        let in_game = jars(&mods);
        assert!(in_game.iter().any(|j| j.starts_with("modmenu")), "{in_game:?}");

        // For a server: Mod Menu is only for players' games, Fabric API goes on the server too.
        let plan = server_plan(&app, Some("Fabric 1.21.4")).await.unwrap();
        assert!(plan.client_only.iter().any(|n| n.contains("Mod Menu")), "{:?}", plan.client_only);
        assert!(plan.server.iter().any(|(n, _)| n.contains("Fabric API")), "{:?}", plan.server);
        assert!(plan.compose.contains("TYPE: \"FABRIC\"") && plan.compose.contains("        fabric-api:"), "{}", plan.compose);
        assert!(!plan.compose.contains("modmenu"), "{}", plan.compose);
        let out = tmp.path().join("server-mods");
        let msg = server_export(&app, Some("Fabric 1.21.4"), &out.to_string_lossy(), false).unwrap();
        let copied = jars(&out);
        assert!(copied.iter().any(|j| j.starts_with("fabric-api")) && !copied.iter().any(|j| j.starts_with("modmenu")), "{msg} {copied:?}");
        let zip_path = tmp.path().join("server.zip");
        server_export(&app, Some("Fabric 1.21.4"), &zip_path.to_string_lossy(), true).unwrap();
        let archive = ::zip::ZipArchive::new(std::fs::File::open(&zip_path).unwrap()).unwrap();
        assert_eq!(archive.len(), copied.len());

        // Removing a mod takes its file out of the game; the player's own jar stays.
        {
            let mut data = app.data.lock().unwrap();
            let name = menu_dir.file_name().unwrap().to_string_lossy().to_string();
            service::remove_mod(&mut data, minecraft::KEY, &name).unwrap();
            finish(&app, &mut data, minecraft::KEY, Vec::new()).unwrap();
        }
        let in_game = jars(&mods);
        assert!(!in_game.iter().any(|j| j.starts_with("modmenu")), "{in_game:?}");
        assert!(in_game.contains(&"players-own.jar".to_string()));

        // Fabric goes into the launcher like its own installer puts it.
        let target = minecraft::Target::parse("1.21.4-fabric").unwrap();
        let id = minecraft::install_loader(&mc, &target).await.unwrap();
        assert_eq!(minecraft::profile_for(&mc, &target).map(|p| p.id), Some(id.clone()));
        let profiles = std::fs::read_to_string(mc.join("launcher_profiles.json")).unwrap();
        assert!(profiles.contains(&id) && profiles.contains("Fabric 1.21.4"));
    }

    #[test]
    fn mod_pages_from_the_browser_extension_find_their_games() {
        let p = games_for_mod_page("https://www.nexusmods.com/stardewvalley/mods/2400?tab=files".into()).unwrap();
        assert_eq!((p.site.as_str(), p.id.as_str()), ("nexus", "2400"));
        assert_eq!(p.keys.len(), 1, "{:?}", p.keys);
        let wow = games_for_mod_page("https://www.curseforge.com/wow/addons/baganator".into()).unwrap();
        if cfg!(windows) { assert!(wow.keys.len() >= 2, "retail and Forever: {:?}", wow.keys); }
        assert!(games_for_mod_page("https://example.com/mods/1".into()).is_none());
    }

    #[test]
    fn decodes_download_file_names() {
        assert_eq!(percent_decode("Lookup%20Anything%201.40.7z"), "Lookup Anything 1.40.7z");
        assert_eq!(percent_decode("a%2F..%2Fb.zip"), "a..b.zip");
        assert_eq!(percent_decode("%2E%2E"), "download.zip");
        assert_eq!(percent_decode("odd%zz.zip"), "odd%zz.zip");
    }
}
