//! Game definitions.
//!
//! Paths marked VERIFY are a best understanding of where each game looks for
//! mods. Check them against the game's own mod documentation.

use std::path::{Path, PathBuf};

pub struct Loader {
    /// Display name, like "SMAPI".
    pub name: &'static str,
    /// File or folder that must exist in the install folder for the loader to count as installed.
    pub file: &'static str,
    /// File whose version number is shown.
    pub version_file: &'static str,
    /// Where to get it.
    pub url: &'static str,
    /// Thunderstore package ("Owner/Name") the app can install it from, if any.
    pub pack: Option<&'static str>,
}

/// A site the app can search for this game's mods.
#[derive(Clone, Copy)]
pub enum Source {
    /// Nexus Mods, by the game's domain name in Nexus URLs.
    Nexus(&'static str),
    /// CurseForge, by game id and game version type (WoW Retail is 1 / 517).
    CurseForge { game_id: u32, version_type: u32 },
    /// Thunderstore, by community name.
    Thunderstore(&'static str),
}

impl Source {
    pub fn id(&self) -> &'static str {
        match self {
            Source::Nexus(_) => "nexus",
            Source::CurseForge { .. } => "curseforge",
            Source::Thunderstore(_) => "thunderstore",
        }
    }
}

pub struct Game {
    pub key: &'static str,
    pub name: &'static str,
    pub steam_appid: Option<u32>,
    /// Where mods are linked to, relative to the install folder ("" = the install folder).
    pub mods_subdir: &'static str,
    /// If set, mods go under the user's Documents folder instead of the install.
    pub documents_subdir: Option<&'static str>,
    /// Where to send the user to find mods.
    pub mod_site: &'static str,
    /// Games that aren't on Steam (like WoW) need their folder chosen by hand.
    pub needs_manual_install: bool,
    pub loader: Option<Loader>,
    /// Link each folder inside a mod, not the mod itself. WoW needs this: an addon
    /// download often holds several addon folders, and each must sit directly in AddOns.
    pub link_children: bool,
    pub sources: &'static [Source],
    /// Battle.net product code ("wow", "wowf"). The game is found and started through Battle.net.
    pub battlenet: Option<&'static str>,
}

pub const GAMES: &[Game] = &[
    Game {
        key: "wow-retail",
        name: "World of Warcraft",
        steam_appid: None,
        mods_subdir: r"_retail_\Interface\AddOns",
        documents_subdir: None,
        mod_site: "https://www.curseforge.com/wow/addons",
        needs_manual_install: true,
        loader: None,
        link_children: true,
        sources: &[Source::CurseForge { game_id: 1, version_type: 517 }],
        battlenet: Some("wow"),
    },
    Game {
        key: "wow-forever",
        name: "World of Warcraft Forever",
        steam_appid: None,
        mods_subdir: r"_forever_\Interface\AddOns",
        documents_subdir: None,
        mod_site: "",
        needs_manual_install: true,
        loader: None,
        link_children: true,
        sources: &[],
        battlenet: Some("wowf"),
    },
    Game {
        key: "stardew",
        name: "Stardew Valley",
        steam_appid: Some(413150),
        mods_subdir: "Mods", // SMAPI's mods folder
        documents_subdir: None,
        mod_site: "https://www.nexusmods.com/stardewvalley",
        needs_manual_install: false,
        loader: Some(Loader {
            name: "SMAPI",
            file: "StardewModdingAPI.exe",
            version_file: "StardewModdingAPI.dll",
            url: "https://smapi.io",
            pack: None,
        }),
        link_children: false,
        sources: &[Source::Nexus("stardewvalley")],
        battlenet: None,
    },
    Game {
        key: "hollow-knight",
        name: "Hollow Knight",
        steam_appid: Some(367520),
        mods_subdir: r"hollow_knight_Data\Managed\Mods", // VERIFY
        documents_subdir: None,
        mod_site: "https://www.nexusmods.com/hollowknight",
        needs_manual_install: false,
        loader: None,
        link_children: false,
        sources: &[Source::Nexus("hollowknight")],
        battlenet: None,
    },
    Game {
        key: "silksong",
        name: "Hollow Knight: Silksong",
        steam_appid: Some(1030300),
        mods_subdir: r"BepInEx\plugins",
        documents_subdir: None,
        mod_site: "https://thunderstore.io/c/hollow-knight-silksong/",
        needs_manual_install: false,
        loader: Some(Loader {
            name: "BepInEx",
            file: r"BepInEx\core",
            version_file: r"BepInEx\core\BepInEx.dll",
            url: "https://thunderstore.io/c/hollow-knight-silksong/p/BepInEx/BepInExPack_Silksong/",
            pack: Some("BepInEx/BepInExPack_Silksong"),
        }),
        link_children: false,
        sources: &[Source::Thunderstore("hollow-knight-silksong"), Source::Nexus("hollowknightsilksong")],
        battlenet: None,
    },
    Game {
        key: "valheim",
        name: "Valheim",
        steam_appid: Some(892970),
        mods_subdir: r"BepInEx\plugins",
        documents_subdir: None,
        mod_site: "https://thunderstore.io/c/valheim/",
        needs_manual_install: false,
        loader: Some(Loader {
            name: "BepInEx",
            file: r"BepInEx\core",
            version_file: r"BepInEx\core\BepInEx.dll",
            url: "https://thunderstore.io/c/valheim/p/denikson/BepInExPack_Valheim/",
            pack: Some("denikson/BepInExPack_Valheim"),
        }),
        link_children: false,
        sources: &[Source::Thunderstore("valheim"), Source::Nexus("valheim")],
        battlenet: None,
    },
    Game {
        key: "railroader",
        name: "Railroader",
        steam_appid: Some(1683150),
        mods_subdir: "Mods", // Unity Mod Manager's mods folder
        documents_subdir: None,
        mod_site: "https://www.nexusmods.com/railroader",
        needs_manual_install: false,
        loader: Some(Loader {
            name: "Unity Mod Manager",
            file: r"Railroader_Data\Managed\UnityModManager",
            version_file: r"Railroader_Data\Managed\UnityModManager\UnityModManager.dll",
            url: "https://www.nexusmods.com/site/mods/21",
            pack: None,
        }),
        link_children: false,
        sources: &[Source::Nexus("railroader")],
        battlenet: None,
    },
    Game {
        key: "fs22",
        name: "Farming Simulator 22",
        steam_appid: Some(1248130),
        mods_subdir: "",
        documents_subdir: Some(r"My Games\FarmingSimulator2022\mods"), // VERIFY
        mod_site: "https://www.farming-simulator.com/mods.php?title=fs2022",
        needs_manual_install: false,
        loader: None,
        link_children: false,
        sources: &[Source::Nexus("farmingsimulator22")],
        battlenet: None,
    },
    Game {
        key: "msfs2020",
        name: "Flight Simulator 2020",
        steam_appid: Some(1250410),
        mods_subdir: "Community", // VERIFY
        documents_subdir: None,
        mod_site: "https://flightsim.to",
        needs_manual_install: false,
        loader: None,
        link_children: false,
        sources: &[Source::Nexus("microsoftflightsimulator")],
        battlenet: None,
    },
    Game {
        key: "msfs2024",
        name: "Flight Simulator 2024",
        steam_appid: Some(2537590),
        mods_subdir: "Community", // VERIFY
        documents_subdir: None,
        mod_site: "https://flightsim.to",
        needs_manual_install: false,
        loader: None,
        link_children: false,
        sources: &[Source::Nexus("microsoftflightsimulator2024")],
        battlenet: None,
    },
];

/// Games that haven't been tested with real mods yet. The app shows them with a Beta tag.
pub const BETA: &[&str] = &[];

/// The store the game comes from, shown on its page.
pub fn store(game: &Game) -> &'static str {
    if game.steam_appid.is_some() {
        "Steam"
    } else if game.battlenet.is_some() {
        "Battle.net"
    } else {
        "Other"
    }
}

