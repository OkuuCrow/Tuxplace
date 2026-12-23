//! The objects that aren't files, like Drives, Templates or the Mouse settings.
//!
//! Each one is described by a small `.tpo` file (it's TOML inside) in
//! `~/.local/share/tuxplace/objects`. I write the default ones when they're missing, and
//! after that they belong to the user.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tp_common::i18n::tr;
use tp_common::paths;

pub const DESKTOP: &str = "tp:desktop";
pub const SHREDDER: &str = "tp:shredder";
pub const DRIVES: &str = "tp:drives";
pub const PROGRAMS: &str = "tp:programs";
pub const TEMPLATES: &str = "tp:templates";
pub const STARTUP: &str = "tp:startup";
pub const PRINTERS: &str = "tp:printers";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Descriptor {
    pub id: String,
    pub class: String,
    pub title: String,
    pub icon: String,
    /// Every folder that shows this object.
    pub folders: Vec<String>,
    /// If this is a shadow, the object it stands for.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub shadow_of: String,
    pub order: u32,
}

/// id, class, title, icon, folders
type Row = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

const SYSTEM: &str = "tp:system";
const CONNECTIONS: &str = "tp:connections";
const PROMPTS: &str = "tp:prompts";
const HELP: &str = "tp:assistance";

const DEFAULTS: &[Row] = &[
    (SYSTEM, "TPFolder", "System", "tp-system", &[DESKTOP]),
    (PROGRAMS, "TPFolder", "Programs", "tp-programs", &[DESKTOP]),
    (
        CONNECTIONS,
        "TPFolder",
        "Connections",
        "tp-connections",
        &[DESKTOP],
    ),
    (
        HELP,
        "TPFolder",
        "Assistance Center",
        "tp-assistance",
        &[DESKTOP],
    ),
    (DRIVES, "TPDrives", "Drives", "tp-drives", &[DESKTOP]),
    (
        TEMPLATES,
        "TPTemplates",
        "Templates",
        "tp-templates",
        &[DESKTOP],
    ),
    (
        STARTUP,
        "TPStartup",
        "Startup",
        "tp-startup",
        &[DESKTOP, SYSTEM],
    ),
    (
        "tp:information",
        "TPFolder",
        "Information",
        "tp-information",
        &[DESKTOP],
    ),
    (
        SHREDDER,
        "TPShredder",
        "Shredder",
        "tp-shredder",
        &[DESKTOP],
    ),
    (
        "tp:minimized",
        "TPViewer",
        "Minimized Window Viewer",
        "tp-minimized",
        &[DESKTOP],
    ),
    (
        PROMPTS,
        "TPFolder",
        "Command Prompts",
        "tp-prompts",
        &[SYSTEM],
    ),
    (
        "tp:setting/era",
        "TPSetting",
        "Look Era",
        "tp-era",
        &[SYSTEM],
    ),
    (
        "tp:setting/scheme",
        "TPPalette",
        "Scheme Palette",
        "tp-scheme-palette",
        &[SYSTEM],
    ),
    (
        "tp:setting/colors",
        "TPPalette",
        "Color Palette",
        "tp-color-palette",
        &[SYSTEM],
    ),
    (
        "tp:setting/fonts",
        "TPPalette",
        "Font Palette",
        "tp-font-palette",
        &[SYSTEM],
    ),
    (
        "tp:setting/mouse",
        "TPSetting",
        "Mouse",
        "tp-mouse",
        &[SYSTEM],
    ),
    (
        "tp:setting/keyboard",
        "TPSetting",
        "Keyboard",
        "tp-keyboard",
        &[SYSTEM],
    ),
    (
        "tp:setting/sound",
        "TPSetting",
        "Sound",
        "tp-sound",
        &[SYSTEM],
    ),
    (
        "tp:setting/screen",
        "TPSetting",
        "Screen",
        "tp-screen",
        &[SYSTEM],
    ),
    (
        "tp:setting/windows",
        "TPSetting",
        "Windows",
        "tp-windows",
        &[SYSTEM],
    ),
    (
        "tp:setting/panels",
        "TPSetting",
        "Panels",
        "tp-panels",
        &[SYSTEM],
    ),
    (
        "tp:setting/computer",
        "TPSetting",
        "Computer",
        "tp-computer",
        &[SYSTEM],
    ),
    (
        "tp:setting/power",
        "TPSetting",
        "Power",
        "tp-power",
        &[SYSTEM],
    ),
    (
        "tp:setting/lockup",
        "TPSetting",
        "Lockup",
        "tp-lockup",
        &[SYSTEM],
    ),
    (
        "tp:setting/network",
        "TPSetting",
        "Network",
        "tp-network",
        &[SYSTEM, CONNECTIONS],
    ),
    (
        "tp:setting/bluetooth",
        "TPSetting",
        "Bluetooth",
        "tp-bluetooth",
        &[SYSTEM, CONNECTIONS],
    ),
    (
        PRINTERS,
        "TPFolder",
        "Printers",
        "tp-printers",
        &[SYSTEM, CONNECTIONS],
    ),
    (
        "tp:setting/date",
        "TPSetting",
        "Date & Time",
        "tp-date",
        &[SYSTEM],
    ),
    (
        "tp:setting/apps",
        "TPSetting",
        "Default Apps",
        "tp-default-apps",
        &[SYSTEM],
    ),
    (
        "tp:setting/users",
        "TPSetting",
        "Users",
        "tp-users",
        &[SYSTEM],
    ),
    (
        "tp:setting/access",
        "TPSetting",
        "Accessibility",
        "tp-access",
        &[SYSTEM],
    ),
    (
        "tp:setting/about",
        "TPSetting",
        "About Tuxplace",
        "tp-about",
        &[SYSTEM, HELP],
    ),
    ("tp:home", "TPPlace", "Home", "tp-home", &[CONNECTIONS]),
    (
        "tp:terminal",
        "TPTool",
        "Terminal",
        "tp-terminal",
        &[PROMPTS],
    ),
    (
        "tp:root-terminal",
        "TPTool",
        "Terminal (root)",
        "tp-root-terminal",
        &[PROMPTS],
    ),
    ("tp:tasks", "TPTool", "Task Manager", "tp-tasks", &[PROMPTS]),
    ("tp:clock", "TPClock", "Clock", "tp-clock", &[SYSTEM]),
    ("tp:pulse", "TPPulse", "Pulse", "tp-pulse", &[SYSTEM]),
    (
        "tp:help/welcome",
        "TPHelp",
        "Welcome Tour",
        "tp-tour",
        &[HELP],
    ),
    (
        "tp:help/guide",
        "TPHelp",
        "User Guide",
        "tp-help",
        &[HELP, "tp:information"],
    ),
    (
        "tp:help/keys",
        "TPHelp",
        "Keys and Mouse",
        "tp-help",
        &[HELP],
    ),
    (
        "tp:help/objects",
        "TPHelp",
        "About Objects",
        "tp-help",
        &["tp:information"],
    ),
    (
        "tp:help/license",
        "TPHelp",
        "License",
        "tp-help",
        &["tp:information"],
    ),
];

