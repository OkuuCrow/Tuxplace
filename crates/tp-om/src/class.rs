//! What each kind of object can do. A class only has to describe what's different from its
//! parent, so most of them are tiny.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use serde::Deserialize;
use tp_common::bus::ObjectInfo;
use tp_common::i18n::tr;
use tp_plugin::Plugin;

use crate::Result;

/// A menu entry: what it does and what it says. "-" draws a line, and "Open|Settings" puts
/// Settings into the Open submenu.
pub type MenuItem = (String, String);

/// What happens when something lands on an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drop {
    Refuse,
    IntoFolder,
    Shred,
    Print,
    Run,
}

pub trait Class: Send + Sync {
    fn name(&self) -> &str;
    fn parent(&self) -> Option<&str>;
    fn icon(&self) -> Option<&str> {
        None
    }
    /// The entries that sit between Open and the ones every object has.
    fn menu(&self, _object: &ObjectInfo) -> Vec<MenuItem> {
        Vec::new()
    }
    /// The pages of the settings notebook. `None` means the parent decides.
    fn pages(&self, _object: &ObjectInfo) -> Option<Vec<String>> {
        None
    }
    fn on_drop(&self) -> Option<Drop> {
        None
    }
    /// The file extensions that belong to this class.
    fn extensions(&self) -> &[String] {
        &[]
    }
    /// Runs one of the class's own menu entries. `None` means it doesn't know this one.
    fn act(&self, _object: &ObjectInfo, _action: &str) -> Option<Result<String>> {
        None
    }
}

struct BuiltIn {
    name: &'static str,
    parent: &'static str,
    icon: &'static str,
    menu: &'static [(&'static str, &'static str)],
    pages: &'static [&'static str],
    on_drop: Option<Drop>,
    extensions: Vec<String>,
}

fn items(list: &[(&str, &str)]) -> Vec<MenuItem> {
    list.iter()
        .map(|(action, label)| {
            let label: Vec<String> = label.split('|').map(tr).collect();
            ((*action).to_owned(), label.join("|"))
        })
        .collect()
}

impl Class for BuiltIn {
    fn name(&self) -> &str {
        self.name
    }

    fn parent(&self) -> Option<&str> {
        (!self.parent.is_empty()).then_some(self.parent)
    }

    fn icon(&self) -> Option<&str> {
        (!self.icon.is_empty()).then_some(self.icon)
    }

    fn menu(&self, _object: &ObjectInfo) -> Vec<MenuItem> {
        items(self.menu)
    }

    fn pages(&self, object: &ObjectInfo) -> Option<Vec<String>> {
        if self.name == "TPSetting" || self.name == "TPPalette" {
            let page = object.id.rsplit('/').next().unwrap_or_default();
            return Some(vec![page.to_owned()]);
        }
        (!self.pages.is_empty()).then(|| self.pages.iter().map(|&page| page.into()).collect())
    }

    fn on_drop(&self) -> Option<Drop> {
        self.on_drop
    }

    fn extensions(&self) -> &[String] {
        &self.extensions
    }
}

const FOLDER_MENU: &[(&str, &str)] = &[
    ("open:icon", "Open|Icon view"),
    ("open:tree", "Open|Tree view"),
    ("open:details", "Open|Details view"),
    ("find", "Find..."),
];
const FOLDER_PAGES: &[&str] = &[
    "view", "sort", "include", "window", "menu", "general", "file",
];

