//! Installing a game's mod loader (BepInEx) straight into the game's folder.
//!
//! Unlike mods, a loader has to be real files next to the game's .exe, so it isn't
//! linked and isn't removed when Modnip is uninstalled. The app says so before it
//! installs one, and offers step-by-step instructions instead.

use std::fs;
use std::io;
use std::path::Path;

/// The latest download address of a Thunderstore package ("Owner/Name").
pub async fn latest_download_url(package: &str) -> Result<String, String> {
    let url = format!("https://thunderstore.io/api/experimental/package/{package}/");
    let bytes = crate::icons::download(&url).await.ok_or("Couldn't reach Thunderstore.")?;
    let json: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    json["latest"]["download_url"].as_str().map(str::to_string).ok_or_else(|| "Thunderstore didn't list a download.".into())
}

/// The newest version of a game's loader, as its own number (BepInEx "5.4.23.4",
/// SMAPI "4.5.2"), so it can be compared with the installed file's version.
pub async fn latest_version(loader: &crate::games::Loader) -> Result<String, String> {
    if let Some(pack) = loader.pack {
        return pack_core_version(pack).await;
    }
    if let Some(repo) = loader.github {
        return github_latest_zip(repo).await.map(|(tag, _)| tag);
    }
    match loader.name {
        "SMAPI" => {
            let v: serde_json::Value = crate::platforms::client()
                .get("https://api.github.com/repos/Pathoschild/SMAPI/releases/latest")
                .header("Accept", "application/vnd.github+json")
                .send().await.map_err(crate::platforms::err)?
                .json().await.map_err(crate::platforms::err)?;
            v["tag_name"].as_str().map(|t| t.trim_start_matches('v').to_string()).ok_or_else(|| "GitHub didn't list a SMAPI release.".into())
        }
        "Unity Mod Manager" => {
            let q = "query { legacyModsByDomain(ids: [{ gameDomain: \"site\", modId: 21 }]) { nodes { version } } }";
            let v = crate::platforms::nexus_graphql(q, serde_json::json!({})).await?;
            v["data"]["legacyModsByDomain"]["nodes"][0]["version"].as_str().map(str::to_string).ok_or_else(|| "Nexus didn't list Unity Mod Manager.".into())
        }
        _ => Err("Modnip can't check this loader for updates.".into()),
    }
}

/// The newest release of a GitHub repo ("Owner/Name"): its version (without a leading "v")
/// and the address of its first .zip.
pub async fn github_latest_zip(repo: &str) -> Result<(String, String), String> {
    github_latest_asset(repo, |name| name.ends_with(".zip")).await
}

/// The newest release of a GitHub repo, as (tag without "v", download URL of the first
/// asset whose lowercase name `pick` accepts).
pub async fn github_latest_asset(repo: &str, pick: fn(&str) -> bool) -> Result<(String, String), String> {
    let v: serde_json::Value = crate::platforms::client()
        .get(format!("https://api.github.com/repos/{repo}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .send().await.map_err(crate::platforms::err)?
        .json().await.map_err(crate::platforms::err)?;
    let tag = v["tag_name"].as_str().ok_or("GitHub didn't list a release.")?.trim_start_matches('v').to_string();
    let url = v["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"].as_str().is_some_and(|n| pick(&n.to_lowercase()))))
        .and_then(|x| x["browser_download_url"].as_str())
        .ok_or("The release has no file Modnip can install.")?;
    Ok((tag, url.to_string()))
}

/// One file's bytes from a .zip, by its path inside the zip (any slash direction, any case).
pub fn zip_entry(zip_bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    let want = name.replace('\\', "/").to_lowercase();
    let mut archive = zip::ZipArchive::new(io::Cursor::new(zip_bytes)).ok()?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).ok()?;
        if entry.enclosed_name().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default().replace('\\', "/").to_lowercase() == want {
            let mut out = Vec::new();
            io::Read::read_to_end(&mut entry, &mut out).ok()?;
            return Some(out);
        }
    }
    None
}

