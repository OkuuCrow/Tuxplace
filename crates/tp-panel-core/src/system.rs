//! Widgets about the computer itself: the clock, free space and how busy it is.

use std::cell::Cell;
use std::fs;
use std::rc::Rc;
use std::time::Duration;

use tp_common::i18n::tr;
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, glib};
use tp_ui::{icon, look};

use crate::{object, sunken};

/// Calls the function again and again until the widget is gone.
fn every(widget: &impl IsA<gtk::Widget>, seconds: u32, job: impl Fn() + 'static) {
    let weak = widget.as_ref().downgrade();
    job();
    glib::timeout_add_seconds_local(seconds, move || {
        if weak.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        job();
        glib::ControlFlow::Continue
    });
}

pub fn on_click(widget: &impl IsA<gtk::Widget>, act: impl Fn(&gtk::Widget) + 'static) {
    let click = gtk::GestureClick::new();
    click.connect_released(move |gesture, _, _, _| {
        if let Some(widget) = gesture.widget() {
            act(&widget);
        }
    });
    widget.add_controller(click);
}

pub fn clock() -> gtk::Widget {
    let label = gtk::Label::new(None);
    label.add_css_class("clock");
    let holder = sunken(&label);
    let weak = label.downgrade();
    tick(weak);
    on_click(&holder, |widget| {
        let calendar = gtk::Calendar::new();
        let popover = gtk::Popover::builder()
            .child(&calendar)
            .has_arrow(false)
            .build();
        popover.set_parent(widget);
        popover.connect_closed(|popover| {
            let popover = popover.clone();
            glib::idle_add_local_once(move || popover.unparent());
        });
        popover.popup();
    });
    holder.upcast()
}

/// Shows the time and sleeps until it changes. Without seconds that's once a minute, so the
/// processor can stay asleep.
fn tick(label: glib::WeakRef<gtk::Label>) {
    let Some(shown) = label.upgrade() else { return };
    let center = &look::current().config.center;
    let format = match (center.clock_24h, center.clock_seconds) {
        (true, true) => "%H:%M:%S",
        (true, false) => "%H:%M",
        (false, true) => "%I:%M:%S %p",
        (false, false) => "%I:%M %p",
    };
    let wait = match glib::DateTime::now_local() {
        Ok(now) => {
            shown.set_label(&now.format(format).unwrap_or_default());
            shown.set_tooltip_text(now.format("%A, %x").ok().as_deref());
            let into_second = now.microsecond() / 1000;
            let left = if center.clock_seconds {
                0
            } else {
                59 - now.second()
            };
            left * 1000 + (1000 - into_second)
        }
        Err(_) => 1000,
    };
    let wait = Duration::from_millis(wait.max(20) as u64 + 5);
    glib::timeout_add_local_once(wait, move || tick(label));
}

/// Free space, like `C: 399 MB Free`. Clicking goes on to the next drive.
pub fn drive() -> gtk::Widget {
    let label = gtk::Label::new(None);
    let holder = sunken(&label);
    let turn = Rc::new(Cell::new(0_usize));
    let refresh = {
        let (label, turn) = (label.downgrade(), turn.clone());
        move || {
            let Some(label) = label.upgrade() else { return };
            let mounts = drives();
            let Some((path, letter)) = mounts.get(turn.get() % mounts.len().max(1)) else {
                return;
            };
            let Ok(info) = rustix::fs::statvfs(path.as_str()) else {
                return;
            };
            let free = tp_ui::size_text(info.f_bavail * info.f_frsize);
            label.set_label(&format!("{letter}: {free} {}", tr("Free")));
            let size = tp_ui::size_text(info.f_blocks * info.f_frsize);
            let tip = tr("%1 of %2 free on %3")
                .replace("%1", &free)
                .replace("%2", &size)
                .replace("%3", path);
            label.set_tooltip_text(Some(&tip));
        }
    };
    every(&label, 15, refresh.clone());
    let click = gtk::GestureClick::builder().button(0).build();
    click.connect_released(move |gesture, _, _, _| match gesture.current_button() {
        1 => object::open("tp:drives"),
        _ => {
            turn.set(turn.get() + 1);
            refresh();
        }
    });
    holder.add_controller(click);
    holder.upcast()
}

/// Mounted drives that people care about, with our letters.
fn drives() -> Vec<(String, char)> {
    let text = fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    let mut seen = Vec::new();
    let mut paths = vec!["/".to_owned()];
    for line in text.lines() {
        let mut words = line.split(' ');
        let (Some(device), Some(path)) = (words.next(), words.next()) else {
            continue;
        };
        let outside = ["/media", "/run/media", "/mnt"]
            .iter()
            .any(|start| path.starts_with(start));
        if device.starts_with("/dev/") && outside && !seen.contains(&device) {
            seen.push(device);
            paths.push(path.replace("\\040", " "));
        }
    }
    paths.into_iter().zip('C'..='Z').collect()
}

/// A tiny chart of the last minute.
pub fn pulse() -> gtk::Widget {
    let area = tp_ui::pulse::chart(46, 16, 30);
    on_click(&area, |_| object::open("tp:tasks"));
    sunken(&area).upcast()
}

/// A small picture with a tip, for things like the battery.
pub fn picture(name: &str) -> gtk::Image {
    icon::image(name, 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_drive_is_c() {
        assert_eq!(drives()[0], ("/".to_owned(), 'C'));
    }
}