fn built_in() -> Vec<BuiltIn> {
    let class = |name, parent, icon| BuiltIn {
        name,
        parent,
        icon,
        menu: &[],
        pages: &[],
        on_drop: None,
        extensions: Vec::new(),
    };
    let extensions = |text: &str| text.split(' ').map(str::to_owned).collect();
    vec![
        BuiltIn {
            pages: &["general", "window"],
            on_drop: Some(Drop::Refuse),
            ..class("TPObject", "", "application-x-generic")
        },
        class("TPFileSystem", "TPObject", ""),
        BuiltIn {
            pages: &["view", "menu", "file", "details", "window", "general"],
            menu: &[("print", "Print"), ("open-with", "Open with...")],
            ..class("TPDataFile", "TPFileSystem", "text-x-generic")
        },
        BuiltIn {
            on_drop: Some(Drop::Run),
            pages: &["program", "session", "association", "window", "general"],
            menu: &[],
            ..class("TPProgramFile", "TPDataFile", "application-x-executable")
        },
        BuiltIn {
            menu: &[
                ("print", "Print"),
                ("open-with", "Open with..."),
                ("wallpaper", "Use as wallpaper"),
            ],
            extensions: extensions("png jpg jpeg gif webp svg bmp tif tiff avif ico"),
            ..class("TPImageFile", "TPDataFile", "image-x-generic")
        },
        BuiltIn {
            extensions: extensions("mp3 ogg oga flac wav opus m4a mid"),
            ..class("TPSoundFile", "TPDataFile", "audio-x-generic")
        },
        BuiltIn {
            extensions: extensions("mp4 mkv webm avi mov ogv mpg mpeg"),
            ..class("TPVideoFile", "TPDataFile", "video-x-generic")
        },
        BuiltIn {
            extensions: extensions("zip tar gz bz2 xz zst 7z rar deb rpm"),
            ..class("TPArchiveFile", "TPDataFile", "package-x-generic")
        },
        BuiltIn {
            extensions: extensions("odt doc docx rtf pdf ps epub"),
            ..class("TPDocumentFile", "TPDataFile", "x-office-document")
        },
        BuiltIn {
            extensions: extensions("ods xls xlsx csv"),
            ..class("TPSheetFile", "TPDataFile", "x-office-spreadsheet")
        },
        BuiltIn {
            extensions: extensions("html htm xhtml"),
            ..class("TPWebFile", "TPDataFile", "text-html")
        },
        BuiltIn {
            extensions: extensions("sh py rs c h cpp js ts lua pl rb go java toml json xml"),
            ..class("TPCodeFile", "TPDataFile", "text-x-script")
        },
        BuiltIn {
            menu: &[],
            extensions: extensions("note"),
            pages: &["general", "window", "file"],
            ..class("TPStickyNote", "TPDataFile", "tp-note")
        },
        BuiltIn {
            menu: FOLDER_MENU,
            pages: FOLDER_PAGES,
            on_drop: Some(Drop::IntoFolder),
            ..class("TPFolder", "TPFileSystem", "folder")
        },
        BuiltIn {
            menu: &[
                ("open:icon", "Open|Icon view"),
                ("open:tree", "Open|Tree view"),
                ("open:details", "Open|Details view"),
                ("arrange", "Arrange"),
                ("find", "Find..."),
                ("-", "-"),
                ("lockup", "Lockup now"),
                ("shutdown", "Shut down..."),
            ],
            pages: &["view", "background", "sort", "include", "general"],
            ..class("TPDesktop", "TPFolder", "tp-desktop")
        },
        class("TPStartup", "TPFolder", "tp-startup"),
        class("TPTemplates", "TPFolder", "tp-templates"),
        class("TPDrives", "TPFolder", "tp-drives"),
        class("TPPlace", "TPFolder", "tp-home"),
        BuiltIn {
            on_drop: Some(Drop::Run),
            pages: &["program", "session", "association", "window", "general"],
            ..class("TPProgram", "TPObject", "application-x-executable")
        },
        class("TPLink", "TPObject", "text-html"),
        BuiltIn {
            menu: &[("original", "Show original")],
            ..class("TPShadow", "TPObject", "tp-shadow-broken")
        },
        BuiltIn {
            menu: &[("empty-shredder", "Empty shredder...")],
            on_drop: Some(Drop::Shred),
            pages: &["general", "window"],
            ..class("TPShredder", "TPObject", "tp-shredder")
        },
        BuiltIn {
            menu: FOLDER_MENU,
            on_drop: Some(Drop::IntoFolder),
            pages: &["disk", "view", "sort", "general"],
            ..class("TPDisk", "TPObject", "drive-harddisk")
        },
        BuiltIn {
            menu: &[("make-default", "Make default")],
            on_drop: Some(Drop::Print),
            pages: &["queue", "general"],
            ..class("TPPrinter", "TPObject", "printer")
        },
        class("TPClock", "TPObject", "tp-clock"),
        class("TPPulse", "TPObject", "tp-pulse"),
        class("TPViewer", "TPObject", "tp-minimized"),
        class("TPTool", "TPObject", "tp-terminal"),
        class("TPHelp", "TPObject", "tp-help"),
        class("TPSetting", "TPObject", "tp-system"),
        class("TPPalette", "TPSetting", "tp-color-palette"),
    ]
}

/// What a plugin says about its class, in TOML.
#[derive(Debug, Deserialize)]
struct Description {
    name: String,
    #[serde(default = "data_file")]
    parent: String,
    #[serde(default)]
    icon: String,
    #[serde(default)]
    extensions: Vec<String>,
    /// Pairs of an action and a label.
    #[serde(default)]
    menu: Vec<(String, String)>,
}

fn data_file() -> String {
    "TPDataFile".into()
}

/// A class that comes from a WebAssembly plugin.
struct FromPlugin {
    description: Description,
    plugin: Mutex<Plugin>,
}

impl FromPlugin {
    fn new(mut plugin: Plugin) -> Result<Self> {
        let text = plugin.text("tp_class")?;
        let description: Description = toml::from_str(&text).map_err(|e| e.to_string())?;
        if description.name.is_empty() || description.name.starts_with("TP") {
            return Err("names that start with TP are only for built-in classes".into());
        }
        Ok(Self {
            description,
            plugin: Mutex::new(plugin),
        })
    }
}

impl Class for FromPlugin {
    fn name(&self) -> &str {
        &self.description.name
    }

