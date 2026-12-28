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
    /// GitHub repo ("Owner/Name") whose latest release has the loader as a .zip, unpacked next to the game's .exe.
    pub github: Option<&'static str>,
}

/// A site the app can search for this game's mods.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Nexus Mods, by the game's domain name in Nexus URLs.
    Nexus(&'static str),
    /// CurseForge, by game id and game version type (WoW Retail is 1 / 517).
    CurseForge { game_id: u32, version_type: u32 },
    /// Thunderstore, by community name.
    Thunderstore(&'static str),
    /// Modrinth, for Minecraft mods. Searches and downloads follow the Minecraft version and loader chosen.
    Modrinth,
    /// BeatSaver, for Beat Saber songs.
    BeatSaver,
}

impl Source {
    pub fn id(&self) -> &'static str {
        match self {
            Source::Nexus(_) => "nexus",
            Source::CurseForge { .. } => "curseforge",
            Source::Thunderstore(_) => "thunderstore",
            Source::Modrinth => "modrinth",
            Source::BeatSaver => "beatsaver",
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
    /// The game's .exe, relative to its folder (or a full path for custom games). Play starts it
    /// directly when the game isn't on Steam or Battle.net.
    pub exe: Option<&'static str>,
    /// Finds the install folder on its own, for games outside Steam and Battle.net.
    pub finder: Option<fn() -> Option<PathBuf>>,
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
        exe: None,
        finder: None,
    },
    Game {
        key: "wow-forever",
        name: "World of Warcraft: Forever",
        steam_appid: None,
        mods_subdir: r"_forever_\Interface\AddOns",
        documents_subdir: None,
        mod_site: "",
        needs_manual_install: true,
        loader: None,
        link_children: true,
        sources: &[Source::CurseForge { game_id: 1, version_type: crate::platforms::CF_FOREVER }],
        battlenet: Some("wowf"),
        exe: None,
        finder: None,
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
            github: None,
        }),
        link_children: false,
        sources: &[Source::Nexus("stardewvalley")],
        battlenet: None,
        exe: None,
        finder: None,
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
        exe: None,
        finder: None,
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
            github: None,
        }),
        link_children: false,
        sources: &[Source::Thunderstore("hollow-knight-silksong"), Source::Nexus("hollowknightsilksong")],
        battlenet: None,
        exe: None,
        finder: None,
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
            github: None,
        }),
        link_children: false,
        sources: &[Source::Thunderstore("valheim"), Source::Nexus("valheim")],
        battlenet: None,
        exe: None,
        finder: None,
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
            github: None,
        }),
        link_children: false,
        sources: &[Source::Nexus("railroader")],
        battlenet: None,
        exe: None,
        finder: None,
    },
    Game {
        key: crate::beatsaver::KEY,
        name: "Beat Saber",
        steam_appid: Some(620980),
        // The game's own folder for custom songs, which works without any mods.
        mods_subdir: r"Beat Saber_Data\CustomLevels",
        documents_subdir: None,
        mod_site: "https://beatsaver.com",
        needs_manual_install: false,
        loader: None,
        link_children: false,
        sources: &[Source::BeatSaver],
        battlenet: None,
        exe: None,
        finder: None,
    },
    Game {
        key: crate::hogwarts::KEY,
        name: "Hogwarts Legacy",
        steam_appid: Some(990080),
        // The game loads .pak files from this folder and the folders in it.
        mods_subdir: r"Phoenix\Content\Paks\~mods",
        documents_subdir: None,
        mod_site: "https://www.nexusmods.com/hogwartslegacy",
        needs_manual_install: false,
        loader: None,
        link_children: false,
        sources: &[Source::Nexus("hogwartslegacy")],
        battlenet: None,
        exe: None,
        finder: None,
    },
    Game {
        key: crate::bg3::KEY,
        name: "Baldur's Gate 3",
        steam_appid: Some(1086940),
        // .pak files in the game's folder under Local AppData, plus its mod list; see bg3.rs.
        mods_subdir: "",
        documents_subdir: None,
        mod_site: "https://www.nexusmods.com/baldursgate3",
        needs_manual_install: false,
        loader: Some(Loader {
            name: "Script Extender",
            file: r"bin\DWrite.dll",
            version_file: r"bin\DWrite.dll",
            url: "https://github.com/Norbyte/bg3se/releases",
            pack: None,
            github: Some("Norbyte/bg3se"),
        }),
        link_children: false,
        sources: &[Source::Nexus("baldursgate3")],
        battlenet: None,
        exe: None,
        finder: None,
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
        exe: None,
        finder: None,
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
        exe: None,
        finder: None,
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
        exe: None,
        finder: None,
    },
    Game {
        key: "halo-ce",
        name: "Halo: Combat Evolved",
        steam_appid: None,
        // HaloCEVR and other Halo PC mods are files next to halo.exe, so the game's own folder.
        mods_subdir: "",
        documents_subdir: None,
        mod_site: "https://github.com/LivingFray/HaloCEVR",
        needs_manual_install: true,
        loader: Some(Loader {
            name: "HaloCEVR",
            file: r"VR\OpenVR\haloce.vrmanifest",
            version_file: "d3d9.dll",
            url: "https://github.com/LivingFray/HaloCEVR/releases",
            pack: None,
            github: Some("LivingFray/HaloCEVR"),
        }),
        link_children: false,
        sources: &[],
        battlenet: None,
        exe: Some("halo.exe"),
        finder: Some(find_halo),
    },
    Game {
        key: "freelancer",
        name: "Freelancer",
        steam_appid: None,
        // Freelancer's mods replace or edit the game's own files; see freelancer.rs. With Freelancer
        // Mod Manager (FLMM) chosen instead, they're linked into its mods folder; see target_for.
        mods_subdir: "",
        documents_subdir: None,
        mod_site: "https://the-starport.com/",
        needs_manual_install: true,
        loader: None,
        link_children: false,
        sources: &[Source::Nexus("freelancer")],
        battlenet: None,
        exe: Some(r"EXE\Freelancer.exe"),
        finder: Some(find_freelancer),
    },
    Game {
        key: crate::minecraft::KEY,
        name: "Minecraft: Java Edition",
        steam_appid: None,
        // Mods are .jar files for one Minecraft version and loader; see minecraft.rs.
        mods_subdir: "mods",
        documents_subdir: None,
        mod_site: "https://modrinth.com/mods",
        needs_manual_install: true,
        loader: None,
        link_children: false,
        sources: &[Source::Modrinth, Source::CurseForge { game_id: crate::platforms::CF_MINECRAFT, version_type: 0 }],
        battlenet: None,
        exe: None,
        finder: Some(crate::minecraft::find_minecraft),
    },
];

