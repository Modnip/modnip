//! Minecraft: Java Edition.
//!
//! A Minecraft mod is a .jar made for one Minecraft version and one mod loader (Fabric, NeoForge,
//! Forge or Quilt), so the same mod has a different file for each. Modnip plays one *target*
//! (a version and a loader) at a time and keeps each mod's files by target, in
//! `<mod>/<version>-<loader>/`. Switching targets swaps which files are in `.minecraft/mods`,
//! and switching back needs no new downloads. Files directly in a mod's folder (a .jar added by
//! hand) are used for every target.
//!
//! Minecraft only loads .jar files sitting directly in its mods folder, so mods are put there as
//! files: hard links where Windows allows it, otherwise copies (see `linker::sync_files`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};

pub const KEY: &str = "minecraft-java";

/// Mod loaders, as (Modrinth's id, name).
pub const LOADERS: &[(&str, &str)] = &[("fabric", "Fabric"), ("neoforge", "NeoForge"), ("forge", "Forge"), ("quilt", "Quilt")];

pub fn is_minecraft(key: &str) -> bool {
    key == KEY
}

pub fn loader_name(id: &str) -> &'static str {
    LOADERS.iter().find(|(l, _)| *l == id).map(|(_, n)| *n).unwrap_or("Vanilla")
}

/// The Minecraft version and loader mods are chosen for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub version: String,
    pub loader: String,
}

impl Target {
    pub fn new(version: &str, loader: &str) -> Option<Target> {
        let version = version.trim();
        let ok = !version.is_empty() && version.chars().all(|c| c.is_ascii_alphanumeric() || ".-_+ ".contains(c));
        (ok && LOADERS.iter().any(|(l, _)| *l == loader)).then(|| Target { version: version.into(), loader: loader.into() })
    }

    /// "1.21.4-fabric", also the name of the folder that mod files for it are kept in.
    pub fn parse(id: &str) -> Option<Target> {
        let (version, loader) = id.rsplit_once('-')?;
        Target::new(version, loader)
    }

    pub fn id(&self) -> String {
        format!("{}-{}", self.version, self.loader)
    }

    /// "1.21.4 · Fabric"
    pub fn label(&self) -> String {
        format!("{} · {}", self.version, loader_name(&self.loader))
    }
}

/// Where the Minecraft Launcher keeps the game: `.minecraft`.
pub fn find_minecraft() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if cfg!(windows) {
        if let Some(roaming) = dirs::config_dir() {
            candidates.push(roaming.join(".minecraft"));
        }
    } else if cfg!(target_os = "macos") {
        if let Some(support) = dirs::data_dir() {
            candidates.push(support.join("minecraft"));
        }
    } else if let Some(home) = dirs::home_dir() {
        candidates.push(home.join(".minecraft"));
        // The Flatpak version of the launcher.
        candidates.push(home.join(".var/app/com.mojang.Minecraft/.minecraft"));
    }
    candidates.into_iter().find(|d| d.join("versions").is_dir() || d.join("launcher_profiles.json").is_file())
}

/// A version the launcher can start, from `.minecraft/versions`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    /// The launcher's name for it, like "fabric-loader-0.16.10-1.21.4".
    pub id: String,
    /// The Minecraft version it runs.
    pub version: String,
    /// "fabric", "neoforge", "forge", "quilt", or "vanilla".
    pub loader: String,
    pub loader_version: String,
}