/// Unpack a loader's .zip (like HaloCEVR) into the game folder, next to its .exe.
/// Settings files that already exist are kept. Returns how many files were written.
pub fn install_zip(zip_bytes: &[u8], game_dir: &Path) -> io::Result<usize> {
    if !game_dir.is_dir() {
        return Err(io::Error::other("The game's folder wasn't found."));
    }
    let mut archive = zip::ZipArchive::new(io::Cursor::new(zip_bytes)).map_err(io::Error::other)?;
    let mut written = 0;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(io::Error::other)?;
        // enclosed_name refuses paths that would escape the folder (like "../x").
        let Some(rel) = entry.enclosed_name() else { continue };
        let dest = game_dir.join(&rel);
        if entry.is_dir() {
            fs::create_dir_all(&dest)?;
            continue;
        }
        let name = rel.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let is_settings = name.ends_with(".ini") || name.ends_with(".cfg") || name == "config.txt";
        if is_settings && dest.exists() {
            continue;
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = fs::File::create(&dest)?;
        io::copy(&mut entry, &mut out)?;
        written += 1;
    }
    Ok(written)
}

/// Thunderstore numbers its BepInEx packs its own way ("5.4.2360"), so read the version
/// of BepInEx.dll inside the newest pack instead. Remembered per pack version, so the
/// pack is only downloaded again when a new one comes out.
static PACK_CORE: std::sync::Mutex<Option<std::collections::HashMap<String, (String, String)>>> = std::sync::Mutex::new(None);

async fn pack_core_version(package: &str) -> Result<String, String> {
    let url = format!("https://thunderstore.io/api/experimental/package/{package}/");
    let bytes = crate::icons::download(&url).await.ok_or("Couldn't reach Thunderstore.")?;
    let json: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let pack_version = json["latest"]["version_number"].as_str().unwrap_or_default().to_string();
    if let Some((v, core)) = PACK_CORE.lock().unwrap().as_ref().and_then(|m| m.get(package)) {
        if *v == pack_version { return Ok(core.clone()); }
    }
    let download = json["latest"]["download_url"].as_str().ok_or("Thunderstore didn't list a download.")?;
    let zip_bytes = crate::icons::download_large(download).await.ok_or("Couldn't download the BepInEx pack.")?;
    let core = tauri::async_runtime::spawn_blocking(move || core_version_in(&zip_bytes)).await.map_err(|e| e.to_string())??;
    PACK_CORE.lock().unwrap().get_or_insert_with(Default::default).insert(package.into(), (pack_version, core.clone()));
    Ok(core)
}

/// The file version of BepInEx\core\BepInEx.dll inside a pack's zip.
fn core_version_in(zip_bytes: &[u8]) -> Result<String, String> {
    let mut zip = zip::ZipArchive::new(io::Cursor::new(zip_bytes)).map_err(|e| e.to_string())?;
    let mut index = None;
    for i in 0..zip.len() {
        let Ok(entry) = zip.by_index(i) else { continue };
        let Ok(name) = entry.name() else { continue };
        if name.replace('\\', "/").to_lowercase().ends_with("bepinex/core/bepinex.dll") {
            index = Some(i);
            break;
        }
    }
    let index = index.ok_or("The pack has no BepInEx.dll.")?;
    let temp = crate::state::app_dir().join("downloads").join("bepinex-version-check.dll");
    fs::create_dir_all(temp.parent().unwrap()).map_err(|e| e.to_string())?;
    let mut out = fs::File::create(&temp).map_err(|e| e.to_string())?;
    io::copy(&mut zip.by_index(index).map_err(|e| e.to_string())?, &mut out).map_err(|e| e.to_string())?;
    drop(out);
    let version = crate::fileinfo::file_version(&temp);
    let _ = fs::remove_file(&temp);
    version.ok_or_else(|| "Couldn't read the pack's BepInEx version.".into())
}

