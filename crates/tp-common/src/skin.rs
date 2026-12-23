//! Sizes and colors of the window frames and controls.

use std::collections::BTreeMap;
use std::fs;

use serde::Deserialize;

use crate::{paths, Color, Config, Era};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TitleButton {
    Minimize,
    Maximize,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    Left,
    Center,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Skin {
    pub border: i32,
    pub title_height: i32,
    pub button_size: i32,
    pub buttons: Vec<TitleButton>,
    pub title_align: Align,
    pub title_font_size: f32,
    pub colors: Colors,
}

macro_rules! colors {
    ($($name:ident),* $(,)?) => {
        #[derive(Clone, Debug, PartialEq, Deserialize)]
        pub struct Colors { $(pub $name: Color,)* }

        impl Colors {
            pub const NAMES: &'static [&'static str] = &[$(stringify!($name)),*];

            pub fn get(&self, name: &str) -> Option<Color> {
                match name { $(stringify!($name) => Some(self.$name),)* _ => None }
            }

            /// Replaces the colors that are in the list. Names I don't know are skipped.
            pub fn apply(&mut self, changes: &BTreeMap<String, Color>) {
                $(if let Some(color) = changes.get(stringify!($name)) { self.$name = *color; })*
            }
        }
    };
}

colors!(
    face,
    light,
    shadow,
    dark,
    field,
    text,
    disabled_text,
    active_title,
    active_title_text,
    inactive_title,
    inactive_title_text,
    selection,
    selection_text,
    help,
    help_text,
    notebook_tab,
);

/// A named set of colors from the Scheme Palette.
#[derive(Clone, Debug, Deserialize)]
pub struct Scheme {
    #[serde(skip)]
    pub id: String,
    pub name: String,
    pub colors: BTreeMap<String, Color>,
}

impl Scheme {
    pub fn load(id: &str) -> Option<Self> {
        if id.contains('/') {
            return None;
        }
        let file = format!("schemes/{id}.toml");
        [paths::user_data_dir(), paths::shared_dir()]
            .iter()
            .find_map(|dir| fs::read_to_string(dir.join(&file)).ok())
            .and_then(|text| toml::from_str(&text).ok())
            .map(|scheme| Self {
                id: id.to_owned(),
                ..scheme
            })
    }

    pub fn all() -> Vec<Self> {
        let mut ids: Vec<String> = [paths::shared_dir(), paths::user_data_dir()]
            .iter()
            .filter_map(|dir| fs::read_dir(dir.join("schemes")).ok())
            .flatten()
            .flatten()
            .filter_map(|entry| Some(entry.path().file_stem()?.to_str()?.to_owned()))
            .collect();
        ids.sort();
        ids.dedup();
        ids.iter().filter_map(|id| Self::load(id)).collect()
    }
}

impl Skin {
    pub fn load(name: &str) -> Result<Self, String> {
        let path = paths::shared_dir()
            .join("skins")
            .join(format!("{name}.toml"));
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The era's skin with the user's scheme and color changes on top.
    pub fn for_user(era: Era, config: &Config) -> Result<Self, String> {
        let mut skin = Self::load(&era.load()?.skin)?;
        let scheme = if config.access.high_contrast {
            "high-contrast"
        } else {
            &config.look.scheme
        };
        if let Some(scheme) = Scheme::load(scheme) {
            skin.colors.apply(&scheme.colors);
        }
        if !config.access.high_contrast {
            skin.colors.apply(&config.look.colors);
        }
        Ok(skin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schemes_only_use_real_color_names() {
        let schemes = Scheme::all();
        assert!(schemes.len() >= 4);
        for scheme in schemes {
            for name in scheme.colors.keys() {
                assert!(Colors::NAMES.contains(&name.as_str()), "{name}");
            }
        }
    }

    #[test]
    fn user_colors_win() {
        let mut config = Config::default();
        config.look.scheme = "plum".into();
        config.look.colors.insert("face".into(), Color::WHITE);
        let skin = Skin::for_user(Era(4), &config).unwrap();
        assert_eq!(skin.colors.face, Color::WHITE);
        assert_eq!(skin.colors.active_title.to_string(), "#6A2C70");
    }
}
