//! Find Steam, its library folders, and installed games.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::vdf::{self, Value};

#[allow(dead_code)] // name is handy when debugging detection
pub struct Installed {
    pub name: String,
    pub install_dir: PathBuf,
}

/// Likely Steam install folders, most specific first.
fn steam_root_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Valve\Steam") {
            if let Ok(path) = key.get_value::<String, _>("SteamPath") {
                candidates.push(PathBuf::from(path));
            }
        }
        for var in ["ProgramFiles(x86)", "ProgramFiles"] {
            if let Ok(base) = std::env::var(var) {
                candidates.push(PathBuf::from(base).join("Steam"));
            }
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(home) = dirs::home_dir() {
            candidates.push(home.join(".steam/steam"));
            candidates.push(home.join(".local/share/Steam"));
        }
    }
    candidates.into_iter().filter(|c| c.exists()).collect()
}

/// All Steam library folders (the main one plus any extra drives).
pub fn library_folders(steam_root: &Path) -> Vec<PathBuf> {
    let mut libraries = vec![steam_root.to_path_buf()];
    let vdf_file = steam_root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(text) = fs::read_to_string(&vdf_file) {
        let data = vdf::parse(&text);
        if let Some(folders) = data.get("libraryfolders").and_then(Value::as_map) {
            for entry in folders.values() {
                if let Some(path) = entry.get("path").and_then(Value::as_str) {
                    libraries.push(PathBuf::from(path));
                }
            }
        }
    }
    let mut unique: Vec<PathBuf> = Vec::new();
    for lib in libraries {
        let same = |u: &PathBuf| u.to_string_lossy().eq_ignore_ascii_case(&lib.to_string_lossy());
        if !unique.iter().any(same) && lib.join("steamapps").exists() {
            unique.push(lib);
        }
    }
    unique
}

/// Map Steam app id -> installed game, for every library given.
pub fn installed_games(libraries: &[PathBuf]) -> HashMap<u32, Installed> {
    let mut found = HashMap::new();
    for lib in libraries {
        let steamapps = lib.join("steamapps");
        let Ok(entries) = fs::read_dir(&steamapps) else { continue };
        for entry in entries.flatten() {
            let file_name = entry.file_name().to_string_lossy().to_string();
            if !(file_name.starts_with("appmanifest_") && file_name.ends_with(".acf")) {
                continue;
            }
            let Ok(text) = fs::read_to_string(entry.path()) else { continue };
            let data = vdf::parse(&text);
            let Some(state) = data.get("AppState") else { continue };
            let Some(appid) = state.get("appid").and_then(Value::as_str).and_then(|s| s.parse::<u32>().ok()) else {
                continue;
            };
            let Some(installdir) = state.get("installdir").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
                continue;
            };
            let name = state.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
            found.insert(appid, Installed { name, install_dir: steamapps.join("common").join(installdir) });
        }
    }
    found
}

/// Scan every Steam library on this PC.
pub fn find_installed() -> HashMap<u32, Installed> {
    for root in steam_root_candidates() {
        let libs = library_folders(&root);
        if !libs.is_empty() {
            return installed_games(&libs);
        }
    }
    HashMap::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_installed_game_in_fake_library() {
        let tmp = tempfile::tempdir().unwrap();
        let steamapps = tmp.path().join("steamapps");
        fs::create_dir(&steamapps).unwrap();
        fs::write(
            steamapps.join("appmanifest_413150.acf"),
            r#""AppState" { "appid" "413150" "name" "Stardew Valley" "installdir" "Stardew Valley" }"#,
        )
        .unwrap();
        let found = installed_games(&[tmp.path().to_path_buf()]);
        let game = found.get(&413150).expect("Stardew found");
        assert_eq!(game.name, "Stardew Valley");
        assert_eq!(game.install_dir, steamapps.join("common").join("Stardew Valley"));
    }
}
