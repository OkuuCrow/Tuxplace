//! The user's settings, saved in `~/.config/tuxplace/config.toml`.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{paths, Color, Era};

macro_rules! choices {
    ($(#[$meta:meta])* $name:ident { $first:ident, $($rest:ident),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $name { #[default] $first, $($rest),* }
    };
}

choices!(
    /// What happens to a window when you minimize it.
    Minimize {
        Desktop,
        Hide,
        Viewer
    }
);
choices!(Edge {
    Bottom,
    Top,
    Left,
    Right
});
choices!(
    /// Whether a panel shows up on one screen or on all of them.
    Screens { Primary, All }
);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub era: Option<Era>,
    pub first_run_done: bool,
    pub look: Look,
    pub windows: Windows,
    pub desktop: Desktop,
    pub mouse: Mouse,
    pub keyboard: Keyboard,
    pub screen: Screen,
    pub sound: Sound,
    pub power: Power,
    pub lock: Lock,
    pub pad: Pad,
    pub center: Center,
    pub access: Access,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub scheme: String,
    pub colors: BTreeMap<String, Color>,
    pub font: String,
    pub font_size: Option<f32>,
    /// Colors and fonts that people added to the palettes.
    pub palette: Vec<Color>,
    pub fonts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Windows {
    pub minimize: Minimize,
    pub snap: bool,
    pub desktops: u32,
    pub middle_click_list: bool,
    /// Title bar colors for single apps, dropped there from the Color Palette.
    pub title_colors: BTreeMap<String, Color>,
    /// Title bar fonts for single apps, like "DejaVu Serif 10".
    pub title_fonts: BTreeMap<String, String>,
}

impl Default for Windows {
    fn default() -> Self {
        Self {
            minimize: Minimize::Desktop,
            snap: false,
            desktops: 4,
            middle_click_list: true,
            title_colors: BTreeMap::new(),
            title_fonts: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Desktop {
    pub color: Option<Color>,
    /// A picture to use instead of the era's own. "none" turns it off.
    pub wallpaper: String,
    /// "center", "tile", "scale" or "fill". Empty means whatever the era says.
    pub wallpaper_mode: String,
    pub snap_to_grid: bool,
}

impl Default for Desktop {
    fn default() -> Self {
        Self {
            color: None,
            wallpaper: String::new(),
            wallpaper_mode: String::new(),
            snap_to_grid: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mouse {
    /// From -1.0 (slow) to 1.0 (fast).
    pub speed: f64,
    pub left_handed: bool,
    pub natural_scroll: bool,
    pub tap_to_click: bool,
    pub double_click_ms: u32,
    /// Which button drags things: 2 for the right one, 1 for the left one.
    pub drag_button: u32,
}

impl Default for Mouse {
    fn default() -> Self {
        Self {
            speed: 0.0,
            left_handed: false,
            natural_scroll: false,
            tap_to_click: true,
            double_click_ms: 400,
            drag_button: 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keyboard {
    pub layout: String,
    pub variant: String,
    pub options: String,
    pub repeat_rate: i32,
    pub repeat_delay: i32,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self {
            layout: String::new(),
            variant: String::new(),
            options: String::new(),
            repeat_rate: 30,
            repeat_delay: 400,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Screen {
    /// "", "640x480" or "1024x768".
    pub retro: String,
    pub outputs: BTreeMap<String, OutputSetup>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OutputSetup {
    pub off: bool,
    pub scale: Option<f64>,
    /// Like "1920x1080@60".
    pub mode: String,
    pub position: Option<(i32, i32)>,
    /// "normal", "90", "180", "270" or one of those with "flipped-" in front.
    pub transform: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    pub events: bool,
}

impl Default for Sound {
    fn default() -> Self {
        Self { events: true }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Power {
    /// Minutes until the screen turns off. 0 means never.
    pub blank_after: u32,
    /// Minutes until the computer suspends. 0 means never.
    pub suspend_after: u32,
}

impl Default for Power {
    fn default() -> Self {
        Self {
            blank_after: 10,
            suspend_after: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lock {
    /// Minutes until Lockup starts by itself. 0 means never.
    pub after: u32,
    pub on_suspend: bool,
    pub message: String,
}

impl Default for Lock {
    fn default() -> Self {
        Self {
            after: 0,
            on_suspend: true,
            message: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pad {
    pub edge: Edge,
    pub vertical: bool,
    pub on_top: bool,
    pub autohide: bool,
    pub icon_size: i32,
    /// Where the user dragged it, counted from the edge's middle.
    pub offset: i32,
    pub screens: Screens,
    pub drawers: Vec<PadDrawer>,
}

/// One icon on TuxPad and everything in the drawer above it.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PadDrawer {
    pub object: String,
    pub items: Vec<String>,
}

impl Default for Pad {
    fn default() -> Self {
        let drawer = |object: &str, items: &[&str]| PadDrawer {
            object: object.into(),
            items: items.iter().map(|&item| item.into()).collect(),
        };
        Self {
            edge: Edge::Bottom,
            vertical: false,
            on_top: true,
            autohide: false,
            icon_size: 32,
            offset: 0,
            screens: Screens::Primary,
            drawers: vec![
                drawer("tp:drives", &["tp:connections"]),
                drawer(
                    "tp:prompts",
                    &["tp:terminal", "tp:root-terminal", "tp:tasks"],
                ),
                drawer("tp:assistance", &["tp:information"]),
                drawer("tp:shredder", &[]),
            ],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Center {
    pub edge: Edge,
    pub autohide: bool,
    pub screens: Screens,
    pub clock_24h: bool,
    pub clock_seconds: bool,
    pub quick_menu: bool,
    pub widgets: Vec<String>,
    pub objects: Vec<String>,
}

impl Default for Center {
    fn default() -> Self {
        let strings = |list: &[&str]| list.iter().map(|&item| item.into()).collect();
        Self {
            edge: Edge::Top,
            autohide: false,
            screens: Screens::Primary,
            clock_24h: false,
            clock_seconds: true,
            quick_menu: false,
            widgets: strings(&[
                "logo", "objects", "drawer", "drive", "windows", "pager", "pulse", "tray",
                "volume", "battery", "network", "clock",
            ]),
            objects: strings(&["tp:drives", "tp:terminal", "tp:assistance", "tp:shredder"]),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Access {
    pub high_contrast: bool,
    pub large_cursor: bool,
    pub large_icons: bool,
}

impl Config {
    /// Icon names on the desktop have to stay readable on whatever color is behind them.
    pub fn desktop_text(&self, usual: Color) -> Color {
        match self.desktop.color {
            Some(color) if color.is_light() => Color::BLACK,
            Some(_) => Color::WHITE,
            None => usual,
        }
    }

    pub fn path() -> PathBuf {
        paths::config_dir().join("config.toml")
    }

    /// Reads the settings. If the file is broken I use the defaults and say why, because a
    /// typo shouldn't lock anyone out of their desktop.
    pub fn load() -> Self {
        match Self::try_load() {
            Ok(config) => config,
            Err(error) => {
                tracing::error!("using default settings: {error}");
                Self::default()
            }
        }
    }

    pub fn try_load() -> Result<Self, String> {
        let path = Self::path();
        match fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        paths::write_atomic(&Self::path(), text.as_bytes())
            .map_err(|e| format!("{}: {e}", Self::path().display()))
    }

    /// Changes some settings and saves them. A broken file is an error here, because
    /// saving over it would throw away what the user wrote.
    pub fn update(change: impl FnOnce(&mut Self)) -> Result<(), String> {
        let mut config = Self::try_load()?;
        change(&mut config);
        config.save()
    }

    fn table(&self) -> toml::Value {
        toml::Value::try_from(self).expect("settings always fit in TOML")
    }

    /// Looks up a setting by a name like `windows.snap`.
    pub fn get(&self, key: &str) -> Option<toml::Value> {
        key.split('.')
            .try_fold(&self.table(), |value, part| value.get(part))
            .cloned()
    }

    /// Changes a setting by name. It fails if there's no setting like that, or if the value
    /// is the wrong kind.
    pub fn set(&mut self, key: &str, value: toml::Value) -> Result<(), String> {
        let mut table = self.table();
        let (parents, last) = key.rsplit_once('.').unwrap_or(("", key));
        let parent = parents
            .split('.')
            .filter(|part| !part.is_empty())
            .try_fold(&mut table, |value, part| value.get_mut(part))
            .and_then(toml::Value::as_table_mut)
            .ok_or_else(|| format!("there is no setting called {key}"))?;
        // Whole numbers are fine for settings that can have decimals.
        let value = match (parent.get(last), value) {
            (Some(toml::Value::Float(_)), toml::Value::Integer(n)) => toml::Value::Float(n as f64),
            (_, value) => value,
        };
        parent.insert(last.to_owned(), value.clone());
        let changed: Self = table
            .try_into()
            .map_err(|e: toml::de::Error| format!("{key}: {}", e.message()))?;
        if changed.get(key).is_none() {
            return Err(format!("there is no setting called {key}"));
        }
        *self = changed;
        Ok(())
    }

    /// Same as `set`, but it works out the type from text, like on a command line.
    pub fn set_text(&mut self, key: &str, text: &str) -> Result<(), String> {
        let string = toml::Value::String(text.to_owned());
        let parsed = toml::from_str::<toml::Table>(&format!("v = {text}"))
            .ok()
            .and_then(|mut table| table.remove("v"));
        match parsed {
            Some(value) => {
                let mut attempt = self.clone();
                match attempt.set(key, value) {
                    Ok(()) => {
                        *self = attempt;
                        Ok(())
                    }
                    // `10` could still be meant as text.
                    Err(error) => self.set(key, string).map_err(|_| error),
                }
            }
            None => self.set(key, string),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_survive_saving() {
        let config = Config::default();
        let text = toml::to_string_pretty(&config).unwrap();
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), config);
    }

    #[test]
    fn missing_parts_use_defaults() {
        let config: Config = toml::from_str("[windows]\nsnap = true").unwrap();
        assert!(config.windows.snap);
        assert_eq!(config.windows.desktops, 4);
    }

    #[test]
    fn sets_by_name() {
        let mut config = Config::default();
        config.set_text("windows.minimize", "viewer").unwrap();
        assert_eq!(config.windows.minimize, Minimize::Viewer);
        config.set_text("mouse.speed", "1").unwrap();
        assert!((config.mouse.speed - 1.0).abs() < 1e-9);
        config.set_text("era", "3").unwrap();
        assert_eq!(config.era, Some(Era(3)));
        config
            .set_text("windows.title_colors.foot", "#112233")
            .unwrap();
        assert_eq!(config.windows.title_colors["foot"].to_string(), "#112233");
    }

    #[test]
    fn refuses_bad_names_and_values() {
        let mut config = Config::default();
        let before = config.clone();
        for (key, value) in [
            ("nope", "1"),
            ("windows.nope", "1"),
            ("nope.snap", "true"),
            ("windows.snap", "maybe"),
            ("windows.minimize", "explode"),
        ] {
            assert!(config.set_text(key, value).is_err(), "{key} = {value}");
        }
        assert_eq!(config, before);
    }
}
