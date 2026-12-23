//! The mouse pointers, saved in the XCursor format that X11 and Wayland both understand.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use tiny_skia::Pixmap;

use crate::pen::{Pen, Rgb, BLACK, BLUE, GREEN, RED, WHITE, YELLOW};
use crate::Done;

const SIZES: [u32; 4] = [24, 32, 48, 64];

type Draw = fn(&mut Pen, usize);

struct Cursor {
    name: &'static str,
    /// The spot that clicks, on the 32 by 32 grid.
    hot: (f32, f32),
    frames: usize,
    draw: Draw,
    aliases: &'static str,
}

fn arrow(p: &mut Pen, _: usize) {
    p.shape(
        &[
            (1.0, 1.0),
            (1.0, 21.0),
            (6.0, 17.0),
            (10.0, 26.0),
            (14.0, 24.0),
            (10.0, 16.0),
            (17.0, 16.0),
        ],
        WHITE,
    );
}

/// The same line twice, so it shows up on light and dark things.
fn both(p: &mut Pen, points: &[(f32, f32)], width: f32) {
    p.line(points, WHITE, width + 2.0);
    p.line(points, BLACK, width);
}

fn hourglass(p: &mut Pen, frame: usize) {
    p.shape(
        &[
            (8.0, 5.0),
            (23.0, 5.0),
            (23.0, 9.0),
            (17.0, 15.5),
            (23.0, 22.0),
            (23.0, 26.0),
            (8.0, 26.0),
            (8.0, 22.0),
            (14.0, 15.5),
            (8.0, 9.0),
        ],
        WHITE,
    );
    // The sand runs down a bit in every frame.
    let left = 5.0 - frame as f32;
    if left > 0.0 {
        p.flat(
            &[
                (15.5 - left, 15.0 - left),
                (15.5 + left, 15.0 - left),
                (15.5, 15.0),
            ],
            YELLOW,
        );
    }
    let done = frame as f32;
    p.flat(
        &[
            (15.5 - done - 1.0, 25.0),
            (15.5, 25.0 - done),
            (15.5 + done + 1.0, 25.0),
        ],
        YELLOW,
    );
    if frame < 5 {
        p.line(&[(15.5, 15.0), (15.5, 24.0)], YELLOW, 1.0);
    }
    p.block(6.0, 2.0, 19.0, 3.0, BLUE);
    p.block(6.0, 26.0, 19.0, 3.0, BLUE);
}

fn arrow_and_hourglass(p: &mut Pen, frame: usize) {
    p.small(0.0, 0.0, 0.72, |p| arrow(p, 0));
    p.small(14.0, 14.0, 0.56, |p| hourglass(p, frame));
}

fn text(p: &mut Pen, _: usize) {
    both(p, &[(15.5, 5.0), (15.5, 26.0)], 1.5);
    both(p, &[(12.0, 4.0), (19.0, 4.0)], 1.5);
    both(p, &[(12.0, 27.0), (19.0, 27.0)], 1.5);
}

fn crosshair(p: &mut Pen, _: usize) {
    both(p, &[(15.5, 3.0), (15.5, 28.0)], 1.5);
    both(p, &[(3.0, 15.5), (28.0, 15.5)], 1.5);
}

fn hand(p: &mut Pen, _: usize) {
    p.shape(
        &[
            (10.0, 3.0),
            (13.0, 3.0),
            (14.0, 12.0),
            (17.0, 11.0),
            (20.0, 12.0),
            (23.0, 13.0),
            (25.0, 15.0),
            (25.0, 23.0),
            (22.0, 29.0),
            (12.0, 29.0),
            (5.0, 19.0),
            (7.0, 17.0),
            (10.0, 19.0),
        ],
        WHITE,
    );
    for x in [14.0, 18.0, 22.0] {
        p.line(&[(x, 13.0), (x, 18.0)], BLACK, 1.0);
    }
}

fn open_hand(p: &mut Pen, _: usize) {
    p.shape(
        &[
            (8.0, 6.0),
            (11.0, 5.0),
            (13.0, 3.0),
            (16.0, 3.0),
            (18.0, 5.0),
            (21.0, 5.0),
            (23.0, 9.0),
            (25.0, 10.0),
            (25.0, 21.0),
            (22.0, 28.0),
            (12.0, 28.0),
            (4.0, 18.0),
            (6.0, 15.0),
            (9.0, 17.0),
        ],
        WHITE,
    );
    for x in [12.0, 16.5, 21.0] {
        p.line(&[(x, 6.0), (x, 15.0)], BLACK, 1.0);
    }
}

fn closed_hand(p: &mut Pen, _: usize) {
    p.shape(
        &[
            (8.0, 12.0),
            (13.0, 10.0),
            (18.0, 10.0),
            (23.0, 12.0),
            (25.0, 15.0),
            (24.0, 22.0),
            (21.0, 28.0),
            (12.0, 28.0),
            (6.0, 20.0),
            (6.0, 16.0),
        ],
        WHITE,
    );
    for x in [12.0, 16.5, 21.0] {
        p.line(&[(x, 11.0), (x, 16.0)], BLACK, 1.0);
    }
}

