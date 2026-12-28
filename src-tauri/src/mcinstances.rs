//! Minecraft installs and instances: the Minecraft Launcher's installations, Prism Launcher's
//! instances and the CurseForge app's profiles.
//!
//! Finding them only reads the launchers' own files. Each folder Minecraft is played from is a
//! *place* with its own mods folder, so Modnip remembers for each which mods are on, and which
//! files it put there. Switching places leaves the others' files where they are.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::minecraft::{self, KEY, Target};
use crate::state::{McPlace, State};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    /// Tells it apart from the others: launcher, its own id, and folder.
    pub id: String,
    /// "minecraft", "prism" or "curseforge".
    pub launcher: String,
    pub name: String,
    /// The launcher's own id for it (Prism's folder name), used to start it.
    #[serde(skip)]
    pub launch_id: String,
    /// The folder the game runs in, with mods, saves and resourcepacks in it.
    pub dir: String,
    /// The Minecraft version, or empty when it isn't known.
    pub version: String,
    /// "fabric", "neoforge", "forge", "quilt", or "vanilla".
    pub loader: String,
    /// It's the launcher's own .minecraft folder, where the version can be changed in Modnip.
    pub shared: bool,
    /// Played last: newer sorts higher, within one launcher.
    #[serde(skip)]
    pub played: String,
}

impl Instance {
    pub fn target(&self) -> Option<Target> {
        Target::new(&self.version, &self.loader)
    }
}

/// Where to look. Gathered from this PC by `Roots::here`.
#[derive(Debug, Default, Clone)]
pub struct Roots {
    /// The Minecraft Launcher's .minecraft folder.
    pub minecraft: Option<PathBuf>,
    /// Prism Launcher's data folders (the ones with prismlauncher.cfg).
    pub prism: Vec<PathBuf>,
    /// The CurseForge app's Minecraft folders (the ones with Instances in them).
    pub curseforge: Vec<PathBuf>,
}

impl Roots {
    pub fn here() -> Roots {
        let mut prism = Vec::new();
        let mut curseforge = Vec::new();
        if let Some(dir) = std::env::var_os("PRISMLAUNCHER_DATA_DIR") {
            prism.push(PathBuf::from(dir));
        }
        // %APPDATA% on Windows, ~/.local/share on Linux, Application Support on a Mac.
        prism.extend(dirs::data_dir().map(|d| d.join("PrismLauncher")));
        #[cfg(windows)]
        {
            use winreg::{RegKey, enums::HKEY_CURRENT_USER};
            if let Ok(k) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Overwolf\CurseForge") {
                let root: String = k.get_value("minecraft_root").unwrap_or_default();
                if !root.is_empty() {
                    curseforge.push(PathBuf::from(root));
                }
            }
        }
        curseforge.extend(dirs::config_dir().and_then(|d| curseforge_root(&d.join("CurseForge/storage.json"))));
        if let Some(home) = dirs::home_dir() {
            if cfg!(target_os = "linux") {
                prism.push(home.join(".var/app/org.prismlauncher.PrismLauncher/data/PrismLauncher"));
            }
            curseforge.push(home.join("curseforge/minecraft"));
            curseforge.push(home.join("Documents/curseforge/minecraft"));
        }
        Roots { minecraft: minecraft::find_minecraft(), prism, curseforge }
    }
}

/// The CurseForge app's settings hold its Minecraft folder as JSON inside a JSON string.
fn curseforge_root(storage: &Path) -> Option<PathBuf> {
    let doc: Value = serde_json::from_str(&fs::read_to_string(storage).ok()?).ok()?;
    let settings: Value = serde_json::from_str(doc["minecraft-settings"].as_str()?).ok()?;
    settings["minecraftRoot"].as_str().filter(|s| !s.trim().is_empty()).map(PathBuf::from)
}

