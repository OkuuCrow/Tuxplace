//! The little gray windows in the corner.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use gtk4_layer_shell::{Edge, Layer, LayerShell};
use tp_common::audio;
use tp_common::i18n::tr;
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, gdk, glib, pango};
use tp_ui::icon;

use crate::server::{Notification, Picture, Reason, Server, Urgency};

/// More than this would cover up the whole screen.
const MOST: usize = 5;

struct Popup {
    id: u32,
    widget: gtk::Widget,
    timer: Option<glib::SourceId>,
}

pub struct Popups {
    window: gtk::Window,
    list: gtk::Box,
    shown: RefCell<Vec<Popup>>,
    server: Server,
}

fn picture(picture: &Picture) -> gdk::MemoryTexture {
    let format = if picture.alpha {
        gdk::MemoryFormat::R8g8b8a8
    } else {
        gdk::MemoryFormat::R8g8b8
    };
    gdk::MemoryTexture::new(
        picture.width,
        picture.height,
        format,
        &glib::Bytes::from(&picture.bytes),
        picture.stride as usize,
    )
}

/// Apps may use a bit of HTML. If it's broken, I show the text exactly as it came.
fn markup(text: &str) -> String {
    if pango::parse_markup(&without_links(text), '\0').is_ok() {
        text.to_owned()
    } else {
        glib::markup_escape_text(text).into()
    }
}

/// Labels understand links, but the function that checks the markup doesn't.
fn without_links(text: &str) -> String {
    let mut rest = text;
    let mut result = String::new();
    while let Some(start) = rest.find("<a ") {
        let Some(end) = rest[start..].find('>') else {
            break;
        };
        result.push_str(&rest[..start]);
        result.push_str("<span>");
        rest = &rest[start + end + 1..];
    }
    result.push_str(rest);
    result.replace("</a>", "</span>")
}

fn time_to_stay(notification: &Notification) -> Option<Duration> {
    match (notification.timeout, notification.urgency) {
        (0, _) | (..=-1, Urgency::Critical) => None,
        (..=-1, Urgency::Low) => Some(Duration::from_secs(4)),
        (..=-1, Urgency::Normal) => Some(Duration::from_secs(7)),
        (wanted, _) => Some(Duration::from_millis(wanted.clamp(1000, 60_000) as u64)),
    }
}

impl Popups {
    pub fn new(server: Server) -> Rc<Self> {
        let window = gtk::Window::builder().title(tr("Notifications")).build();
        window.init_layer_shell();
        window.set_namespace(Some("tuxplace-notifications"));
        window.set_layer(Layer::Overlay);
        for edge in [Edge::Top, Edge::Right] {
            window.set_anchor(edge, true);
            window.set_margin(edge, 8);
        }
        window.add_css_class("see-through");
        let list = gtk::Box::new(gtk::Orientation::Vertical, 6);
        window.set_child(Some(&list));
        Rc::new(Self {
            window,
            list,
            shown: RefCell::default(),
            server,
        })
    }

    pub fn show(self: &Rc<Self>, notification: Notification) {
        let widget = self.build(&notification);
        let timer = time_to_stay(&notification).map(|wait| {
            let (me, id) = (self.clone(), notification.id);
            glib::timeout_add_local_once(wait, move || {
                // It just went off, so there's nothing left to cancel.
                if let Some(popup) = me.shown.borrow_mut().iter_mut().find(|p| p.id == id) {
                    popup.timer = None;
                }
                me.close(id, Reason::Expired);
            })
        });
        let popup = Popup {
            id: notification.id,
            widget: widget.clone(),
            timer,
        };
        let mut shown = self.shown.borrow_mut();
        match shown.iter().position(|popup| popup.id == notification.id) {
            // An update replaces the old one right where it was.
            Some(index) => {
                let old = std::mem::replace(&mut shown[index], popup);
                self.list.insert_child_after(&widget, Some(&old.widget));
                self.list.remove(&old.widget);
                if let Some(timer) = old.timer {
                    timer.remove();
                }
            }
            None => {
                self.list.append(&widget);
                shown.push(popup);
                if !notification.silent {
                    audio::play("notification");
                }
            }
        }
        let oldest = (shown.len() > MOST).then(|| shown[0].id);
        drop(shown);
        if let Some(id) = oldest {
            self.close(id, Reason::Expired);
        }
        self.window.present();
    }