/// The 2003 PC edition of Halo records its folder in the registry ("EXE Path").
/// Also looks in the usual install folders.
pub fn find_halo() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        for path in [r"SOFTWARE\WOW6432Node\Microsoft\Microsoft Games\Halo\1", r"SOFTWARE\WOW6432Node\Microsoft\Microsoft Games\Halo",
            r"SOFTWARE\Microsoft\Microsoft Games\Halo\1", r"SOFTWARE\Microsoft\Microsoft Games\Halo"] {
            if let Ok(key) = hklm.open_subkey(path) {
                if let Ok(dir) = key.get_value::<String, _>("EXE Path") {
                    candidates.push(PathBuf::from(dir.trim().trim_matches('"')));
                }
            }
        }
    }
    candidates.push(PathBuf::from(r"C:\Program Files (x86)\Microsoft Games\Halo"));
    candidates.push(PathBuf::from(r"C:\Program Files\Microsoft Games\Halo"));
    candidates.into_iter().find(|dir| dir.join("halo.exe").is_file())
}

/// Freelancer (2003), from the folder its installer recorded, or the usual one.
pub fn find_freelancer() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        for path in [r"SOFTWARE\WOW6432Node\Microsoft\Microsoft Games\Freelancer\1.0", r"SOFTWARE\Microsoft\Microsoft Games\Freelancer\1.0"] {
            if let Ok(key) = hklm.open_subkey(path) {
                if let Ok(dir) = key.get_value::<String, _>("AppPath") {
                    candidates.push(PathBuf::from(dir.trim().trim_matches('"')));
                }
            }
        }
    }
    candidates.push(PathBuf::from(r"C:\Program Files (x86)\Microsoft Games\Freelancer"));
    candidates.push(PathBuf::from(r"C:\Program Files\Microsoft Games\Freelancer"));
    candidates.into_iter().find(|dir| dir.join("EXE").join("Freelancer.exe").is_file())
}

