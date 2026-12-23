//! Small pictures of what an era or a color scheme looks like.

use gtk4::prelude::*;
use gtk4::{cairo, gdk};
use tp_common::skin::{Colors, Scheme};
use tp_common::{Color, Era, EraFile, Skin};

use crate::background::wallpaper_path;

fn set(context: &cairo::Context, color: Color) {
    let part = |value: u8| f64::from(value) / 255.0;
    context.set_source_rgb(part(color.r), part(color.g), part(color.b));
}

fn fill(context: &cairo::Context, area: [f64; 4], color: Color) {
    set(context, color);
    context.rectangle(area[0], area[1], area[2], area[3]);
    // Drawing onto a widget can't fail in a way that anyone could fix.
    let _ = context.fill();
}

fn raised(context: &cairo::Context, area: [f64; 4], colors: &Colors) {
    let [x, y, w, h] = area;
    fill(context, area, colors.dark);
    fill(context, [x, y, w - 1.0, h - 1.0], colors.light);
    fill(context, [x + 1.0, y + 1.0, w - 2.0, h - 2.0], colors.shadow);
    fill(context, [x + 1.0, y + 1.0, w - 3.0, h - 3.0], colors.face);
}

fn window(context: &cairo::Context, area: [f64; 4], colors: &Colors, active: bool) {
    let [x, y, w, h] = area;
    raised(context, area, colors);
    let title = if active {
        colors.active_title
    } else {
        colors.inactive_title
    };
    fill(context, [x + 3.0, y + 3.0, w - 6.0, 7.0], title);
    for button in [8.0, 16.0] {
        raised(context, [x + w - 3.0 - button, y + 3.0, 7.0, 7.0], colors);
    }
    fill(
        context,
        [x + 3.0, y + 11.0, w - 6.0, h - 14.0],
        colors.field,
    );
    for line in 0..3 {
        let length = (w - 16.0) * [0.8, 0.5, 0.65][line];
        let top = y + 15.0 + line as f64 * 5.0;
        if top + 2.0 < y + h - 4.0 {
            fill(context, [x + 7.0, top, length, 1.0], colors.text);
        }
    }
}

/// A tiny desktop with a window and a panel, 200 by 130 pixels.
pub fn era(file: &EraFile) -> gtk4::DrawingArea {
    let area = gtk4::DrawingArea::builder()
        .content_width(200)
        .content_height(130)
        .build();
    let Ok(skin) = Skin::load(&file.skin) else {
        return area;
    };
    let file = file.clone();
    let texture = |name: &Option<String>| {
        let path = wallpaper_path(name.as_deref()?);
        gdk::gdk_pixbuf::Pixbuf::from_file(path).ok()
    };
    let (tile, picture) = (
        texture(&file.desktop.tile),
        texture(&file.desktop.wallpaper),
    );
    area.set_draw_func(move |_, context, width, height| {
        let (width, height) = (f64::from(width), f64::from(height));
        let colors = &skin.colors;
        fill(context, [0.0, 0.0, width, height], file.desktop.color);
        if let Some(tile) = &tile {
            context.set_source_pixbuf(tile, 0.0, 0.0);
            context.source().set_extend(cairo::Extend::Repeat);
            let _ = context.paint();
        }
        if let Some(picture) = &picture {
            let scale = width * 0.62 / f64::from(picture.width());
            let _ = context.save();
            context.translate(
                width * 0.36,
                (height - f64::from(picture.height()) * scale) / 2.0,
            );
            context.scale(scale, scale);
            context.set_source_pixbuf(picture, 0.0, 0.0);
            let _ = context.paint();
            let _ = context.restore();
        }
        for index in 0..4 {
            let y = 24.0 + f64::from(index) * 20.0;
            raised(context, [8.0, y, 9.0, 9.0], colors);
        }
        window(context, [26.0, 30.0, 82.0, 54.0], colors, true);
        if file.panel == "tp-pad" {
            let left = width / 2.0 - 45.0;
            raised(context, [left, height - 18.0, 90.0, 16.0], colors);
            for index in 0..4 {
                let (column, row) = (f64::from(index % 2), f64::from(index / 2));
                let spot = [
                    left + 3.0 + column * 15.0,
                    height - 16.0 + row * 6.0,
                    15.0,
                    6.0,
                ];
                raised(context, spot, colors);
            }
            for index in 0..4 {
                let x = left + 36.0 + f64::from(index) * 13.0;
                raised(context, [x, height - 15.0, 11.0, 11.0], colors);
            }
        } else {
            raised(context, [0.0, 0.0, width, 9.0], colors);
            for index in 0..5 {
                raised(
                    context,
                    [2.0 + f64::from(index) * 9.0, 1.0, 7.0, 7.0],
                    colors,
                );
            }
            fill(context, [width - 30.0, 2.0, 28.0, 5.0], colors.shadow);
        }
    });
    area
}

/// Two windows in a scheme's colors.
pub fn scheme(scheme: Option<&Scheme>) -> gtk4::DrawingArea {
    let area = gtk4::DrawingArea::builder()
        .content_width(110)
        .content_height(64)
        .halign(gtk4::Align::Center)
        .build();
    let skin = Era::current()
        .load()
        .and_then(|file| Skin::load(&file.skin));
    let Ok(mut skin) = skin else { return area };
    if let Some(scheme) = scheme {
        skin.colors.apply(&scheme.colors);
    }
    area.set_draw_func(move |_, context, _, _| {
        window(context, [4.0, 2.0, 76.0, 44.0], &skin.colors, false);
        window(context, [28.0, 16.0, 78.0, 46.0], &skin.colors, true);
    });
    area
}
