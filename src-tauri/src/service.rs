//! Ties games, Steam detection, saved state and linking together.
//! Nothing here depends on the window, so it can be tested on its own.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::fileinfo;
use crate::games::{self, Game};
use crate::linker;
use crate::minecraft;
use crate::state::{GameState, McPlace, Origin, Preset, State};
use crate::steam::Installed;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderStatus {
    pub name: String,
    pub url: String,
    /// None when the loader isn't installed.
    pub version: Option<String>,
    /// The app can install it for you.
    pub installable: bool,
    /// Installed but switched off for now (HaloCEVR when playing on the monitor).
    pub off: bool,
}

/// On Linux, the Steam launch option a BepInEx game needs, and whether it's set.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchHint {
    pub option: String,
    pub set: bool,
    pub proton: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameStatus {
    pub key: String,
    pub name: String,
    pub steam_appid: Option<u32>,
    pub found: bool,
    pub install_dir: Option<String>,
    pub target_dir: Option<String>,
    /// The mods folder above was chosen by hand.
    pub target_chosen: bool,
    /// Modnip can create links in the mods folder (false for Program Files without permission).
    pub target_writable: bool,
    pub mod_site: String,
    pub needs_manual_install: bool,
    pub loader: Option<LoaderStatus>,
    /// Sites that can be searched for this game's mods ("nexus", "curseforge", "thunderstore").
    pub sources: Vec<String>,
    /// Not tested with real mods yet.
    pub beta: bool,
    /// Where the game comes from: "Steam", "Battle.net" or "Other".
    pub store: String,
    /// Websites with mods for this game, as (name, address).
    pub mod_sites: Vec<(String, String)>,
    /// Play can start it: through Steam, Battle.net or its own .exe.
    pub can_play: bool,
    /// Added by hand, so it can be removed.
    pub custom: bool,
    /// Freelancer: mods go through Freelancer Mod Manager rather than straight into the game.
    pub flmm: bool,
    /// Freelancer: Freelancer Mod Manager's program was found, so it can be opened.
    pub flmm_found: bool,
    pub launch_hint: Option<LaunchHint>,
    /// Your own artwork: "icon", "hero" and "logo" to the picture's file name.
    pub art: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModInfo {
    pub name: String,
    pub enabled: bool,
    /// Where it was installed from, when it came from a mod site.
    pub origin: Option<Origin>,
    /// Minecraft: the mod has no file for the chosen version and loader, so it isn't in the game.
    pub unavailable: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetInfo {
    pub name: String,
    pub count: usize,
    pub mods: Vec<String>,
    /// Minecraft: the version and loader it's for, like "1.21.4 · Fabric".
    pub target: Option<String>,
    /// The creator, for a creator loadout (its name can't be changed).
    pub creator: Option<String>,
    /// Added from a loadout someone shared.
    pub shared: bool,
    pub description: String,
    /// Who shared it, for a shared loadout.
    pub by: Option<String>,
    /// Made for a mod session.
    pub session: bool,
    /// The address of their public profile, if it was on.
    pub by_url: String,
    /// Your own icon for it, as a data URL.
    pub icon: Option<String>,
}

/// Everything the game page shows below the header.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDetail {
    pub mods: Vec<ModInfo>,
    pub presets: Vec<PresetInfo>,
    pub active_preset: Option<String>,
    /// The enabled mods no longer match the active preset.
    pub preset_changed: bool,
    pub mods_dir: String,
    pub mods_dir_is_default: bool,
    /// Mods update by themselves (a per-game setting, off by default).
    pub auto_update: bool,
    /// Minecraft: the version and loader mods are chosen for.
    pub mc_target: Option<minecraft::Target>,
}

fn install_dir_for(game: &Game, state: &State, installed: &HashMap<u32, Installed>) -> Option<PathBuf> {
    if let Some(found) = game.steam_appid.and_then(|id| installed.get(&id)) {
        return Some(found.install_dir.clone());
    }
    if game.needs_manual_install {
        let dir = state.game_ref(game.key).map(|g| g.install_dir.as_str()).unwrap_or("");
        if !dir.is_empty() && Path::new(dir).exists() {
            return Some(PathBuf::from(dir));
        }
    }
    // Battle.net games are found on their own; a folder chosen by hand (above) still wins.
    if let Some(product) = game.battlenet {
        return crate::battlenet::find_wow(product);
    }
    if let Some(find) = game.finder {
        return find();
    }
    None
}

/// Freelancer (or a copy of it) whose mods Modnip puts in the game itself. Someone who already used
/// it with Freelancer Mod Manager stays on that until they switch.
pub fn freelancer_direct(state: &State, key: &str) -> bool {
    use crate::freelancer;
    if key != freelancer::KEY { return freelancer::is_copy(key) }
    let with_flmm = state.game_ref(key).is_some_and(|g| g.flmm.unwrap_or(!g.mods_target.is_empty() || !g.links.is_empty()));
    !with_flmm
}

/// Freelancer Mod Manager's program: next to the mods folder chosen for it, or the one Modnip finds.
pub fn flmm_exe_for(state: &State, install_dir: Option<&Path>) -> Option<PathBuf> {
    let chosen = state.game_ref(crate::freelancer::KEY).map(|g| PathBuf::from(&g.mods_target)).and_then(|d| games::flmm_exe(&d));
    chosen.or_else(|| games::flmm_exe(&games::find_flmm_mods(install_dir?)?))
}

pub fn status_for(game: &Game, state: &State, installed: &HashMap<u32, Installed>) -> GameStatus {
    let install_dir = install_dir_for(game, state, installed);
    // A game only counts as found when its install folder is known, even if its
    // mods live under Documents (like FS22).
    let direct = freelancer_direct(state, game.key);
    let chosen = state.game_ref(game.key).map(|g| g.mods_target.as_str()).filter(|s| !s.is_empty() && !direct).map(PathBuf::from);
    let target_chosen = chosen.is_some();
    let target_dir = install_dir.as_deref().and_then(|dir| if direct { Some(dir.to_path_buf()) } else { chosen.or_else(|| games::target_for(game, dir)) });
    let target_writable = target_dir.as_deref().is_none_or(crate::access::writable);
    let loader = match (&game.loader, &install_dir) {
        (Some(loader), Some(dir)) => {
            let off_file = dir.join(crate::halo::VR_OFF_FILE);
            let off = game.key == "halo-ce" && !games::rel(dir, loader.version_file).exists() && off_file.exists();
            let version = games::loader_present(dir, loader.file).then(|| {
                let version_file = if off { off_file.clone() } else { games::rel(dir, loader.version_file) };
                // The Script Extender's file is only what downloads it.
                if crate::bg3::is_bg3(game.key) {
                    return crate::bg3::extender_version(dir).unwrap_or_else(|| "installed".into());
                }
                fileinfo::file_version(&version_file)
                    .or_else(|| {
                        // Loaders whose files carry no version: the one Modnip installed, if it's still there.
                        let saved = state.game_ref(game.key)?;
                        let size = fs::metadata(&version_file).ok()?.len();
                        (!saved.loader_version.is_empty() && saved.loader_size == size).then(|| saved.loader_version.clone())
                    })
                    .unwrap_or_else(|| "installed".into())
            });
            let installable = loader.pack.is_some() || loader.github.is_some();
            Some(LoaderStatus { name: loader.name.into(), url: loader.url.into(), version, installable, off })
        }
        _ => None,
    };
    let launch_hint = launch_hint(game, install_dir.as_deref(), loader.as_ref());
    GameStatus {
        key: game.key.into(),
        name: game.name.into(),
        steam_appid: game.steam_appid,
        found: install_dir.is_some(),
        install_dir: install_dir.as_ref().map(|p| p.to_string_lossy().to_string()),
        target_dir: target_dir.as_ref().map(|p| p.to_string_lossy().to_string()),
        target_chosen,
        target_writable,
        mod_site: game.mod_site.into(),
        needs_manual_install: game.needs_manual_install,
        loader,
        sources: game.sources.iter().map(|s| s.id().to_string()).collect(),
        beta: games::BETA.contains(&game.key) || crate::freelancer::is_copy(game.key),
        store: games::store(game).into(),
        mod_sites: games::mod_sites(game),
        can_play: game.steam_appid.is_some() || game.battlenet.is_some() || game.exe.is_some() || minecraft::is_minecraft(game.key),
        custom: games::is_custom(game.key),
        flmm: game.key == crate::freelancer::KEY && !direct,
        flmm_found: game.key == crate::freelancer::KEY && flmm_exe_for(state, install_dir.as_deref()).is_some(),
        launch_hint,
        art: crate::artwork::in_use(state, &crate::sync::art_dir(), game.key),
    }
}

/// Which Steam launch option makes BepInEx load on Linux. Native games start it through
/// BepInEx's start script; Windows games under Proton need winhttp loaded from the game folder.
#[cfg_attr(windows, allow(dead_code))]
pub fn hint_for(dir: &Path, launch: Option<&str>) -> LaunchHint {
    let script = ["start_game_bepinex.sh", "run_bepinex.sh"].into_iter().find(|s| dir.join(s).is_file());
    let launch = launch.unwrap_or("").to_lowercase();
    match script {
        Some(s) => LaunchHint { option: format!("./{s} %command%"), set: launch.contains(s), proton: false },
        None => LaunchHint {
            option: "WINEDLLOVERRIDES=\"winhttp=n,b\" %command%".into(),
            set: launch.contains("winhttp=n"),
            proton: true,
        },
    }
}

#[cfg(not(windows))]
fn launch_hint(game: &Game, dir: Option<&Path>, loader: Option<&LoaderStatus>) -> Option<LaunchHint> {
    let (dir, appid) = (dir?, game.steam_appid?);
    loader?.version.as_ref()?;
    if crate::bg3::is_bg3(game.key) {
        let set = crate::steam::launch_options(appid).is_some_and(|o| o.to_lowercase().contains("dwrite"));
        return Some(LaunchHint { option: "WINEDLLOVERRIDES=\"DWrite.dll=n,b\" %command%".into(), set, proton: true });
    }
    // Unity Mod Manager starts through winhttp.dll too, as Railroader is a Windows game.
    if !loader?.name.contains("BepInEx") && game.key != crate::railroader::KEY { return None }
    Some(hint_for(dir, crate::steam::launch_options(appid).as_deref()))
}

#[cfg(windows)]
fn launch_hint(_: &Game, _: Option<&Path>, _: Option<&LoaderStatus>) -> Option<LaunchHint> { None }

pub fn detect_games(state: &State, installed: &HashMap<u32, Installed>) -> Vec<GameStatus> {
    games::all().into_iter().map(|g| status_for(g, state, installed)).collect()
}

/// Names of the mod folders kept for this game.
pub(crate) fn mod_names(state: &State, key: &str) -> Vec<String> {
    let Ok(entries) = fs::read_dir(state.central_dir(key)) else { return Vec::new() };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

pub fn list_mods(state: &State, key: &str) -> Vec<ModInfo> {
    let enabled: BTreeSet<&str> =
        state.game_ref(key).map(|g| g.enabled.iter().map(String::as_str).collect()).unwrap_or_default();
    let origins = state.game_ref(key).map(|g| g.origins.clone()).unwrap_or_default();
    let target = mc_target(state, key);
    let central = state.central_dir(key);
    mod_names(state, key)
        .into_iter()
        .map(|name| ModInfo {
            enabled: enabled.contains(name.as_str()),
            origin: origins.get(&name).cloned(),
            unavailable: target.is_some() && minecraft::files_for(&central.join(&name), target.as_ref()).is_empty(),
            name,
        })
        .collect()
}

/// Minecraft's chosen version and loader, once it's been chosen.
pub fn mc_target(state: &State, key: &str) -> Option<minecraft::Target> {
    if !minecraft::is_minecraft(key) {
        return None;
    }
    minecraft::Target::parse(&state.game_ref(key)?.mc_target)
}

fn same_set(a: &[String], b: &[String]) -> bool {
    a.iter().collect::<BTreeSet<_>>() == b.iter().collect::<BTreeSet<_>>()
}

pub fn detail(state: &State, key: &str) -> GameDetail {
    let mods = list_mods(state, key);
    let game = state.game_ref(key).cloned().unwrap_or_default();
    let active = game.presets.iter().find(|p| p.name == game.active_preset);
    let mods_dir = state.central_dir(key);
    GameDetail {
        presets: game.presets.iter().map(|p| PresetInfo {
            name: p.name.clone(),
            count: p.mods.len(),
            mods: p.mods.clone(),
            target: minecraft::Target::parse(&p.target).map(|t| t.label()),
            creator: (!p.creator.is_empty()).then(|| p.creator.clone()),
            shared: p.shared,
            description: p.description.clone(),
            by: (!p.by.is_empty()).then(|| p.by.clone()),
            session: p.session,
            by_url: crate::share::profile_page(&p.by_profile),
            icon: p.icon.starts_with(crate::state::ICON_PREFIX).then(|| p.icon.clone()),
        }).collect(),
        active_preset: active.map(|p| p.name.clone()),
        preset_changed: active.is_some_and(|p| !same_set(&p.mods, &game.enabled)),
        mods_dir_is_default: mods_dir == state.default_dir(key),
        mods_dir: mods_dir.to_string_lossy().into(),
        auto_update: game.auto_update,
        mc_target: mc_target(state, key),
        mods,
    }
}

pub(crate) fn copy_dir(source: &Path, dest: &Path) -> io::Result<()> {
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let to = dest.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

/// Move a folder, falling back to copy-then-delete when it's on another drive.
fn move_dir(from: &Path, to: &Path) -> io::Result<()> {
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    copy_dir(from, to)?;
    fs::remove_dir_all(from)
}

/// Put `incoming` in place as the mod folder `name`, replacing an older copy.
pub(crate) fn install_folder(state: &State, key: &str, incoming: &Path, name: &str) -> io::Result<String> {
    let dest = state.central_dir(key).join(name);
    if !dest.exists() {
        move_dir(incoming, &dest)?;
        return Ok(name.to_string());
    }
    // An update: set the old version aside until the new one is in place, so a failed
    // move leaves the mod as it was. Links point at this path, so they keep working.
    let old = state.central_dir(key).join(format!(".previous-{name}"));
    let _ = fs::remove_dir_all(&old);
    fs::rename(&dest, &old)?;
    if let Err(e) = move_dir(incoming, &dest) {
        let _ = fs::remove_dir_all(&dest);
        let _ = fs::rename(&old, &dest);
        return Err(e);
    }
    let _ = fs::remove_dir_all(&old);
    Ok(name.to_string())
}

pub fn add_mod_folder(state: &State, key: &str, source: &Path) -> io::Result<String> {
    let name = source
        .file_name()
        .ok_or_else(|| io::Error::other("That folder has no name"))?
        .to_string_lossy()
        .to_string();
    let central = state.central_dir(key);
    if source.starts_with(&central) {
        return Err(io::Error::other("That folder is already in the mods folder."));
    }
    let staging = central.join(format!(".incoming-{name}"));
    let _ = fs::remove_dir_all(&staging);
    copy_dir(source, &staging)?;
    install_folder(state, key, &staging, &name)
}

/// The archive formats mods can be added from.
pub const ARCHIVE_EXTENSIONS: &[&str] = &["zip", "7z", "flmod"];

pub fn is_archive(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| ARCHIVE_EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Whether a file can be added as a mod: an archive, or a .pak for Baldur's Gate 3.
pub fn can_add(key: &str, path: &Path) -> bool {
    is_archive(path) || (crate::bg3::is_bg3(key) && crate::bg3::is_pak(path))
}

/// Unpack a .zip or .7z into `dest`. Both refuse entries that would land outside it
/// (like "../x" or an absolute path). A .7z is also capped in size and entry count,
/// so a "zip bomb" is refused before anything is written.
pub fn unpack(archive: &Path, dest: &Path) -> io::Result<()> {
    let mut is_7z = archive.extension().is_some_and(|e| e.eq_ignore_ascii_case("7z"));
    // Freelancer's .flmod is an archive under another name.
    if archive.extension().is_some_and(|e| e.eq_ignore_ascii_case("flmod")) {
        let mut start = Vec::new();
        fs::File::open(archive)?.take(6).read_to_end(&mut start)?;
        if start.starts_with(b"Rar!") {
            return Err(io::Error::other("This .flmod is a RAR file inside, which Modnip can't unpack. Unpack it with a program like 7-Zip, then add the folder."));
        }
        is_7z = start.starts_with(b"7z");
    }
    if is_7z {
        let limits = sevenz_rust2::ExtractLimits::new()
            .max_total_size(200 * 1024 * 1024 * 1024)
            .max_entries(500_000)
            .max_memory_kb(2 * 1024 * 1024);
        sevenz_rust2::decompress_file_with_limits(archive, dest, limits).map_err(|e| io::Error::other(format!("Couldn't unpack the .7z: {e}")))
    } else {
        let mut zip = zip::ZipArchive::new(fs::File::open(archive)?).map_err(io::Error::other)?;
        zip.extract(dest).map_err(io::Error::other)
    }
}

/// Freelancer mods often come as a .flmod inside a .zip, beside a readme: unpack that too.
fn unpack_flmod(dir: &Path) -> io::Result<()> {
    let inside: Vec<PathBuf> = fs::read_dir(dir)?.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("flmod"))).collect();
    match inside.as_slice() {
        [] => Ok(()),
        [one] => {
            unpack(one, dir)?;
            fs::remove_file(one)
        }
        _ => {
            let names: Vec<_> = inside.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).collect();
            Err(io::Error::other(format!("This download holds several mods ({}). Unpack it and add the .flmod you want.", names.join(", "))))
        }
    }
}

/// Unpack a mod archive (.zip or .7z). One that holds a single folder (the usual layout)
/// becomes that folder; otherwise the archive's name is used. WoW keeps the archive's
/// layout, because its addon folders are linked one by one.
pub fn add_mod_zip(state: &State, key: &str, zip_path: &Path, preferred_name: Option<&str>) -> io::Result<String> {
    let game = games::by_key(key).ok_or_else(|| io::Error::other("Unknown game"))?;
    let stem = zip_path
        .file_stem()
        .ok_or_else(|| io::Error::other("That zip has no name"))?
        .to_string_lossy()
        .to_string();
    let freelancer = crate::freelancer::is(key);
    let stem = if freelancer { crate::freelancer::mod_name(&stem) } else { stem };
    let central = state.central_dir(key);
    let staging = central.join(format!(".incoming-{stem}"));
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging)?;
    let result = (|| {
        if is_archive(zip_path) {
            unpack(zip_path, &staging)?;
            if freelancer { unpack_flmod(&staging)?; }
        } else if can_add(key, zip_path) {
            fs::copy(zip_path, staging.join(zip_path.file_name().unwrap_or_default()))?;
        } else {
            return Err(io::Error::other("Only .zip and .7z files can be added."));
        }
        let entries: Vec<_> = fs::read_dir(&staging)?.flatten().collect();
        let single_dir = entries.len() == 1 && entries[0].file_type().map(|t| t.is_dir()).unwrap_or(false);
        // A Freelancer mod with only a DATA folder in it needs that folder.
        let single_dir = single_dir && !(freelancer && crate::freelancer::is_game_folder(&entries[0].file_name().to_string_lossy()));
        if single_dir && !game.link_children {
            let inner = entries[0].path();
            let folder = entries[0].file_name().to_string_lossy().to_string();
            // Hogwarts Legacy mods are often zipped as "~mods" or "Phoenix", which isn't the mod's name.
            let folder = if key == crate::hogwarts::KEY && crate::hogwarts::is_layout_folder(&folder) { stem.clone() } else { folder };
            // Baldur's Gate 3 mods are sometimes zipped in the "Mods" folder they go in.
            let folder = if crate::bg3::is_bg3(key) && folder.eq_ignore_ascii_case("mods") { stem.clone() } else { folder };
            let name = preferred_name.map(str::to_string).unwrap_or(folder);
            install_folder(state, key, &inner, &name)
        } else {
            let name = preferred_name.map(str::to_string).unwrap_or(stem.clone());
            let moved = install_folder(state, key, &staging, &name)?;
            Ok(moved)
        }
    })();
    let _ = fs::remove_dir_all(&staging);
    result
}

