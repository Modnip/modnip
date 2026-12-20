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
