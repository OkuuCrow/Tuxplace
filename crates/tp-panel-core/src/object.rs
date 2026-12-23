//! Buttons for objects, and the drawers they can sit in.

use std::rc::Rc;

use tp_common::bus::ObjectInfo;
use tp_common::i18n::tr;
use tp_ui::bus::{self, or_complain};
use tp_ui::carry::{self, Cargo, Item};
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, gdk, glib};
use tp_ui::{icon, menu};

pub fn open(id: &str) {
    let id = id.to_owned();
    bus::shell(move |shell| shell.open(&id), or_complain);
}

/// Asks the object model for an object. It keeps trying, because at login the panel can be
/// ready before the object model is.
pub fn look_up(id: &str, tries: u32, then: impl FnOnce(ObjectInfo) + 'static) {
    let (id, again) = (id.to_owned(), id.to_owned());
    bus::objects(
        move |om| om.get(&id),
        move |answer| match answer {
            Ok(object) => then(object),
            Err(_) if tries > 0 => {
                let wait = std::time::Duration::from_millis(400);
                glib::timeout_add_local_once(wait, move || look_up(&again, tries - 1, then));
            }
            Err(error) => tracing::warn!("{again}: {error}"),
        },
    );
}

/// A button with an object's icon. Clicking opens it, and things can be dropped on it.
/// `extra` adds entries to its menu, and `picked` hears about those. `keep` gets dropped
/// things first and hands back whatever the panel doesn't want for itself.
pub fn button(
    id: &str,
    size: i32,
    extra: &[(&str, &str)],
    picked: impl Fn(&str) + 'static,
    keep: impl Fn(Vec<Item>) -> Vec<Item> + 'static,
) -> gtk::Button {
    let button = icon::button("application-x-generic", id, size);
    button.add_css_class("object-button");
    let weak = button.downgrade();
    look_up(id, 20, move |object| {
        if let Some(button) = weak.upgrade() {
            button.set_child(Some(&icon::image(&object.icon, size)));
            button.set_tooltip_text(Some(&object.title));
            button.update_property(&[gtk::accessible::Property::Label(&object.title)]);
        }
    });
    let target = id.to_owned();
    button.connect_clicked(move |_| open(&target));

    let mut entries = menu::entries(&[("open", "Open"), ("settings", "Settings")]);
    if id == "tp:shredder" {
        entries.extend(menu::entries(&[("empty", "Empty shredder...")]));
    }
    if !extra.is_empty() {
        entries.extend(menu::entries(&[("-", "-")]));
        entries.extend(menu::entries(extra));
    }
    let click = gtk::GestureClick::builder()
        .button(gdk::BUTTON_SECONDARY)
        .build();
    let (target, picked) = (id.to_owned(), Rc::new(picked));
    click.connect_released(move |gesture, _, x, y| {
        let Some(widget) = gesture.widget() else {
            return;
        };
        gesture.set_state(gtk::EventSequenceState::Claimed);
        let (id, picked) = (target.clone(), picked.clone());
        menu::pop_up(&widget, x, y, &entries, move |action| {
            let id = id.clone();
            match action {
                "open" => open(&id),
                "settings" => bus::shell(move |shell| shell.open_settings(&id), or_complain),
                "empty" => tp_ui::dialog::confirm(
                    &tr("Empty the shredder"),
                    &tr("Everything in the shredder will be gone for good."),
                    &tr("Empty it"),
                    || bus::objects(|om| om.empty_shredder(), or_complain),
                ),
                other => picked(other),
            }
        });
    });
    button.add_controller(click);

    let source = gtk::DragSource::new();
    source.set_button(gdk::BUTTON_SECONDARY);
    source.set_actions(gdk::DragAction::COPY | gdk::DragAction::MOVE | gdk::DragAction::LINK);
    let target = id.to_owned();
    source.connect_prepare(move |_, _, _| {
        let item = Item {
            id: target.clone(),
            offset: (-16, -16),
        };
        Some(carry::provider("", &[item], &[]))
    });
    button.add_controller(source);

    let target = id.to_owned();
    carry::catch(&button, &[carry::OBJECTS], move |cargo, _, _| {
        let Cargo::Objects { action, items } = cargo else {
            return;
        };
        if items.iter().any(|item| item.id == target) {
            return;
        }
        let ids: Vec<String> = keep(items).into_iter().map(|item| item.id).collect();
        if ids.is_empty() {
            return;
        }
        let target = target.clone();
        bus::objects(
            move |om| {
                let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
                om.drop_on(&ids, &target, &action, -1, -1)
            },
            or_complain,
        );
    });
    button
}

/// Splits dropped things into launchers for the panel and files for the object below.
/// System objects can't be moved into anything, so they always become launchers, and so do
/// things that the panel has already, because then someone is only changing the order.
pub fn launchers(items: Vec<Item>, there: &[String]) -> (Vec<Item>, Vec<Item>) {
    items
        .into_iter()
        .partition(|item| item.id.starts_with("tp:") || there.contains(&item.id))
}

/// Opens a drawer: a small panel with one row per object.
pub fn open_drawer(
    over: &impl IsA<gtk::Widget>,
    side: gtk::PositionType,
    items: &[String],
    removed: impl Fn(&str) + 'static,
) {
    let list = gtk::Box::new(gtk::Orientation::Vertical, 1);
    list.add_css_class("drawer");
    let popover = gtk::Popover::builder()
        .child(&list)
        .has_arrow(false)
        .position(side)
        .build();
    popover.set_parent(over);
    let removed = Rc::new(removed);
    for id in items {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let label = gtk::Label::builder()
            .label(id)
            .xalign(0.0)
            .hexpand(true)
            .build();
        let (name, gone, weak) = (id.clone(), removed.clone(), popover.downgrade());
        let button = button(
            id,
            24,
            &[("remove", "Take it out of the drawer")],
            move |_| {
                gone(&name);
                if let Some(popover) = weak.upgrade() {
                    popover.popdown();
                }
            },
            |items| items,
        );
        row.append(&button);
        row.append(&label);
        let target = label.clone();
        look_up(id, 0, move |object| target.set_label(&object.title));
        let click = gtk::GestureClick::new();
        let (target, weak) = (id.clone(), popover.downgrade());
        click.connect_released(move |_, _, _, _| {
            open(&target);
            if let Some(popover) = weak.upgrade() {
                popover.popdown();
            }
        });
        label.add_controller(click);
        list.append(&row);
    }
    if items.is_empty() {
        list.append(&gtk::Label::new(Some(&tr(
            "Drop objects here to fill this drawer.",
        ))));
    }
    popover.connect_closed(|popover| {
        let popover = popover.clone();
        glib::idle_add_local_once(move || popover.unparent());
    });
    popover.popup();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_objects_become_launchers() {
        let item = |id: &str| Item {
            id: id.to_owned(),
            offset: (0, 0),
        };
        let items = vec![
            item("tp:drives"),
            item("/a/note.txt"),
            item("/a/app.desktop"),
        ];
        let (kept, files) = launchers(items, &["/a/app.desktop".to_owned()]);
        assert_eq!(kept, [item("tp:drives"), item("/a/app.desktop")]);
        assert_eq!(files, [item("/a/note.txt")]);
    }
}