/// Delete a mod: unlink it from the game first, then remove its folder.
pub fn remove_mod(state: &mut State, key: &str, name: &str) -> io::Result<()> {
    set_enabled(state, key, name, false);
    let dir = state.central_dir(key).join(name);
    let direct = freelancer_direct(state, key);
    let game = state.game(key);
    if !game.linked_dir.is_empty() {
        let names = if minecraft::is_minecraft(key) {
            // Every file this mod has for any version, in case some were put in the game.
            let mut files = minecraft::files_for(&dir, None);
            for t in minecraft::targets_of(&dir) {
                files.extend(minecraft::files_for(&dir.join(t), None));
            }
            let (kind, world) = game.origins.get(name).map(|o| (o.kind.clone(), o.world.clone())).unwrap_or_default();
            let prefix = minecraft::kind_prefix(&kind, &world).unwrap_or_default();
            files.iter()
                .filter_map(|p| p.file_name().map(|f| format!("{prefix}{}", f.to_string_lossy())))
                .filter(|f| game.placed.contains_key(f))
                .collect()
        } else if direct {
            Vec::new() // its changes to the game are undone in freelancer::apply
        } else if crate::bg3::is_bg3(key) {
            Vec::new() // its files and its entry in the mod list go together, in bg3::apply
        } else {
            link_names_for(key, name, &dir)
        };
        let linked_dir = PathBuf::from(&game.linked_dir);
        let kept = linker::remove_files(&linked_dir, &names, &game.placed);
        game.links.retain(|l| !names.contains(l) || kept.contains(l));
        game.placed.retain(|l, _| !names.contains(l) || kept.contains(l));
    }
    for preset in &mut state.game(key).presets {
        preset.mods.retain(|m| m != name);
    }
    state.game(key).origins.remove(name);
    state.game(key).mod_options.remove(name);
    if dir.is_dir() { fs::remove_dir_all(dir) } else { Ok(()) }
}

