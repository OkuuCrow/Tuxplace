//! The desktop backgrounds: our name as a big 3D logo, and patterns that repeat.

use std::f32::consts::TAU;
use std::fs;
use std::path::Path;

use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, Shader, Transform};

use crate::pen::{dark, light, mix, Pen, Rgb, BLACK, GRAY, TEAL};
use crate::Done;

/// Our own letters. Each one is a list of outlines on a grid that's 10 high.
#[rustfmt::skip]
fn letter(name: char) -> (f32, Vec<Vec<(f32, f32)>>) {
    let one = |width, points: &[(f32, f32)]| (width, vec![points.to_vec()]);
    match name {
        'T' => one(8.0, &[(0.0, 0.0), (8.0, 0.0), (8.0, 2.4), (5.3, 2.4), (5.3, 10.0), (2.7, 10.0), (2.7, 2.4), (0.0, 2.4)]),
        'U' => one(8.0, &[(0.0, 0.0), (2.6, 0.0), (2.6, 6.8), (3.4, 7.7), (4.6, 7.7), (5.4, 6.8), (5.4, 0.0), (8.0, 0.0), (8.0, 7.4), (5.8, 10.0), (2.2, 10.0), (0.0, 7.4)]),
        'X' => one(8.4, &[(0.0, 0.0), (3.0, 0.0), (4.2, 2.6), (5.4, 0.0), (8.4, 0.0), (5.8, 5.0), (8.4, 10.0), (5.4, 10.0), (4.2, 7.4), (3.0, 10.0), (0.0, 10.0), (2.6, 5.0)]),
        'P' => (7.6, vec![
            vec![(0.0, 0.0), (5.6, 0.0), (7.6, 1.8), (7.6, 4.8), (5.6, 6.6), (2.6, 6.6), (2.6, 10.0), (0.0, 10.0)],
            vec![(2.6, 2.2), (2.6, 4.4), (4.6, 4.4), (5.0, 4.0), (5.0, 2.6), (4.6, 2.2)],
        ]),
        'L' => one(6.8, &[(0.0, 0.0), (2.6, 0.0), (2.6, 7.6), (6.8, 7.6), (6.8, 10.0), (0.0, 10.0)]),
        'A' => (8.6, vec![
            vec![(2.9, 0.0), (5.7, 0.0), (8.6, 10.0), (5.9, 10.0), (5.4, 8.0), (3.2, 8.0), (2.7, 10.0), (0.0, 10.0)],
            vec![(4.3, 3.2), (3.7, 5.8), (4.9, 5.8)],
        ]),
        'C' => one(7.8, &[(2.2, 0.0), (5.8, 0.0), (7.8, 2.2), (7.8, 3.4), (5.2, 3.4), (4.6, 2.4), (3.4, 2.4), (2.6, 3.4), (2.6, 6.6), (3.4, 7.6), (4.6, 7.6), (5.2, 6.6), (7.8, 6.6), (7.8, 7.8), (5.8, 10.0), (2.2, 10.0), (0.0, 7.6), (0.0, 2.4)]),
        _ => one(6.8, &[(0.0, 0.0), (6.8, 0.0), (6.8, 2.4), (2.6, 2.4), (2.6, 3.8), (6.0, 3.8), (6.0, 6.0), (2.6, 6.0), (2.6, 7.6), (6.8, 7.6), (6.8, 10.0), (0.0, 10.0)]),
    }
}

fn word_path(scale: f32, slant: f32, big_first: bool) -> tiny_skia::Path {
    let mut path = PathBuilder::new();
    let mut x = 0.0;
    for (index, name) in "TUXPLACE".chars().enumerate() {
        let grow = if big_first && index == 0 { 1.25 } else { 1.0 };
        let (width, outlines) = letter(name);
        for outline in outlines {
            for (corner, (px, py)) in outline.iter().enumerate() {
                let y = 10.0 - (10.0 - py) * grow;
                let place = ((x + px * grow + (10.0 - y) * slant) * scale, y * scale);
                if corner == 0 {
                    path.move_to(place.0, place.1);
                } else {
                    path.line_to(place.0, place.1);
                }
            }
            path.close();
        }
        x += width * grow + 1.1;
    }
    path.finish().expect("the word has letters")
}