/// Every install and instance on this PC, grouped by launcher, last played first.
pub fn find(roots: &Roots) -> Vec<Instance> {
    let mut out = roots.minecraft.as_deref().map(launcher_installations).unwrap_or_default();
    out.extend(roots.prism.iter().flat_map(|d| prism_instances(d)));
    out.extend(roots.curseforge.iter().flat_map(|d| curseforge_instances(d)));
    let mut seen = BTreeSet::new();
    out.retain(|i| seen.insert((i.launcher.clone(), i.launch_id.clone(), path_key(&i.dir))));
    out
}

fn instance(launcher: &str, launch_id: &str, name: &str, dir: &Path, version: String, loader: &str) -> Instance {
    let dir = dir.to_string_lossy().to_string();
    Instance {
        id: format!("{launcher}|{launch_id}|{dir}"),
        launcher: launcher.into(),
        name: if name.trim().is_empty() { launch_id.into() } else { name.trim().into() },
        launch_id: launch_id.into(),
        dir,
        version,
        loader: loader.into(),
        shared: false,
        played: String::new(),
    }
}

fn newest_first(list: &mut [Instance]) {
    list.sort_by(|a, b| b.played.cmp(&a.played).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
}

/// The Minecraft Launcher's installations that have a mod loader, or a folder of their own.
fn launcher_installations(dir: &Path) -> Vec<Instance> {
    let installed = minecraft::installed_profiles(dir);
    let mut out = Vec::new();
    // The Microsoft Store version of the launcher keeps a file of its own beside the usual one.
    for file in ["launcher_profiles.json", "launcher_profiles_microsoft_store.json"] {
        let Some(doc) = fs::read_to_string(dir.join(file)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { continue };
        for (key, p) in doc["profiles"].as_object().into_iter().flatten() {
            let version_id = p["lastVersionId"].as_str().unwrap_or_default();
            // "latest-release" and versions that aren't downloaded have nothing to read.
            let Some(v) = installed.iter().find(|v| v.id == version_id) else { continue };
            let own = p["gameDir"].as_str().map(str::trim).filter(|d| !d.is_empty() && !same_path(d, &dir.to_string_lossy()));
            if own.is_none() && v.loader == "vanilla" {
                continue;
            }
            if own.is_some_and(|d| !Path::new(d).is_dir()) {
                continue;
            }
            let name = p["name"].as_str().filter(|n| !n.trim().is_empty()).unwrap_or(version_id);
            let mut i = instance("minecraft", key, name, own.map_or(dir, Path::new), v.version.clone(), &v.loader);
            i.shared = own.is_none();
            i.played = p["lastUsed"].as_str().unwrap_or_default().into();
            out.push(i);
        }
    }
    newest_first(&mut out);
    out
}

/// A value from an .ini file as Qt writes it: maybe in quotes, with \\ and \xHHHH escapes.
fn ini_value(raw: &str) -> String {
    let raw = raw.trim();
    let raw = raw.strip_prefix('"').and_then(|r| r.strip_suffix('"')).unwrap_or(raw);
    let mut out = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('x') => {
                let mut hex = String::new();
                while hex.len() < 4 && chars.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
                    hex.extend(chars.next());
                }
                out.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

fn ini_get(text: &str, key: &str) -> Option<String> {
    text.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == key).map(|(_, v)| ini_value(v))
}

fn prism_instances(data: &Path) -> Vec<Instance> {
    let cfg = fs::read_to_string(data.join("prismlauncher.cfg")).unwrap_or_default();
    // A relative folder is inside Prism's data folder; join leaves a full path as it is.
    let mut folders = vec![data.join(ini_get(&cfg, "InstanceDir").filter(|d| !d.is_empty()).unwrap_or_else(|| "instances".into()))];
    let more = ini_get(&cfg, "AdditionalInstanceDirs").and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok()).unwrap_or_default();
    folders.extend(more.iter().filter(|d| !d.is_empty()).map(|d| data.join(d)));
    let mut out = Vec::new();
    for entry in folders.iter().filter_map(|f| fs::read_dir(f).ok()).flatten().flatten() {
        let root = entry.path();
        let Ok(settings) = fs::read_to_string(root.join("instance.cfg")) else { continue };
        let Some(pack) = fs::read_to_string(root.join("mmc-pack.json")).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { continue };
        let component = |uid: &str| pack["components"].as_array().into_iter().flatten()
            .find(|c| c["uid"].as_str() == Some(uid) && c["disabled"].as_bool() != Some(true));
        let version = component("net.minecraft")
            .and_then(|c| c["version"].as_str().filter(|v| !v.is_empty()).or(c["cachedVersion"].as_str()))
            .unwrap_or_default().to_string();
        let loader = [("net.fabricmc.fabric-loader", "fabric"), ("org.quiltmc.quilt-loader", "quilt"), ("net.neoforged", "neoforge"), ("net.minecraftforge", "forge")]
            .into_iter().find(|(uid, _)| component(uid).is_some()).map_or("vanilla", |(_, l)| l);
        // Prism uses .minecraft only when there's no "minecraft" folder.
        let (plain, dotted) = (root.join("minecraft"), root.join(".minecraft"));
        let game = if dotted.is_dir() && !plain.exists() { dotted } else { plain };
        let id = entry.file_name().to_string_lossy().to_string();
        let mut i = instance("prism", &id, &ini_get(&settings, "name").unwrap_or_default(), &game, version, loader);
        // Milliseconds since 1970, padded so they sort as text.
        i.played = format!("{:0>16}", ini_get(&settings, "lastLaunchTime").unwrap_or_default());
        out.push(i);
    }
    newest_first(&mut out);
    out
}

fn curseforge_instances(root: &Path) -> Vec<Instance> {
    // The file also lists every mod with its details, so only what's needed is kept.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Profile {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        game_version: Option<String>,
        #[serde(default)]
        base_mod_loader: Option<Loader>,
        #[serde(default)]
        last_played: Option<String>,
    }
    #[derive(Deserialize)]
    struct Loader {
        #[serde(default)]
        name: Option<String>,
    }
    let mut out = Vec::new();
    for entry in fs::read_dir(root.join("Instances")).into_iter().flatten().flatten() {
        let Ok(text) = fs::read_to_string(entry.path().join("minecraftinstance.json")) else { continue };
        let Ok(p) = serde_json::from_str::<Profile>(text.trim_start_matches('\u{feff}')) else { continue };
        // "neoforge-21.1.77", "fabric-0.16.10-1.21.1"; none for a profile without a loader.
        let loader = p.base_mod_loader.and_then(|l| l.name).unwrap_or_default().to_lowercase();
        let loader = loader.split('-').next().unwrap_or_default();
        let loader = minecraft::LOADERS.iter().find(|(l, _)| *l == loader).map_or("vanilla", |(l, _)| *l);
        let id = entry.file_name().to_string_lossy().to_string();
        let mut i = instance("curseforge", &id, &p.name.unwrap_or_default(), &entry.path(), p.game_version.unwrap_or_default(), loader);
        i.played = p.last_played.unwrap_or_default();
        out.push(i);
    }
    newest_first(&mut out);
    out
}

