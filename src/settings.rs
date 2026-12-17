//! Tiny persisted preferences in ~/.config/casulo: the theme, the last
//! connection and the connections the user added.

use std::path::PathBuf;

fn file(name: &str) -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("casulo").join(name))
}

fn path() -> Option<PathBuf> {
    file("theme")
}

fn write(name: &str, content: &str) {
    let Some(p) = file(name) else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(p, content);
}

/// The connection used last, if any.
pub fn load_uri() -> Option<String> {
    let u = std::fs::read_to_string(file("connection")?).ok()?;
    let u = u.trim();
    (!u.is_empty()).then(|| u.to_string())
}

pub fn save_uri(uri: &str) {
    write("connection", &format!("{uri}\n"));
}

/// Connections the user added (remote hosts and such).
pub fn load_connections() -> Vec<String> {
    file("connections")
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|s| s.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect())
        .unwrap_or_default()
}

pub fn save_connections(list: &[String]) {
    write("connections", &(list.join("\n") + "\n"));
}

/// Saved choice first; otherwise follow GNOME's color scheme; otherwise dark.
pub fn load_dark() -> bool {
    if let Some(saved) = path().and_then(|p| std::fs::read_to_string(p).ok()) {
        match saved.trim() {
            "dark" => return true,
            "light" => return false,
            _ => {}
        }
    }
    std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "color-scheme"])
        .output()
        .ok()
        .map(|o| {
            let v = String::from_utf8_lossy(&o.stdout);
            !v.contains("prefer-light") && (v.contains("dark") || !o.status.success())
        })
        .unwrap_or(true)
}

pub fn save_dark(dark: bool) {
    let Some(p) = path() else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(p, if dark { "dark\n" } else { "light\n" });
}