/// Freelancer Mod Manager's mods folder, where it looks for mods to activate.
pub fn find_flmm_mods(freelancer: &Path) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        for path in [r"SOFTWARE\WOW6432Node\Freelancer Mod Manager", r"SOFTWARE\Freelancer Mod Manager"] {
            if let Ok(dir) = hklm.open_subkey(path).and_then(|k| k.get_value::<String, _>("Install_Dir")) {
                candidates.push(PathBuf::from(dir.trim().trim_matches('"')));
            }
        }
    }
    candidates.extend([freelancer.join("FLMM"), freelancer.join("Freelancer Mod Manager")]);
    if let Some(parent) = freelancer.parent() {
        candidates.push(parent.join("Freelancer Mod Manager"));
    }
    for base in [r"C:\Program Files (x86)", r"C:\Program Files"] {
        candidates.push(Path::new(base).join("Freelancer Mod Manager"));
    }
    candidates.into_iter().find(|dir| dir.is_dir()).map(|dir| dir.join("mods"))
}

/// FLModManager.exe, found next to FLMM's mods folder.
pub fn flmm_exe(mods_dir: &Path) -> Option<PathBuf> {
    let exe = mods_dir.parent()?.join("FLModManager.exe");
    exe.is_file().then_some(exe)
}

/// The folder a game loads mods from, or None when it can't be found. For Freelancer that's FLMM's.
pub fn target_for(game: &Game, install_dir: &Path) -> Option<PathBuf> {
    if game.key == "freelancer" {
        return find_flmm_mods(install_dir);
    }
    if crate::bg3::is_bg3(game.key) {
        return crate::bg3::data_dir(install_dir).map(|d| d.join("Mods"));
    }
    Some(mods_target(game, install_dir))
}

/// Mod sites to offer for a game besides its main one and the ones Modnip searches.
fn extra_sites(key: &str) -> &'static [&'static str] {
    match key {
        key if crate::freelancer::is(key) => &["https://www.moddb.com/games/freelancer/mods"],
        _ => &[],
    }
}

/// Games that haven't been tested with real mods yet. The app shows them with a Beta tag.
pub const BETA: &[&str] = &["halo-ce", "freelancer", crate::minecraft::KEY, crate::hogwarts::KEY, crate::bg3::KEY, crate::beatsaver::KEY];

/// The store the game comes from, shown on its page.
pub fn store(game: &Game) -> &'static str {
    if game.steam_appid.is_some() {
        "Steam"
    } else if game.battlenet.is_some() {
        "Battle.net"
    } else if crate::minecraft::is_minecraft(game.key) {
        "Minecraft Launcher"
    } else if game.finder.is_some() {
        // Halo's 2003 PC edition came on disc.
        "Disc"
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
            Source::CurseForge { game_id: crate::platforms::CF_MINECRAFT, .. } => "https://www.curseforge.com/minecraft/search?class=mc-mods".into(),
            Source::CurseForge { .. } => "https://www.curseforge.com/".into(),
            Source::Modrinth => "https://modrinth.com/mods".into(),
            Source::BeatSaver => "https://beatsaver.com".into(),
        });
    }
    for url in extra_sites(game.key) {
        push(url.to_string());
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
        "the-starport.com" => "The Starport",
        "moddb.com" => "ModDB",
        "beatsaver.com" => "BeatSaver",
        other => return other.to_string(),
    }
    .to_string()
}