fn read_profile(id: &str, json: &Value) -> Profile {
    let lower = id.to_lowercase();
    let parent = json["inheritsFrom"].as_str().unwrap_or_default().to_string();
    let (loader, loader_version) = if let Some(rest) = lower.strip_prefix("fabric-loader-") {
        ("fabric", rest.strip_suffix(&format!("-{}", parent.to_lowercase())).unwrap_or(rest).to_string())
    } else if let Some(rest) = lower.strip_prefix("quilt-loader-") {
        ("quilt", rest.strip_suffix(&format!("-{}", parent.to_lowercase())).unwrap_or(rest).to_string())
    } else if lower.contains("neoforge") {
        ("neoforge", lower.rsplit('-').next().unwrap_or_default().to_string())
    } else if lower.contains("forge") {
        ("forge", lower.rsplit("forge-").next().unwrap_or_default().trim_start_matches('-').to_string())
    } else {
        ("vanilla", String::new())
    };
    let version = if parent.is_empty() { id.to_string() } else { parent };
    Profile { id: id.to_string(), version, loader: loader.into(), loader_version }
}

/// Every version in the launcher's versions folder, most recently installed first.
pub fn installed_profiles(dir: &Path) -> Vec<Profile> {
    let mut found: Vec<(std::time::SystemTime, Profile)> = Vec::new();
    for entry in fs::read_dir(dir.join("versions")).into_iter().flatten().flatten() {
        let id = entry.file_name().to_string_lossy().to_string();
        let file = entry.path().join(format!("{id}.json"));
        let Ok(text) = fs::read_to_string(&file) else { continue };
        let Ok(json) = serde_json::from_str::<Value>(&text) else { continue };
        let when = fs::metadata(&file).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        found.push((when, read_profile(&id, &json)));
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().map(|(_, p)| p).collect()
}

/// The installed launcher version that plays this target, if there is one.
pub fn profile_for(dir: &Path, target: &Target) -> Option<Profile> {
    installed_profiles(dir).into_iter().find(|p| p.loader == target.loader && p.version == target.version)
}

/// A sensible first target: the newest loader installed in the launcher.
pub fn default_target(dir: Option<&Path>) -> Option<Target> {
    let p = installed_profiles(dir?).into_iter().find(|p| p.loader != "vanilla")?;
    Target::new(&p.version, &p.loader)
}

/// Fabric and Quilt publish ready-made launcher versions, so Modnip can install them itself.
/// NeoForge and Forge need their own installers.
pub fn can_install_loader(loader: &str) -> bool {
    matches!(loader, "fabric" | "quilt")
}

/// Where to get a loader by hand.
pub fn loader_page(loader: &str) -> &'static str {
    match loader {
        "fabric" => "https://fabricmc.net/use/installer/",
        "quilt" => "https://quiltmc.org/en/install/client/",
        "neoforge" => "https://neoforged.net/",
        "forge" => "https://files.minecraftforge.net/",
        _ => "https://www.minecraft.net/",
    }
}

/// The launcher is open: it rewrites its profiles file when it closes, which would undo a change.
pub fn launcher_running() -> bool {
    crate::running::named(&["MinecraftLauncher.exe", "Minecraft.exe", "minecraft-launcher"])
}

/// Install Fabric or Quilt for the target, the way their own installers do: add the loader's
/// version to `.minecraft/versions` and an installation to the launcher. Returns the version's id.
pub async fn install_loader(dir: &Path, target: &Target) -> Result<String, String> {
    if !can_install_loader(&target.loader) {
        return Err(format!("{} has its own installer. Get it from its website.", loader_name(&target.loader)));
    }
    if launcher_running() {
        return Err("Close the Minecraft Launcher first, so it doesn't undo the new installation when it closes.".into());
    }
    let meta = if target.loader == "fabric" { "https://meta.fabricmc.net/v2" } else { "https://meta.quiltmc.org/v3" };
    let list: Value = get_json(&format!("{meta}/versions/loader/{}", target.version)).await?;
    let loaders = list.as_array().cloned().unwrap_or_default();
    if loaders.is_empty() {
        return Err(format!("{} isn't available for Minecraft {} yet.", loader_name(&target.loader), target.version));
    }
    // Fabric marks its stable builds; Quilt's newest build may be a beta.
    let pick = loaders
        .iter()
        .find(|l| l["loader"]["stable"].as_bool() == Some(true))
        .or_else(|| loaders.iter().find(|l| !l["loader"]["version"].as_str().unwrap_or_default().contains(['-', '+'])))
        .unwrap_or(&loaders[0]);
    let loader_version = pick["loader"]["version"].as_str().ok_or("The loader's list didn't look as expected.")?;
    let profile: Value = get_json(&format!("{meta}/versions/loader/{}/{loader_version}/profile/json", target.version)).await?;
    let id = profile["id"].as_str().filter(|i| !i.is_empty() && !i.contains(['/', '\\']) && !i.contains("..")).ok_or("The loader's launcher profile didn't look as expected.")?.to_string();
    let version_dir = dir.join("versions").join(&id);
    fs::create_dir_all(&version_dir).map_err(|e| e.to_string())?;
    fs::write(version_dir.join(format!("{id}.json")), serde_json::to_vec_pretty(&profile).unwrap()).map_err(|e| e.to_string())?;
    // The launcher wants a .jar beside the .json; the real game comes from the version it builds on.
    let jar = version_dir.join(format!("{id}.jar"));
    if !jar.exists() {
        fs::write(&jar, b"").map_err(|e| e.to_string())?;
    }
    add_launcher_installation(dir, target, &id)?;
    Ok(id)
}