fn double_arrow(p: &mut Pen, turn: impl Fn(f32, f32) -> (f32, f32)) {
    let points = [
        (1.0, 15.5),
        (8.0, 8.5),
        (8.0, 13.0),
        (23.0, 13.0),
        (23.0, 8.5),
        (30.0, 15.5),
        (23.0, 22.5),
        (23.0, 18.0),
        (8.0, 18.0),
        (8.0, 22.5),
    ];
    p.shape(&points.map(|(x, y)| turn(x, y)), WHITE);
}

fn sideways(p: &mut Pen, _: usize) {
    double_arrow(p, |x, y| (x, y));
}

fn upright(p: &mut Pen, _: usize) {
    double_arrow(p, |x, y| (y, x));
}

fn turned(x: f32, y: f32, way: f32) -> (f32, f32) {
    let (x, y) = (x - 15.5, y - 15.5);
    let half = std::f32::consts::FRAC_1_SQRT_2;
    (15.5 + (x - way * y) * half, 15.5 + (way * x + y) * half)
}

fn falling(p: &mut Pen, _: usize) {
    double_arrow(p, |x, y| turned(x, y, 1.0));
}

fn rising(p: &mut Pen, _: usize) {
    double_arrow(p, |x, y| turned(x, y, -1.0));
}

fn four_ways(p: &mut Pen, _: usize) {
    p.shape(
        &[
            (15.5, 1.0),
            (21.0, 7.0),
            (18.0, 7.0),
            (18.0, 13.0),
            (24.0, 13.0),
            (24.0, 10.0),
            (30.0, 15.5),
            (24.0, 21.0),
            (24.0, 18.0),
            (18.0, 18.0),
            (18.0, 24.0),
            (21.0, 24.0),
            (15.5, 30.0),
            (10.0, 24.0),
            (13.0, 24.0),
            (13.0, 18.0),
            (7.0, 18.0),
            (7.0, 21.0),
            (1.0, 15.5),
            (7.0, 10.0),
            (7.0, 13.0),
            (13.0, 13.0),
            (13.0, 7.0),
            (10.0, 7.0),
        ],
        WHITE,
    );
}

fn forbidden(p: &mut Pen, _: usize) {
    p.ring(4.0, 4.0, 23.0, 23.0, BLACK, 6.0);
    p.ring(4.0, 4.0, 23.0, 23.0, RED, 4.0);
    p.line(&[(8.0, 8.0), (23.0, 23.0)], RED, 4.0);
}

fn with_badge(p: &mut Pen, color: Rgb, badge: impl FnOnce(&mut Pen)) {
    arrow(p, 0);
    p.block(17.0, 17.0, 13.0, 13.0, color);
    badge(p);
}

fn help(p: &mut Pen, _: usize) {
    with_badge(p, WHITE, |p| {
        p.line(
            &[
                (21.0, 21.0),
                (22.0, 20.0),
                (25.0, 20.0),
                (26.0, 22.0),
                (23.5, 24.0),
                (23.5, 25.0),
            ],
            BLUE,
            1.5,
        );
        p.fill(23.0, 27.0, 2.0, 2.0, BLUE);
    });
}

fn copy(p: &mut Pen, _: usize) {
    with_badge(p, GREEN, |p| {
        p.line(&[(23.5, 20.0), (23.5, 27.0)], WHITE, 2.0);
        p.line(&[(20.0, 23.5), (27.0, 23.5)], WHITE, 2.0);
    });
}

fn link(p: &mut Pen, _: usize) {
    with_badge(p, WHITE, |p| {
        p.line(&[(20.0, 27.0), (26.0, 21.0)], BLACK, 1.5);
        p.line(&[(22.0, 20.0), (27.0, 20.0), (27.0, 25.0)], BLACK, 1.5);
    });
}

fn zoom_in(p: &mut Pen, _: usize) {
    zoom(p);
    p.line(&[(13.0, 9.0), (13.0, 17.0)], BLACK, 1.5);
    p.line(&[(9.0, 13.0), (17.0, 13.0)], BLACK, 1.5);
}

fn zoom_out(p: &mut Pen, _: usize) {
    zoom(p);
    p.line(&[(9.0, 13.0), (17.0, 13.0)], BLACK, 1.5);
}

fn zoom(p: &mut Pen) {
    p.line(&[(20.0, 20.0), (28.0, 28.0)], BLACK, 5.0);
    p.oval(3.0, 3.0, 20.0, 20.0, WHITE);
}

const CENTER: (f32, f32) = (15.5, 15.5);

