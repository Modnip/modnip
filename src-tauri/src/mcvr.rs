//! Minecraft in VR with Vivecraft: a checklist of what it needs, and starting the game in VR or
//! on the monitor.
//!
//! Vivecraft is an ordinary mod, installed from Modrinth like any other. It includes everything
//! else it needs, works with all four loaders, and runs through SteamVR. The same file plays on
//! the monitor too: whether the game starts in VR is a setting in its own settings file.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};

use crate::halo::Step;
use crate::minecraft::{self, Target};

/// Vivecraft on Modrinth.
pub const VIVECRAFT: &str = "wGoQDPN5";

const SETTINGS: &str = "config/vivecraft-client-config.json";

type Support = BTreeSet<(String, String)>;

/// The Minecraft versions and loaders Vivecraft has files for (kept for an hour).
pub async fn support() -> Result<Support, String> {
    static CACHE: Mutex<Option<(Instant, Support)>> = Mutex::new(None);
    if let Some((when, set)) = CACHE.lock().unwrap().as_ref() {
        if when.elapsed() < Duration::from_secs(3600) {
            return Ok(set.clone());
        }
    }
    let set = crate::platforms::mc_support("modrinth", VIVECRAFT, None).await?;
    *CACHE.lock().unwrap() = Some((Instant::now(), set.clone()));
    Ok(set)
}

/// The version to play in VR when the chosen one has no Vivecraft: the newest for the same
/// loader, or for Fabric when that loader has none.
pub fn newest(support: &Support, loader: &str) -> Option<Target> {
    let best = |l: &str| support.iter().filter(|(_, x)| x == l).max_by_key(|(v, _)| crate::version_key(v)).and_then(|(v, l)| Target::new(v, l));
    best(loader).or_else(|| best("fabric"))
}

/// The mod file in the game's mods folder that starts with `name`, whoever put it there.
fn jar_in(mods: &Path, name: &str) -> Option<String> {
    fs::read_dir(mods).ok()?.flatten().map(|e| e.file_name().to_string_lossy().to_string()).find(|f| {
        let f = f.to_lowercase();
        // "vivecraft-1.21.4-…", but not add-ons like "sodium-extra-…".
        f.ends_with(".jar") && f.strip_prefix(name).is_some_and(|rest| {
            let rest = rest.trim_start_matches(['-', '_']);
            rest.starts_with(|c: char| c.is_ascii_digit()) || rest.starts_with("mc") || minecraft::LOADERS.iter().any(|(l, _)| rest.starts_with(l))
        })
    })
}

/// What the checklist is worked out from.
pub struct Facts<'a> {
    pub target: &'a Target,
    /// None when Modrinth couldn't be asked.
    pub support: Option<&'a Support>,
    /// The loader is installed for this version.
    pub loader: bool,
    /// The launcher that sets the version, when it isn't Modnip.
    pub own: Option<&'a str>,
    /// The folder the game runs in, and its mods folder.
    pub game: &'a Path,
    pub mods: &'a Path,
    pub steamvr: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Setup {
    pub steps: Vec<Step>,
    /// A version to switch to, when the chosen one has no Vivecraft and Modnip can change it.
    pub switch_to: Option<Target>,
}