/// The groups in the Programs folder, in the order people see them.
pub const GROUPS: [&str; 9] = [
    "Games",
    "Internet",
    "Office",
    "Graphics",
    "Multimedia",
    "Utilities",
    "Development",
    "System",
    "Other",
];

fn file_name(id: &str) -> String {
    format!("{}.tpo", id.trim_start_matches("tp:").replace('/', "-"))
}

pub fn read(path: &Path) -> Option<Descriptor> {
    toml::from_str(&fs::read_to_string(path).ok()?).ok()
}

/// Every system object, by its ID.
#[derive(Debug, Default)]
pub struct System {
    objects: BTreeMap<String, Descriptor>,
}

impl System {
    pub fn load() -> Self {
        let dir = paths::objects_dir();
        let mut objects = BTreeMap::new();
        for (order, (id, class, title, icon, folders)) in DEFAULTS.iter().enumerate() {
            let default = Descriptor {
                id: (*id).into(),
                class: (*class).into(),
                title: (*title).into(),
                icon: (*icon).into(),
                folders: folders.iter().map(|&folder| folder.into()).collect(),
                shadow_of: String::new(),
                order: order as u32,
            };
            let file = dir.join(file_name(id));
            // A broken file gets ignored, not replaced. Someone might still want to fix it.
            let mut object = match file.exists() {
                true => read(&file).filter(|object| object.id == *id),
                false => {
                    let text = toml::to_string(&default).expect("descriptors fit in TOML");
                    if let Err(error) = paths::write_atomic(&file, text.as_bytes()) {
                        tracing::warn!("{}: {error}", file.display());
                    }
                    None
                }
            }
            .unwrap_or(default);
            if object.title == *title {
                object.title = tr(title);
            }
            objects.insert(object.id.clone(), object);
        }
        // People can add their own too.
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "tpo") {
                if let Some(object) = read(&path).filter(|object| object.id.starts_with("tp:")) {
                    objects.entry(object.id.clone()).or_insert(object);
                }
            }
        }
        Self { objects }
    }

    pub fn get(&self, id: &str) -> Option<&Descriptor> {
        self.objects.get(id)
    }

    pub fn in_folder(&self, folder: &str) -> Vec<&Descriptor> {
        let mut found: Vec<&Descriptor> = self
            .objects
            .values()
            .filter(|object| object.folders.iter().any(|name| name == folder))
            .collect();
        found.sort_by_key(|object| object.order);
        found
    }
}