// Places

/// A path to compare with: Windows ignores case and takes both slashes.
fn path_key(path: &str) -> String {
    let p = if cfg!(windows) { path.replace('/', "\\").to_lowercase() } else { path.to_string() };
    p.trim_end_matches(['/', '\\']).to_string()
}

fn same_path(a: &str, b: &str) -> bool {
    path_key(a) == path_key(b)
}

/// A place as (game folder, mods folder), with an empty mods folder for the usual `mods` in the
/// game folder, and an empty game folder for the launcher's own .minecraft.
fn normal(install_dir: &str, mods_target: &str, default: Option<&Path>) -> (String, String) {
    let (mut install, mut mods) = (install_dir.to_string(), mods_target.to_string());
    let path = Path::new(mods_target);
    if path.file_name().is_some_and(|n| n.eq_ignore_ascii_case("mods")) {
        if let Some(parent) = path.parent() {
            install = parent.to_string_lossy().into();
            mods = String::new();
        }
    }
    if default.is_some_and(|d| same_path(&d.to_string_lossy(), &install)) {
        install = String::new();
    }
    (install, mods)
}

fn place_key((install, mods): &(String, String)) -> String {
    path_key(if mods.is_empty() { install } else { mods })
}

/// What the folder being played from is called in `mc_places`.
pub fn current_place(state: &State) -> String {
    let (dir, mods) = state.game_ref(KEY).map(|g| (g.install_dir.clone(), g.mods_target.clone())).unwrap_or_default();
    place_key(&normal(&dir, &mods, minecraft::find_minecraft().as_deref()))
}