pub fn set_enabled(state: &mut State, key: &str, name: &str, enabled: bool) {
    let game = state.game(key);
    let has = game.enabled.iter().any(|n| n == name);
    if enabled && !has {
        game.enabled.push(name.to_string());
    }
    if !enabled && has {
        game.enabled.retain(|n| n != name);
    }
}

/// Turns every installed mod of a game on or off. Returns how many changed.
pub fn set_all_enabled(state: &mut State, key: &str, enabled: bool) -> usize {
    let names: Vec<String> = list_mods(state, key).into_iter().map(|m| m.name).collect();
    let before = state.game(key).enabled.len();
    if enabled {
        for n in &names { set_enabled(state, key, n, true); }
        state.game(key).enabled.len() - before
    } else {
        state.game(key).enabled.retain(|n| !names.contains(n));
        before - state.game(key).enabled.len()
    }
}

/// Link names one mod produces: the mod itself, or for WoW each folder inside it.
fn link_names_for(key: &str, name: &str, dir: &Path) -> Vec<String> {
    let children = games::by_key(key).is_some_and(|g| g.link_children);
    if !children {
        return vec![name.to_string()];
    }
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Link enabled mods into the game. Returns warnings.
pub fn apply(state: &mut State, status: &GameStatus) -> io::Result<Vec<String>> {
    let Some(target) = &status.target_dir else {
        return Ok(vec!["The folder the game loads mods from wasn't found, so nothing was linked.".into()]);
    };
    let key = status.key.as_str();
    if minecraft::is_minecraft(key) {
        return apply_files(state, key, Path::new(target));
    }
    if crate::bg3::is_bg3(key) {
        return crate::bg3::apply(state, status, Path::new(target));
    }
    if freelancer_direct(state, key) {
        return Ok(apply_freelancer(state, key, Path::new(target)));
    }
    let central = state.central_dir(key);
    let mut warnings = Vec::new();
    let mut entries: BTreeMap<String, PathBuf> = BTreeMap::new();
    let enabled: Vec<String> =
        state.game(key).enabled.iter().filter(|n| central.join(n).is_dir()).cloned().collect();
    for name in &enabled {
        let dir = central.join(name);
        let children = games::by_key(key).is_some_and(|g| g.link_children);
        for link in link_names_for(key, name, &dir) {
            let source = if children { dir.join(&link) } else { dir.clone() };
            if entries.contains_key(&link) {
                warnings.push(format!("{link} is in more than one mod, so only the first was linked."));
                continue;
            }
            entries.insert(link, source);
        }
    }
    let game = state.game(key);
    let previous: BTreeSet<String> = game.links.iter().cloned().collect();
    // If the game's mods folder moved, take the old links down first.
    if !game.linked_dir.is_empty() && Path::new(&game.linked_dir) != Path::new(target) {
        linker::remove_named(Path::new(&game.linked_dir), &game.links);
        // Before 0.12, Linux builds made a folder literally named "BepInEx\plugins". Tidy it if empty.
        if !cfg!(windows) && Path::new(&game.linked_dir).file_name().is_some_and(|n| n.to_string_lossy().contains('\\')) {
            let _ = fs::remove_dir(&game.linked_dir);
        }
    }
    let previous = if Path::new(&game.linked_dir) == Path::new(target) { previous } else { BTreeSet::new() };
    let (present, more) = linker::sync(Path::new(target), &entries, &previous)?;
    warnings.extend(more);
    if key == crate::hogwarts::KEY {
        // Said once, when a mod is turned on.
        warnings.extend(present.iter().filter(|n| !previous.contains(*n)).filter_map(|n| crate::hogwarts::mod_problem(n, &central.join(n))));
    }
    game.links = present.into_iter().collect();
    game.linked_dir = target.clone();
    game.enabled = enabled;
    Ok(warnings)
}

/// Minecraft: put the enabled mods' files for the chosen version and loader into its mods folder.
fn apply_files(state: &mut State, key: &str, target: &Path) -> io::Result<Vec<String>> {
    let g = state.game(key);
    let mut place = McPlace {
        enabled: g.enabled.clone(),
        links: g.links.clone(),
        placed: g.placed.clone(),
        linked_dir: g.linked_dir.clone(),
        mc_target: g.mc_target.clone(),
        active_preset: String::new(),
    };
    let warnings = place_files(state, key, &mut place, target)?;
    let g = state.game(key);
    (g.enabled, g.links, g.placed, g.linked_dir) = (place.enabled, place.links, place.placed, place.linked_dir);
    // Other instances use the same mods, so one that was updated or removed changes there too.
    for (name, mut place) in state.game(key).mc_places.clone() {
        let dir = PathBuf::from(&place.linked_dir);
        // Only where Modnip has put files before, and never into an instance that's gone.
        if place.linked_dir.is_empty() || dir == target || !dir.parent().is_some_and(Path::is_dir) {
            continue;
        }
        match place_files(state, key, &mut place, &dir) {
            Ok(_) => { state.game(key).mc_places.insert(name, place); }
            Err(e) => { crate::applog::error("minecraft", &format!("couldn't update the mods in another instance: {e}")); }
        }
    }
    Ok(warnings)
}

/// Put one Minecraft folder's mods in place.
fn place_files(state: &State, key: &str, place: &mut McPlace, target: &Path) -> io::Result<Vec<String>> {
    let central = state.central_dir(key);
    let chosen = minecraft::Target::parse(&place.mc_target);
    let mut warnings = Vec::new();
    let mut entries: BTreeMap<String, PathBuf> = BTreeMap::new();
    place.enabled.retain(|n| central.join(n).is_dir());
    for name in &place.enabled {
        // Mods go in the mods folder; resource packs and shaders in the folders beside it.
        let (kind, world) = state.game_ref(key).and_then(|g| g.origins.get(name)).map(|o| (o.kind.clone(), o.world.clone())).unwrap_or_default();
        let Some(prefix) = minecraft::kind_prefix(&kind, &world) else {
            warnings.push(if kind == "datapack" { format!("{name} is a data pack with no world chosen, so it was skipped.") } else { format!("{name} is a kind of Minecraft item Modnip can't put in place, so it was skipped.") });
            continue;
        };
        // A data pack's world is in one instance; don't make a folder for it in the others.
        if kind == "datapack" && !target.parent().is_some_and(|d| d.join("saves").join(&world).is_dir()) {
            warnings.push(format!("{name} is a data pack for the world “{world}”, which isn't here, so it was skipped."));
            continue;
        }
        for file in minecraft::files_for(&central.join(name), chosen.as_ref()) {
            let file_name = format!("{prefix}{}", file.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default());
            if entries.contains_key(&file_name) {
                warnings.push(format!("{file_name} is in more than one mod, so only the first was used."));
                continue;
            }
            entries.insert(file_name, file);
        }
    }
    if !place.linked_dir.is_empty() && Path::new(&place.linked_dir) != target {
        linker::remove_files(Path::new(&place.linked_dir), &place.links, &place.placed);
        place.placed.clear();
        place.links.clear();
    }
    let (present, more) = linker::sync_files(target, &entries, &place.placed)?;
    warnings.extend(more);
    place.links = present.keys().cloned().collect();
    place.placed = present;
    place.linked_dir = target.to_string_lossy().into();
    Ok(warnings)
}

/// The mods kept for Freelancer or a copy of it that are named, with their options.
pub fn freelancer_mods(state: &State, key: &str, names: &[String]) -> Vec<crate::freelancer::Mod> {
    let central = state.central_dir(key);
    let options = state.game_ref(key).map(|g| &g.mod_options);
    names.iter().map(|n| crate::freelancer::Mod { name: n.clone(), dir: central.join(n), chosen: options.and_then(|o| o.get(n)).cloned().unwrap_or_default() }).collect()
}

/// Put Freelancer's enabled mods in the game's files, and take the others' changes out.
fn apply_freelancer(state: &mut State, key: &str, dir: &Path) -> Vec<String> {
    use crate::freelancer;
    let saves = freelancer::saves_dir();
    let mut warnings = Vec::new();
    // The game moved: put the old folder back as it was.
    let old = PathBuf::from(&state.game(key).linked_dir);
    if !old.as_os_str().is_empty() && old != dir && freelancer::changed(&old) {
        match freelancer::apply(&old, saves.as_deref(), &[], &BTreeSet::new()) {
            Ok(out) => warnings.extend(out.blocked.map(|b| format!("{} still has mods in it: {b}", old.display()))),
            Err(e) => warnings.push(format!("{} still has mods in it: {e}", old.display())),
        }
    }
    // Saved games are shared, so what one copy's mods change there another's can't.
    let taken: BTreeSet<String> = state.games.iter()
        .filter(|(k, g)| *k != key && freelancer::is(k) && !g.linked_dir.is_empty())
        .flat_map(|(_, g)| freelancer::saves_changed(Path::new(&g.linked_dir)))
        .collect();
    let central = state.central_dir(key);
    let enabled: Vec<String> = state.game(key).enabled.iter().filter(|n| central.join(n).is_dir()).cloned().collect();
    let mods = freelancer_mods(state, key, &enabled);
    let now_on = if (freelancer::changed(dir) || !mods.is_empty()) && !crate::access::writable(dir) {
        warnings.push("Windows doesn't let Modnip change Freelancer's folder, so its mods stay as they were. Choose Allow on the game's page first.".into());
        freelancer::mods_in(dir)
    } else {
        match freelancer::apply(dir, saves.as_deref(), &mods, &taken) {
            Ok(out) => {
                warnings.extend(out.warnings);
                warnings.extend(out.blocked);
                out.mods
            }
            Err(e) => {
                warnings.push(format!("Freelancer's mods couldn't be changed: {e}."));
                freelancer::mods_in(dir)
            }
        }
    };
    let game = state.game(key);
    game.enabled = now_on;
    game.linked_dir = dir.to_string_lossy().into();
    if key == freelancer::KEY { game.flmm = Some(false); }
    warnings
}

/// Switch Freelancer between Freelancer Mod Manager and putting mods in the game directly. What the
/// old way left in place is taken away first; the caller applies the new way.
pub fn set_freelancer_flmm(state: &mut State, status: &GameStatus, on: bool) -> Result<(), String> {
    use crate::freelancer;
    let key = freelancer::KEY;
    if on != freelancer_direct(state, key) { return Ok(()) }
    let dir = PathBuf::from(status.install_dir.as_deref().ok_or("Freelancer isn't installed.")?);
    if on {
        let out = freelancer::apply(&dir, freelancer::saves_dir().as_deref(), &[], &BTreeSet::new()).map_err(|e| e.to_string())?;
        if let Some(why) = out.blocked.filter(|_| freelancer::changed(&dir)) { return Err(why); }
    } else {
        if freelancer::flmm_active(&dir) {
            return Err("Freelancer Mod Manager still has mods on. Open it, deactivate them, then switch.".into());
        }
        let game = state.game(key);
        if !game.linked_dir.is_empty() { linker::remove_named(Path::new(&game.linked_dir), &game.links); }
    }
    let game = state.game(key);
    game.links.clear();
    game.linked_dir.clear();
    game.flmm = Some(on);
    Ok(())
}

/// Take down the files in the Minecraft folders that aren't in use now. Returns what was left.
fn clear_other_places(game: &mut GameState) -> Vec<String> {
    let mut left = Vec::new();
    for place in game.mc_places.values_mut().filter(|p| !p.linked_dir.is_empty()) {
        let kept = linker::remove_files(Path::new(&place.linked_dir), &place.links, &place.placed);
        place.placed.retain(|n, _| kept.contains(n));
        left.extend(kept.iter().cloned());
        place.links = kept;
    }
    left
}

/// Remove every link this app made, in every game. Used by the uninstaller.
/// Mods stay enabled in the saved state, so reinstalling restores them.
pub fn remove_all_links(state: &mut State) -> Vec<String> {
    let mut problems = Vec::new();
    for (key, game) in state.games.iter_mut() {
        problems.extend(clear_other_places(game).iter().map(|n| format!("{key}: {n}")));
        if !game.listed.is_empty() {
            match crate::bg3::unlist(Path::new(&game.linked_dir), &game.listed) {
                Ok(()) => game.listed.clear(),
                Err(e) => problems.push(format!("{key}: {e}")),
            }
        }
        if crate::freelancer::is(key) && crate::freelancer::changed(Path::new(&game.linked_dir)) {
            // The game goes back to its original files.
            match crate::freelancer::apply(Path::new(&game.linked_dir), crate::freelancer::saves_dir().as_deref(), &[], &BTreeSet::new()) {
                Ok(out) => problems.extend(out.blocked.map(|b| format!("{key}: {b}"))),
                Err(e) => problems.push(format!("{key}: {e}")),
            }
        }
        if game.linked_dir.is_empty() || game.links.is_empty() {
            continue;
        }
        let kept = linker::remove_files(Path::new(&game.linked_dir), &game.links, &game.placed);
        problems.extend(kept.iter().map(|n| format!("{key}: {n}")));
        game.placed.retain(|n, _| kept.contains(n));
        game.links = kept;
    }
    problems
}

/// Recreate links for enabled mods in installed games (after an update or reinstall).
pub fn resync_all(state: &mut State, installed: &HashMap<u32, Installed>) {
    crate::mcinstances::settle(state);
    for game in games::all() {
        let has_enabled = state.game_ref(game.key).is_some_and(|g| !g.enabled.is_empty() || g.mc_places.values().any(|p| !p.enabled.is_empty()));
        if !has_enabled {
            continue;
        }
        let status = status_for(game, state, installed);
        if status.found {
            let _ = apply(state, &status);
        }
    }
}

/// Move this game's mods to another folder. Links are taken down first and remade after.
pub fn move_mods_dir(state: &mut State, status: &GameStatus, new_dir: &Path) -> io::Result<()> {
    let key = status.key.as_str();
    let old = state.central_dir(key);
    if new_dir == old {
        return Ok(());
    }
    if let Some(target) = &status.target_dir {
        if new_dir.starts_with(target) {
            return Err(io::Error::other("Mods can't be kept inside the game's own mods folder."));
        }
    }
    if new_dir.starts_with(&old) {
        return Err(io::Error::other("Choose a folder outside the current mods folder."));
    }
    if new_dir.exists() && fs::read_dir(new_dir)?.next().is_some() {
        return Err(io::Error::other("Choose an empty folder, so nothing already there gets mixed in."));
    }
    let game = state.game(key);
    clear_other_places(game);
    if !game.linked_dir.is_empty() {
        let kept = linker::remove_files(Path::new(&game.linked_dir), &game.links, &game.placed);
        game.placed.retain(|n, _| kept.contains(n));
        game.links = kept;
    }
    fs::create_dir_all(new_dir)?;
    if old.exists() {
        for entry in fs::read_dir(&old)?.flatten() {
            move_dir(&entry.path(), &new_dir.join(entry.file_name()))?;
        }
        let _ = fs::remove_dir(&old);
    }
    let is_default = new_dir == state.default_dir(key);
    state.game(key).mods_dir = if is_default { String::new() } else { new_dir.to_string_lossy().into() };
    if status.found {
        apply(state, status)?;
    }
    Ok(())
}

/// How many mods sit in the default folder (games without their own folder).
pub fn mods_in_root(state: &State) -> usize {
    games::all()
        .into_iter()
        .filter(|g| state.game_ref(g.key).is_none_or(|s| s.mods_dir.is_empty()))
        .map(|g| mod_names(state, g.key).len())
        .sum()
}

/// Change the default mods folder. With `move_mods`, each game's mods move along
/// (games with their own folder stay put). Without it, mods left behind are no longer
/// listed and their links are taken down.
pub fn change_mods_root(
    state: &mut State,
    new_root: &Path,
    statuses: &[GameStatus],
    move_mods: bool,
) -> io::Result<()> {
    let old_root = PathBuf::from(&state.central_root);
    if new_root == old_root {
        return Ok(());
    }
    for status in statuses {
        if let Some(target) = &status.target_dir {
            if new_root.starts_with(target) {
                return Err(io::Error::other(format!("That folder is inside {}'s own mods folder.", status.name)));
            }
        }
    }
    let uses_default: Vec<&GameStatus> =
        statuses.iter().filter(|s| state.game_ref(&s.key).is_none_or(|g| g.mods_dir.is_empty())).collect();
    if move_mods {
        // Check everything first, so a problem doesn't leave mods half moved.
        for status in &uses_default {
            let dest = new_root.join(&status.key);
            if dest.exists() && fs::read_dir(&dest)?.next().is_some() && !mod_names(state, &status.key).is_empty() {
                return Err(io::Error::other(format!("{} already has files in the new folder.", status.name)));
            }
        }
        for status in &uses_default {
            if !mod_names(state, &status.key).is_empty() {
                move_mods_dir(state, status, &new_root.join(&status.key))?;
            }
        }
    }
    state.central_root = new_root.to_string_lossy().into();
    // Games moved above now match the new default, so they don't need their own folder.
    for status in &uses_default {
        let key = status.key.as_str();
        if state.game_ref(key).is_some_and(|g| Path::new(&g.mods_dir) == state.default_dir(key)) {
            state.game(key).mods_dir.clear();
        }
        if !move_mods && status.found {
            apply(state, status)?;
        }
    }
    let _ = fs::remove_dir(&old_root); // only if it ended up empty
    Ok(())
}

// Presets

/// Seconds since 1970.
pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub fn save_preset(state: &mut State, key: &str, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the loadout a name.".into());
    }
    let game = state.game(key);
    let mods = game.enabled.clone();
    let target = if minecraft::is_minecraft(key) { game.mc_target.clone() } else { String::new() };
    match game.presets.iter_mut().find(|p| p.name == name) {
        Some(existing) => {
            existing.mods = mods;
            existing.target = target;
            existing.updated = now();
        }
        None => game.presets.push(Preset { name: name.into(), mods, updated: now(), target, ..Default::default() }),
    }
    game.active_preset = name.into();
    Ok(())
}

