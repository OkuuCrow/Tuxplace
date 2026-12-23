//! Things the whole shell shares: which windows are open, and which folders are showing.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use tp_common::bus::WindowInfo;
use tp_ui::bus;
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, glib};

use crate::pane::Pane;

#[derive(Default)]
struct Shared {
    /// Open windows by a name like `folder:tp:drives` or `settings:tp:drives`.
    windows: HashMap<String, glib::WeakRef<gtk::Window>>,
    panes: Vec<Weak<Pane>>,
    minimized: Vec<WindowInfo>,
}

thread_local! {
    static SHARED: RefCell<Shared> = RefCell::default();
}

pub fn add_pane(pane: &Rc<Pane>) {
    SHARED.with_borrow_mut(|shared| {
        shared.panes.retain(|pane| pane.strong_count() > 0);
        shared.panes.push(Rc::downgrade(pane));
    });
}

pub fn panes() -> Vec<Rc<Pane>> {
    SHARED.with_borrow(|shared| shared.panes.iter().filter_map(Weak::upgrade).collect())
}

/// Shows a window that's already open. False means there isn't one.
pub fn show_existing(name: &str) -> bool {
    let window = SHARED.with_borrow(|shared| shared.windows.get(name)?.upgrade());
    window.is_some_and(|window| {
        window.present();
        true
    })
}

/// Remembers a window, so opening the same thing again just shows it.
pub fn remember(name: &str, window: &gtk::Window) {
    SHARED.with_borrow_mut(|shared| {
        shared.windows.insert(name.to_owned(), window.downgrade());
    });
    let name = name.to_owned();
    window.connect_destroy(move |_| {
        SHARED.with_borrow_mut(|shared| shared.windows.remove(&name));
        mark_open();
    });
    mark_open();
}

/// Whether something has a window right now. Its icon gets stripes then.
pub fn is_open(id: &str) -> bool {
    SHARED.with_borrow(|shared| shared.windows.contains_key(&format!("folder:{id}")))
}

fn mark_open() {
    for pane in panes() {
        pane.mark_open();
    }
}

pub fn minimized() -> Vec<WindowInfo> {
    SHARED.with_borrow(|shared| shared.minimized.clone())
}

pub fn start() {
    bus::on_objects_changed(|folder| {
        for pane in panes() {
            if pane.shows(&folder) {
                pane.changed(&folder);
            }
        }
    });
    bus::on_windows_changed(|windows| {
        let minimized: Vec<WindowInfo> = windows
            .into_iter()
            .filter(|window| window.minimized)
            .collect();
        let changed = SHARED.with_borrow_mut(|shared| {
            let same = shared.minimized == minimized;
            shared.minimized = minimized;
            !same
        });
        if changed {
            for pane in panes() {
                if pane.shows_windows() {
                    pane.reload_soon();
                }
            }
        }
    });
}
