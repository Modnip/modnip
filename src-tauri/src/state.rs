//! Saved settings: where mods are kept, manual install paths, enabled mods, presets.
//!
//! Everything lives in the app's own data folder, %APPDATA%\app.modnip,
//! so the uninstaller's "Delete the application data" box removes it.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const APP_ID: &str = "app.modnip";

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preset {
    pub name: String,
    pub mods: Vec<String>,
    /// Minecraft: the version and loader it's for ("1.21.4-fabric"); empty for other games.
    pub target: String,
    /// When it was last saved (seconds since 1970), so the newest copy wins when syncing.
    pub updated: u64,
    /// The creator it came from, for a creator loadout from the shared list. It keeps the
    /// creator's name: only its mods can be changed.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub creator: String,
    /// Added from a loadout link or file someone shared.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shared: bool,
    /// What it's for, in a sentence or two. Shown with the loadout and sent when it's shared.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// For a shared loadout: the display name of who shared it, if they set one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
    /// Made for a mod session: it goes when you leave, and isn't backed up.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub session: bool,
    /// Their public profile on modnip.app, if it was on: the name in modnip.app/u/<name>.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by_profile: String,
    /// Your own icon for it, as a PNG data URL; empty for the game's icon. Backed up with the
    /// loadout, but not sent when it's shared.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
}

/// How a loadout's icon starts. Anything else (from an edited backup folder, say) isn't shown.
pub const ICON_PREFIX: &str = "data:image/png;base64,";

/// Where an installed mod came from, so the app can tell which version you have.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Origin {
    /// nexus, curseforge or thunderstore.
    pub source: String,
    /// The site's id for it: a mod id, "modId:fileId", or Thunderstore's "Owner-Name".
    pub id: String,
    pub version: String,
    /// The site's id for the exact file, when known and not part of `id`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub file: String,
    /// Minecraft: the version of the mod kept for each Minecraft version and loader ("1.21.4-fabric").
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub versions: BTreeMap<String, String>,
    /// Minecraft: where it's needed ("client", "server", "both" or "either"), from Modrinth.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub side: String,
    /// Minecraft: what it is: "" or "mod", "resourcepack", "shader" or "datapack". Says which folder its files go in.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kind: String,
    /// Minecraft data packs: the world (folder in saves) it's for.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub world: String,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GameState {
    pub enabled: Vec<String>,
    /// Names of the links this app made in the game's mods folder.
    pub links: Vec<String>,
    /// Folder the links above live in, so they can be removed without detecting the game.
    pub linked_dir: String,
    /// Only used for manual installs, like WoW.
    pub install_dir: String,
    /// Where this game's mods are kept, if not the default.
    pub mods_dir: String,
    pub presets: Vec<Preset>,
    pub active_preset: String,
    /// Mods installed from a mod site, by folder name.
    pub origins: BTreeMap<String, Origin>,
    /// Version of the loader Modnip installed, for loaders whose files carry no version (HaloCEVR),
    /// and the size of its version file then, so a loader replaced by hand isn't mislabelled.
    pub loader_version: String,
    pub loader_size: u64,
    /// The folder the game loads mods from, when chosen by hand instead of found.
    pub mods_target: String,
    /// Update this game's mods by themselves when a new version is out (off unless chosen).
    pub auto_update: bool,
    /// Minecraft: the version and loader mods are chosen for ("1.21.4-fabric").
    pub mc_target: String,
    /// Files Modnip put in the mods folder as files rather than links (Minecraft on Windows),
    /// with each one's size and modified time, so only files still as Modnip left them are removed.
    pub placed: BTreeMap<String, String>,
    /// Mods removed here since a backup folder was chosen. A copy that's still in the backup folder
    /// doesn't come back at the next sync, unless it's brought back in Import.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    /// Baldur's Gate 3: ids of the mods Modnip added to the game's own mod list (see bg3.rs).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub listed: Vec<String>,
    /// Minecraft: what's on in each other folder it's played from (see mcinstances.rs), by folder;
    /// "" is the launcher's own .minecraft. The one in use is in the fields above.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub mc_places: BTreeMap<String, McPlace>,
    /// Freelancer: its mods go through Freelancer Mod Manager instead of straight into the game.
    /// None until its mods are first used here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flmm: Option<bool>,
    /// Freelancer: what's chosen in each mod's options, by mod: option to item.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub mod_options: BTreeMap<String, BTreeMap<i64, i64>>,
    /// Artwork chosen for this game ("icon", "hero", "logo"), instead of the usual pictures.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub art: crate::artwork::Picks,
}

