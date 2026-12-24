//! Linux desktop integration, the freedesktop.org way:
//!
//! - Links (`modnip://`, `nxm://`): a `.desktop` file in `~/.local/share/applications` that
//!   names the link type, made the default in `~/.config/mimeapps.list`. Browsers open links
//!   through `xdg-open`, which reads that file.
//! - Open at login: a `.desktop` file in `~/.config/autostart`.
//!
//! Everything is per user. The AppImage's path comes from `$APPIMAGE`, because the program
//! inside it runs from a temporary mount that changes every start.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const LINKS_DESKTOP: &str = "modnip-links.desktop";
pub const NXM_DESKTOP: &str = "modnip-nxm.desktop";
pub const AUTOSTART_DESKTOP: &str = "modnip.desktop";
const PREVIOUS: &str = "X-Modnip-Previous";

fn home() -> io::Result<PathBuf> {
    dirs::home_dir().ok_or_else(|| io::Error::other("No home folder."))
}

fn env_dir(var: &str, fallback: &str) -> io::Result<PathBuf> {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() => Ok(PathBuf::from(v)),
        _ => Ok(home()?.join(fallback)),
    }
}

pub fn applications_dir() -> io::Result<PathBuf> {
    Ok(env_dir("XDG_DATA_HOME", ".local/share")?.join("applications"))
}

fn config_dir() -> io::Result<PathBuf> {
    env_dir("XDG_CONFIG_HOME", ".config")
}

fn mimeapps() -> io::Result<PathBuf> {
    Ok(config_dir()?.join("mimeapps.list"))
}

/// The program to start: the AppImage itself when running from one.
pub fn program() -> io::Result<PathBuf> {
    match std::env::var_os("APPIMAGE") {
        Some(p) if !p.is_empty() => Ok(PathBuf::from(p)),
        _ => std::env::current_exe(),
    }
}

/// A path quoted for a desktop file's Exec line (the spec's double-quote rules).
pub fn exec_quote(path: &Path) -> String {
    let mut out = String::from("\"");
    for c in path.to_string_lossy().chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// A desktop file that opens links of `scheme` with this program.
pub fn link_desktop_file(name: &str, scheme: &str, program: &Path, previous: Option<&str>) -> String {
    let mut s = format!(
        "[Desktop Entry]\nType=Application\nName={name}\nExec={} %u\nIcon=modnip\nTerminal=false\nNoDisplay=true\nMimeType=x-scheme-handler/{scheme};\n",
        exec_quote(program)
    );
    if let Some(p) = previous {
        s.push_str(&format!("{PREVIOUS}={p}\n"));
    }
    s
}

pub fn autostart_desktop_file(program: &Path, arg: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Modnip\nExec={} {arg}\nIcon=modnip\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        exec_quote(program)
    )
}

/// The default app for `mime` in a mimeapps.list, if it names one.
pub fn default_in(text: &str, mime: &str) -> Option<String> {
    let mut in_defaults = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_defaults = line == "[Default Applications]";
        } else if in_defaults {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == mime {
                    return v.split(';').map(str::trim).find(|d| !d.is_empty()).map(String::from);
                }
            }
        }
    }
    None
}

/// `text` with `mime`'s default set to `desktop`, or removed when `desktop` is None.
/// Everything else in the file is kept as it was.
pub fn set_default_in(text: &str, mime: &str, desktop: Option<&str>) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut in_defaults = false;
    let mut seen_section = false;
    let mut done = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            if in_defaults && !done {
                if let Some(d) = desktop {
                    out.push(format!("{mime}={d};"));
                }
                done = true;
            }
            in_defaults = t == "[Default Applications]";
            seen_section |= in_defaults;
            out.push(line.to_string());
            continue;
        }
        if in_defaults && t.split_once('=').is_some_and(|(k, _)| k.trim() == mime) {
            if !done {
                if let Some(d) = desktop {
                    out.push(format!("{mime}={d};"));
                }
                done = true;
            }
            continue;
        }
        out.push(line.to_string());
    }
    if !done {
        if let Some(d) = desktop {
            if !seen_section {
                if out.last().is_some_and(|l| !l.trim().is_empty()) {
                    out.push(String::new());
                }
                out.push("[Default Applications]".into());
            }
            out.push(format!("{mime}={d};"));
        }
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

/// The app that opens `scheme` links now: the user's own choice first, then the system's.
pub fn default_for(scheme: &str) -> Option<String> {
    let mime = format!("x-scheme-handler/{scheme}");
    let mut files = Vec::new();
    if let Ok(p) = mimeapps() {
        files.push(p);
    }
    if let Ok(p) = applications_dir() {
        files.push(p.join("mimeapps.list"));
    }
    for dir in ["/etc/xdg", "/usr/local/share/applications", "/usr/share/applications"] {
        files.push(Path::new(dir).join("mimeapps.list"));
    }
    for f in files {
        if let Some(d) = fs::read_to_string(&f).ok().and_then(|t| default_in(&t, &mime)) {
            return Some(d);
        }
    }
    let out = std::process::Command::new("xdg-mime").args(["query", "default", &mime]).output().ok()?;
    let d = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!d.is_empty()).then_some(d)
}