fn paint(color: Rgb, alpha: u8) -> Paint<'static> {
    Paint {
        shader: Shader::SolidColor(Color::from_rgba8(color.0, color.1, color.2, alpha)),
        anti_alias: true,
        ..Paint::default()
    }
}

fn gradient(top: Rgb, bottom: Rgb, from: f32, to: f32) -> Paint<'static> {
    let color = |c: Rgb| Color::from_rgba8(c.0, c.1, c.2, 255);
    let stops = vec![
        tiny_skia::GradientStop::new(0.0, color(top)),
        tiny_skia::GradientStop::new(1.0, color(bottom)),
    ];
    let shader = tiny_skia::LinearGradient::new(
        tiny_skia::Point::from_xy(0.0, from),
        tiny_skia::Point::from_xy(0.0, to),
        stops,
        tiny_skia::SpreadMode::Pad,
        Transform::identity(),
    );
    Paint {
        shader: shader.expect("the two ends are different"),
        anti_alias: true,
        ..Paint::default()
    }
}

fn little_screen(size: u32, color: Rgb) -> Pixmap {
    let mut pen = Pen::new(size);
    pen.block(3.0, 4.0, 26.0, 19.0, GRAY);
    pen.shape(&[(6.0, 7.0), (26.0, 7.0), (26.0, 20.0), (6.0, 20.0)], color);
    pen.line(&[(8.0, 9.0), (13.0, 9.0)], light(color), 1.0);
    pen.block(12.0, 23.0, 8.0, 3.0, GRAY);
    pen.block(8.0, 26.0, 16.0, 3.0, GRAY);
    pen.map
}

