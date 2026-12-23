//! Variables and files that other programs look at.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use tp_common::{paths, Config, Era, EraFile};
use zbus::blocking::Connection;

/// The ones that programs started over D-Bus need too.
const SHARED: [&str; 10] = [
    "WAYLAND_DISPLAY",
    "DISPLAY",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_TYPE",
    "XDG_SESSION_DESKTOP",
    "XCURSOR_THEME",
    "XCURSOR_SIZE",
    "XCURSOR_PATH",
    "QT_QPA_PLATFORMTHEME",
    "QT_STYLE_OVERRIDE",
];

pub fn write_era(era: Era) -> Result<(), String> {
    let path = Era::state_file();
    paths::write_atomic(&path, format!("{era}\n").as_bytes())
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Sets everything that doesn't depend on the compositor.
pub fn prepare() {
    let config = Config::load();
    let size = if config.access.large_cursor {
        "48"
    } else {
        "24"
    };
    for (name, value) in [
        // The second name tells the screen sharing portal that we speak its protocol.
        ("XDG_CURRENT_DESKTOP", "Tuxplace:wlroots"),
        ("XDG_SESSION_TYPE", "wayland"),
        ("XDG_SESSION_DESKTOP", "tuxplace"),
        ("XCURSOR_THEME", "Tuxplace"),
        ("XCURSOR_SIZE", size),
        ("QT_QPA_PLATFORM", "wayland;xcb"),
        ("QT_QPA_PLATFORMTHEME", "gtk3"),
        ("QT_WAYLAND_DISABLE_WINDOWDECORATION", "1"),
        ("MOZ_ENABLE_WAYLAND", "1"),
        ("ELECTRON_OZONE_PLATFORM_HINT", "auto"),
    ] {
        env::set_var(name, value);
    }
    // Apps only look for pointers in a few places, and /usr/local isn't one of them.
    let icons = paths::icons_dir();
    if !icons.starts_with("/usr/share") {
        let icons = icons.to_string_lossy();
        env::set_var(
            "XCURSOR_PATH",
            format!("{icons}:~/.local/share/icons:~/.icons:/usr/share/icons"),
        );
    }
    // Kvantum is a style that makes Qt apps match. Not everyone has it.
    let kvantum = [
        "/usr/lib",
        "/usr/lib64",
        "/usr/lib/x86_64-linux-gnu",
        "/usr/lib/aarch64-linux-gnu",
    ]
    .iter()
    .flat_map(|lib| ["qt6", "qt5"].map(|qt| format!("{lib}/{qt}/plugins/styles/libkvantum.so")))
    .any(|path| Path::new(&path).exists());
    if kvantum {
        env::set_var("QT_STYLE_OVERRIDE", "kvantum");
    }
}

/// Waits until the compositor takes connections, and picks up its display names.
pub fn wait_for(ready: &Path, gone: impl Fn() -> bool) -> Result<(), String> {
    let start = Instant::now();
    loop {
        if let Ok(text) = fs::read_to_string(ready) {
            for (name, value) in text.lines().filter_map(|line| line.split_once('=')) {
                if value.is_empty() {
                    env::remove_var(name);
                } else {
                    env::set_var(name, value);
                }
            }
            return Ok(());
        }
        if gone() || start.elapsed() > Duration::from_secs(20) {
            return Err("the compositor didn't start".into());
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Tells D-Bus and systemd about our variables, so programs they start can find us.
pub fn share(connection: &Connection) {
    let values: HashMap<&str, String> = SHARED
        .iter()
        .filter_map(|name| Some((*name, env::var(name).ok()?)))
        .collect();
    let shared = connection.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "UpdateActivationEnvironment",
        &(&values,),
    );
    if let Err(error) = shared {
        tracing::warn!("D-Bus didn't take our variables: {error}");
    }
    let list: Vec<String> = values
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    // Not every system has systemd, and we don't need it.
    let _ = systemd(connection, "SetEnvironment", &(&list,));
}

fn systemd<T: serde::Serialize + zbus::zvariant::DynamicType>(
    connection: &Connection,
    method: &str,
    values: &T,
) -> zbus::Result<()> {
    connection
        .call_method(
            Some("org.freedesktop.systemd1"),
            "/org/freedesktop/systemd1",
            Some("org.freedesktop.systemd1.Manager"),
            method,
            values,
        )
        .map(drop)
}

/// While this exists, systemd knows that a desktop is running. The portals won't start
/// without that.
pub struct Graphical(Connection);

const TARGET: &str = "tuxplace-session.target";

impl Graphical {
    pub fn start(connection: &Connection) -> Self {
        if let Err(error) = systemd(connection, "StartUnit", &(TARGET, "replace")) {
            tracing::info!("systemd doesn't know about this session: {error}");
        }
        Self(connection.clone())
    }
}

impl Drop for Graphical {
    fn drop(&mut self) {
        // This fails when systemd isn't there, and then there's nothing to stop.
        let _ = systemd(&self.0, "StopUnit", &(TARGET, "replace"));
    }
}

const INTERFACE: &str = "org.gnome.desktop.interface";

fn gsettings(key: &str, value: &str) -> bool {
    Command::new("gsettings")
        .args(["set", INTERFACE, key, value])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Other desktops use the same settings for GTK apps, so I write down what was there.
fn before_file() -> PathBuf {
    paths::user_data_dir().join("before-theme")
}

fn remember() {
    let file = before_file();
    // If the last session crashed, the file is still there and has the right values.
    if file.exists() {
        return;
    }
    let mut text = String::new();
    for key in [
        "icon-theme",
        "cursor-theme",
        "overlay-scrolling",
        "font-name",
        "gtk-theme",
    ] {
        let value = Command::new("gsettings")
            .args(["get", INTERFACE, key])
            .stderr(Stdio::null())
            .output()
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
            .unwrap_or_default();
        if !value.is_empty() && !value.contains("Tuxplace") {
            text.push_str(&format!("{key} {value}\n"));
        }
    }
    if let Err(error) = paths::write_atomic(&file, text.as_bytes()) {
        tracing::warn!("{}: {error}", file.display());
    }
}

/// Gives the next desktop its own GTK theme back.
pub fn restore() {
    let file = before_file();
    let Ok(text) = fs::read_to_string(&file) else {
        return;
    };
    for (key, value) in text.lines().filter_map(|line| line.split_once(' ')) {
        gsettings(key, value);
    }
    let _ = fs::remove_file(&file);
}

/// Points GTK and Qt apps at the theme that fits the era. GTK apps change right away.
pub fn theme(look: &EraFile) {
    let theme = look.icon_theme.clone();
    let config = Config::load();
    let family = look.font.family.split(',').next().unwrap_or("Sans");
    let font = match config.look.font.as_str() {
        "" => family.to_owned(),
        chosen => chosen.to_owned(),
    };
    let size = config.look.font_size.unwrap_or(look.font.size);
    thread::spawn(move || {
        remember();
        gsettings("icon-theme", &theme);
        gsettings("cursor-theme", "Tuxplace");
        gsettings("overlay-scrolling", "false");
        gsettings("font-name", &format!("{font} {size}"));
        gsettings("gtk-theme", &theme);
        kvantum(&theme);
    });
}

/// Kvantum keeps its choice in a file. I only touch it if it's missing or already ours.
fn kvantum(theme: &str) {
    let path = paths::xdg_config_home().join("Kvantum/kvantum.kvconfig");
    let ours = match fs::read_to_string(&path) {
        Ok(text) => text.contains("theme=Tuxplace"),
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    };
    if ours {
        let text = format!("[General]\ntheme={theme}\n");
        if let Err(error) = paths::write_atomic(&path, text.as_bytes()) {
            tracing::debug!("{}: {error}", path.display());
        }
    }
}
