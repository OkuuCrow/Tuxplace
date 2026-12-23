//! Pop-up menus.

use std::cell::Cell;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{gdk, gio, glib};

/// Turns entries into a menu. `-` starts a new group and `Open|Settings` goes into a
/// submenu called Open.
pub fn model(entries: &[(String, String)]) -> gio::Menu {
    let menu = gio::Menu::new();
    let mut section = gio::Menu::new();
    let mut submenu: Option<(String, gio::Menu)> = None;
    for (action, label) in entries {
        if action == "-" {
            menu.append_section(None, &section);
            section = gio::Menu::new();
            submenu = None;
            continue;
        }
        let (parent, text) = match label.split_once('|') {
            Some((parent, text)) => (Some(parent), text),
            None => (None, label.as_str()),
        };
        let item = gio::MenuItem::new(Some(text), None);
        item.set_action_and_target_value(Some("menu.pick"), Some(&action.to_variant()));
        let Some(parent) = parent else {
            submenu = None;
            section.append_item(&item);
            continue;
        };
        let same = submenu.as_ref().is_some_and(|(name, _)| name == parent);
        if !same {
            let new = gio::Menu::new();
            section.append_submenu(Some(parent), &new);
            submenu = Some((parent.to_owned(), new));
        }
        if let Some((_, submenu)) = &submenu {
            submenu.append_item(&item);
        }
    }
    menu.append_section(None, &section);
    menu
}

/// The action that every entry in our menus triggers.
pub fn actions(picked: impl Fn(&str) + 'static) -> gio::SimpleActionGroup {
    let group = gio::SimpleActionGroup::new();
    let action = gio::SimpleAction::new("pick", Some(glib::VariantTy::STRING));
    action.connect_activate(move |_, value| {
        if let Some(text) = value.and_then(|value| value.str()) {
            picked(text);
        }
    });
    group.add_action(&action);
    group
}

/// Shows a menu at a spot inside of a widget.
pub fn pop_up(
    parent: &impl IsA<gtk4::Widget>,
    x: f64,
    y: f64,
    entries: &[(String, String)],
    picked: impl Fn(&str) + 'static,
) {
    let popover =
        gtk4::PopoverMenu::from_model_full(&model(entries), gtk4::PopoverMenuFlags::NESTED);
    popover.set_parent(parent);
    popover.set_has_arrow(false);
    popover.set_halign(gtk4::Align::Start);
    popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    popover.insert_action_group("menu", Some(&actions(picked)));
    let gone = Rc::new(Cell::new(false));
    popover.connect_closed(move |popover| {
        // The entry's action runs after this, so the menu has to live a little longer.
        if !gone.replace(true) {
            let popover = popover.clone();
            glib::idle_add_local_once(move || popover.unparent());
        }
    });
    popover.popup();
}

/// A shorter way to write entries.
pub fn entries(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(action, label)| {
            let label: Vec<String> = label.split('|').map(tp_common::i18n::tr).collect();
            ((*action).to_owned(), label.join("|"))
        })
        .collect()
}