/// Era 3: thick blue and red letters with screens swirling around them.
fn wordmark3() -> Pixmap {
    let mut map = Pixmap::new(760, 420).expect("that size is fine");
    // The far half of the swirl goes behind the letters, the near half in front.
    let swirl = |map: &mut Pixmap, front: bool| {
        for step in 0..22 {
            let turn = step as f32 / 22.0;
            let angle = turn * TAU * 1.5 + 0.4;
            let near = angle.sin() > 0.0;
            if near != front {
                continue;
            }
            let reach = 330.0 - turn * 90.0;
            let depth = (angle.sin() + 1.0) / 2.0;
            let size = (22.0 + depth * 34.0) as u32;
            let color = [TEAL, (40, 60, 190), (190, 50, 60)][step % 3];
            let x = 380.0 + reach * angle.cos() - size as f32 / 2.0;
            let y = 205.0 + (145.0 - turn * 30.0) * angle.sin() - size as f32 / 2.0;
            map.draw_pixmap(
                x as i32,
                y as i32,
                little_screen(size, color).as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        }
    };
    swirl(&mut map, false);
    let path = word_path(8.4, 0.0, true);
    let (left, top) = (100.0, 158.0);
    for depth in (1..=14).rev() {
        let side = mix((120, 20, 30), BLACK, depth as f32 / 26.0);
        let moved = Transform::from_translate(left + depth as f32, top + depth as f32);
        map.fill_path(&path, &paint(side, 255), FillRule::EvenOdd, moved, None);
    }
    let edge = Transform::from_translate(left - 1.5, top - 1.5);
    map.fill_path(
        &path,
        &paint((220, 230, 255), 255),
        FillRule::EvenOdd,
        edge,
        None,
    );
    let face = gradient((70, 110, 230), (20, 30, 140), -10.0, 84.0);
    let place = Transform::from_translate(left, top);
    map.fill_path(&path, &face, FillRule::EvenOdd, place, None);
    swirl(&mut map, true);
    map
}

/// Era 4: calm slanted letters in slate blue with a soft shadow.
fn wordmark4() -> Pixmap {
    let mut map = Pixmap::new(720, 200).expect("that size is fine");
    let path = word_path(8.2, 0.24, false);
    let (left, top) = (52.0, 52.0);
    // Many faint copies next to each other look like one blurry shadow.
    for x in -5..=5 {
        for y in -5..=5 {
            let far = (x * x + y * y) as f32;
            if far <= 25.0 {
                let shadow =
                    Transform::from_translate(left + 14.0 + x as f32, top + 16.0 + y as f32);
                map.fill_path(
                    &path,
                    &paint((0, 0, 40), 7),
                    FillRule::EvenOdd,
                    shadow,
                    None,
                );
            }
        }
    }
    let slate = (112, 130, 196);
    for depth in (1..=7).rev() {
        let moved = Transform::from_translate(left + depth as f32, top + depth as f32);
        map.fill_path(
            &path,
            &paint(dark(dark(slate)), 255),
            FillRule::EvenOdd,
            moved,
            None,
        );
    }
    let edge = Transform::from_translate(left - 1.0, top - 1.0);
    map.fill_path(
        &path,
        &paint((214, 222, 250), 255),
        FillRule::EvenOdd,
        edge,
        None,
    );
    let face = gradient(light(slate), dark(slate), -20.0, 110.0);
    let place = Transform::from_translate(left, top);
    map.fill_path(&path, &face, FillRule::EvenOdd, place, None);
    map
}

/// A square that repeats without a visible edge. `bump` says how high each spot is, and the
/// light comes from the top left.
fn tile(size: u32, base: Rgb, strength: f32, bump: impl Fn(f32, f32) -> f32) -> Pixmap {
    let mut map = Pixmap::new(size, size).expect("that size is fine");
    let height = |x: i32, y: i32| {
        let part = |value: i32| value.rem_euclid(size as i32) as f32 / size as f32;
        bump(part(x), part(y))
    };
    for y in 0..size as i32 {
        for x in 0..size as i32 {
            let slope = height(x + 1, y + 1) - height(x - 1, y - 1);
            let color = if slope > 0.0 {
                mix(base, (255, 255, 255), (slope * strength).min(0.5))
            } else {
                mix(base, BLACK, (-slope * strength).min(0.5))
            };
            let index = (y as u32 * size + x as u32) as usize;
            map.pixels_mut()[index] =
                tiny_skia::ColorU8::from_rgba(color.0, color.1, color.2, 255).premultiply();
        }
    }
    map
}

pub fn write(dir: &Path) -> Done {
    fs::create_dir_all(dir)?;
    let weave = |x: f32, y: f32| {
        // Threads that go over and under each other.
        let over = (x * TAU * 4.0).sin() * (y * TAU * 4.0).sin();
        over + 0.35 * (x * TAU * 16.0).sin() * (y * TAU * 2.0).cos() + 0.2 * (y * TAU * 16.0).cos()
    };
    let pebbles = |x: f32, y: f32| {
        (x * TAU * 3.0 + (y * TAU * 2.0).sin()).sin() + (y * TAU * 3.0 + (x * TAU).cos()).sin()
    };
    let waves = |x: f32, y: f32| ((x + y) * TAU * 4.0 + (x * TAU * 2.0).sin()).sin();
    let linen = |x: f32, y: f32| (x * TAU * 21.0).sin() * 0.6 + (y * TAU * 21.0).sin() * 0.6;
    let bricks = |x: f32, y: f32| {
        let row = (y * 4.0).floor();
        let along = (x * 2.0 + if row as i32 % 2 == 0 { 0.0 } else { 0.5 }).fract();
        let edge = |value: f32| (value * 12.0).min((1.0 - value) * 12.0).min(1.0);
        edge(along).min(edge((y * 4.0).fract()))
    };
    let pictures = [
        ("wordmark-era3", wordmark3()),
        ("wordmark-era4", wordmark4()),
        ("weave-era4", tile(64, (26, 42, 159), 0.1, weave)),
        ("pebbles", tile(96, (120, 128, 120), 0.8, pebbles)),
        ("waves", tile(96, (0, 110, 130), 0.5, waves)),
        ("linen", tile(64, (196, 184, 160), 0.12, linen)),
        ("bricks", tile(96, (150, 84, 70), 0.25, bricks)),
    ];
    for (name, map) in &pictures {
        map.save_png(dir.join(format!("{name}.png")))?;
    }
    println!("{} wallpapers", pictures.len());
    Ok(())
}
