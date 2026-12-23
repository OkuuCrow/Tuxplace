//! Folder windows. Each one remembers its place, its size and its view.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use tp_common::bus::ObjectInfo;
use tp_common::i18n::tr;
use tp_ui::gtk;
use tp_ui::gtk::gio;
use tp_ui::gtk::prelude::*;
use tp_ui::{bus, dialog, icon, look, menu};

use crate::pane::{Kind, Pane};
use crate::{actions, shell};

/// Every folder needs its own name, so the compositor can remember where it goes.
fn app_id(folder: &str) -> String {
    let mut hasher = DefaultHasher::new();
    folder.hash(&mut hasher);
    format!("org.tuxplace.folder-{:016x}", hasher.finish())
}

pub fn open(id: &str, view: Option<Kind>) {
    let id = id.to_owned();
    let shown = id.clone();
    bus::objects(
        move |om| Ok((om.get(&id)?, om.settings(&id)?)),
        move |answer| match answer {
            Ok((object, notes)) => {
                let notes = toml::from_str(&notes).unwrap_or_default();
                show(&object, &notes, view);
            }
            Err(error) => dialog::complain(&format!("{shown}: {error}")),
        },
    );
}

fn show(object: &ObjectInfo, notes: &BTreeMap<String, String>, view: Option<Kind>) {
    let note = |key: &str| notes.get(key).map(String::as_str).unwrap_or_default();
    let name = format!("folder:{}", object.id);
    if note("open-again") != "new" && shell::show_existing(&name) {
        if let (Some(view), Some(pane)) = (
            view,
            shell::panes().into_iter().find(|pane| pane.id == object.id),
        ) {
            pane.set_kind(view);
        }
        return;
    }
    let app_id = app_id(&object.id);
    let number = |key: &str, usual: i32| note(key).parse().unwrap_or(usual);
    let window = tp_ui::window(
        &object.title,
        &app_id,
        &object.icon,
        number("window-width", 480),
        number("window-height", 300),
    );
    let pane = Pane::new(&object.id);
    if let Some(view) = view {
        pane.set_kind(view);
    }
    pane.reload_soon();

    let actions = {
        let pane = Rc::downgrade(&pane);
        menu::actions(move |action| {
            if let Some(pane) = pane.upgrade() {
                pane.run_on_chosen(action);
            }
        })
    };
    window.insert_action_group("menu", Some(&actions));
    let menu_bar = gtk::PopoverMenuBar::from_model(Some(&menu_bar()));
    let toolbar = toolbar(&pane);
    let status = gtk::Label::builder().xalign(0.0).build();
    status.add_css_class("status-line");
    let line = status.clone();
    pane.on_status(move |text| line.set_label(text));

    let inside = gtk::Frame::new(None);
    inside.add_css_class("sunken");
    inside.set_child(Some(&pane.widget));
    let all = gtk::Box::new(gtk::Orientation::Vertical, 0);
    all.append(&menu_bar);
    all.append(&toolbar);
    all.append(&inside);
    all.append(&status);
    window.set_child(Some(&all));
    look::follow(&all, move |_, look| {
        menu_bar.set_visible(look.file.folder.menu_bar);
        toolbar.set_visible(look.file.folder.toolbar);
        status.set_visible(look.file.folder.status_line);
    });

    shell::remember(&name, &window);
    remember_place(&window, &pane, &app_id);
    let place = (
        note("window-x").parse::<i32>(),
        note("window-y").parse::<i32>(),
    );
    let ready = window.clone();
    // The window keeps its pane alive. When it closes, both go away.
    window.connect_destroy(move |_| {
        let _ = &pane;
    });
    match place {
        (Ok(x), Ok(y)) => bus::windows(
            move |wm| wm.place(&app_id, x, y),
            // Without our compositor it just opens wherever.
            move |_| ready.present(),
        ),
        _ => ready.present(),
    }
}