/// Everything Minecraft needs for VR, in the order to do it.
pub fn checklist(f: &Facts) -> Setup {
    let step = |id, title, ok, optional, detail: String| Step { id, title, ok, optional, detail };
    let (version, loader) = (&f.target.version, minecraft::loader_name(&f.target.loader));
    let jar = jar_in(f.mods, "vivecraft");
    let fits = f.support.map(|s| s.contains(&(version.clone(), f.target.loader.clone())));
    let best = f.support.and_then(|s| newest(s, &f.target.loader));
    let mut steps = Vec::new();

    let no_file = fits == Some(false);
    steps.push(step("version", "A Minecraft version Vivecraft works on", fits == Some(true) || (fits.is_none() && jar.is_some()), false, match (fits, &best, f.own) {
        (Some(true), _, _) => format!("Vivecraft has a file for {version} with {loader}."),
        (None, _, _) => "Modnip couldn't ask Modrinth which versions Vivecraft works on. Check your connection.".into(),
        (_, Some(b), None) => format!("Vivecraft has no file for {version} with {loader} yet. The newest it works on is {}.", b.label()),
        (_, Some(b), Some(launcher)) => format!("Vivecraft has no file for {version} with {loader} yet. The newest it works on is {}. This instance's version is set in {launcher}: change it there, or switch to another instance.", b.label()),
        _ => format!("Vivecraft has no file for {version} with {loader} yet."),
    }));

    steps.push(step("loader", "Mod loader installed", f.loader, false, if f.loader {
        format!("{loader} for {version} is ready.")
    } else if let Some(launcher) = f.own {
        format!("The instance doesn't play {version} with {loader}. Its version is set in {launcher}.")
    } else {
        format!("{loader} for {version} isn't in the Minecraft Launcher yet. Modnip can add it.")
    }));

    steps.push(step("vivecraft", "Vivecraft installed", jar.is_some(), false, match &jar {
        Some(file) => format!("{file} is in the game."),
        None => "The VR mod itself, from Modrinth. Modnip can install it for you.".into(),
    }));

    steps.push(step("steamvr", "SteamVR installed", f.steamvr, false, if f.steamvr {
        "Vivecraft runs through SteamVR.".into()
    } else {
        "Vivecraft runs through SteamVR, which is free on Steam. Every headset needs it, Quest too.".into()
    }));

    // Vivecraft copies its controller files to the game's folder, and SteamVR can't read them
    // from a path with letters like é in it. Only worth mentioning when it's the case.
    if !f.game.to_string_lossy().is_ascii() {
        steps.push(step("path", "Game folder SteamVR can read", false, false, format!("{} has letters SteamVR can't read, so Vivecraft won't start in VR there. Use an instance in a folder with only plain letters.", f.game.display())));
    }

    if f.target.loader != "forge" {
        let sodium = jar_in(f.mods, "sodium");
        steps.push(step("sodium", "Sodium (optional)", sodium.is_some(), true, match sodium {
            Some(file) => format!("{file} is in the game."),
            None => "Makes Minecraft run much faster, which VR needs more than a monitor does. Vivecraft works with it.".into(),
        }));
    }
    Setup { steps, switch_to: best.filter(|_| no_file && f.own.is_none()) }
}

