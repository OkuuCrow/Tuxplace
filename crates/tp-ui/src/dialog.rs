//! Small windows that say or ask something.

use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{gdk, glib};
use tp_common::i18n::tr;

use crate::icon;

fn focused_window() -> Option<gtk4::Window> {
    gtk4::Window::list_toplevels()
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk4::Window>().ok())
        .find(|window| window.is_active() && window.is_visible())
}

/// An empty dialog: a picture on the left, room for content, and buttons at the bottom. The
/// callback gets the number of the button. Escape counts as the last one.
pub fn build(
    title: &str,
    picture: &str,
    content: &impl IsA<gtk4::Widget>,
    buttons: &[&str],
    picked: impl Fn(&gtk4::Window, usize) + 'static,
) -> gtk4::Window {
    let window = crate::window(title, "org.tuxplace.Dialog", picture, -1, -1);
    window.set_resizable(false);
    // A layer surface, like the desktop, can't be a parent.
    let parent = focused_window().filter(|parent| parent.is_decorated());
    window.set_transient_for(parent.as_ref());
    window.set_modal(parent.is_some());
    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
    let image = icon::image(picture, 32);
    image.set_valign(gtk4::Align::Start);
    row.append(&image);
    content.set_hexpand(true);
    row.append(content);
    let bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    bar.set_homogeneous(true);
    bar.set_halign(gtk4::Align::Start);
    let picked = Rc::new(picked);
    for (index, label) in buttons.iter().enumerate() {
        let button = gtk4::Button::with_mnemonic(label);
        let (picked, weak) = (picked.clone(), window.downgrade());
        button.connect_clicked(move |_| {
            if let Some(window) = weak.upgrade() {
                picked(&window, index);
            }
        });
        bar.append(&button);
        if index == 0 {
            button.add_css_class("default");
            window.set_default_widget(Some(&button));
        }
    }
    let all = gtk4::Box::new(gtk4::Orientation::Vertical, 14);
    for edge in ["top", "bottom", "start", "end"] {
        all.set_property(&format!("margin-{edge}"), 14);
    }
    all.append(&row);
    all.append(&bar);
    window.set_child(Some(&all));
    let keys = gtk4::EventControllerKey::new();
    let last = buttons.len().saturating_sub(1);
    let weak = window.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            if let Some(window) = weak.upgrade() {
                picked(&window, last);
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    window.add_controller(keys);
    window
}

fn text(message: &str) -> gtk4::Label {
    gtk4::Label::builder()
        .label(message)
        .wrap(true)
        .max_width_chars(48)
        .xalign(0.0)
        .selectable(true)
        .can_focus(false)
        .build()
}

pub fn say(title: &str, picture: &str, message: &str) {
    build(title, picture, &text(message), &[&tr("OK")], |window, _| {
        window.close();
    })
    .present();
}

pub fn complain(message: &str) {
    tracing::warn!("told the user: {message}");
    say(&tr("That didn't work"), "dialog-warning", message);
}

/// Asks before doing something that can't be undone.
pub fn confirm(title: &str, message: &str, yes: &str, then: impl Fn() + 'static) {
    build(
        title,
        "dialog-question",
        &text(message),
        &[yes, &tr("Cancel")],
        move |window, button| {
            window.close();
            if button == 0 {
                then();
            }
        },
    )
    .present();
}

/// Asks for one line of text.
pub fn prompt(title: &str, message: &str, start: &str, then: impl Fn(&str) + 'static) {
    let content = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    content.append(&text(message));
    let entry = gtk4::Entry::builder()
        .text(start)
        .activates_default(true)
        .width_chars(36)
        .build();
    entry.update_property(&[gtk4::accessible::Property::Label(message)]);
    content.append(&entry);
    let field = entry.clone();
    build(
        title,
        "dialog-question",
        &content,
        &[&tr("OK"), &tr("Cancel")],
        move |window, button| {
            let text = field.text();
            window.close();
            if button == 0 && !text.trim().is_empty() {
                then(text.trim());
            }
        },
    )
    .present();
    entry.grab_focus();
}
