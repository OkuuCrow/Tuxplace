//! A clock with hands.

use std::f64::consts::TAU;
use std::time::Duration;

use tp_common::bus::ObjectInfo;
use tp_common::Color;
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, cairo, glib};
use tp_ui::look;

fn set(context: &cairo::Context, color: Color) {
    let part = |value: u8| f64::from(value) / 255.0;
    context.set_source_rgb(part(color.r), part(color.g), part(color.b));
}

/// The end of a hand. `turn` goes from 0 to 1, and 0 is at the top.
fn spot(center: (f64, f64), turn: f64, length: f64) -> (f64, f64) {
    let angle = turn * TAU;
    (
        center.0 + angle.sin() * length,
        center.1 - angle.cos() * length,
    )
}

fn draw(context: &cairo::Context, width: f64, height: f64, time: (i32, i32, i32)) {
    let colors = &look::current().skin.colors;
    let center = ((width / 2.0).floor(), (height / 2.0).floor());
    let size = (width.min(height) / 2.0 - 6.0).max(10.0);
    set(context, colors.field);
    // Drawing onto a widget can't fail in a way that anyone could fix.
    let _ = context.paint();
    for mark in 0..60 {
        let (x, y) = spot(center, f64::from(mark) / 60.0, size - 3.0);
        let big = mark % 5 == 0;
        let half = if big { 2.5 } else { 0.5 };
        set(
            context,
            if big {
                colors.active_title
            } else {
                colors.shadow
            },
        );
        context.rectangle(
            (x - half).round(),
            (y - half).round(),
            half * 2.0,
            half * 2.0,
        );
        let _ = context.fill();
    }
    let (hour, minute, second) = (f64::from(time.0), f64::from(time.1), f64::from(time.2));
    let hands = [
        ((hour + minute / 60.0) / 12.0, 0.55, 5.0, colors.text),
        ((minute + second / 60.0) / 60.0, 0.82, 3.0, colors.text),
        (second / 60.0, 0.86, 1.0, Color::new(0xC0, 0, 0)),
    ];
    for (turn, length, thick, color) in hands {
        let tip = spot(center, turn, size * length);
        let tail = spot(center, turn + 0.5, size * 0.12);
        set(context, color);
        context.set_line_width(thick);
        context.move_to(tail.0, tail.1);
        context.line_to(tip.0, tip.1);
        let _ = context.stroke();
    }
    set(context, colors.text);
    context.arc(center.0, center.1, 4.0, 0.0, TAU);
    let _ = context.fill();
}

pub fn window(object: &ObjectInfo) -> gtk::Window {
    let window = tp_ui::window(&object.title, "org.tuxplace.clock", &object.icon, 200, 230);
    let face = gtk::DrawingArea::builder()
        .hexpand(true)
        .vexpand(true)
        .build();
    face.set_draw_func(|_, context, width, height| {
        let time = glib::DateTime::now_local()
            .map_or((0, 0, 0), |now| (now.hour(), now.minute(), now.second()));
        draw(context, f64::from(width), f64::from(height), time);
    });
    look::follow(&face, |face, _| face.queue_draw());
    let frame = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    frame.add_css_class("sunken");
    frame.append(&face);
    let date = gtk::Label::new(None);
    let all = gtk::Box::new(gtk::Orientation::Vertical, 3);
    all.append(&frame);
    all.append(&date);
    window.set_child(Some(&all));
    tick(face.downgrade(), date.downgrade());
    window
}

fn tick(face: glib::WeakRef<gtk::DrawingArea>, date: glib::WeakRef<gtk::Label>) {
    let (Some(clock), Some(label)) = (face.upgrade(), date.upgrade()) else {
        return;
    };
    let mut wait = 1000;
    if let Ok(now) = glib::DateTime::now_local() {
        label.set_label(&now.format("%A, %x").unwrap_or_default());
        // Starting right after the second changes keeps the hand from jumping around.
        wait = 1000 - now.microsecond() / 1000;
    }
    clock.queue_draw();
    let wait = Duration::from_millis(wait.clamp(20, 1000) as u64 + 5);
    glib::timeout_add_local_once(wait, move || tick(face, date));
}

#[cfg(test)]
mod tests {
    use super::spot;

    #[test]
    fn hands_point_the_right_way() {
        let near =
            |(x, y): (f64, f64), (a, b): (f64, f64)| (x - a).abs() < 1e-9 && (y - b).abs() < 1e-9;
        assert!(near(spot((0.0, 0.0), 0.0, 10.0), (0.0, -10.0)));
        assert!(near(spot((0.0, 0.0), 0.25, 10.0), (10.0, 0.0)));
        assert!(near(spot((0.0, 0.0), 0.5, 10.0), (0.0, 10.0)));
    }
}