/// Every website with mods for this game, as (name, address): the main mod site first,
/// then each site the app can search, without repeats.
pub fn mod_sites(game: &Game) -> Vec<(String, String)> {
    let mut sites: Vec<(String, String)> = Vec::new();
    let mut push = |url: String| {
        if !url.is_empty() && !sites.iter().any(|(_, u)| u.trim_end_matches('/') == url.trim_end_matches('/')) {
            sites.push((site_name(&url), url));
        }
    };
    push(game.mod_site.to_string());
    for source in game.sources {
        push(match source {
            Source::Nexus(domain) => format!("https://www.nexusmods.com/{domain}"),
            Source::Thunderstore(community) => format!("https://thunderstore.io/c/{community}/"),
            Source::CurseForge { game_id: 1, .. } => "https://www.curseforge.com/wow/addons".into(),
            Source::CurseForge { .. } => "https://www.curseforge.com/".into(),
        });
    }
    sites
}

fn site_name(url: &str) -> String {
    let host = url.split("//").nth(1).unwrap_or(url).split('/').next().unwrap_or("").trim_start_matches("www.");
    match host {
        "nexusmods.com" => "Nexus Mods",
        "curseforge.com" => "CurseForge",
        "thunderstore.io" => "Thunderstore",
        "farming-simulator.com" => "Farming Simulator ModHub",
        "flightsim.to" => "Flightsim.to",
        other => return other.to_string(),
    }
    .to_string()
}

pub fn by_key(key: &str) -> Option<&'static Game> {
    GAMES.iter().find(|g| g.key == key)
}

/// Folder the enabled mods are linked into.
pub fn mods_target(game: &Game, install_dir: &Path) -> PathBuf {
    if let Some(sub) = game.documents_subdir {
        let docs = dirs::document_dir().unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join("Documents"));
        return docs.join(sub);
    }
    if game.mods_subdir.is_empty() {
        install_dir.to_path_buf()
    } else {
        install_dir.join(game.mods_subdir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_each_mod_site_once() {
        let silksong = mod_sites(by_key("silksong").unwrap());
        let names: Vec<&str> = silksong.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Thunderstore", "Nexus Mods"]);
        let stardew = mod_sites(by_key("stardew").unwrap());
        assert_eq!(stardew.len(), 1, "main site and Nexus are the same page");
        assert!(mod_sites(by_key("wow-forever").unwrap()).is_empty());
    }
}
