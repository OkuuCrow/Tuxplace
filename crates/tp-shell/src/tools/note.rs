//! Sticky notes. A note is just a small text file, and it saves itself while you type.

use std::fs;
use std::path::PathBuf;

use tp_common::bus::ObjectInfo;
use tp_common::paths;
use tp_notebook::calm;
use tp_ui::dialog;
use tp_ui::gtk;
use tp_ui::gtk::prelude::*;

pub fn window(object: &ObjectInfo) -> gtk::Window {
    let path = PathBuf::from(&object.path);
    let window = tp_ui::window(&object.title, "org.tuxplace.note", &object.icon, 220, 200);
    let text = gtk::TextView::builder()
        .wrap_mode(gtk::WrapMode::WordChar)
        .left_margin(8)
        .right_margin(8)
        .top_margin(6)
        .bottom_margin(6)
        .build();
    text.add_css_class("sticky-note");
    let buffer = text.buffer();
    match fs::read_to_string(&path) {
        Ok(words) => buffer.set_text(&words),
        Err(error) => {
            // Typing into it would replace whatever is in there.
            text.set_editable(false);
            dialog::complain(&format!("{}: {error}", object.title));
        }
    }
    buffer.set_modified(false);
    let save = {
        let buffer = buffer.clone();
        move || {
            if !buffer.is_modified() {
                return;
            }
            let words = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
            match paths::write_in_place(&path, words.as_bytes()) {
                Ok(()) => buffer.set_modified(false),
                Err(error) => dialog::complain(&format!("{}: {error}", path.display())),
            }
        }
    };
    let later = calm(800, save.clone());
    buffer.connect_changed(move |_| later());
    window.connect_close_request(move |_| {
        save();
        gtk::glib::Propagation::Proceed
    });
    let scroller = gtk::ScrolledWindow::builder().child(&text).build();
    scroller.add_css_class("sticky-note");
    window.set_child(Some(&scroller));
    window
}