#[rustfmt::skip]
const CURSORS: &[Cursor] = &[
    Cursor { name: "default", hot: (1.0, 1.0), frames: 1, draw: arrow, aliases: "left_ptr arrow top_left_arrow context-menu" },
    Cursor { name: "wait", hot: CENTER, frames: 6, draw: hourglass, aliases: "watch" },
    Cursor { name: "progress", hot: (1.0, 1.0), frames: 6, draw: arrow_and_hourglass, aliases: "left_ptr_watch half-busy" },
    Cursor { name: "text", hot: CENTER, frames: 1, draw: text, aliases: "xterm ibeam vertical-text" },
    Cursor { name: "crosshair", hot: CENTER, frames: 1, draw: crosshair, aliases: "cross tcross cell" },
    Cursor { name: "pointer", hot: (11.0, 3.0), frames: 1, draw: hand, aliases: "hand1 hand2 pointing_hand" },
    Cursor { name: "grab", hot: CENTER, frames: 1, draw: open_hand, aliases: "openhand" },
    Cursor { name: "grabbing", hot: CENTER, frames: 1, draw: closed_hand, aliases: "closedhand dnd-none" },
    Cursor { name: "ew-resize", hot: CENTER, frames: 1, draw: sideways, aliases: "e-resize w-resize col-resize sb_h_double_arrow left_side right_side size_hor split_h" },
    Cursor { name: "ns-resize", hot: CENTER, frames: 1, draw: upright, aliases: "n-resize s-resize row-resize sb_v_double_arrow top_side bottom_side size_ver split_v" },
    Cursor { name: "nwse-resize", hot: CENTER, frames: 1, draw: falling, aliases: "nw-resize se-resize top_left_corner bottom_right_corner size_fdiag" },
    Cursor { name: "nesw-resize", hot: CENTER, frames: 1, draw: rising, aliases: "ne-resize sw-resize top_right_corner bottom_left_corner size_bdiag" },
    Cursor { name: "move", hot: CENTER, frames: 1, draw: four_ways, aliases: "fleur all-scroll size_all dnd-move" },
    Cursor { name: "not-allowed", hot: CENTER, frames: 1, draw: forbidden, aliases: "no-drop forbidden crossed_circle dnd-no-drop" },
    Cursor { name: "help", hot: (1.0, 1.0), frames: 1, draw: help, aliases: "question_arrow whats_this" },
    Cursor { name: "copy", hot: (1.0, 1.0), frames: 1, draw: copy, aliases: "dnd-copy" },
    Cursor { name: "alias", hot: (1.0, 1.0), frames: 1, draw: link, aliases: "dnd-link dnd-ask link" },
    Cursor { name: "zoom-in", hot: (13.0, 13.0), frames: 1, draw: zoom_in, aliases: "" },
    Cursor { name: "zoom-out", hot: (13.0, 13.0), frames: 1, draw: zoom_out, aliases: "" },
];

/// Puts pictures into one XCursor file. It starts with a list that says where each picture
/// is, and every number has its lowest byte first.
fn pack(pictures: &[(u32, (u32, u32), Pixmap)], delay: u32) -> Vec<u8> {
    const IMAGE: u32 = 0xfffd_0002;
    let mut out = b"Xcur".to_vec();
    let number = |out: &mut Vec<u8>, value: u32| out.extend(value.to_le_bytes());
    for value in [16, 0x1_0000, pictures.len() as u32] {
        number(&mut out, value);
    }
    let mut at = 16 + 12 * pictures.len() as u32;
    for (size, _, map) in pictures {
        for value in [IMAGE, *size, at] {
            number(&mut out, value);
        }
        at += 36 + 4 * map.width() * map.height();
    }
    for (size, hot, map) in pictures {
        for value in [
            36,
            IMAGE,
            *size,
            1,
            map.width(),
            map.height(),
            hot.0,
            hot.1,
            delay,
        ] {
            number(&mut out, value);
        }
        for pixel in map.pixels() {
            out.extend([pixel.blue(), pixel.green(), pixel.red(), pixel.alpha()]);
        }
    }
    out
}

pub fn write(dir: &Path) -> Done {
    fs::create_dir_all(dir)?;
    for cursor in CURSORS {
        let mut pictures = Vec::new();
        for size in SIZES {
            for frame in 0..cursor.frames {
                let mut pen = Pen::new(size);
                (cursor.draw)(&mut pen, frame);
                let spot = |value: f32| (value * size as f32 / 32.0) as u32;
                pictures.push((size, (spot(cursor.hot.0), spot(cursor.hot.1)), pen.map));
            }
        }
        let delay = if cursor.frames > 1 { 180 } else { 0 };
        fs::write(dir.join(cursor.name), pack(&pictures, delay))?;
        for alias in cursor.aliases.split_whitespace() {
            let path = dir.join(alias);
            let _ = fs::remove_file(&path);
            symlink(cursor.name, path)?;
        }
    }
    println!("{} pointers", CURSORS.len());
    Ok(())
}