/// The mods that are on in one Minecraft folder, and the files Modnip put there.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct McPlace {
    pub enabled: Vec<String>,
    pub links: Vec<String>,
    pub placed: BTreeMap<String, String>,
    pub linked_dir: String,
    pub mc_target: String,
    pub active_preset: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// Default folder for mods; each game gets a subfolder.
    pub central_root: String,
    /// The first-run welcome has been completed.
    pub setup_done: bool,
    /// Games left out of the sidebar.
    pub hidden_games: Vec<String>,
    /// Backup folder that mods, presets and artwork are copied to and from. Empty = none.
    pub sync_dir: String,
    /// When the last sync finished (seconds since 1970).
    pub last_sync: u64,
    pub games: BTreeMap<String, GameState>,
    /// Games added by hand from Add a game.
    pub custom_games: Vec<CustomGame>,
    /// Closing the window keeps Modnip running in the system tray.
    pub close_to_tray: bool,
    /// The service the browser extension talks to is turned off.
    pub extension_off: bool,
    /// Settings → Profile: the name shown as Curated by on your loadouts, and sent with ones you share.
    pub display_name: String,
    /// Settings → Profile: one line about you, shown on your profile card.
    pub profile_bio: String,
    /// How many loadout links you've made with Share, for the profile card.
    pub shares_made: u32,
    /// Signed in with Discord: who as (the session itself is kept with the API keys).
    pub discord: Option<crate::account::Account>,
    /// Settings → Profile: the sidebar profile card, turned on by hand. It also shows whenever
    /// you're signed in with Discord, unless `profile_card_hidden`.
    pub profile_card: bool,
    /// The profile card was turned off by hand.
    pub profile_card_hidden: bool,
    /// The mod session you're in, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<crate::session::Current>,
}

/// A game added by hand: its folder, where its mods go, and optionally its .exe.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CustomGame {
    /// "custom-" followed by a short name made from the game's name.
    pub key: String,
    pub name: String,
    pub install_dir: String,
    /// Full path of the folder mods are linked into.
    pub mods_dir: String,
    /// Full path of the game's .exe, for Play. Empty = no Play button.
    pub exe: String,
    /// Link each folder inside a mod instead of the mod itself (like WoW addons).
    pub link_children: bool,
}

impl Default for State {
    fn default() -> Self {
        State { central_root: default_mods_root().to_string_lossy().into(), setup_done: false, hidden_games: Vec::new(), sync_dir: String::new(), last_sync: 0, games: BTreeMap::new(), custom_games: Vec::new(), close_to_tray: false, extension_off: false, display_name: String::new(), profile_bio: String::new(), shares_made: 0, discord: None, profile_card: false, profile_card_hidden: false, session: None }
    }
}

impl State {
    pub fn game(&mut self, key: &str) -> &mut GameState {
        self.games.entry(key.to_string()).or_default()
    }

    pub fn game_ref(&self, key: &str) -> Option<&GameState> {
        self.games.get(key)
    }

    pub fn default_dir(&self, key: &str) -> PathBuf {
        PathBuf::from(&self.central_root).join(key)
    }

    /// Folder this game's mods are kept in.
    pub fn central_dir(&self, key: &str) -> PathBuf {
        match self.game_ref(key).map(|g| g.mods_dir.as_str()) {
            Some(dir) if !dir.is_empty() => PathBuf::from(dir),
            _ => self.default_dir(key),
        }
    }
}

/// %APPDATA%\app.modnip
pub fn app_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_default().join(APP_ID)
}

pub fn default_mods_root() -> PathBuf {
    app_dir().join("mods")
}

pub fn default_path() -> PathBuf {
    app_dir().join("state.json")
}

/// Where the Python version and 0.2.0 kept the state file.
pub fn legacy_path() -> PathBuf {
    dirs::config_dir().unwrap_or_default().join("ModManager").join("state.json")
}

pub fn load(path: &Path) -> State {
    fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

/// Load state, moving it from the old location first if that's where it is.
pub fn load_or_migrate(path: &Path, legacy: &Path) -> State {
    if !path.exists() && legacy.exists() {
        let mut state = load(legacy);
        // Someone who used the old version already chose where mods live.
        state.setup_done = true;
        if save(&state, path).is_ok() {
            let _ = fs::remove_file(legacy);
            if let Some(dir) = legacy.parent() {
                let _ = fs::remove_dir(dir); // only succeeds if empty
            }
        }
        return state;
    }
    load(path)
}

pub fn save(state: &State, path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    // Write to a temp file first so a crash can't leave a half-written state file.
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(state)?)?;
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_python_version_state() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("state.json");
        fs::write(
            &path,
            r#"{"central_root": "C:\\Users\\Player\\ModManager", "games": {"stardew": {"enabled": ["A"], "links": ["A"], "install_dir": ""}}}"#,
        )
        .unwrap();
        let state = load(&path);
        assert_eq!(state.games["stardew"].enabled, vec!["A"]);
        save(&state, &path).unwrap();
        assert_eq!(load(&path).games["stardew"].links, vec!["A"]);
    }

    #[test]
    fn migrates_from_legacy_location_and_removes_it() {
        let tmp = tempfile::tempdir().unwrap();
        let legacy = tmp.path().join("ModManager/state.json");
        fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        fs::write(&legacy, r#"{"central_root": "C:\\Mods", "games": {"stardew": {"enabled": ["A"]}}}"#).unwrap();
        let path = tmp.path().join("app.modnip/state.json");

        let state = load_or_migrate(&path, &legacy);
        assert_eq!(state.central_root, r"C:\Mods");
        assert!(state.setup_done);
        assert!(path.exists());
        assert!(!legacy.exists());
        assert!(!legacy.parent().unwrap().exists(), "empty old folder is removed too");
    }

    #[test]
    #[cfg(windows)]
    fn per_game_mods_folder_overrides_default() {
        let mut state = State { central_root: r"C:\Mods".into(), ..State::default() };
        assert_eq!(state.central_dir("stardew"), PathBuf::from(r"C:\Mods\stardew"));
        state.game("stardew").mods_dir = r"D:\StardewMods".into();
        assert_eq!(state.central_dir("stardew"), PathBuf::from(r"D:\StardewMods"));
    }
}