    pub fn close(&self, id: u32, reason: Reason) {
        let mut shown = self.shown.borrow_mut();
        let Some(index) = shown.iter().position(|popup| popup.id == id) else {
            return;
        };
        let popup = shown.remove(index);
        if let Some(timer) = popup.timer {
            timer.remove();
        }
        self.list.remove(&popup.widget);
        if shown.is_empty() {
            self.window.set_visible(false);
        } else {
            // Without this the window would keep its old, bigger size.
            self.window.set_default_size(-1, -1);
        }
        self.server.closed(id, reason);
    }

    fn build(self: &Rc<Self>, notification: &Notification) -> gtk::Widget {
        let id = notification.id;
        let image = match &notification.picture {
            Some(sent) => {
                let image = gtk::Image::from_paintable(Some(&picture(sent)));
                image.set_pixel_size(48);
                image
            }
            None if Path::new(&notification.icon).is_absolute() => {
                let image = gtk::Image::from_file(&notification.icon);
                image.set_pixel_size(48);
                image
            }
            None => {
                let fallback = match notification.urgency {
                    Urgency::Critical => "dialog-warning",
                    _ => "dialog-information",
                };
                let known =
                    gtk::IconTheme::for_display(&gtk::prelude::WidgetExt::display(&self.window))
                        .has_icon(&notification.icon);
                let name = if known { &notification.icon } else { fallback };
                icon::image(name, 32)
            }
        };
        image.set_valign(gtk::Align::Start);
        let label = |text: &str| {
            gtk::Label::builder()
                .label(text)
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(pango::WrapMode::WordChar)
                .width_chars(30)
                .max_width_chars(40)
                .lines(8)
                .ellipsize(pango::EllipsizeMode::End)
                .build()
        };
        let title = label(&notification.title);
        title.add_css_class("heading");
        let words = gtk::Box::new(gtk::Orientation::Vertical, 3);
        words.set_hexpand(true);
        words.append(&title);
        if !notification.text.is_empty() {
            let text = label("");
            text.set_markup(&markup(&notification.text));
            words.append(&text);
        }
        if !notification.app.is_empty() {
            let app = label(&notification.app);
            app.add_css_class("dim-label");
            words.append(&app);
        }
        let close = gtk::Button::with_label("×");
        close.set_valign(gtk::Align::Start);
        close.add_css_class("small-button");
        close.set_tooltip_text(Some(&tr("Close")));
        close.update_property(&[gtk::accessible::Property::Label(&tr("Close"))]);
        let me = self.clone();
        close.connect_clicked(move |_| me.close(id, Reason::Dismissed));
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row.append(&image);
        row.append(&words);
        row.append(&close);

        let all = gtk::Box::new(gtk::Orientation::Vertical, 8);
        all.add_css_class("notification");
        if notification.urgency == Urgency::Critical {
            all.add_css_class("critical");
        }
        all.append(&row);
        // "default" is what happens when someone clicks the notification itself.
        let default = notification
            .actions
            .iter()
            .any(|(name, _)| name == "default");
        let named: Vec<_> = notification
            .actions
            .iter()
            .filter(|(name, _)| name != "default")
            .collect();
        if !named.is_empty() {
            let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            bar.set_halign(gtk::Align::End);
            for (name, text) in named {
                let button = gtk::Button::with_label(text);
                let (me, name) = (self.clone(), name.clone());
                button.connect_clicked(move |_| {
                    me.server.picked(id, &name);
                    me.close(id, Reason::Dismissed);
                });
                bar.append(&button);
            }
            all.append(&bar);
        }
        let click = gtk::GestureClick::new();
        let me = self.clone();
        click.connect_released(move |_, _, _, _| {
            if default {
                me.server.picked(id, "default");
            }
            me.close(id, Reason::Dismissed);
        });
        all.add_controller(click);
        all.upcast()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_markup_becomes_plain_text() {
        assert_eq!(markup("<b>hi</b>"), "<b>hi</b>");
        assert_eq!(markup("a & b < c"), "a &amp; b &lt; c");
        let link = "<a href=\"https://example.org\">look</a>";
        assert_eq!(markup(link), link);
    }

    #[test]
    fn important_ones_stay() {
        let make = |timeout, urgency| {
            time_to_stay(&Notification {
                timeout,
                urgency,
                ..Notification::default()
            })
        };
        assert_eq!(make(-1, Urgency::Critical), None);
        assert_eq!(make(0, Urgency::Low), None);
        assert_eq!(make(1, Urgency::Low), Some(Duration::from_secs(1)));
        assert_eq!(make(-1, Urgency::Normal), Some(Duration::from_secs(7)));
    }
}