/// Make `desktop` the default for `scheme` links in the user's mimeapps.list.
pub fn set_default(scheme: &str, desktop: Option<&str>) -> io::Result<()> {
    let path = mimeapps()?;
    let text = fs::read_to_string(&path).unwrap_or_default();
    let new = set_default_in(&text, &format!("x-scheme-handler/{scheme}"), desktop);
    if new != text {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, new)?;
    }
    Ok(())
}

/// Write a desktop file, only when it changed, and let the desktop know.
pub fn write_desktop(name: &str, contents: &str) -> io::Result<()> {
    let dir = applications_dir()?;
    let path = dir.join(name);
    if fs::read_to_string(&path).is_ok_and(|t| t == contents) {
        return Ok(());
    }
    fs::create_dir_all(&dir)?;
    fs::write(&path, contents)?;
    refresh(&dir);
    Ok(())
}

pub fn remove_desktop(name: &str) {
    if let Ok(dir) = applications_dir() {
        if fs::remove_file(dir.join(name)).is_ok() {
            refresh(&dir);
        }
    }
}

/// Ask the desktop to read the applications folder again. Not every desktop has the tool,
/// and most watch the folder anyway, so failure is fine.
fn refresh(dir: &Path) {
    let _ = std::process::Command::new("update-desktop-database").arg(dir).output();
}

/// A value from one of the user's desktop files.
pub fn desktop_value(name: &str, key: &str) -> Option<String> {
    let text = fs::read_to_string(applications_dir().ok()?.join(name)).ok()?;
    text.lines().find_map(|l| l.strip_prefix(&format!("{key}=")).map(|v| v.trim().to_string()))
}

/// The name an app's desktop file shows, such as "Vortex", else its file name.
pub fn app_name(desktop: &str) -> String {
    let mut dirs = Vec::new();
    if let Ok(d) = applications_dir() {
        dirs.push(d);
    }
    dirs.push("/usr/local/share/applications".into());
    dirs.push("/usr/share/applications".into());
    for d in dirs {
        if let Ok(text) = fs::read_to_string(d.join(desktop)) {
            if let Some(n) = text.lines().find_map(|l| l.strip_prefix("Name=")) {
                return n.trim().to_string();
            }
        }
    }
    desktop.trim_end_matches(".desktop").to_string()
}

pub fn previous_key() -> &'static str {
    PREVIOUS
}

