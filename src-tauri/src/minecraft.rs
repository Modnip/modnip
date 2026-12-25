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

/// The folder with the launcher's versions: `dir` itself, or .minecraft when `dir` is only a
/// folder the game is played from.
pub fn launcher_dir(dir: &Path) -> PathBuf {
    if dir.join("versions").is_dir() || dir.join("launcher_profiles.json").is_file() {
        return dir.to_path_buf();
    }
    find_minecraft().unwrap_or_else(|| dir.to_path_buf())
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
    matches!(loader, "fabric" | "quilt" | "forge" | "neoforge")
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
    if matches!(target.loader.as_str(), "forge" | "neoforge") {
        let id = install_forge(dir, target).await?;
        add_launcher_installation(dir, target, &id)?;
        return Ok(id);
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

// Forge and NeoForge come with their own installers. Old Forge (before 1.13) is only a
// launcher profile and a few files, so Modnip sets it up itself. Newer versions have to build
// the game's files, so their installer runs, with the Java the Minecraft Launcher brought.

/// The installer to use: (its download link, a name for messages).
async fn forge_installer(target: &Target) -> Result<String, String> {
    let mc = &target.version;
    if target.loader == "neoforge" {
        // NeoForge numbers follow Minecraft's: 1.21.4 → 21.4.x, 26.4.1 → 26.4.1.x.
        let prefix = match mc.strip_prefix("1.") {
            Some(rest) if rest.contains('.') => format!("{rest}."),
            Some(rest) => format!("{rest}.0."),
            None => format!("{mc}."),
        };
        let xml = get_text("https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml").await?;
        let versions: Vec<&str> = xml.split("<version>").skip(1).filter_map(|v| v.split('<').next()).filter(|v| v.starts_with(&prefix)).collect();
        let pick = versions.iter().rev().find(|v| !v.contains("beta")).or(versions.last())
            .ok_or_else(|| format!("NeoForge isn't available for Minecraft {mc} yet."))?;
        return Ok(format!("https://maven.neoforged.net/releases/net/neoforged/neoforge/{pick}/neoforge-{pick}-installer.jar"));
    }
    let promos = get_json("https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json").await?;
    let forge = promos["promos"][format!("{mc}-recommended")].as_str().or_else(|| promos["promos"][format!("{mc}-latest")].as_str())
        .ok_or_else(|| format!("Forge isn't available for Minecraft {mc}."))?;
    // Older builds carry the Minecraft version twice in their name.
    for v in [format!("{mc}-{forge}"), format!("{mc}-{forge}-{mc}")] {
        let url = format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{v}/forge-{v}-installer.jar");
        let ok = crate::platforms::client().head(&url).send().await.is_ok_and(|r| r.status().is_success());
        if ok {
            return Ok(url);
        }
    }
    Err(format!("Forge's installer for Minecraft {mc} wasn't found."))
}

async fn get_text(url: &str) -> Result<String, String> {
    let resp = crate::platforms::client().get(url).send().await.map_err(crate::platforms::err)?;
    if !resp.status().is_success() {
        return Err(format!("{} answered {}.", url.split('/').nth(2).unwrap_or("The site"), resp.status()));
    }
    resp.text().await.map_err(crate::platforms::err)
}

/// "group:name:version" → "group/path/name/version/name-version.jar"
fn maven_path(name: &str) -> Option<String> {
    let parts: Vec<&str> = name.split(':').collect();
    let [group, artifact, version] = parts[..] else { return None };
    if [group, artifact, version].iter().any(|p| p.is_empty() || p.contains("..") || p.contains(['/', '\\'])) {
        return None;
    }
    Some(format!("{}/{artifact}/{version}/{artifact}-{version}.jar", group.replace('.', "/")))
}

fn read_entry(zip: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut f = zip.by_name(name).ok()?;
    let mut out = Vec::new();
    f.read_to_end(&mut out).ok()?;
    Some(out)
}

async fn install_forge(dir: &Path, target: &Target) -> Result<String, String> {
    let url = forge_installer(target).await?;
    let work = std::env::temp_dir().join(format!("modnip-{}-{}", target.loader, std::process::id()));
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let jar = work.join("installer.jar");
    let result = async {
        crate::platforms::download(&url, &jar).await?;
        let mut zip = zip::ZipArchive::new(fs::File::open(&jar).map_err(|e| e.to_string())?).map_err(|_| "The installer download was damaged. Try again.".to_string())?;
        let profile: Value = read_entry(&mut zip, "install_profile.json").and_then(|b| serde_json::from_slice(&b).ok())
            .ok_or("The installer didn't look as expected.")?;
        if profile["versionInfo"].is_object() {
            install_old_forge(dir, &mut zip, &profile).await
        } else {
            let id = read_entry(&mut zip, "version.json").and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                .and_then(|v| v["id"].as_str().map(str::to_string)).ok_or("The installer didn't look as expected.")?;
            drop(zip);
            let before = profile_keys(dir);
            run_installer(dir, &work, &jar).await?;
            // The installer adds its own launcher entry; Modnip adds one named like its others.
            drop_new_profiles(dir, &before, &id);
            if !dir.join("versions").join(&id).join(format!("{id}.json")).is_file() {
                return Err(format!("{}'s installer finished, but the new version isn't in the launcher's folder.", loader_name(&target.loader)));
            }
            Ok(id)
        }
    }.await;
    let _ = fs::remove_dir_all(&work);
    result
}

/// Forge before Minecraft 1.13: the launcher profile, Forge's own file, and the libraries it lists.
async fn install_old_forge(dir: &Path, zip: &mut zip::ZipArchive<std::fs::File>, profile: &Value) -> Result<String, String> {
    let info = &profile["versionInfo"];
    let id = info["id"].as_str().filter(|i| !i.is_empty() && !i.contains(['/', '\\']) && !i.contains("..")).ok_or("The installer didn't look as expected.")?.to_string();
    let forge_name = profile["install"]["path"].as_str().unwrap_or_default();
    let forge_file = profile["install"]["filePath"].as_str().unwrap_or_default();
    let libs = dir.join("libraries");
    // Forge itself comes inside the installer.
    let forge_path = maven_path(forge_name).ok_or("The installer didn't look as expected.")?;
    let bytes = read_entry(zip, forge_file).ok_or("The installer didn't look as expected.")?;
    let dest = libs.join(&forge_path);
    fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
    fs::write(&dest, bytes).map_err(|e| e.to_string())?;
    // The libraries it marks as needed by players, from where it says (the launcher gets the rest).
    for lib in info["libraries"].as_array().cloned().unwrap_or_default() {
        let name = lib["name"].as_str().unwrap_or_default();
        if name == forge_name || lib["clientreq"].as_bool() != Some(true) {
            continue;
        }
        let Some(path) = maven_path(name) else { continue };
        let dest = libs.join(&path);
        if dest.is_file() {
            continue;
        }
        let base = lib["url"].as_str().unwrap_or("https://libraries.minecraft.net/").replace("http://files.minecraftforge.net/maven/", "https://maven.minecraftforge.net/");
        fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
        crate::platforms::download(&format!("{}/{path}", base.trim_end_matches('/')), &dest).await
            .map_err(|e| format!("Couldn't download {name}, which Forge needs: {e}"))?;
    }
    let version_dir = dir.join("versions").join(&id);
    fs::create_dir_all(&version_dir).map_err(|e| e.to_string())?;
    fs::write(version_dir.join(format!("{id}.json")), serde_json::to_vec_pretty(info).unwrap()).map_err(|e| e.to_string())?;
    Ok(id)
}

/// The Java to run an installer with: the newest one the Minecraft Launcher downloaded, else
/// one on this PC.
pub fn find_java(dir: &Path) -> Option<PathBuf> {
    let exe = if cfg!(windows) { "java.exe" } else { "java" };
    let mut roots = vec![dir.join("runtime")];
    if let Some(local) = dirs::data_local_dir() {
        // The Microsoft Store version of the launcher keeps its Java here.
        roots.push(local.join("Packages/Microsoft.4297127D64EC6_8wekyb3d8bbwe/LocalCache/Local/runtime"));
    }
    let mut found: Vec<PathBuf> = Vec::new();
    for root in roots {
        let Ok(runtimes) = fs::read_dir(&root) else { continue };
        for rt in runtimes.flatten() {
            // runtime/<name>/<platform>/<name>/bin/java
            let Ok(platforms) = fs::read_dir(rt.path()) else { continue };
            for p in platforms.flatten() {
                let java = p.path().join(rt.file_name()).join("bin").join(exe);
                if java.is_file() {
                    found.push(java);
                }
            }
        }
    }
    // java-runtime-epsilon is newer than -delta and so on; jre-legacy (Java 8) only as a last resort.
    let rank = |p: &PathBuf| p.components().rev().nth(2).map(|c| c.as_os_str().to_string_lossy().to_string()).unwrap_or_default();
    found.sort_by_key(|p| { let r = rank(p); (!r.starts_with("jre-legacy"), r) });
    if let Some(best) = found.pop() {
        return Some(best);
    }
    if let Some(home) = std::env::var_os("JAVA_HOME") {
        let java = PathBuf::from(home).join("bin").join(exe);
        if java.is_file() {
            return Some(java);
        }
    }
    std::env::var_os("PATH").and_then(|paths| std::env::split_paths(&paths).map(|p| p.join(exe)).find(|p| p.is_file()))
}

fn profile_keys(dir: &Path) -> Vec<String> {
    fs::read_to_string(dir.join("launcher_profiles.json")).ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|d| d["profiles"].as_object().map(|o| o.keys().cloned().collect()))
        .unwrap_or_default()
}

fn drop_new_profiles(dir: &Path, before: &[String], id: &str) {
    let file = dir.join("launcher_profiles.json");
    let Some(mut doc) = fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { return };
    let Some(profiles) = doc["profiles"].as_object_mut() else { return };
    let len = profiles.len();
    profiles.retain(|k, p| before.contains(k) || p["lastVersionId"].as_str() != Some(id));
    if profiles.len() != len {
        let _ = fs::write(&file, serde_json::to_vec_pretty(&doc).unwrap());
    }
}

async fn run_installer(dir: &Path, work: &Path, jar: &Path) -> Result<(), String> {
    let java = find_java(dir).ok_or("Installing this needs Java. Play any Minecraft version once from the launcher (it downloads its own Java), then try again.")?;
    let (dir, work, jar) = (dir.to_path_buf(), work.to_path_buf(), jar.to_path_buf());
    let out = tauri::async_runtime::spawn_blocking(move || {
        let mut cmd = std::process::Command::new(java);
        cmd.arg("-jar").arg(&jar).arg("--installClient").arg(&dir).current_dir(&work);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // no console window
        }
        cmd.output()
    }).await.map_err(|e| e.to_string())?.map_err(|e| format!("Couldn't start Java: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    let tail: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).rev().take(3).collect();
    crate::applog::error("minecraft", &format!("installer failed: {}", text.lines().rev().take(20).collect::<Vec<_>>().join(" | ")));
    Err(format!("The installer stopped with an error: {}", tail.into_iter().rev().collect::<Vec<_>>().join(" ")))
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

// What a Minecraft item is

/// Where an item's files go, relative to the mods folder: mods in it, resource packs and shaders
/// in the folders beside it, data packs in their world's datapacks folder. None when it can't be
/// placed (a data pack with no world, or an unknown kind).
pub fn kind_prefix(kind: &str, world: &str) -> Option<String> {
    match kind {
        "" | "mod" => Some(String::new()),
        "resourcepack" => Some("../resourcepacks/".into()),
        "shader" => Some("../shaderpacks/".into()),
        "datapack" if valid_world(world) => Some(format!("../saves/{world}/datapacks/")),
        _ => None,
    }
}

/// A world's folder name, safe to put in a path (no separators or "..").
pub fn valid_world(world: &str) -> bool {
    !world.trim().is_empty() && world != "." && world != ".." && !world.contains(['/', '\\', ':']) && world.len() <= 120
}

/// The worlds in .minecraft/saves, newest played first.
pub fn worlds(dir: &Path) -> Vec<String> {
    let mut list: Vec<(std::time::SystemTime, String)> = fs::read_dir(dir.join("saves")).into_iter().flatten().flatten()
        .filter(|e| e.path().join("level.dat").is_file())
        .map(|e| (e.path().join("level.dat").metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), e.file_name().to_string_lossy().to_string()))
        .filter(|(_, n)| valid_world(n))
        .collect();
    list.sort_by(|a, b| b.0.cmp(&a.0));
    list.into_iter().map(|(_, n)| n).collect()
}

/// What a file is, from its name and (for a .zip) what's inside: a .jar is a mod; a .zip with
/// shaders/ is a shader; with pack.mcmeta and data/ a data pack; with pack.mcmeta a resource pack.
/// None when it can't tell.
pub fn detect_kind(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    if name.ends_with(".jar") {
        return Some("mod");
    }
    if !name.ends_with(".zip") {
        return None;
    }
    let zip = zip::ZipArchive::new(fs::File::open(path).ok()?).ok()?;
    let names: Vec<String> = zip.file_names().filter_map(|n| n.ok()).map(|n| n.replace('\\', "/").to_lowercase()).collect();
    // Some packs are zipped with their folder inside: look one level down too.
    let top = |want: &str| names.iter().any(|n| n.starts_with(want) || n.split_once('/').is_some_and(|(_, rest)| rest.starts_with(want)));
    if top("shaders/") {
        Some("shader")
    } else if top("pack.mcmeta") && top("data/") && !top("assets/") {
        Some("datapack")
    } else if top("pack.mcmeta") {
        Some("resourcepack")
    } else {
        None
    }
}

/// CurseForge's class of a Minecraft project, as Modnip's kind.
pub fn cf_kind(class_id: u64) -> &'static str {
    match class_id {
        12 => "resourcepack",
        6552 => "shader",
        6945 => "datapack",
        4471 => "modpack",
        _ => "mod",
    }
}

/// CurseForge's class for a kind, for searching.
pub fn cf_class(kind: &str) -> u64 {
    match kind {
        "resourcepack" => 12,
        "shader" => 6552,
        "datapack" => 6945,
        _ => 6,
    }
}

/// A file of the right type for its kind: mods are .jar files, packs and shaders .zip files.
pub fn file_fits_kind(kind: &str, filename: &str) -> bool {
    let lower = filename.to_lowercase();
    if matches!(kind, "resourcepack" | "shader" | "datapack") { lower.ends_with(".zip") } else { lower.ends_with(".jar") }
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
    fn kinds_go_in_their_folders() {
        assert_eq!(kind_prefix("", "").as_deref(), Some(""));
        assert_eq!(kind_prefix("resourcepack", "").as_deref(), Some("../resourcepacks/"));
        assert_eq!(kind_prefix("shader", "").as_deref(), Some("../shaderpacks/"));
        assert_eq!(kind_prefix("datapack", "").as_deref(), None);
        assert_eq!(kind_prefix("datapack", "My World").as_deref(), Some("../saves/My World/datapacks/"));
        assert_eq!(kind_prefix("datapack", "../evil").as_deref(), None);
        assert_eq!(kind_prefix("datapack", "a\\b").as_deref(), None);
        assert_eq!(cf_kind(12), "resourcepack");
        assert_eq!(cf_kind(6552), "shader");
        assert_eq!(cf_class("shader"), 6552);
        assert!(file_fits_kind("mod", "sodium.jar") && !file_fits_kind("mod", "pack.zip"));
        assert!(file_fits_kind("shader", "Complementary.zip") && !file_fits_kind("resourcepack", "x.jar"));
        // A pack's place, worked out from the mods folder.
        let mods = Path::new("C:/mc/mods");
        let placed = mods.join(format!("{}Faithful.zip", kind_prefix("resourcepack", "").unwrap()));
        assert!(placed.to_string_lossy().replace('\\', "/").ends_with("mods/../resourcepacks/Faithful.zip"));
    }

    #[test]
    fn tells_packs_from_their_contents() {
        let dir = tempfile::tempdir().unwrap();
        let make = |name: &str, entries: &[&str]| {
            let p = dir.path().join(name);
            let mut z = zip::ZipWriter::new(fs::File::create(&p).unwrap());
            for e in entries {
                z.start_file(*e, zip::write::SimpleFileOptions::default()).unwrap();
                std::io::Write::write_all(&mut z, b"x").unwrap();
            }
            z.finish().unwrap();
            p
        };
        assert_eq!(detect_kind(&make("a.zip", &["pack.mcmeta", "assets/minecraft/x.png"])), Some("resourcepack"));
        assert_eq!(detect_kind(&make("b.zip", &["pack.mcmeta", "data/ns/function/x.mcfunction"])), Some("datapack"));
        assert_eq!(detect_kind(&make("c.zip", &["Complementary/shaders/final.fsh"])), Some("shader"));
        assert_eq!(detect_kind(&make("d.zip", &["readme.txt"])), None);
        fs::write(dir.path().join("m.jar"), "x").unwrap();
        assert_eq!(detect_kind(&dir.path().join("m.jar")), Some("mod"));
        // Worlds: folders in saves with a level.dat.
        let mc = dir.path().join(".minecraft");
        fs::create_dir_all(mc.join("saves/Survival")).unwrap();
        fs::write(mc.join("saves/Survival/level.dat"), "x").unwrap();
        fs::create_dir_all(mc.join("saves/not a world")).unwrap();
        assert_eq!(worlds(&mc), vec!["Survival"]);
    }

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