/// Add (or point at the new version) an installation called like "Fabric 1.21.4" in the launcher.
fn add_launcher_installation(dir: &Path, target: &Target, id: &str) -> Result<(), String> {
    let file = dir.join("launcher_profiles.json");
    let mut doc: Value = match fs::read_to_string(&file) {
        Ok(text) => serde_json::from_str(&text).map_err(|_| "The launcher's profiles file couldn't be read, so it was left alone.".to_string())?,
        Err(_) => json!({ "profiles": {} }),
    };
    let backup = dir.join("launcher_profiles.json.modnip-backup");
    if file.exists() && !backup.exists() {
        fs::copy(&file, &backup).map_err(|e| e.to_string())?;
    }
    if !doc["profiles"].is_object() {
        doc["profiles"] = json!({});
    }
    let now = iso_now();
    let key = format!("{}-loader-{}", target.loader, target.version);
    let profiles = doc["profiles"].as_object_mut().unwrap();
    let created = profiles.get(&key).and_then(|p| p["created"].as_str()).unwrap_or(&now).to_string();
    profiles.insert(key, json!({
        "name": format!("{} {}", loader_name(&target.loader), target.version),
        "type": "custom",
        "created": created,
        "lastUsed": now,
        "lastVersionId": id,
        "icon": "Furnace",
    }));
    fs::write(&file, serde_json::to_vec_pretty(&doc).unwrap()).map_err(|e| e.to_string())
}

/// The time now as "2026-12-24T10:15:16.000Z", as the launcher writes it.
fn iso_now() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    iso_from(secs)
}

fn iso_from(secs: u64) -> String {
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    // Days since 1970 to a calendar date (Howard Hinnant's method).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.000Z", rem / 3600, rem / 60 % 60, rem % 60)
}

/// Start the Minecraft Launcher.
pub fn open_launcher() -> Result<(), String> {
    #[cfg(windows)]
    {
        // The Microsoft Store and Xbox app version of the launcher.
        let store = dirs::data_local_dir().map(|d| d.join(r"Packages\Microsoft.4297127D64EC6_8wekyb3d8bbwe"));
        if store.is_some_and(|d| d.is_dir()) {
            return std::process::Command::new("explorer.exe")
                .arg(r"shell:AppsFolder\Microsoft.4297127D64EC6_8wekyb3d8bbwe!Minecraft")
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("Couldn't open the Minecraft Launcher: {e}"));
        }
        for exe in [r"C:\XboxGames\Minecraft Launcher\Content\Minecraft.exe", r"C:\Program Files (x86)\Minecraft Launcher\MinecraftLauncher.exe", r"C:\Program Files\Minecraft Launcher\MinecraftLauncher.exe"] {
            if Path::new(exe).is_file() {
                return std::process::Command::new(exe).spawn().map(|_| ()).map_err(|e| format!("Couldn't open the Minecraft Launcher: {e}"));
            }
        }
    }
    #[cfg(not(windows))]
    {
        if std::process::Command::new("minecraft-launcher").spawn().is_ok() {
            return Ok(());
        }
        if std::process::Command::new("flatpak").args(["run", "com.mojang.Minecraft"]).spawn().is_ok() {
            return Ok(());
        }
    }
    Err("The Minecraft Launcher wasn't found. Get it from minecraft.net, or start your own launcher.".into())
}