pub fn autostart_path() -> io::Result<PathBuf> {
    Ok(config_dir()?.join("autostart").join(AUTOSTART_DESKTOP))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_paths_for_exec_lines() {
        assert_eq!(exec_quote(Path::new("/home/a b/Modnip.AppImage")), "\"/home/a b/Modnip.AppImage\"");
        assert_eq!(exec_quote(Path::new("/opt/$x/\"m\"")), "\"/opt/\\$x/\\\"m\\\"\"");
    }

    #[test]
    fn sets_and_reads_link_defaults_without_touching_the_rest() {
        let start = "[Added Associations]\ntext/html=firefox.desktop;\n\n[Default Applications]\nx-scheme-handler/nxm=vortex.desktop;\ntext/plain=gedit.desktop;\n";
        assert_eq!(default_in(start, "x-scheme-handler/nxm").as_deref(), Some("vortex.desktop"));
        assert_eq!(default_in(start, "text/html"), None, "only the Default Applications section counts");

        let ours = set_default_in(start, "x-scheme-handler/nxm", Some(NXM_DESKTOP));
        assert_eq!(default_in(&ours, "x-scheme-handler/nxm").as_deref(), Some(NXM_DESKTOP));
        assert!(ours.contains("text/plain=gedit.desktop;") && ours.contains("text/html=firefox.desktop;"));
        assert_eq!(ours.matches("x-scheme-handler/nxm=").count(), 1);

        let added = set_default_in(&ours, "x-scheme-handler/modnip", Some(LINKS_DESKTOP));
        assert_eq!(default_in(&added, "x-scheme-handler/modnip").as_deref(), Some(LINKS_DESKTOP));
        let removed = set_default_in(&added, "x-scheme-handler/modnip", None);
        assert_eq!(default_in(&removed, "x-scheme-handler/modnip"), None);

        let fresh = set_default_in("", "x-scheme-handler/modnip", Some(LINKS_DESKTOP));
        assert_eq!(fresh, "[Default Applications]\nx-scheme-handler/modnip=modnip-links.desktop;\n");
    }

    /// Runs the real setup against a throwaway home folder. Ignored because it changes this
    /// process's environment: run it with `cargo test xdg_live -- --ignored --test-threads=1`.
    #[test]
    #[ignore]
    fn xdg_live_links_and_login() {
        let tmp = tempfile::tempdir().unwrap();
        // SAFETY: this ignored test runs alone (--test-threads=1), so nothing reads the environment meanwhile.
        unsafe {
            std::env::set_var("XDG_CONFIG_HOME", tmp.path().join("config"));
            std::env::set_var("XDG_DATA_HOME", tmp.path().join("data"));
            std::env::set_var("APPIMAGE", "/home/someone/Apps/Modnip.AppImage");
        }
        let apps = tmp.path().join("data/applications");
        // Another app has nxm:// links first.
        fs::create_dir_all(&apps).unwrap();
        fs::write(apps.join("vortex.desktop"), "[Desktop Entry]\nName=Vortex\nExec=vortex %u\n").unwrap();
        set_default("nxm", Some("vortex.desktop")).unwrap();

        crate::share::register_scheme().unwrap();
        assert_eq!(default_for("modnip").as_deref(), Some(LINKS_DESKTOP));
        let links = fs::read_to_string(apps.join(LINKS_DESKTOP)).unwrap();
        assert!(links.contains("Exec=\"/home/someone/Apps/Modnip.AppImage\" %u"), "{links}");

        let h = crate::nxm::handler();
        assert!(!h.ours && h.other.as_deref() == Some("Vortex"), "{h:?}");
        crate::nxm::take_over().unwrap();
        assert!(crate::nxm::handler().ours);
        crate::nxm::give_back().unwrap();
        assert_eq!(default_for("nxm").as_deref(), Some("vortex.desktop"), "given back to Vortex");
        assert!(!apps.join(NXM_DESKTOP).exists());

        assert!(!crate::desktop::open_at_login());
        crate::desktop::set_open_at_login(true).unwrap();
        assert!(crate::desktop::open_at_login());
        let auto = fs::read_to_string(tmp.path().join("config/autostart/modnip.desktop")).unwrap();
        assert!(auto.contains("--background"));
        crate::desktop::set_open_at_login(false).unwrap();
        assert!(!crate::desktop::open_at_login());

        crate::share::unregister_scheme();
        assert_eq!(default_for("modnip"), None);
        let list = fs::read_to_string(tmp.path().join("config/mimeapps.list")).unwrap();
        assert!(list.contains("x-scheme-handler/nxm=vortex.desktop;"), "{list}");

        // Keys: with no keyring in tests, they go to keys.dat, readable only by the user.
        let path = tmp.path().join("keys.dat");
        let keys = crate::keys::Keys::from([("nexus".to_string(), "k-1234".to_string())]);
        crate::keys::save(&keys, &path).unwrap();
        assert_eq!(crate::keys::load(&path), keys);
    }

    #[test]
    fn desktop_files_open_links_and_start_in_the_background() {
        let f = link_desktop_file("Modnip", "nxm", Path::new("/home/a/Modnip.AppImage"), Some("vortex.desktop"));
        assert!(f.contains("Exec=\"/home/a/Modnip.AppImage\" %u\n"));
        assert!(f.contains("MimeType=x-scheme-handler/nxm;\n"));
        assert!(f.contains("X-Modnip-Previous=vortex.desktop\n"));
        let a = autostart_desktop_file(Path::new("/usr/bin/modnip"), "--background");
        assert!(a.contains("Exec=\"/usr/bin/modnip\" --background\n"));
    }
}