/// Finds any game, including Windows-only ones that all() leaves out elsewhere, so settings
/// and backups that mention them still load.
pub fn by_key(key: &str) -> Option<&'static Game> {
    GAMES.iter().chain(CUSTOM.read().unwrap().iter().copied()).find(|g| g.key == key)
}

/// Games added by hand. Kept for the life of the app; replaced when the list changes.
static CUSTOM: std::sync::RwLock<Vec<&'static Game>> = std::sync::RwLock::new(Vec::new());

/// Built-in games followed by the ones added by hand.
/// Games that only run on Windows (Battle.net, disc games from 2003).
pub const WINDOWS_ONLY: [&str; 4] = ["wow-retail", "wow-forever", "halo-ce", "freelancer"];

pub fn all() -> Vec<&'static Game> {
    GAMES.iter().filter(|g| cfg!(windows) || !WINDOWS_ONLY.contains(&g.key)).chain(CUSTOM.read().unwrap().iter().copied()).collect()
}

/// Turn the saved custom games into game definitions. The few bytes each takes are
/// kept for the rest of the session, which is fine for a handful of games.
pub fn set_custom(list: &[crate::state::CustomGame]) {
    fn keep(s: &str) -> &'static str {
        Box::leak(s.to_string().into_boxed_str())
    }
    let games = list
        .iter()
        .map(|c| -> &'static Game {
            let base = crate::freelancer::is_copy(&c.key).then(|| by_key(crate::freelancer::KEY)).flatten();
            Box::leak(Box::new(Game {
                key: keep(&c.key),
                name: keep(&c.name),
                steam_appid: None,
                // A full path: joining it to the install folder gives the path itself.
                mods_subdir: keep(&c.mods_dir),
                documents_subdir: None,
                mod_site: base.map_or("", |g| g.mod_site),
                needs_manual_install: true,
                loader: None,
                link_children: c.link_children,
                sources: base.map_or(&[], |g| g.sources),
                battlenet: None,
                exe: (!c.exe.is_empty()).then(|| keep(&c.exe)),
                finder: None,
            }))
        })
        .collect();
    *CUSTOM.write().unwrap() = games;
}

pub fn is_custom(key: &str) -> bool {
    key.starts_with("custom-")
}

/// A key for a new custom game, unique among the ones given.
pub fn custom_key(name: &str, taken: &[String]) -> String {
    let slug: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let slug = slug.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    let base = format!("custom-{}", if slug.is_empty() { "game" } else { &slug });
    let mut key = base.clone();
    let mut n = 2;
    while taken.contains(&key) || GAMES.iter().any(|g| g.key == key) {
        key = format!("{base}-{n}");
        n += 1;
    }
    key
}

/// On Linux, a Windows game run through Proton keeps "Documents" inside its own prefix:
/// steamapps/compatdata/<appid>/pfx/drive_c/users/steamuser/Documents.
fn proton_documents(game: &Game, install_dir: &Path) -> Option<PathBuf> {
    if cfg!(windows) {
        return None;
    }
    let steamapps = install_dir.parent()?.parent()?;
    let docs = steamapps.join("compatdata").join(game.steam_appid?.to_string())
        .join("pfx/drive_c/users/steamuser/Documents");
    docs.is_dir().then_some(docs)
}

/// Whether a loader's main file is there. Native Linux builds drop the ".exe"
/// (SMAPI installs "StardewModdingAPI" next to the game).
/// Joins a path written Windows-style (r"BepInEx\core") onto a folder. On Linux a backslash is
/// an ordinary character in a file name, so each part is joined separately.
pub fn rel(dir: &Path, path: &str) -> PathBuf {
    // A full path (a custom game's own mods folder) is used as it is.
    if Path::new(path).is_absolute() || path.starts_with('/') {
        return PathBuf::from(path);
    }
    path.split(['\\', '/']).filter(|p| !p.is_empty()).fold(dir.to_path_buf(), |p, part| p.join(part))
}