// Files kept for each target

/// Mod files used for this target: ones kept for it, and ones directly in the mod's folder.
pub fn files_for(mod_dir: &Path, target: Option<&Target>) -> Vec<PathBuf> {
    let mut files = loose_files(mod_dir);
    if let Some(t) = target {
        files.extend(loose_files(&mod_dir.join(t.id())));
    }
    files
}

fn loose_files(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| !n.to_string_lossy().starts_with('.')))
        .collect();
    out.sort();
    out
}

/// Targets a mod has files for, like ["1.21.4-fabric"].
pub fn targets_of(mod_dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(mod_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| Target::parse(n).is_some() && !loose_files(&mod_dir.join(n)).is_empty())
        .collect();
    out.sort();
    out
}

/// Recent Minecraft releases, newest first, from Modrinth's list (kept for an hour).
pub async fn releases() -> Result<Vec<String>, String> {
    static CACHE: Mutex<Option<(Instant, Vec<String>)>> = Mutex::new(None);
    if let Some((when, list)) = CACHE.lock().unwrap().as_ref() {
        if when.elapsed() < Duration::from_secs(3600) {
            return Ok(list.clone());
        }
    }
    let tags: Value = get_json("https://api.modrinth.com/v2/tag/game_version").await?;
    let list: Vec<String> = tags
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter(|t| t["version_type"].as_str() == Some("release"))
        .filter_map(|t| t["version"].as_str().map(str::to_string))
        .collect();
    if list.is_empty() {
        return Err("Modrinth's list of Minecraft versions came back empty.".into());
    }
    *CACHE.lock().unwrap() = Some((Instant::now(), list.clone()));
    Ok(list)
}

async fn get_json(url: &str) -> Result<Value, String> {
    let resp = crate::platforms::modrinth_client().get(url).send().await.map_err(crate::platforms::err)?;
    if !resp.status().is_success() {
        return Err(format!("{} answered {}.", url.split('/').nth(2).unwrap_or("The site"), resp.status()));
    }
    resp.json().await.map_err(crate::platforms::err)
}

// Client and server

/// Where a mod is needed, from Modrinth's `client_side` and `server_side`
/// ("required", "optional", "unsupported" or "unknown"):
/// "client" (only the player's game), "server" (only the server), "both", or "either"
/// (works on one side alone). Empty when Modrinth doesn't say.
pub fn side_of(client: &str, server: &str) -> &'static str {
    match (client, server) {
        (_, "unsupported") if client != "unsupported" => "client",
        ("unsupported", _) if server != "unsupported" => "server",
        ("required", "required") => "both",
        ("required", "optional") => "client",
        ("optional", "required") => "server",
        ("optional", "optional") => "either",
        _ => "",
    }
}

/// The server's mods: everything not just for the player's game.
pub fn for_server(side: &str) -> bool {
    side != "client"
}

/// The `TYPE` the itzg/minecraft-server image uses for a loader.
fn server_type(loader: &str) -> &'static str {
    match loader {
        "fabric" => "FABRIC",
        "quilt" => "QUILT",
        "neoforge" => "NEOFORGE",
        "forge" => "FORGE",
        _ => "VANILLA",
    }
}