/// Unpack a BepInEx pack into the game folder. Thunderstore packs keep the files in one
/// folder named like "BepInExPack" or "BepInExPack_Valheim"; its contents go next to the
/// game's .exe. Existing settings in BepInEx\config are kept. Returns how many files were written.
pub fn install_pack(zip_bytes: &[u8], game_dir: &Path) -> io::Result<usize> {
    if !game_dir.is_dir() {
        return Err(io::Error::other("The game's folder wasn't found."));
    }
    let mut archive = zip::ZipArchive::new(io::Cursor::new(zip_bytes)).map_err(io::Error::other)?;
    let mut written = 0;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(io::Error::other)?;
        // enclosed_name refuses paths that would escape the folder (like "../x").
        let Some(path) = entry.enclosed_name() else { continue };
        let mut parts = path.components();
        let Some(top) = parts.next() else { continue };
        if !top.as_os_str().to_string_lossy().to_lowercase().starts_with("bepinexpack") {
            continue; // the pack's own icon, readme and manifest
        }
        let rel = parts.as_path();
        if rel.as_os_str().is_empty() {
            continue;
        }
        let dest = game_dir.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&dest)?;
            continue;
        }
        let in_config = rel.starts_with(Path::new("BepInEx").join("config"));
        if in_config && dest.exists() {
            continue;
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = fs::File::create(&dest)?;
        io::copy(&mut entry, &mut out)?;
        written += 1;
    }
    if written == 0 {
        return Err(io::Error::other("That download didn't contain a BepInEx pack."));
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacks_a_loader_zip_next_to_the_exe() {
        let dir = std::env::temp_dir().join(format!("modnip-loaderzip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("VR")).unwrap();
        fs::write(dir.join("VR").join("config.txt"), "mine").unwrap();
        let mut buf = io::Cursor::new(Vec::new());
        {
            use std::io::Write;
            let mut zip = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            for (name, body) in [("d3d9.dll", "dll"), ("VR/OpenVR/haloce.vrmanifest", "{}"), ("VR/config.txt", "theirs"), ("../escape.txt", "no")] {
                zip.start_file(name, opts).unwrap();
                zip.write_all(body.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
        }
        let written = install_zip(buf.get_ref(), &dir).unwrap();
        assert_eq!(written, 2);
        assert!(dir.join("VR").join("OpenVR").join("haloce.vrmanifest").is_file());
        assert_eq!(fs::read_to_string(dir.join("VR").join("config.txt")).unwrap(), "mine", "existing settings are kept");
        assert!(!dir.parent().unwrap().join("escape.txt").exists());
        let _ = fs::remove_dir_all(&dir);
    }
    use std::io::Write;

    fn pack(files: &[(&str, &str)]) -> Vec<u8> {
        let mut buf = io::Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            for (name, text) in files {
                zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(text.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
        }
        buf.into_inner()
    }

    #[test]
    fn puts_the_pack_next_to_the_exe_and_keeps_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        fs::create_dir_all(game.join(r"BepInEx\config")).unwrap();
        fs::write(game.join(r"BepInEx\config\BepInEx.cfg"), "mine").unwrap();
        let zip = pack(&[
            ("BepInExPack_Valheim/winhttp.dll", "dll"),
            ("BepInExPack_Valheim/BepInEx/core/BepInEx.dll", "core"),
            ("BepInExPack_Valheim/BepInEx/config/BepInEx.cfg", "default"),
            ("icon.png", "x"),
            ("manifest.json", "{}"),
        ]);
        assert_eq!(install_pack(&zip, game).unwrap(), 2);
        assert!(game.join("winhttp.dll").is_file());
        assert!(game.join(r"BepInEx\core\BepInEx.dll").is_file());
        assert_eq!(fs::read_to_string(game.join(r"BepInEx\config\BepInEx.cfg")).unwrap(), "mine");
        assert!(!game.join("icon.png").exists());
    }

    #[test]
    fn refuses_a_zip_without_a_pack() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(install_pack(&pack(&[("SomeMod/plugin.dll", "x")]), tmp.path()).is_err());
    }

    #[tokio::test]
    #[ignore]
    async fn finds_real_pack_downloads() {
        for p in ["BepInEx/BepInExPack_Silksong", "denikson/BepInExPack_Valheim"] {
            let url = latest_download_url(p).await.unwrap();
            assert!(url.starts_with("https://"), "{url}");
        }
    }
}