    fn parent(&self) -> Option<&str> {
        Some(&self.description.parent)
    }

    fn icon(&self) -> Option<&str> {
        (!self.description.icon.is_empty()).then_some(&*self.description.icon)
    }

    fn menu(&self, _object: &ObjectInfo) -> Vec<MenuItem> {
        self.description.menu.clone()
    }

    fn extensions(&self) -> &[String] {
        &self.description.extensions
    }

    fn act(&self, object: &ObjectInfo, action: &str) -> Option<Result<String>> {
        let known = self.description.menu.iter().any(|(name, _)| name == action);
        if !known {
            return None;
        }
        let mut plugin = self.plugin.lock().unwrap_or_else(|e| e.into_inner());
        Some(plugin.text_with(
            "tp_act",
            &format!("{action}\n{}\n{}", object.id, object.title),
        ))
    }
}

pub struct Classes {
    classes: HashMap<String, Box<dyn Class>>,
    by_extension: HashMap<String, String>,
}

impl Default for Classes {
    fn default() -> Self {
        let mut classes = Self {
            classes: HashMap::new(),
            by_extension: HashMap::new(),
        };
        for class in built_in() {
            classes.add(Box::new(class));
        }
        classes
    }
}

impl Classes {
    pub fn add(&mut self, class: Box<dyn Class>) {
        for extension in class.extensions() {
            self.by_extension
                .insert(extension.to_lowercase(), class.name().to_owned());
        }
        self.classes.insert(class.name().to_owned(), class);
    }

    /// Adds the classes from every plugin in a folder.
    pub fn load_plugins(&mut self, dir: &Path) {
        let (plugins, mut problems) = tp_plugin::load_all(dir);
        for plugin in plugins.into_iter().filter(|plugin| plugin.has("tp_class")) {
            let path = plugin.path.clone();
            match FromPlugin::new(plugin) {
                Ok(class) if self.classes.contains_key(&class.description.parent) => {
                    self.add(Box::new(class));
                }
                Ok(class) => problems.push(format!(
                    "{}: there's no class called {}",
                    path.display(),
                    class.description.parent
                )),
                Err(error) => problems.push(format!("{}: {error}", path.display())),
            }
        }
        for problem in problems {
            tracing::warn!("skipping a plugin: {problem}");
        }
    }

    pub fn for_extension(&self, extension: &str) -> &str {
        self.by_extension
            .get(&extension.to_lowercase())
            .map_or("TPDataFile", String::as_str)
    }

    /// The class itself, then its parent, then its grandparent and so on.
    pub fn line(&self, name: &str) -> Vec<&dyn Class> {
        let mut line: Vec<&dyn Class> = Vec::new();
        let mut next = Some(name);
        while let Some(class) = next.and_then(|name| self.classes.get(name)) {
            // A plugin can't make its own parent loop forever.
            if line.len() > 16 {
                break;
            }
            line.push(class.as_ref());
            next = class.parent();
        }
        line
    }

    pub fn is_a(&self, name: &str, ancestor: &str) -> bool {
        self.line(name).iter().any(|class| class.name() == ancestor)
    }

    pub fn icon(&self, name: &str) -> String {
        self.line(name)
            .iter()
            .find_map(|class| class.icon())
            .unwrap_or("application-x-generic")
            .to_owned()
    }

    pub fn pages(&self, object: &ObjectInfo) -> Vec<String> {
        self.line(&object.class)
            .iter()
            .find_map(|class| class.pages(object))
            .unwrap_or_default()
    }

    pub fn on_drop(&self, name: &str) -> Drop {
        self.line(name)
            .iter()
            .find_map(|class| class.on_drop())
            .unwrap_or(Drop::Refuse)
    }

    pub fn menu(&self, object: &ObjectInfo) -> Vec<MenuItem> {
        self.classes
            .get(&object.class)
            .map(|class| {
                let own = class.menu(object);
                // Folders of every kind should open like folders.
                match (own.is_empty(), class.parent()) {
                    (true, Some("TPFolder")) => items(FOLDER_MENU),
                    _ => own,
                }
            })
            .unwrap_or_default()
    }

    pub fn act(&self, object: &ObjectInfo, action: &str) -> Option<Result<String>> {
        self.line(&object.class)
            .iter()
            .find_map(|class| class.act(object, action))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_class_leads_back_to_the_first() {
        let classes = Classes::default();
        for name in classes.classes.keys() {
            assert_eq!(
                classes.line(name).last().unwrap().name(),
                "TPObject",
                "{name}"
            );
        }
        assert!(classes.is_a("TPDesktop", "TPFileSystem"));
        assert!(!classes.is_a("TPPrinter", "TPFileSystem"));
        assert_eq!(classes.on_drop("TPStartup"), Drop::IntoFolder);
        assert_eq!(classes.for_extension("PNG"), "TPImageFile");
        assert_eq!(classes.for_extension("weird"), "TPDataFile");
    }
}
