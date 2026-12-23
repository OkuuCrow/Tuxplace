//! The window that greets you the very first time. It asks a few questions, and each answer
//! works right away, so you can see what you're picking.

use std::cell::Cell;
use std::rc::Rc;

use tp_common::i18n::tr;
use tp_common::Config;
use tp_notebook::{column, note};
use tp_ui::bus::or_complain;
use tp_ui::gtk;
use tp_ui::gtk::prelude::*;
use tp_ui::icon;

use crate::{actions, pages, shell};

const KEY: &str = "tool:wizard";

/// Shows the wizard, but only to someone who hasn't seen it yet.
pub fn greet() {
    if !Config::load().first_run_done {
        open();
    }
}

fn change(change: impl FnOnce(&mut Config)) {
    or_complain(Config::update(change));
}

fn switch(label: &str, on: bool, set: impl Fn(&mut Config, bool) + 'static) -> gtk::CheckButton {
    let button = gtk::CheckButton::with_mnemonic(&tr(label));
    button.set_active(on);
    button.connect_toggled(move |button| change(|config| set(config, button.is_active())));
    button
}

fn welcome() -> gtk::Box {
    let page = column();
    page.append(&note(&tr(
        "Nice to meet you! I have a few quick questions, and then the desktop is all yours.",
    )));
    page.append(&note(&tr(
        "Here everything is an object: your files, the drives, the clock and even the \
         shredder. They all work the same way, so there isn't much to learn.",
    )));
    page.append(&note(&tr(
        "You can change every answer later. They're all in System Setup.",
    )));
    page
}

fn era() -> gtk::Box {
    let page = column();
    page.append(&pages::era_choice());
    page.append(&note(&tr(
        "Click one to try it. The whole desktop changes right away.",
    )));
    page
}

fn mouse() -> gtk::Box {
    let page = column();
    page.append(&note(&tr(
        "The left button selects and opens. The right button drags things around, and if \
         you click it without moving, you get a menu.",
    )));
    let config = Config::load();
    let right = gtk::CheckButton::with_mnemonic(&tr("Drag with the _right button"));
    let left = gtk::CheckButton::with_mnemonic(&tr("Drag with the _left button, like elsewhere"));
    left.set_group(Some(&right));
    if config.mouse.drag_button == 1 {
        left.set_active(true);
    } else {
        right.set_active(true);
    }
    left.connect_toggled(|left| {
        let button = if left.is_active() { 1 } else { 2 };
        change(|config| config.mouse.drag_button = button);
    });
    page.append(&right);
    page.append(&left);
    page.append(&switch(
        "I'm left-_handed, so swap the buttons",
        config.mouse.left_handed,
        |config, on| config.mouse.left_handed = on,
    ));
    page
}

fn seeing() -> gtk::Box {
    let page = column();
    page.append(&note(&tr(
        "Small icons and text look great, but only if you can read them.",
    )));
    let access = Config::load().access;
    page.append(&switch(
        "High _contrast colors",
        access.high_contrast,
        |config, on| config.access.high_contrast = on,
    ));
    page.append(&switch("Large _icons", access.large_icons, |config, on| {
        config.access.large_icons = on
    }));
    page.append(&switch(
        "Large _pointer",
        access.large_cursor,
        |config, on| config.access.large_cursor = on,
    ));
    page
}

fn done() -> gtk::Box {
    let page = column();
    page.append(&note(&tr(
        "That's it! Here are three things worth knowing:",
    )));
    for text in [
        "Drag something out of Templates to make a new one of it.",
        "Every object has Settings. They're in its menu.",
        "Shredded something by accident? Press Ctrl+Z.",
    ] {
        page.append(&note(&format!("•  {}", tr(text))));
    }
    let tour = gtk::Button::with_mnemonic(&tr("Show me the _tour"));
    tour.set_halign(gtk::Align::Start);
    tour.connect_clicked(|_| actions::open("tp:help/welcome", None));
    page.append(&tour);
    page
}

pub fn open() {
    if shell::show_existing(KEY) {
        return;
    }
    let title = tr("Welcome to Tuxplace");
    let window = tp_ui::window(&title, "org.tuxplace.wizard", "tp-about", 540, 400);
    let steps: [(&str, gtk::Box); 5] = [
        ("Welcome to Tuxplace", welcome()),
        ("Pick a look", era()),
        ("Your mouse", mouse()),
        ("Easier to see", seeing()),
        ("All set", done()),
    ];
    let stack = gtk::Stack::new();
    stack.set_vexpand(true);
    let count = steps.len();
    for (index, (title, content)) in steps.into_iter().enumerate() {
        let page = gtk::Box::new(gtk::Orientation::Vertical, 12);
        let heading = gtk::Label::builder().label(tr(title)).xalign(0.0).build();
        heading.add_css_class("big");
        page.append(&heading);
        page.append(&content);
        stack.add_named(&page, Some(&index.to_string()));
    }

    let back = gtk::Button::with_mnemonic(&tr("_Back"));
    let next = gtk::Button::with_mnemonic(&tr("_Next"));
    let skip = gtk::Button::with_mnemonic(&tr("_Skip"));
    let count_label = gtk::Label::builder().hexpand(true).xalign(0.0).build();
    let now = Rc::new(Cell::new(0));
    let turn = {
        let (stack, back, next, skip) = (stack.clone(), back.clone(), next.clone(), skip.clone());
        let (now, count_label) = (now.clone(), count_label.clone());
        move |to: usize| {
            now.set(to);
            stack.set_visible_child_name(&to.to_string());
            let last = to + 1 == count;
            back.set_sensitive(to > 0);
            skip.set_visible(!last);
            next.set_label(&tr(if last { "_Done" } else { "_Next" }));
            let text = tr("Page %1 of %2")
                .replace("%1", &(to + 1).to_string())
                .replace("%2", &count.to_string());
            count_label.set_label(&text);
        }
    };
    turn(0);
    let (go, at) = (turn.clone(), now.clone());
    back.connect_clicked(move |_| go(at.get().saturating_sub(1)));
    let weak = window.downgrade();
    next.connect_clicked(move |_| {
        if now.get() + 1 < count {
            turn(now.get() + 1);
        } else if let Some(window) = weak.upgrade() {
            window.close();
        }
    });
    let weak = window.downgrade();
    skip.connect_clicked(move |_| {
        if let Some(window) = weak.upgrade() {
            window.close();
        }
    });

    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    for widget in [count_label.upcast_ref::<gtk::Widget>(), skip.upcast_ref()] {
        bar.append(widget);
    }
    bar.append(&back);
    bar.append(&next);
    let picture = icon::image("tp-about", 48);
    picture.set_valign(gtk::Align::Start);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    row.append(&picture);
    row.append(&stack);
    let all = gtk::Box::new(gtk::Orientation::Vertical, 10);
    for edge in ["top", "bottom", "start", "end"] {
        all.set_property(&format!("margin-{edge}"), 12);
    }
    all.append(&row);
    all.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    all.append(&bar);
    window.set_child(Some(&all));
    window.set_default_widget(Some(&next));
    next.grab_focus();
    // However it closes, once is enough.
    window.connect_close_request(|_| {
        change(|config| config.first_run_done = true);
        gtk::glib::Propagation::Proceed
    });
    shell::remember(KEY, &window);
    window.present();
}