/// Rename a preset and choose its mods. If it's the active preset, its mods are turned on to match.
pub fn edit_preset(state: &mut State, key: &str, old: &str, name: &str, mods: Vec<String>) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the loadout a name.".into());
    }
    let available: BTreeSet<String> = mod_names(state, key).into_iter().collect();
    let game = state.game(key);
    if name != old && game.presets.iter().any(|p| p.name == name) {
        return Err(format!("A loadout called “{name}” already exists."));
    }
    let mods: Vec<String> = mods.into_iter().filter(|m| available.contains(m)).collect();
    let preset = game.presets.iter_mut().find(|p| p.name == old).ok_or("That loadout doesn't exist.")?;
    if name != old && !preset.creator.is_empty() {
        return Err("Creator loadouts keep their creator's name. You can still change which mods they turn on.".into());
    }
    preset.name = name.into();
    preset.mods = mods.clone();
    preset.updated = now();
    if game.active_preset == old {
        game.active_preset = name.into();
        game.enabled = mods;
    }
    Ok(())
}

/// Turn on exactly the preset's mods. Returns mods the preset names that are no longer installed.
pub fn use_preset(state: &mut State, key: &str, name: &str) -> Result<Vec<String>, String> {
    let available: BTreeSet<String> = mod_names(state, key).into_iter().collect();
    let game = state.game(key);
    let preset = game.presets.iter().find(|p| p.name == name).ok_or("That loadout doesn't exist.")?.clone();
    let (present, missing): (Vec<String>, Vec<String>) = preset.mods.into_iter().partition(|m| available.contains(m));
    game.enabled = present;
    game.active_preset = name.into();
    // A Minecraft loadout brings its version and loader with it.
    if minecraft::Target::parse(&preset.target).is_some() {
        game.mc_target = preset.target.clone();
    }
    Ok(missing)
}