/// A Docker Compose file for the itzg/minecraft-server image that downloads the given
/// Modrinth projects ("slug" or "slug:version") for the target at start-up.
pub fn compose(title: &str, target: &Target, projects: &[String], hand_added: &[String]) -> String {
    let mut out = String::new();
    out.push_str(&format!("# Minecraft server for \"{}\" ({}), made by Modnip.\n", title.replace(['\n', '\r', '"'], " "), target.label()));
    out.push_str("# Setting EULA to TRUE means you accept the Minecraft EULA: https://aka.ms/MinecraftEULA\n");
    if !hand_added.is_empty() {
        out.push_str("# Not from Modrinth, so copy these into ./data/mods yourself:\n");
        for n in hand_added {
            out.push_str(&format!("#   {}\n", n.replace(['\n', '\r'], " ")));
        }
    }
    out.push_str("services:\n  minecraft:\n    image: itzg/minecraft-server\n    container_name: minecraft\n    environment:\n");
    out.push_str("      EULA: \"TRUE\"\n");
    out.push_str(&format!("      TYPE: \"{}\"\n      VERSION: \"{}\"\n", server_type(&target.loader), target.version));
    out.push_str("      MEMORY: \"4G\"\n");
    if !projects.is_empty() {
        out.push_str("      MODRINTH_PROJECTS: |-\n");
        for p in projects {
            out.push_str(&format!("        {p}\n"));
        }
    }
    out.push_str("    ports:\n      - \"25565:25565\"\n    volumes:\n      - ./data:/data\n    restart: unless-stopped\n");
    out
}

#[cfg(test)]
mod tests {

    #[test]
    fn sides_and_server_compose() {
        assert_eq!(side_of("required", "unsupported"), "client");
        assert_eq!(side_of("unsupported", "required"), "server");
        assert_eq!(side_of("required", "required"), "both");
        assert_eq!(side_of("optional", "optional"), "either");
        assert_eq!(side_of("unknown", "unknown"), "");
        assert!(!for_server("client") && for_server("both") && for_server(""));
        let t = Target::parse("1.21.4-fabric").unwrap();
        let c = compose("My \"pack\"", &t, &["fabric-api:0.119.2+1.21.4".into(), "lithium".into()], &["mine.jar".into()]);
        assert!(c.contains("TYPE: \"FABRIC\"") && c.contains("VERSION: \"1.21.4\""));
        assert!(c.contains("        fabric-api:0.119.2+1.21.4\n        lithium\n"));
        assert!(c.contains("#   mine.jar") && c.contains("My  pack "));
    }
    use super::*;

    #[test]
    fn targets_round_trip_and_reject_bad_input() {
        let t = Target::parse("1.21.4-fabric").unwrap();
        assert_eq!((t.version.as_str(), t.loader.as_str()), ("1.21.4", "fabric"));
        assert_eq!(t.id(), "1.21.4-fabric");
        assert_eq!(t.label(), "1.21.4 · Fabric");
        assert_eq!(Target::parse("26.1-neoforge").unwrap().label(), "26.1 · NeoForge");
        assert!(Target::parse("1.21.4-vanilla").is_none());
        assert!(Target::parse("../evil-fabric").is_none());
        assert!(Target::parse("fabric").is_none());
    }

    #[test]
    fn reads_the_launchers_versions() {
        let p = read_profile("fabric-loader-0.16.10-1.21.4", &json!({ "inheritsFrom": "1.21.4" }));
        assert_eq!((p.version.as_str(), p.loader.as_str(), p.loader_version.as_str()), ("1.21.4", "fabric", "0.16.10"));
        let p = read_profile("quilt-loader-0.27.1-1.21.1", &json!({ "inheritsFrom": "1.21.1" }));
        assert_eq!((p.loader.as_str(), p.loader_version.as_str()), ("quilt", "0.27.1"));
        let p = read_profile("neoforge-21.1.77", &json!({ "inheritsFrom": "1.21.1" }));
        assert_eq!((p.version.as_str(), p.loader.as_str(), p.loader_version.as_str()), ("1.21.1", "neoforge", "21.1.77"));
        let p = read_profile("1.20.1-forge-47.3.0", &json!({ "inheritsFrom": "1.20.1" }));
        assert_eq!((p.version.as_str(), p.loader.as_str(), p.loader_version.as_str()), ("1.20.1", "forge", "47.3.0"));
        let p = read_profile("1.21.4", &json!({}));
        assert_eq!((p.version.as_str(), p.loader.as_str()), ("1.21.4", "vanilla"));
    }

