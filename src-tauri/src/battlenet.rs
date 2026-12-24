//! Find games installed through Battle.net. World of Warcraft keeps every version in
//! one folder (like C:\Program Files (x86)\World of Warcraft), with a subfolder per
//! version: _retail_ for the live game and _forever_ for WoW Forever.

use std::path::{Path, PathBuf};

/// The version's subfolder inside the WoW folder, from its Battle.net product code.
pub fn wow_flavor_dir(product: &str) -> Option<&'static str> {
    match product {
        "wow" => Some("_retail_"),
        "wowf" => Some("_forever_"),
        _ => None,
    }
}

/// Likely WoW folders, most reliable first.
fn wow_root_candidates() -> Vec<PathBuf> {
    let mut found = Vec::new();
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_LOCAL_MACHINE;
        for path in [
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\World of Warcraft",
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\World of Warcraft",
        ] {
            if let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(path) {
                if let Ok(dir) = key.get_value::<String, _>("InstallLocation") {
                    found.push(PathBuf::from(dir));
                }
            }
        }
        // Battle.net's own list of installed games.
        let aggregate = PathBuf::from(std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into()))
            .join(r"Battle.net\Agent\aggregate.json");
        found.extend(roots_from_aggregate(&std::fs::read_to_string(aggregate).unwrap_or_default()));
        for var in ["ProgramFiles(x86)", "ProgramFiles"] {
            if let Ok(base) = std::env::var(var) {
                found.push(PathBuf::from(base).join("World of Warcraft"));
            }
        }
    }
    found
}

/// WoW folders named in Battle.net's aggregate.json (the folder holding each game's launcher).
fn roots_from_aggregate(text: &str) -> Vec<PathBuf> {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(text) else { return Vec::new() };
    json["installed"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|g| g["product_id"].as_str().is_some_and(|p| p.starts_with("wow")))
        .filter_map(|g| Path::new(g["icon_path"].as_str()?).parent().map(Path::to_path_buf))
        .collect()
}

/// The WoW folder that holds this version, if it's installed.
pub fn find_wow(product: &str) -> Option<PathBuf> {
    let flavor = wow_flavor_dir(product)?;
    find_in(&wow_root_candidates(), flavor)
}

fn find_in(candidates: &[PathBuf], flavor: &str) -> Option<PathBuf> {
    candidates.iter().find(|root| root.join(flavor).join("Wow.exe").is_file()).cloned()
}

/// The link that starts the game through Battle.net, so it signs in as usual.
pub fn launch_uri(product: &str) -> String {
    format!("battlenet://game/{product}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_only_installed_versions() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("World of Warcraft");
        std::fs::create_dir_all(root.join("_retail_")).unwrap();
        std::fs::write(root.join("_retail_").join("Wow.exe"), b"").unwrap();
        let candidates = vec![tmp.path().join("missing"), root.clone()];
        assert_eq!(find_in(&candidates, "_retail_"), Some(root));
        assert_eq!(find_in(&candidates, "_forever_"), None);
    }

    #[test]
    fn reads_battlenet_install_list() {
        let text = r#"{"installed":[{"product_id":"wow","icon_path":"D:/Games/World of Warcraft/World of Warcraft Launcher.exe"},
            {"product_id":"d4","icon_path":"D:/Games/Diablo IV/Diablo IV Launcher.exe"}]}"#;
        assert_eq!(roots_from_aggregate(text), vec![PathBuf::from("D:/Games/World of Warcraft")]);
        assert!(roots_from_aggregate("not json").is_empty());
    }
}
