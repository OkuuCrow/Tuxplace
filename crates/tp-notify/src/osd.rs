//! The bar for volume and brightness. OSD is short for "on-screen display".

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gtk4_layer_shell::{Edge, Layer, LayerShell};
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, glib};
use tp_ui::icon;

pub struct Osd {
    window: gtk::Window,
    image: gtk::Image,
    bar: gtk::ProgressBar,
    number: gtk::Label,
    timer: Rc<RefCell<Option<glib::SourceId>>>,
}

impl Osd {
    pub fn new() -> Self {
        let window = gtk::Window::builder().build();
        window.init_layer_shell();
        window.set_namespace(Some("tuxplace-osd"));
        window.set_layer(Layer::Overlay);
        window.set_anchor(Edge::Bottom, true);
        window.set_margin(Edge::Bottom, 90);
        window.add_css_class("see-through");
        let image = icon::image("audio-volume-high", 32);
        let bar = gtk::ProgressBar::builder()
            .valign(gtk::Align::Center)
            .width_request(200)
            .build();
        let number = gtk::Label::builder().width_chars(4).xalign(1.0).build();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.add_css_class("notification");
        row.append(&image);
        row.append(&bar);
        row.append(&number);
        window.set_child(Some(&row));
        Self {
            window,
            image,
            bar,
            number,
            timer: Rc::default(),
        }
    }

    pub fn show(&self, picture: &str, percent: u32) {
        icon::set(&self.image, picture, 32);
        self.bar.set_fraction(f64::from(percent.min(100)) / 100.0);
        self.number.set_label(&format!("{percent}%"));
        self.window.present();
        let (window, timer) = (self.window.clone(), self.timer.clone());
        let new = glib::timeout_add_local_once(Duration::from_millis(1400), move || {
            timer.take();
            window.set_visible(false);
        });
        if let Some(old) = self.timer.replace(Some(new)) {
            old.remove();
        }
    }
}