/// Play from another folder. The mods that are on, and the files Modnip put in the folder being
/// left, are remembered with it and stay there; a folder used for the first time starts with
/// no mods on. `target` is the version it plays, when that's known.
pub fn switch_place(state: &mut State, install_dir: &str, mods_target: &str, target: Option<Target>, default: Option<&Path>) {
    let g = state.game(KEY);
    let from = normal(&g.install_dir, &g.mods_target, default);
    let to = normal(install_dir, mods_target, default);
    if place_key(&from) != place_key(&to) {
        let next = g.mc_places.remove(&place_key(&to)).unwrap_or_else(|| McPlace { mc_target: g.mc_target.clone(), ..Default::default() });
        let left = McPlace {
            enabled: std::mem::replace(&mut g.enabled, next.enabled),
            links: std::mem::replace(&mut g.links, next.links),
            placed: std::mem::replace(&mut g.placed, next.placed),
            linked_dir: std::mem::replace(&mut g.linked_dir, next.linked_dir),
            mc_target: std::mem::replace(&mut g.mc_target, next.mc_target),
            active_preset: std::mem::replace(&mut g.active_preset, next.active_preset),
        };
        g.mc_places.insert(place_key(&from), left);
    }
    (g.install_dir, g.mods_target) = to;
    if let Some(t) = target {
        g.mc_target = t.id();
    }
}

/// Go back to .minecraft when the chosen folder is gone (an instance deleted in its launcher, or
/// a drive that isn't connected), so its mods don't end up in .minecraft. Without the Minecraft
/// Launcher, the first instance with a mod loader is used. True when something changed.
pub fn settle(state: &mut State) -> bool {
    let (dir, mods) = state.game_ref(KEY).map(|g| (g.install_dir.clone(), g.mods_target.clone())).unwrap_or_default();
    let default = minecraft::find_minecraft();
    let (install, _) = normal(&dir, &mods, default.as_deref());
    if !install.is_empty() && Path::new(&install).is_dir() || install.is_empty() && default.is_some() {
        return false;
    }
    let first = if default.is_none() { find(&Roots::here()).into_iter().find(|i| i.target().is_some()) } else { None };
    match first {
        Some(i) => switch_place(state, &i.dir, "", i.target(), None),
        None if !install.is_empty() => switch_place(state, "", "", None, default.as_deref()),
        None => return false,
    }
    true
}

/// The folder Minecraft is played from now, as a full path.
pub fn current_dir(state: &State, default: Option<&Path>) -> Option<PathBuf> {
    let (dir, mods) = state.game_ref(KEY).map(|g| (g.install_dir.clone(), g.mods_target.clone())).unwrap_or_default();
    let (install, _) = normal(&dir, &mods, default);
    if install.is_empty() { default.map(Path::to_path_buf) } else { Some(install.into()) }
}

/// The instance with a folder of its own that's being played, if it's one.
pub fn current<'a>(found: &'a [Instance], dir: Option<&Path>) -> Option<&'a Instance> {
    let dir = dir?.to_string_lossy();
    found.iter().find(|i| !i.shared && same_path(&i.dir, &dir))
}

/// An instance for the page's switcher.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    #[serde(flatten)]
    pub instance: Instance,
    /// Being played now.
    pub current: bool,
    /// How many of Modnip's mods are on there.
    pub mods_on: usize,
    /// It has a mod loader, so mods can be used with it.
    pub usable: bool,
}

