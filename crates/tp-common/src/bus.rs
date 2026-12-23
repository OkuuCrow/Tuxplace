//! D-Bus names and typed clients for our own interfaces. doc/architecture.md describes them.

use serde::{Deserialize, Serialize};
use zbus::zvariant::Type;

pub const OBJECT_MODEL: &str = "org.tuxplace.ObjectModel";
pub const SESSION: &str = "org.tuxplace.Session";
pub const WINDOW_MANAGER: &str = "org.tuxplace.WindowManager";
pub const SHELL: &str = "org.tuxplace.Shell";
pub const OSD: &str = "org.tuxplace.Osd";

/// What the panels need to know about one window.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct WindowInfo {
    pub id: u32,
    pub title: String,
    pub app_id: String,
    pub active: bool,
    pub minimized: bool,
    pub maximized: bool,
    pub desktop: u32,
    pub x: i32,
    pub y: i32,
}

/// A screen and how it's set up.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct ScreenInfo {
    pub name: String,
    pub description: String,
    /// Like "1920x1080@60".
    pub mode: String,
    pub modes: Vec<String>,
    pub scale: f64,
    pub transform: String,
    pub x: i32,
    pub y: i32,
}

/// One object, the way `tp-om` describes it to everyone else.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct ObjectInfo {
    /// A path for files, or something like `tp:shredder`.
    pub id: String,
    pub class: String,
    pub title: String,
    pub icon: String,
    /// The real file, or empty if there isn't one.
    pub path: String,
    /// The original, if this is a shadow.
    pub target: String,
    /// Where it sits in its folder. Negative means nobody placed it yet.
    pub x: i32,
    pub y: i32,
    pub size: u64,
    pub modified: i64,
    pub is_folder: bool,
    pub is_shadow: bool,
    pub is_template: bool,
    pub text_color: String,
    pub font: String,
}

#[zbus::proxy(
    interface = "org.tuxplace.ObjectModel",
    default_service = "org.tuxplace.ObjectModel",
    default_path = "/org/tuxplace/ObjectModel"
)]
pub trait ObjectModel {
    fn list(&self, folder: &str) -> zbus::Result<Vec<ObjectInfo>>;
    fn get(&self, id: &str) -> zbus::Result<ObjectInfo>;
    fn menu(&self, id: &str) -> zbus::Result<Vec<(String, String)>>;
    fn pages(&self, id: &str) -> zbus::Result<Vec<String>>;
    fn settings(&self, id: &str) -> zbus::Result<String>;
    fn set_setting(&self, id: &str, key: &str, value: &str) -> zbus::Result<()>;
    fn set_position(&self, id: &str, x: i32, y: i32) -> zbus::Result<()>;
    fn create(&self, template: &str, folder: &str, x: i32, y: i32) -> zbus::Result<String>;
    fn make_template(&self, id: &str) -> zbus::Result<String>;
    fn rename(&self, id: &str, title: &str) -> zbus::Result<String>;
    fn drop_on(
        &self,
        sources: &[&str],
        target: &str,
        action: &str,
        x: i32,
        y: i32,
    ) -> zbus::Result<Vec<String>>;
    fn shred(&self, ids: &[&str]) -> zbus::Result<u32>;
    fn restore(&self, token: u32) -> zbus::Result<Vec<String>>;
    fn undo(&self) -> zbus::Result<Vec<String>>;
    fn delete_forever(&self, ids: &[&str]) -> zbus::Result<()>;
    fn empty_shredder(&self) -> zbus::Result<()>;
    /// Runs a menu item that belongs to the class, like "mount" or "eject".
    fn act(&self, id: &str, action: &str) -> zbus::Result<String>;
    fn find(&self, folder: &str, text: &str) -> zbus::Result<Vec<ObjectInfo>>;
    #[zbus(signal)]
    fn changed(&self, folder: String) -> zbus::Result<()>;
}

#[zbus::proxy(
    interface = "org.tuxplace.WindowManager",
    default_service = "org.tuxplace.WindowManager",
    default_path = "/org/tuxplace/WindowManager"
)]
pub trait WindowManager {
    fn windows(&self) -> zbus::Result<Vec<WindowInfo>>;
    fn activate(&self, id: u32) -> zbus::Result<()>;
    fn minimize(&self, id: u32) -> zbus::Result<()>;
    fn close(&self, id: u32) -> zbus::Result<()>;
    fn desktops(&self) -> zbus::Result<(u32, u32)>;
    fn switch_desktop(&self, index: u32) -> zbus::Result<()>;
    fn show_window_list(&self) -> zbus::Result<()>;
    fn reload(&self) -> zbus::Result<()>;
    fn screens(&self) -> zbus::Result<Vec<ScreenInfo>>;
    fn screenshot(&self, path: &str) -> zbus::Result<()>;
    fn set_screens_on(&self, on: bool) -> zbus::Result<()>;
    fn drop_color(&self, color: &str) -> zbus::Result<bool>;
    fn drop_font(&self, font: &str) -> zbus::Result<bool>;
    fn place(&self, app_id: &str, x: i32, y: i32) -> zbus::Result<()>;
    #[zbus(signal)]
    fn windows_changed(&self) -> zbus::Result<()>;
    #[zbus(signal)]
    fn quick_menu(&self) -> zbus::Result<()>;
}

#[zbus::proxy(
    interface = "org.tuxplace.Session",
    default_service = "org.tuxplace.Session",
    default_path = "/org/tuxplace/Session"
)]
pub trait Session {
    fn era(&self) -> zbus::Result<u8>;
    fn set_era(&self, era: u8) -> zbus::Result<()>;
    fn lock(&self) -> zbus::Result<()>;
    fn logout(&self) -> zbus::Result<()>;
    /// "poweroff", "reboot", "suspend" or "hibernate".
    fn power(&self, action: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    fn era_changed(&self, era: u8) -> zbus::Result<()>;
}

#[zbus::proxy(
    interface = "org.tuxplace.Shell",
    default_service = "org.tuxplace.Shell",
    default_path = "/org/tuxplace/Shell"
)]
pub trait Shell {
    fn open(&self, id: &str) -> zbus::Result<()>;
    fn open_settings(&self, id: &str) -> zbus::Result<()>;
    fn show(&self, what: &str) -> zbus::Result<()>;
}

#[zbus::proxy(
    interface = "org.tuxplace.Osd",
    default_service = "org.tuxplace.Osd",
    default_path = "/org/tuxplace/Osd"
)]
pub trait Osd {
    fn show_level(&self, icon: &str, percent: u32) -> zbus::Result<()>;
}
