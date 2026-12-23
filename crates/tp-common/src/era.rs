//! The two looks. An era is just a TOML file, so adding one doesn't need new code.

use std::fmt;
use std::fs;
use std::path::PathBuf;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::{paths, Color, Config};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Era(pub u8);

impl Default for Era {
    fn default() -> Self {
        Self(4)
    }
}

impl fmt::Display for Era {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for Era {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let era = text
            .trim()
            .parse()
            .map(Self)
            .map_err(|_| format!("\"{text}\" is not an era number"))?;
        if era.file_path().is_file() {
            Ok(era)
        } else {
            Err(format!("there is no era {era}"))
        }
    }
}

impl Era {
    /// The era for a session that's just starting: the variable, then the saved choice,
    /// then the default.
    pub fn at_login() -> Self {
        std::env::var("TUXPLACE_ERA")
            .ok()
            .and_then(|text| text.parse().ok())
            .or(Config::load().era)
            .unwrap_or_default()
    }

    /// The era that's on screen right now.
    pub fn current() -> Self {
        fs::read_to_string(Self::state_file())
            .ok()
            .and_then(|text| text.parse().ok())
            .unwrap_or_else(Self::at_login)
    }

    /// `tp-session` writes the current era here, and every program watches it.
    pub fn state_file() -> PathBuf {
        paths::runtime_dir().join("era")
    }

    fn file_path(self) -> PathBuf {
        paths::shared_dir()
            .join("eras")
            .join(format!("era{}.toml", self.0))
    }

    pub fn load(self) -> Result<EraFile, String> {
        let path = self.file_path();
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Every era that's installed, in order.
    pub fn all() -> Vec<EraFile> {
        let mut eras: Vec<EraFile> = fs::read_dir(paths::shared_dir().join("eras"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| toml::from_str(&fs::read_to_string(entry.path()).ok()?).ok())
            .collect();
        eras.sort_by_key(|era| era.number);
        eras
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct EraFile {
    pub number: Era,
    pub name: String,
    pub summary: String,
    pub panel: String,
    pub skin: String,
    pub icon_theme: String,
    pub quick_menu: bool,
    pub desktop: DesktopLook,
    pub folder: FolderLook,
    pub label: LabelLook,
    pub font: FontLook,
}

#[derive(Clone, Debug, Deserialize)]
pub struct DesktopLook {
    pub color: Color,
    pub alternate_color: Color,
    pub tile: Option<String>,
    pub wallpaper: Option<String>,
    pub wallpaper_mode: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct FolderLook {
    pub menu_bar: bool,
    pub toolbar: bool,
    pub status_line: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct LabelLook {
    pub text: Color,
    pub plate: String,
    pub selected_text: Color,
    pub selected_plate: Color,
    pub desktop_text: Color,
}

#[derive(Clone, Debug, Deserialize)]
pub struct FontLook {
    pub family: String,
    pub size: f32,
    pub antialias: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_eras_load() {
        let eras = Era::all();
        let numbers: Vec<_> = eras.iter().map(|era| era.number.0).collect();
        assert_eq!(numbers, [3, 4]);
        for era in eras {
            crate::Skin::load(&era.skin).unwrap();
        }
        assert!("9".parse::<Era>().is_err());
    }
}