    #[test]
    fn finds_installed_loaders_and_files_by_target() {
        let tmp = tempfile::tempdir().unwrap();
        let mc = tmp.path();
        for (id, parent) in [("1.21.4", ""), ("fabric-loader-0.16.10-1.21.4", "1.21.4")] {
            fs::create_dir_all(mc.join("versions").join(id)).unwrap();
            let body = if parent.is_empty() { json!({ "id": id }) } else { json!({ "id": id, "inheritsFrom": parent }) };
            fs::write(mc.join("versions").join(id).join(format!("{id}.json")), body.to_string()).unwrap();
        }
        let fabric = Target::parse("1.21.4-fabric").unwrap();
        assert_eq!(profile_for(mc, &fabric).unwrap().id, "fabric-loader-0.16.10-1.21.4");
        assert!(profile_for(mc, &Target::parse("1.21.4-neoforge").unwrap()).is_none());
        assert_eq!(default_target(Some(mc)), Some(fabric.clone()));

        let m = mc.join("store/Sodium");
        fs::create_dir_all(m.join("1.21.4-fabric")).unwrap();
        fs::create_dir_all(m.join("1.21.1-neoforge")).unwrap();
        fs::write(m.join("1.21.4-fabric/sodium-fabric.jar"), "a").unwrap();
        fs::write(m.join("1.21.1-neoforge/sodium-neoforge.jar"), "b").unwrap();
        let names = |t: Option<&Target>| files_for(&m, t).iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect::<Vec<_>>();
        assert_eq!(names(Some(&fabric)), vec!["sodium-fabric.jar"]);
        assert!(names(Some(&Target::parse("26.1-fabric").unwrap())).is_empty());
        assert_eq!(targets_of(&m), vec!["1.21.1-neoforge", "1.21.4-fabric"]);
        // A .jar added by hand sits in the mod's own folder and counts for every target.
        fs::write(m.join("extra.jar"), "c").unwrap();
        assert_eq!(names(Some(&Target::parse("26.1-fabric").unwrap())), vec!["extra.jar"]);
    }

    #[test]
    fn adds_an_installation_to_the_launcher_and_keeps_a_backup() {
        let tmp = tempfile::tempdir().unwrap();
        let mc = tmp.path();
        fs::write(mc.join("launcher_profiles.json"), r#"{"profiles":{"abc":{"name":"Mine","type":"custom"}},"settings":{"keep":true}}"#).unwrap();
        let t = Target::parse("1.21.4-fabric").unwrap();
        add_launcher_installation(mc, &t, "fabric-loader-0.16.10-1.21.4").unwrap();
        let doc: Value = serde_json::from_str(&fs::read_to_string(mc.join("launcher_profiles.json")).unwrap()).unwrap();
        assert_eq!(doc["profiles"]["abc"]["name"], "Mine", "other installations stay");
        assert_eq!(doc["settings"]["keep"], true, "other settings stay");
        assert_eq!(doc["profiles"]["fabric-loader-1.21.4"]["lastVersionId"], "fabric-loader-0.16.10-1.21.4");
        assert_eq!(doc["profiles"]["fabric-loader-1.21.4"]["name"], "Fabric 1.21.4");
        assert!(mc.join("launcher_profiles.json.modnip-backup").is_file());
    }

    #[test]
    fn writes_dates_like_the_launcher() {
        assert_eq!(iso_from(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_from(1_798_108_516), "2026-12-24T10:35:16.000Z");
    }
}