/// Saves where the window was when it closes.
fn remember_place(window: &gtk::Window, pane: &Rc<Pane>, app_id: &str) {
    let (id, app_id) = (pane.id.clone(), app_id.to_owned());
    window.connect_close_request(move |window| {
        let size = (window.width(), window.height());
        let (id, app_id) = (id.clone(), app_id.clone());
        let maximized = window.is_maximized();
        bus::ask(
            move || {
                let connection = bus::session()?;
                let wm = tp_common::bus::WindowManagerProxyBlocking::new(connection)
                    .map_err(bus::message)?;
                let windows = wm.windows().unwrap_or_default();
                let place = windows
                    .iter()
                    .find(|window| window.app_id == app_id)
                    .map(|window| (window.x, window.y));
                let om = tp_common::bus::ObjectModelProxyBlocking::new(connection)
                    .map_err(bus::message)?;
                let save = |key: &str, value: i32| {
                    om.set_setting(&id, key, &value.to_string())
                        .map_err(bus::message)
                };
                // A maximized window's size isn't the one to remember.
                if !maximized {
                    save("window-width", size.0)?;
                    save("window-height", size.1)?;
                    if let Some((x, y)) = place {
                        save("window-x", x)?;
                        save("window-y", y)?;
                    }
                }
                Ok(())
            },
            |answer| {
                if let Err(error) = answer {
                    tracing::warn!("couldn't save where a window was: {error}");
                }
            },
        );
        gtk::glib::Propagation::Proceed
    });
}

fn menu_bar() -> gio::Menu {
    let bar = gio::Menu::new();
    let add = |title: &str, entries: &[(&str, &str)]| {
        bar.append_submenu(Some(&tr(title)), &menu::model(&menu::entries(entries)));
    };
    add(
        "Folder",
        &[
            ("new-folder", "New folder"),
            ("find", "Find..."),
            ("up", "Open parent"),
            ("-", "-"),
            ("folder-settings", "Settings"),
            ("-", "-"),
            ("close-window", "Close"),
        ],
    );
    add(
        "Edit",
        &[
            ("undo", "Undo"),
            ("-", "-"),
            ("select-all", "Select all"),
            ("select-none", "Deselect all"),
        ],
    );
    add(
        "View",
        &[
            ("view:icon", "Icons"),
            ("view:tree", "Tree"),
            ("view:details", "Details"),
            ("-", "-"),
            ("sort:name", "Sort|By name"),
            ("sort:class", "Sort|By kind"),
            ("sort:size", "Sort|By size"),
            ("sort:modified", "Sort|By last change"),
            ("arrange", "Arrange"),
            ("refresh", "Refresh"),
        ],
    );
    add(
        "Selected",
        &[
            ("open", "Open"),
            ("settings", "Settings"),
            ("rename", "Rename"),
            ("copy", "Make a copy"),
            ("shadow", "Create shadow"),
            ("-", "-"),
            ("shred", "Shred"),
        ],
    );
    add(
        "Help",
        &[
            ("help:guide", "User guide"),
            ("help:keys", "Keys and mouse"),
        ],
    );
    bar
}

fn toolbar(pane: &Rc<Pane>) -> gtk::Box {
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 1);
    bar.add_css_class("toolbar");
    let groups: [&[(&str, &str, &str)]; 3] = [
        &[
            ("up", "go-up", "Open parent"),
            ("undo", "edit-undo", "Undo"),
            ("find", "edit-find", "Find"),
        ],
        &[
            ("view:icon", "view-grid", "Icons"),
            ("view:tree", "view-list-tree", "Tree"),
            ("view:details", "view-list", "Details"),
        ],
        &[
            ("settings", "document-properties", "Settings"),
            ("shred", "edit-delete", "Shred"),
        ],
    ];
    for (index, group) in groups.iter().enumerate() {
        if index > 0 {
            let line = gtk::Separator::new(gtk::Orientation::Vertical);
            line.set_margin_start(4);
            line.set_margin_end(4);
            bar.append(&line);
        }
        for (action, picture, tip) in *group {
            let button = icon::button(picture, &tr(tip), 16);
            let weak = Rc::downgrade(pane);
            button.connect_clicked(move |_| {
                if let Some(pane) = weak.upgrade() {
                    pane.run_on_chosen(action);
                }
            });
            bar.append(&button);
        }
    }
    bar
}

/// The folder that this one is in.
pub fn open_parent(id: &str) {
    let id = id.to_owned();
    if let Some((parent, _)) = id.strip_prefix("tp:").and_then(|id| id.rsplit_once('/')) {
        actions::open(&format!("tp:{parent}"), None);
        return;
    }
    let parent = std::path::Path::new(&id)
        .parent()
        .filter(|parent| parent.is_absolute());
    if let Some(parent) = parent {
        actions::open(&parent.to_string_lossy(), None);
    }
}
