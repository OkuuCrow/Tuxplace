//! Everything both panels need: the window that sticks to a screen edge, object buttons,
//! drawers, and widgets like the clock and the tray.
#![forbid(unsafe_code)]

pub mod host;
pub mod object;
mod plugin;
mod status;
mod system;
mod tray;
mod windows;

use tp_ui::gtk;

pub use windows::pager;

/// One thing on a panel. Built-in widgets and WebAssembly plugins both look like this.
pub trait PanelWidget {
    /// The name that goes into the settings.
    fn name(&self) -> &str;
    /// Makes the widget. `None` means it makes no sense here, like a battery on a desktop
    /// computer.
    fn build(&self) -> Option<gtk::Widget>;
}

type Build = fn() -> gtk::Widget;

struct BuiltIn {
    name: &'static str,
    build: Build,
}

impl PanelWidget for BuiltIn {
    fn name(&self) -> &str {
        self.name
    }

    fn build(&self) -> Option<gtk::Widget> {
        Some((self.build)())
    }
}

/// Every widget that can go on a panel. The panels add a few of their own.
pub fn widgets() -> Vec<Box<dyn PanelWidget>> {
    let built_in: [(&'static str, Build); 9] = [
        ("drive", system::drive),
        ("windows", windows::list),
        ("pager", windows::pager),
        ("pulse", system::pulse),
        ("tray", tray::build),
        ("volume", status::volume),
        ("battery", status::battery),
        ("network", status::network),
        ("clock", system::clock),
    ];
    let mut all: Vec<Box<dyn PanelWidget>> = built_in
        .into_iter()
        .map(|(name, build)| Box::new(BuiltIn { name, build }) as Box<dyn PanelWidget>)
        .collect();
    all.extend(plugin::load());
    all
}

/// Puts a sunken edge around a widget.
fn sunken(child: &impl gtk::prelude::IsA<gtk::Widget>) -> gtk::Box {
    use gtk::prelude::*;
    let holder = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    holder.add_css_class("field-box");
    holder.append(child);
    holder
}
