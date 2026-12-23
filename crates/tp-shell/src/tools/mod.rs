//! Small programs that live inside the shell, so opening one is instant.

mod clock;
mod help;
mod note;
mod tasks;
pub mod wizard;

use tp_common::bus::ObjectInfo;
use tp_ui::gtk;
use tp_ui::gtk::prelude::*;

use crate::shell;

/// Shows an object's window. If there is one already, it just comes to the front.
pub fn open(object: &ObjectInfo) {
    let key = format!("tool:{}", object.id);
    if shell::show_existing(&key) {
        return;
    }
    let window = match object.class.as_str() {
        "TPClock" => clock::window(object),
        "TPPulse" => pulse(object),
        "TPStickyNote" => note::window(object),
        "TPHelp" => help::window(object),
        _ => tasks::window(object),
    };
    shell::remember(&key, &window);
    window.present();
}

fn pulse(object: &ObjectInfo) -> gtk::Window {
    let window = tp_ui::window(&object.title, "org.tuxplace.pulse", &object.icon, 300, 170);
    let chart = tp_ui::pulse::chart(200, 100, 90);
    chart.set_hexpand(true);
    chart.set_vexpand(true);
    let frame = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    frame.add_css_class("sunken");
    frame.append(&chart);
    window.set_child(Some(&frame));
    window
}