/// What the switcher shows. .minecraft is always in it, also when no installation in the
/// launcher plays the version chosen for it.
pub fn choices(state: &State, found: &[Instance], default: Option<&Path>) -> Vec<Choice> {
    let g = state.game_ref(KEY).cloned().unwrap_or_default();
    let here = place_key(&normal(&g.install_dir, &g.mods_target, default));
    let mut list = found.to_vec();
    if let Some(dir) = default {
        let target = if here.is_empty() { &g.mc_target } else { g.mc_places.get("").map_or(&g.mc_target, |p| &p.mc_target) };
        let target = Target::parse(target);
        if !list.iter().any(|i| i.shared && i.target() == target) {
            let mut i = instance("minecraft", "", ".minecraft", dir, String::new(), "vanilla");
            if let Some(t) = target {
                (i.version, i.loader) = (t.version, t.loader);
            }
            i.shared = true;
            list.insert(0, i);
        }
    }
    list.into_iter().map(|i| {
        let key = if i.shared { String::new() } else { path_key(&i.dir) };
        let at = key == here;
        Choice {
            current: at && (!i.shared || i.target().is_some_and(|t| t.id() == g.mc_target)),
            mods_on: if at { g.enabled.len() } else { g.mc_places.get(&key).map_or(0, |p| p.enabled.len()) },
            usable: i.target().is_some() || i.launch_id.is_empty(),
            instance: i,
        }
    }).collect()
}

// Starting them

/// Start an instance in Prism, or open the CurseForge app, which has no way to start a profile
/// from outside.
pub fn play(i: &Instance) -> Result<(), String> {
    match i.launcher.as_str() {
        "prism" => open_prism(&i.launch_id),
        "curseforge" => open_curseforge(),
        _ => minecraft::open_launcher(),
    }
}

#[cfg(windows)]
fn open_prism(id: &str) -> Result<(), String> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    let mut places: Vec<PathBuf> = Vec::new();
    // Prism's installer records how to open files with it: "C:\...\prismlauncher.exe" "%1"
    if let Ok(k) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Classes\Applications\prismlauncher.exe\shell\open\command") {
        let command: String = k.get_value("").unwrap_or_default();
        places.extend(command.strip_prefix('"').and_then(|c| c.split_once('"')).map(|(exe, _)| PathBuf::from(exe)));
    }
    places.extend(dirs::data_local_dir().map(|d| d.join(r"Programs\PrismLauncher\prismlauncher.exe")));
    places.extend(std::env::var_os("ProgramFiles").map(|d| PathBuf::from(d).join(r"PrismLauncher\prismlauncher.exe")));
    let exe = places.into_iter().find(|p| p.is_file()).ok_or("Prism Launcher's program wasn't found. Open it yourself and start the instance there.")?;
    std::process::Command::new(exe).args(["--launch", id]).spawn().map(|_| ()).map_err(|e| format!("Couldn't open Prism Launcher: {e}"))
}

#[cfg(not(windows))]
fn open_prism(id: &str) -> Result<(), String> {
    use std::process::Command;
    if Command::new("prismlauncher").args(["--launch", id]).spawn().is_ok() {
        return Ok(());
    }
    let flatpak = dirs::home_dir().is_some_and(|h| h.join(".var/app/org.prismlauncher.PrismLauncher").is_dir());
    if flatpak && Command::new("flatpak").args(["run", "org.prismlauncher.PrismLauncher", "--launch", id]).spawn().is_ok() {
        return Ok(());
    }
    Err("Prism Launcher's program wasn't found. Open it yourself and start the instance there.".into())
}