pub fn templates_dir() -> PathBuf {
    paths::user_data_dir().join("templates")
}

/// The normal folder behind a system folder, if there is one.
pub fn real_folder(id: &str) -> Option<PathBuf> {
    match id {
        DESKTOP => Some(paths::desktop_dir()),
        TEMPLATES => Some(templates_dir()),
        STARTUP => Some(paths::xdg_config_home().join("autostart")),
        "tp:home" => Some(paths::home()),
        _ if id.starts_with('/') => Some(id.into()),
        _ => None,
    }
}

/// The other way around, so `~/Desktop` and `tp:desktop` mean the same thing.
pub fn canonical(id: &str) -> String {
    let id = match id.strip_suffix('/') {
        Some(rest) if !rest.is_empty() => rest,
        _ => id,
    };
    for special in [DESKTOP, TEMPLATES, STARTUP] {
        if real_folder(special).is_some_and(|path| path.as_os_str() == id) {
            return special.into();
        }
    }
    id.into()
}

/// Makes the folders we need and fills the Templates folder the first time.
pub fn prepare() -> std::io::Result<()> {
    for id in [DESKTOP, STARTUP] {
        if let Some(dir) = real_folder(id) {
            fs::create_dir_all(dir)?;
        }
    }
    let templates = templates_dir();
    if templates.exists() {
        return Ok(());
    }
    fs::create_dir_all(templates.join(tr("Folder")))?;
    fs::write(templates.join(tr("Text Note.txt")), "")?;
    fs::write(templates.join(tr("Sticky Note.note")), "")?;
    fs::write(
        templates.join("program.desktop"),
        "[Desktop Entry]\nType=Application\nName=Program\nExec=true\nIcon=application-x-executable\n",
    )?;
    fs::write(
        templates.join("web-address.desktop"),
        "[Desktop Entry]\nType=Link\nName=Web Address\nURL=https://example.org/\nIcon=text-html\n",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_make_sense() {
        let ids: Vec<&str> = DEFAULTS.iter().map(|row| row.0).collect();
        for (id, _, _, _, folders) in DEFAULTS {
            assert_eq!(ids.iter().filter(|other| *other == id).count(), 1, "{id}");
            for folder in *folders {
                assert!(*folder == DESKTOP || ids.contains(folder), "{folder}");
            }
        }
        // The panels point at these.
        let config = tp_common::Config::default();
        let mut wanted = config.center.objects;
        for drawer in config.pad.drawers {
            wanted.push(drawer.object);
            wanted.extend(drawer.items);
        }
        for id in wanted {
            assert!(ids.contains(&id.as_str()), "{id}");
        }
    }
}