pub fn loader_present(dir: &Path, file: &str) -> bool {
    rel(dir, file).exists() || (!cfg!(windows) && file.ends_with(".exe") && rel(dir, &file[..file.len() - 4]).exists())
}

/// Folder the enabled mods are linked into.
pub fn mods_target(game: &Game, install_dir: &Path) -> PathBuf {
    if let Some(sub) = game.documents_subdir {
        let docs = proton_documents(game, install_dir).unwrap_or_else(|| {
            dirs::document_dir().unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join("Documents"))
        });
        return sub.split('\\').fold(docs, |p, part| p.join(part));
    }
    if game.mods_subdir.is_empty() {
        install_dir.to_path_buf()
    } else {
        rel(install_dir, game.mods_subdir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_loaders_written_with_backslashes_on_every_system() {
        let dir = std::env::temp_dir().join(format!("modnip-rel-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("BepInEx").join("core")).unwrap();
        assert!(loader_present(&dir, r"BepInEx\core"));
        assert_eq!(rel(&dir, r"BepInEx\plugins"), dir.join("BepInEx").join("plugins"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn makes_custom_games() {
        assert_eq!(custom_key("Halo: Custom Edition!", &[]), "custom-halo-custom-edition");
        assert_eq!(custom_key("Halo", &["custom-halo".into()]), "custom-halo-2");
        assert_eq!(custom_key("???", &[]), "custom-game");
        set_custom(&[crate::state::CustomGame {
            key: "custom-test-game".into(),
            name: "Test Game".into(),
            install_dir: r"C:\Games\Test".into(),
            mods_dir: r"D:\TestMods".into(),
            exe: String::new(),
            link_children: false,
        }, crate::state::CustomGame { key: "custom-freelancer--test".into(), name: "Freelancer Test".into(), ..Default::default() }]);
        let copy = by_key("custom-freelancer--test").unwrap();
        assert_eq!(mod_sites(copy), mod_sites(by_key("freelancer").unwrap()), "a copy gets Freelancer's mod sites");
        let game = by_key("custom-test-game").unwrap();
        assert_eq!(game.name, "Test Game");
        #[cfg(windows)]
        assert_eq!(mods_target(game, Path::new(r"C:\Games\Test")), PathBuf::from(r"D:\TestMods"), "a full mods path wins");
        assert_eq!(store(game), "Other");
        assert!(by_key("stardew").is_some(), "built-in games are still there");
    }

    #[test]
    fn lists_each_mod_site_once() {
        let silksong = mod_sites(by_key("silksong").unwrap());
        let names: Vec<&str> = silksong.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Thunderstore", "Nexus Mods"]);
        let stardew = mod_sites(by_key("stardew").unwrap());
        assert_eq!(stardew.len(), 1, "main site and Nexus are the same page");
        assert_eq!(mod_sites(by_key("wow-forever").unwrap()).len(), 1);
        let freelancer: Vec<_> = mod_sites(by_key("freelancer").unwrap()).into_iter().map(|(n, _)| n).collect();
        assert_eq!(freelancer, ["The Starport", "Nexus Mods", "ModDB"]);
        assert_eq!(mod_sites(by_key("beat-saber").unwrap()), [("BeatSaver".to_string(), "https://beatsaver.com".to_string())]);
        // Without Freelancer Mod Manager there's no FLMM folder to link mods into.
        let tmp = tempfile::tempdir().unwrap();
        let fl = tmp.path().join("Freelancer");
        std::fs::create_dir_all(&fl).unwrap();
        if find_flmm_mods(&fl).is_none() {
            assert!(target_for(by_key("freelancer").unwrap(), &fl).is_none());
        }
        std::fs::create_dir_all(tmp.path().join("Freelancer Mod Manager")).unwrap();
        // A registered FLMM install wins; otherwise the folder next to Freelancer is used.
        let found = target_for(by_key("freelancer").unwrap(), &fl).unwrap();
        assert!(found.ends_with(Path::new("Freelancer Mod Manager").join("mods")), "{found:?}");
    }
}