pub fn delete_preset(state: &mut State, key: &str, name: &str) {
    let game = state.game(key);
    game.presets.retain(|p| p.name != name);
    if game.active_preset == name {
        game.active_preset.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_beat_saber_songs_into_custom_levels() {
        let tmp = tempfile::tempdir().unwrap();
        let game_dir = tmp.path().join("Beat Saber");
        fs::create_dir_all(&game_dir).unwrap();
        // BeatSaver's zips have the song's files at the top.
        let zip_path = tmp.path().join("abc.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&zip_path).unwrap());
        for f in ["Info.dat", "ExpertStandard.dat", "song.egg"] {
            zip.start_file(f, zip::write::SimpleFileOptions::default()).unwrap();
            io::Write::write_all(&mut zip, b"x").unwrap();
        }
        zip.finish().unwrap();
        let key = crate::beatsaver::KEY;
        let mut state = State { central_root: tmp.path().join("mods").to_string_lossy().into(), ..Default::default() };
        let name = add_mod_zip(&state, key, &zip_path, Some("Song - Mapper (25f)")).unwrap();
        set_enabled(&mut state, key, &name, true);
        let installed = HashMap::from([(620980, Installed { name: "Beat Saber".into(), install_dir: game_dir.clone() })]);
        let status = status_for(games::by_key(key).unwrap(), &state, &installed);
        assert!(status.found && status.can_play);
        apply(&mut state, &status).unwrap();
        let song = game_dir.join("Beat Saber_Data").join("CustomLevels").join("Song - Mapper (25f)");
        assert!(linker::is_link(&song) && song.join("Info.dat").is_file(), "the game finds the song's folder");
        remove_mod(&mut state, key, &name).unwrap();
        assert!(!song.exists());
    }
    use std::io::Write;

    #[test]
    fn linux_launch_hint_matches_native_or_proton() {
        let tmp = tempfile::tempdir().unwrap();
        let h = hint_for(tmp.path(), Some(""));
        assert!(h.proton && !h.set && h.option.contains("winhttp=n,b"));
        assert!(hint_for(tmp.path(), Some("WINEDLLOVERRIDES=\"winhttp=n,b\" %command%")).set);
        fs::write(tmp.path().join("start_game_bepinex.sh"), "").unwrap();
        let h = hint_for(tmp.path(), None);
        assert!(!h.proton && !h.set && h.option == "./start_game_bepinex.sh %command%");
        assert!(hint_for(tmp.path(), Some("./start_game_bepinex.sh %command%")).set);
    }

    #[test]
    fn minecraft_instances_keep_their_own_files() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = temp_state(tmp.path());
        let key = minecraft::KEY;
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        for dir in [&a, &b] {
            fs::create_dir_all(dir.join("mods")).unwrap();
            fs::write(dir.join("mods/mine.jar"), "the player's own").unwrap();
        }
        fs::create_dir_all(a.join("saves/World")).unwrap();
        let store = state.central_dir(key);
        for (name, file) in [("Sodium", "sodium.jar"), ("JEI", "jei.jar"), ("Pack", "pack.zip")] {
            fs::create_dir_all(store.join(name)).unwrap();
            fs::write(store.join(name).join(file), name).unwrap();
        }
        state.game(key).origins.insert("Pack".into(), Origin { kind: "datapack".into(), world: "World".into(), ..Default::default() });
        let files = |dir: &Path| {
            let mut n: Vec<String> = fs::read_dir(dir.join("mods")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
            n.sort();
            n
        };
        let apply_now = |state: &mut State| {
            let status = status_for(games::by_key(key).unwrap(), state, &HashMap::new());
            apply(state, &status).unwrap()
        };
        let go = |state: &mut State, dir: &Path| {
            crate::mcinstances::switch_place(state, &dir.to_string_lossy(), "", minecraft::Target::parse("1.21.4-fabric"), None);
        };

        go(&mut state, &a);
        state.game(key).enabled = vec!["Sodium".into(), "JEI".into(), "Pack".into()];
        assert!(apply_now(&mut state).is_empty());
        assert!(a.join("saves/World/datapacks/pack.zip").exists());
        go(&mut state, &b);
        apply_now(&mut state);
        assert_eq!(files(&a), vec!["jei.jar", "mine.jar", "sodium.jar"], "the instance left keeps its mods");
        assert_eq!(files(&b), vec!["mine.jar"], "a new one starts with none of Modnip's");

        // A data pack's world isn't made up in an instance that doesn't have it.
        state.game(key).enabled = vec!["Sodium".into(), "Pack".into()];
        assert_eq!(apply_now(&mut state).len(), 1);
        assert!(!b.join("saves").exists());

        // A new version, and a removed mod, reach the instance that isn't in use too.
        fs::remove_file(store.join("Sodium/sodium.jar")).unwrap();
        fs::write(store.join("Sodium/sodium-2.jar"), "newer").unwrap();
        remove_mod(&mut state, key, "JEI").unwrap();
        apply_now(&mut state);
        assert_eq!(files(&a), vec!["mine.jar", "sodium-2.jar"]);
        assert_eq!(files(&b), vec!["mine.jar", "sodium-2.jar"]);

        // An instance deleted in its launcher isn't brought back.
        fs::rename(&a, tmp.path().join("gone")).unwrap();
        apply_now(&mut state);
        assert!(!a.exists());
        fs::rename(tmp.path().join("gone"), &a).unwrap();

        // Uninstalling takes down every instance's files, and only Modnip's.
        assert!(remove_all_links(&mut state).is_empty());
        assert_eq!(files(&a), vec!["mine.jar"]);
        assert_eq!(files(&b), vec!["mine.jar"]);
        apply_now(&mut state);
        assert_eq!(files(&a), vec!["mine.jar", "sodium-2.jar"], "and they come back when it's opened again");
    }

    #[test]
    fn updating_a_mod_replaces_its_files() {
        let tmp = tempfile::tempdir().unwrap();
        let state = temp_state(tmp.path());
        let first = tmp.path().join("v1/Mod");
        fs::create_dir_all(&first).unwrap();
        fs::write(first.join("old.txt"), "1").unwrap();
        let name = add_mod_folder(&state, "stardew", &first).unwrap();
        let second = state.central_dir("stardew").join(".incoming-test");
        fs::create_dir_all(&second).unwrap();
        fs::write(second.join("new.txt"), "2").unwrap();
        install_folder(&state, "stardew", &second, &name).unwrap();
        let dir = state.central_dir("stardew").join(&name);
        assert!(dir.join("new.txt").exists() && !dir.join("old.txt").exists());
        assert!(!state.central_dir("stardew").join(format!(".previous-{name}")).exists(), "old copy cleaned up");
    }

    fn installed_at(appid: u32, dir: &Path) -> HashMap<u32, Installed> {
        HashMap::from([(appid, Installed { name: String::new(), install_dir: dir.to_path_buf() })])
    }

    fn temp_state(root: &Path) -> State {
        State { central_root: root.join("central").to_string_lossy().into(), ..State::default() }
    }

    fn write_zip(path: &Path, files: &[&str]) {
        let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for file in files {
            zip.start_file(*file, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(b"x").unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn documents_game_not_found_without_install() {
        let statuses = detect_games(&State::default(), &HashMap::new());
        let fs22 = statuses.iter().find(|s| s.key == "fs22").unwrap();
        assert!(!fs22.found);
        assert!(fs22.target_dir.is_none());
    }

    #[test]
    fn missing_loader_is_reported_then_found() {
        let tmp = tempfile::tempdir().unwrap();
        let installed = installed_at(413150, tmp.path());
        let stardew = status_for(games::by_key("stardew").unwrap(), &State::default(), &installed);
        assert!(stardew.found);
        assert_eq!(stardew.loader.as_ref().unwrap().version, None);
        fs::write(tmp.path().join("StardewModdingAPI.exe"), "").unwrap();
        let stardew = status_for(games::by_key("stardew").unwrap(), &State::default(), &installed);
        assert!(stardew.loader.unwrap().version.is_some());
    }

    #[test]
    fn add_enable_apply_disable_and_remove() {
        let tmp = tempfile::tempdir().unwrap();
        let game_dir = tmp.path().join("Stardew Valley");
        fs::create_dir_all(&game_dir).unwrap();
        let mut state = temp_state(tmp.path());

        let source = tmp.path().join("downloads/LookupAnything");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("manifest.json"), "{}").unwrap();
        let name = add_mod_folder(&state, "stardew", &source).unwrap();
        assert_eq!(list_mods(&state, "stardew")[0].name, name);

        let status = status_for(games::by_key("stardew").unwrap(), &state, &installed_at(413150, &game_dir));
        set_enabled(&mut state, "stardew", &name, true);
        assert!(apply(&mut state, &status).unwrap().is_empty());
        assert!(game_dir.join("Mods/LookupAnything/manifest.json").exists());

        set_enabled(&mut state, "stardew", &name, false);
        apply(&mut state, &status).unwrap();
        assert!(!game_dir.join("Mods/LookupAnything").exists());
        assert!(state.central_dir("stardew").join("LookupAnything/manifest.json").exists());

        assert_eq!(set_all_enabled(&mut state, "stardew", true), 1);
        assert_eq!(set_all_enabled(&mut state, "stardew", true), 0, "already on");
        apply(&mut state, &status).unwrap();
        assert!(game_dir.join("Mods/LookupAnything/manifest.json").exists());
        assert_eq!(set_all_enabled(&mut state, "stardew", false), 1);
        apply(&mut state, &status).unwrap();
        assert!(!game_dir.join("Mods/LookupAnything").exists(), "all off unlinks it");

        set_enabled(&mut state, "stardew", &name, true);
        apply(&mut state, &status).unwrap();
        remove_mod(&mut state, "stardew", &name).unwrap();
        assert!(fs::symlink_metadata(game_dir.join("Mods/LookupAnything")).is_err(), "link removed");
        assert!(list_mods(&state, "stardew").is_empty());
    }

    #[test]
    fn zip_with_one_folder_becomes_that_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let state = temp_state(tmp.path());
        let zip_path = tmp.path().join("Lookup Anything 1.40-541-1-40.zip");
        write_zip(&zip_path, &["LookupAnything/manifest.json", "LookupAnything/LookupAnything.dll"]);
        let name = add_mod_zip(&state, "stardew", &zip_path, None).unwrap();
        assert_eq!(name, "LookupAnything");
        assert!(state.central_dir("stardew").join("LookupAnything/manifest.json").exists());
        assert!(!state.central_dir("stardew").join(".incoming-Lookup Anything 1.40-541-1-40").exists());
    }

    #[test]
    fn zip_with_loose_files_uses_zip_name() {
        let tmp = tempfile::tempdir().unwrap();
        let state = temp_state(tmp.path());
        let zip_path = tmp.path().join("CJB Cheats Menu.zip");
        write_zip(&zip_path, &["manifest.json", "CJBCheatsMenu.dll"]);
        assert_eq!(add_mod_zip(&state, "stardew", &zip_path, None).unwrap(), "CJB Cheats Menu");
    }

    #[test]
    fn seven_zip_with_one_folder_becomes_that_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let state = temp_state(tmp.path());
        let src = tmp.path().join("src/SpaceCore");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("manifest.json"), "{}").unwrap();
        let archive = tmp.path().join("SpaceCore 1.27.0-1348-1-27-0.7z");
        sevenz_rust2::compress_to_path(tmp.path().join("src"), &archive).unwrap();
        assert!(is_archive(&archive));
        assert_eq!(add_mod_zip(&state, "stardew", &archive, None).unwrap(), "SpaceCore");
        assert!(state.central_dir("stardew").join("SpaceCore/manifest.json").exists());
    }

    #[test]
    fn broken_archive_leaves_nothing_behind() {
        let tmp = tempfile::tempdir().unwrap();
        let state = temp_state(tmp.path());
        let archive = tmp.path().join("Broken.7z");
        fs::write(&archive, b"not really a 7z").unwrap();
        assert!(add_mod_zip(&state, "stardew", &archive, None).is_err());
        assert!(list_mods(&state, "stardew").is_empty());
        assert!(!state.central_dir("stardew").join(".incoming-Broken").exists());
    }

    /// Links a real addon zip (WOW_ZIP) into the real WoW install found through Battle.net,
    /// checks every addon folder arrives in AddOns, then removes the links again.
    #[test]
    #[ignore]
    fn real_wow_install_links_and_unlinks() {
        let zip_path = PathBuf::from(std::env::var("WOW_ZIP").expect("set WOW_ZIP"));
        for key in ["wow-retail", "wow-forever"] {
            let tmp = tempfile::tempdir().unwrap();
            let mut state = temp_state(tmp.path());
            let game = games::by_key(key).unwrap();
            let status = status_for(game, &state, &HashMap::new());
            let install = status.install_dir.clone().expect("WoW not found through Battle.net");
            let addons = PathBuf::from(status.target_dir.clone().unwrap());
            println!("{key}: {install} -> {}", addons.display());
            let before: Vec<_> = fs::read_dir(&addons).map(|d| d.flatten().map(|e| e.file_name()).collect()).unwrap_or_default();
            let name = add_mod_zip(&state, key, &zip_path, None).unwrap();
            set_enabled(&mut state, key, &name, true);
            apply(&mut state, &status).unwrap();
            let folders: Vec<_> = fs::read_dir(state.central_dir(key).join(&name)).unwrap().flatten().map(|e| e.file_name()).collect();
            for f in &folders {
                assert!(addons.join(f).join(format!("{}.toc", f.to_string_lossy())).exists() || addons.join(f).is_dir(), "{f:?} missing");
                assert!(linker::is_link(&addons.join(f)), "{f:?} isn't a link");
            }
            println!("{key}: linked {} addon folders", folders.len());
            set_enabled(&mut state, key, &name, false);
            apply(&mut state, &status).unwrap();
            let after: Vec<_> = fs::read_dir(&addons).map(|d| d.flatten().map(|e| e.file_name()).collect()).unwrap_or_default();
            assert_eq!(before, after, "AddOns should be back as it was");
        }
    }

    #[test]
    fn wow_links_each_addon_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let wow = tmp.path().join("World of Warcraft");
        fs::create_dir_all(&wow).unwrap();
        let mut state = temp_state(tmp.path());
        state.game("wow-retail").install_dir = wow.to_string_lossy().into();
        let zip_path = tmp.path().join("Details.zip");
        write_zip(&zip_path, &["Details/Details.toc", "Details_Compare/Details_Compare.toc"]);
        let name = add_mod_zip(&state, "wow-retail", &zip_path, None).unwrap();
        assert_eq!(name, "Details");

        let status = status_for(games::by_key("wow-retail").unwrap(), &state, &HashMap::new());
        set_enabled(&mut state, "wow-retail", &name, true);
        apply(&mut state, &status).unwrap();
        let addons = games::rel(&wow, r"_retail_\Interface\AddOns");
        assert!(addons.join("Details/Details.toc").exists());
        assert!(addons.join("Details_Compare/Details_Compare.toc").exists());

        set_enabled(&mut state, "wow-retail", &name, false);
        apply(&mut state, &status).unwrap();
        assert!(fs::read_dir(&addons).unwrap().next().is_none());
    }

    /// Mods go on, change with options and order, come off when uninstalled, and FLMM can take over.
    #[test]
    fn freelancer_mods_go_straight_into_the_game() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = temp_state(tmp.path());
        let game = tmp.path().join("Freelancer");
        for (f, t) in [("EXE/Freelancer.exe", "exe"), ("EXE/freelancer.ini", "[Resources]\nDLL = a.dll\n"), ("DATA/a.txt", "game")] {
            fs::create_dir_all(game.join(f).parent().unwrap()).unwrap();
            fs::write(game.join(f), t).unwrap();
        }
        let key = crate::freelancer::KEY;
        state.game(key).install_dir = game.to_string_lossy().into();
        let read = || fs::read_to_string(game.join("DATA/a.txt")).unwrap();
        for name in ["One", "Two"] {
            // A .flmod in a .zip, holding just the game's DATA folder.
            let inner = tmp.path().join(format!("{name}.zip.flmod"));
            let mut zip = zip::ZipWriter::new(fs::File::create(&inner).unwrap());
            zip.start_file("DATA/a.txt", zip::write::SimpleFileOptions::default()).unwrap();
            io::Write::write_all(&mut zip, name.as_bytes()).unwrap();
            zip.finish().unwrap();
            if name == "One" {
                assert_eq!(add_mod_zip(&state, key, &inner, None).unwrap(), "One");
                continue;
            }
            let outer = tmp.path().join("Two.zip");
            let mut zip = zip::ZipWriter::new(fs::File::create(&outer).unwrap());
            zip.start_file("two.flmod", zip::write::SimpleFileOptions::default()).unwrap();
            io::Write::write_all(&mut zip, &fs::read(&inner).unwrap()).unwrap();
            zip.finish().unwrap();
            assert_eq!(add_mod_zip(&state, key, &outer, None).unwrap(), "Two");
        }
        let status = |state: &State| status_for(games::by_key(key).unwrap(), state, &HashMap::new());
        assert!(!status(&state).flmm);
        assert_eq!(status(&state).target_dir, status(&state).install_dir);
        set_enabled(&mut state, key, "One", true);
        set_enabled(&mut state, key, "Two", true);
        let s = status(&state);
        apply(&mut state, &s).unwrap();
        assert_eq!(read(), "Two");
        state.game(key).enabled.reverse();
        apply(&mut state, &s).unwrap();
        assert_eq!(read(), "One");
        assert!(remove_all_links(&mut state).is_empty());
        assert_eq!(read(), "game");
        assert_eq!(state.game(key).enabled.len(), 2, "still on for next time");
        apply(&mut state, &s).unwrap();
        remove_mod(&mut state, key, "One").unwrap();
        apply(&mut state, &s).unwrap();
        assert_eq!(read(), "Two");

        // The game moves: the old folder goes back to how it was.
        let moved = tmp.path().join("Moved");
        copy_dir(&game, &moved).unwrap();
        fs::remove_dir_all(moved.join("Modnip originals")).unwrap();
        fs::write(moved.join("DATA/a.txt"), "game").unwrap();
        state.game(key).install_dir = moved.to_string_lossy().into();
        let s = status(&state);
        apply(&mut state, &s).unwrap();
        assert_eq!((read().as_str(), fs::read_to_string(moved.join("DATA/a.txt")).unwrap().as_str()), ("game", "Two"));

        // To Freelancer Mod Manager and back.
        fs::create_dir_all(tmp.path().join("FLMM/mods")).unwrap();
        state.game(key).mods_target = tmp.path().join("FLMM/mods").to_string_lossy().into();
        set_freelancer_flmm(&mut state, &s, true).unwrap();
        assert_eq!(fs::read_to_string(moved.join("DATA/a.txt")).unwrap(), "game");
        let s = status(&state);
        assert!(s.flmm);
        apply(&mut state, &s).unwrap();
        assert!(tmp.path().join("FLMM/mods/Two/DATA/a.txt").is_file());
        fs::write(moved.join("DATA/a.txt.flmmbak"), "game").unwrap();
        assert!(set_freelancer_flmm(&mut state, &s, false).is_err());
        fs::remove_file(moved.join("DATA/a.txt.flmmbak")).unwrap();
        set_freelancer_flmm(&mut state, &s, false).unwrap();
        assert!(!tmp.path().join("FLMM/mods/Two").exists());
        let s = status(&state);
        apply(&mut state, &s).unwrap();
        assert_eq!(fs::read_to_string(moved.join("DATA/a.txt")).unwrap(), "Two");
    }

    #[test]
    fn uninstall_removes_links_and_startup_restores_them() {
        let tmp = tempfile::tempdir().unwrap();
        let game_dir = tmp.path().join("Stardew Valley");
        fs::create_dir_all(&game_dir).unwrap();
        fs::create_dir_all(game_dir.join("Mods/MyOwnMod")).unwrap();
        let mut state = temp_state(tmp.path());
        fs::create_dir_all(state.central_dir("stardew").join("A")).unwrap();
        let installed = installed_at(413150, &game_dir);
        let status = status_for(games::by_key("stardew").unwrap(), &state, &installed);
        set_enabled(&mut state, "stardew", "A", true);
        apply(&mut state, &status).unwrap();
        assert!(linker::is_link(&game_dir.join("Mods/A")));

        assert!(remove_all_links(&mut state).is_empty());
        assert!(fs::symlink_metadata(game_dir.join("Mods/A")).is_err());
        assert!(game_dir.join("Mods/MyOwnMod").is_dir(), "a real folder is never touched");
        assert_eq!(state.games["stardew"].enabled, vec!["A"]);

        resync_all(&mut state, &installed);
        assert!(linker::is_link(&game_dir.join("Mods/A")));
    }

    #[test]
    fn moving_mods_folder_keeps_mods_and_relinks() {
        let tmp = tempfile::tempdir().unwrap();
        let game_dir = tmp.path().join("Stardew Valley");
        fs::create_dir_all(&game_dir).unwrap();
        let mut state = temp_state(tmp.path());
        fs::create_dir_all(state.central_dir("stardew").join("A")).unwrap();
        fs::write(state.central_dir("stardew").join("A/manifest.json"), "{}").unwrap();
        let status = status_for(games::by_key("stardew").unwrap(), &state, &installed_at(413150, &game_dir));
        set_enabled(&mut state, "stardew", "A", true);
        apply(&mut state, &status).unwrap();

        let new_dir = tmp.path().join("BigDrive/StardewMods");
        move_mods_dir(&mut state, &status, &new_dir).unwrap();
        assert!(new_dir.join("A/manifest.json").exists());
        assert_eq!(state.central_dir("stardew"), new_dir);
        assert!(game_dir.join("Mods/A/manifest.json").exists(), "link points at the new place");

        let full = tmp.path().join("Full");
        fs::create_dir_all(full.join("something")).unwrap();
        assert!(move_mods_dir(&mut state, &status, &full).is_err(), "won't mix into a non-empty folder");
    }

    #[test]
    fn changing_mods_root_moves_mods_and_keeps_custom_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let game_dir = tmp.path().join("Stardew Valley");
        fs::create_dir_all(&game_dir).unwrap();
        let mut state = temp_state(tmp.path());
        fs::create_dir_all(state.central_dir("stardew").join("A")).unwrap();
        let custom = tmp.path().join("Custom/HK");
        state.game("hollow-knight").mods_dir = custom.to_string_lossy().into();
        fs::create_dir_all(custom.join("HKMod")).unwrap();
        let installed = installed_at(413150, &game_dir);
        let statuses = detect_games(&state, &installed);
        let stardew = statuses.iter().find(|s| s.key == "stardew").unwrap().clone();
        set_enabled(&mut state, "stardew", "A", true);
        apply(&mut state, &stardew).unwrap();
        assert_eq!(mods_in_root(&state), 1);

        let new_root = tmp.path().join("D/Mods");
        change_mods_root(&mut state, &new_root, &statuses, true).unwrap();
        assert!(new_root.join("stardew/A").is_dir());
        assert_eq!(state.central_dir("stardew"), new_root.join("stardew"));
        assert!(state.games["stardew"].mods_dir.is_empty(), "follows the new default");
        assert!(linker::is_link(&game_dir.join("Mods/A")));
        assert_eq!(state.central_dir("hollow-knight"), custom, "own folder untouched");
        assert!(custom.join("HKMod").is_dir());
        assert!(!tmp.path().join("central").exists(), "empty old folder removed");

        let elsewhere = tmp.path().join("E/Mods");
        change_mods_root(&mut state, &elsewhere, &statuses, false).unwrap();
        assert!(new_root.join("stardew/A").is_dir(), "left where it was");
        assert!(fs::symlink_metadata(game_dir.join("Mods/A")).is_err(), "its link is taken down");
    }

    #[test]
    fn presets_save_switch_and_report_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = temp_state(tmp.path());
        for m in ["A", "B", "C"] {
            fs::create_dir_all(state.central_dir("stardew").join(m)).unwrap();
        }
        set_enabled(&mut state, "stardew", "A", true);
        set_enabled(&mut state, "stardew", "B", true);
        save_preset(&mut state, "stardew", "Farming").unwrap();
        let d = detail(&state, "stardew");
        assert_eq!(d.active_preset.as_deref(), Some("Farming"));
        assert!(!d.preset_changed);

        set_enabled(&mut state, "stardew", "C", true);
        assert!(detail(&state, "stardew").preset_changed);
        save_preset(&mut state, "stardew", "Everything").unwrap();

        assert!(use_preset(&mut state, "stardew", "Farming").unwrap().is_empty());
        let mut enabled = state.games["stardew"].enabled.clone();
        enabled.sort();
        assert_eq!(enabled, vec!["A", "B"]);

        fs::remove_dir_all(state.central_dir("stardew").join("B")).unwrap();
        assert_eq!(use_preset(&mut state, "stardew", "Farming").unwrap(), vec!["B"]);

        delete_preset(&mut state, "stardew", "Farming");
        assert_eq!(detail(&state, "stardew").active_preset, None);
        assert!(save_preset(&mut state, "stardew", "  ").is_err());
    }

    #[test]
    fn edits_a_preset_name_and_mods() {
        let tmp = tempfile::tempdir().unwrap();
        let mut state = temp_state(tmp.path());
        for m in ["A", "B", "C"] {
            fs::create_dir_all(state.central_dir("stardew").join(m)).unwrap();
        }
        set_enabled(&mut state, "stardew", "A", true);
        save_preset(&mut state, "stardew", "One").unwrap();
        save_preset(&mut state, "stardew", "Two").unwrap();

        // Two is active: renaming it keeps it active and turns on its new mods; a gone mod is dropped.
        edit_preset(&mut state, "stardew", "Two", " Big ", vec!["B".into(), "C".into(), "Gone".into()]).unwrap();
        let d = detail(&state, "stardew");
        assert_eq!(d.active_preset.as_deref(), Some("Big"));
        assert!(!d.preset_changed);
        assert_eq!(state.games["stardew"].enabled, vec!["B", "C"]);

        // Editing an inactive preset leaves the mods that are on alone.
        edit_preset(&mut state, "stardew", "One", "One", vec!["C".into()]).unwrap();
        assert_eq!(state.games["stardew"].enabled, vec!["B", "C"]);
        assert_eq!(state.games["stardew"].presets.iter().find(|p| p.name == "One").unwrap().mods, vec!["C"]);

        assert!(edit_preset(&mut state, "stardew", "One", "Big", vec![]).is_err());
        assert!(edit_preset(&mut state, "stardew", "One", "", vec![]).is_err());
        // A creator loadout keeps its name, but its mods can change.
        state.game("stardew").presets.iter_mut().find(|p| p.name == "One").unwrap().creator = "Someone".into();
        assert!(edit_preset(&mut state, "stardew", "One", "Renamed", vec![]).is_err());
        edit_preset(&mut state, "stardew", "One", "One", vec!["B".into()]).unwrap();
        assert!(edit_preset(&mut state, "stardew", "Nope", "X", vec![]).is_err());
    }
}