/// Have the game start in VR, or on the monitor, the next time it starts. Vivecraft reads this
/// from its settings file in the game's folder; the other settings in it are kept.
pub fn set_vr(game: &Path, on: bool) -> Result<(), String> {
    let file = game.join(SETTINGS);
    let text = match fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("Couldn't read Vivecraft's settings: {e}")),
    };
    if text.trim().is_empty() && !on {
        return Ok(()); // it starts on the monitor until it's told otherwise
    }
    let mut doc: Value = if text.trim().is_empty() { json!({}) } else {
        serde_json::from_str(&text).ok().filter(Value::is_object)
            .ok_or("Vivecraft's settings file couldn't be read, so it was left alone. Start the game and use the VR button on Minecraft's main menu.")?
    };
    // Older files keep the settings inside a profile.
    let nested = doc.pointer("/Profiles/Default/Vr").is_some_and(Value::is_object);
    let settings = if nested { doc.pointer_mut("/Profiles/Default/Vr").unwrap() } else { &mut doc };
    // Vivecraft writes every setting as text.
    settings["vrEnabled"] = json!(on.to_string());
    if on {
        // Without this one it forgets the setting above when it starts.
        settings["rememberVr"] = json!("true");
    }
    let save = || {
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(&file, serde_json::to_vec_pretty(&doc).unwrap())
    };
    save().map_err(|e: std::io::Error| format!("Couldn't save Vivecraft's settings: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn support() -> Support {
        [("26.3", "fabric"), ("26.3", "neoforge"), ("1.21.11", "fabric"), ("1.21.4", "fabric"), ("1.19.2", "forge")].iter().map(|(v, l)| (v.to_string(), l.to_string())).collect()
    }

    fn step<'a>(s: &'a Setup, id: &str) -> &'a Step {
        s.steps.iter().find(|x| x.id == id).unwrap()
    }

    #[test]
    fn picks_the_newest_version_for_the_loader() {
        assert_eq!(newest(&support(), "fabric"), Target::parse("26.3-fabric"));
        assert_eq!(newest(&support(), "forge"), Target::parse("1.19.2-forge"));
        assert_eq!(newest(&support(), "quilt"), Target::parse("26.3-fabric"), "Fabric when the loader has none");
    }

    #[test]
    fn checklist_follows_the_version_and_the_mods_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let mods = tmp.path().join("mods");
        fs::create_dir_all(&mods).unwrap();
        let (set, new) = (support(), Target::parse("26.4.1-fabric").unwrap());
        let mut f = Facts { target: &new, support: Some(&set), loader: true, own: None, game: tmp.path(), mods: &mods, steamvr: true };
        let s = checklist(&f);
        assert_eq!(s.steps.iter().map(|x| x.id).collect::<Vec<_>>(), ["version", "loader", "vivecraft", "steamvr", "sodium"]);
        assert!(!step(&s, "version").ok && step(&s, "version").detail.contains("26.3 · Fabric"));
        assert_eq!(s.switch_to, Target::parse("26.3-fabric"));

        // An instance's version is changed in its launcher, so there's nothing to switch to here.
        f.own = Some("Prism Launcher");
        let s = checklist(&f);
        assert!(s.switch_to.is_none() && step(&s, "version").detail.contains("Prism Launcher"));

        // Add-ons with similar names aren't the mods themselves.
        fs::write(mods.join("sodium-extra-fabric-0.6.0.jar"), "x").unwrap();
        fs::write(mods.join("vivecraft-compat-1.0.jar"), "x").unwrap();
        let old = Target::parse("1.21.4-fabric").unwrap();
        (f.target, f.own) = (&old, None);
        let s = checklist(&f);
        assert!(step(&s, "version").ok && s.switch_to.is_none());
        assert!(!step(&s, "vivecraft").ok && !step(&s, "sodium").ok);
        fs::write(mods.join("sodium-fabric-0.6.13+mc1.21.4.jar"), "x").unwrap();
        fs::write(mods.join("vivecraft-1.21.4-1.3.19-fabric.jar"), "x").unwrap();
        assert!(checklist(&f).steps.iter().all(|x| x.ok));

        let accent = tmp.path().join("Café");
        f.game = &accent;
        assert!(!step(&checklist(&f), "path").ok);
        // Without a connection, an installed Vivecraft is enough.
        f.support = None;
        assert!(step(&checklist(&f), "version").ok);
    }

    #[test]
    fn switches_vr_and_keeps_other_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join(SETTINGS);
        let read = || serde_json::from_str::<Value>(&fs::read_to_string(&file).unwrap()).unwrap();
        set_vr(tmp.path(), false).unwrap();
        assert!(!file.exists(), "nothing to switch off yet");
        set_vr(tmp.path(), true).unwrap();
        assert_eq!(read(), json!({ "vrEnabled": "true", "rememberVr": "true" }));
        fs::write(&file, r#"{"vrEnabled":"true","rememberVr":"true","worldScale":"1.5"}"#).unwrap();
        set_vr(tmp.path(), false).unwrap();
        assert_eq!(read(), json!({ "vrEnabled": "false", "rememberVr": "true", "worldScale": "1.5" }));
        fs::write(&file, r#"{"Profiles":{"Default":{"Vr":{"worldScale":"2"},"Mc":{}}}}"#).unwrap();
        set_vr(tmp.path(), true).unwrap();
        assert_eq!(read()["Profiles"]["Default"]["Vr"], json!({ "worldScale": "2", "vrEnabled": "true", "rememberVr": "true" }));
        fs::write(&file, "not json").unwrap();
        assert!(set_vr(tmp.path(), true).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "not json");
    }
}