fn open_curseforge() -> Result<(), String> {
    #[cfg(windows)]
    {
        let places = [crate::othermgr::folder("curseforge"), dirs::data_local_dir().map(|d| d.join(r"Programs\CurseForge Windows"))];
        if let Some(exe) = places.into_iter().flatten().map(|d| d.join("CurseForge.exe")).find(|p| p.is_file()) {
            return std::process::Command::new(exe).spawn().map(|_| ()).map_err(|e| format!("Couldn't open the CurseForge app: {e}"));
        }
    }
    Err("The CurseForge app's program wasn't found. Open it yourself and play the profile there.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn write(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn version(mc: &Path, id: &str, parent: &str) {
        let body = if parent.is_empty() { json!({ "id": id }) } else { json!({ "id": id, "inheritsFrom": parent }) };
        write(mc.join(format!("versions/{id}/{id}.json")), &body.to_string());
    }

    #[test]
    fn finds_the_launchers_installations() {
        let tmp = tempfile::tempdir().unwrap();
        let mc = tmp.path().join(".minecraft");
        version(&mc, "1.21.4", "");
        version(&mc, "fabric-loader-0.16.10-1.21.4", "1.21.4");
        version(&mc, "1.20.1-forge-47.3.0", "1.20.1");
        let own = tmp.path().join("My pack");
        fs::create_dir_all(&own).unwrap();
        write(mc.join("launcher_profiles.json"), &json!({ "profiles": {
            "a": { "name": "Fabric 1.21.4", "lastVersionId": "fabric-loader-0.16.10-1.21.4", "lastUsed": "2026-12-01T00:00:00.000Z" },
            "b": { "name": "My pack", "lastVersionId": "1.20.1-forge-47.3.0", "gameDir": own, "lastUsed": "2026-12-02T00:00:00.000Z" },
            "c": { "name": "", "type": "latest-release", "lastVersionId": "latest-release" },
            "d": { "name": "Plain", "lastVersionId": "1.21.4" },
            "e": { "name": "Gone", "lastVersionId": "1.20.1-forge-47.3.0", "gameDir": tmp.path().join("gone") },
        } }).to_string());
        let found = find(&Roots { minecraft: Some(mc), ..Default::default() });
        let seen: Vec<_> = found.iter().map(|i| (i.name.as_str(), i.version.as_str(), i.loader.as_str(), i.shared)).collect();
        assert_eq!(seen, vec![("My pack", "1.20.1", "forge", false), ("Fabric 1.21.4", "1.21.4", "fabric", true)]);
    }

    #[test]
    fn finds_prism_instances() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("PrismLauncher");
        let more = tmp.path().join("more");
        let list = serde_json::to_string(&[more.to_string_lossy()]).unwrap();
        // As Qt writes it: the JSON list in quotes, with its own quotes and backslashes escaped.
        let escaped = list.replace('\\', "\\\\").replace('"', "\\\"");
        write(data.join("prismlauncher.cfg"), &format!("[General]\nInstanceDir=packs\nAdditionalInstanceDirs=\"{escaped}\"\n"));
        let pack = |uid: &str| json!({ "formatVersion": 1, "components": [{ "uid": "org.lwjgl3", "version": "3" }, { "uid": "net.minecraft", "version": "1.21.1" }, { "uid": uid, "version": "1" }] }).to_string();
        write(data.join("packs/one/instance.cfg"), "[General]\nConfigVersion=1.3\nname=\"Caf\\xe9, the pack\"\nlastLaunchTime=1700000000000\n");
        write(data.join("packs/one/mmc-pack.json"), &pack("net.neoforged"));
        fs::create_dir_all(data.join("packs/one/.minecraft")).unwrap();
        write(more.join("two/instance.cfg"), "name=Two\nlastLaunchTime=1800000000000\n");
        write(more.join("two/mmc-pack.json"), &pack("net.fabricmc.fabric-loader"));
        fs::create_dir_all(more.join("two/.minecraft")).unwrap();
        fs::create_dir_all(more.join("two/minecraft")).unwrap();
        write(data.join("packs/plain/instance.cfg"), "name=Plain\n");
        write(data.join("packs/plain/mmc-pack.json"), &pack("org.lwjgl"));
        fs::create_dir_all(data.join("packs/.tmp")).unwrap();
        let found = find(&Roots { prism: vec![data.clone(), data.clone()], ..Default::default() });
        let seen: Vec<_> = found.iter().map(|i| (i.name.as_str(), i.loader.as_str(), Path::new(&i.dir).to_path_buf())).collect();
        assert_eq!(seen, vec![
            ("Two", "fabric", more.join("two/minecraft")),
            ("Café, the pack", "neoforge", data.join("packs/one/.minecraft")),
            ("Plain", "vanilla", data.join("packs/plain/minecraft")),
        ]);
        assert_eq!(found[1].launch_id, "one");
        assert_eq!(found[1].target(), Target::parse("1.21.1-neoforge"));
        assert!(found[2].target().is_none());
    }

    #[test]
    fn finds_curseforge_profiles() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("moved");
        write(tmp.path().join("storage.json"), &json!({ "minecraft-settings": json!({ "minecraftRoot": root }).to_string() }).to_string());
        assert_eq!(curseforge_root(&tmp.path().join("storage.json")), Some(root.clone()));
        let profile = |name: &str, loader: Value| json!({ "name": name, "gameVersion": "1.20.1", "baseModLoader": loader, "installedAddons": [{ "addonID": 1 }], "lastPlayed": "2026-01-01T00:00:00Z" }).to_string();
        write(root.join("Instances/ATM/minecraftinstance.json"), &profile("All the Mods", json!({ "name": "forge-47.2.0", "type": 1 })));
        write(root.join("Instances/Plain/minecraftinstance.json"), &profile("Plain", Value::Null));
        write(root.join("Instances/Broken/minecraftinstance.json"), "{");
        let found = find(&Roots { curseforge: vec![root.clone()], ..Default::default() });
        let seen: Vec<_> = found.iter().map(|i| (i.name.as_str(), i.version.as_str(), i.loader.as_str())).collect();
        assert_eq!(seen, vec![("All the Mods", "1.20.1", "forge"), ("Plain", "1.20.1", "vanilla")]);
        assert_eq!(Path::new(&found[0].dir), root.join("Instances/ATM"));
    }

    #[test]
    fn places_keep_their_own_mods() {
        let default = Path::new("/home/p/.minecraft");
        let mut state = State::default();
        let g = state.game(KEY);
        g.enabled = vec!["Sodium".into()];
        g.mc_target = "1.21.4-fabric".into();
        g.active_preset = "Fast".into();
        let forge = Target::parse("1.20.1-forge");
        switch_place(&mut state, "/packs/atm", "", forge.clone(), Some(default));
        let g = state.game(KEY);
        assert!(g.enabled.is_empty() && g.active_preset.is_empty());
        assert_eq!((g.install_dir.as_str(), g.mc_target.as_str()), ("/packs/atm", "1.20.1-forge"));
        g.enabled = vec!["JEI".into(), "Jade".into()];

        let found = vec![instance("curseforge", "atm", "ATM", Path::new("/packs/atm"), "1.20.1".into(), "forge")];
        let list = choices(&state, &found, Some(default));
        let seen: Vec<_> = list.iter().map(|c| (c.instance.name.as_str(), c.current, c.mods_on, c.instance.version.as_str())).collect();
        assert_eq!(seen, vec![(".minecraft", false, 1, "1.21.4"), ("ATM", true, 2, "1.20.1")]);
        assert_eq!(current(&found, current_dir(&state, Some(default)).as_deref()), Some(&found[0]));

        // .minecraft by its full path is the same place as the one found.
        switch_place(&mut state, "/home/p/.minecraft/", "", None, Some(default));
        let g = state.game(KEY);
        assert_eq!((g.enabled.clone(), g.mc_target.as_str(), g.active_preset.as_str()), (vec!["Sodium".to_string()], "1.21.4-fabric", "Fast"));
        assert!(g.install_dir.is_empty() && g.mc_places.len() == 1);

        // An instance's mods folder chosen by hand is that instance.
        switch_place(&mut state, "", "/packs/atm/mods", None, Some(default));
        assert_eq!(state.game(KEY).enabled, vec!["JEI", "Jade"]);
        let g = state.game(KEY);
        assert_eq!((g.install_dir.as_str(), g.mods_target.as_str()), ("/packs/atm", ""));
    }
}
