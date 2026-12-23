//! Every icon. There are about 90 pictures, and the table at the bottom combines them into
//! all the names that apps look for.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use crate::pen::{
    dark, finish_era3, finish_era4, light, Pen, Rgb, BLACK, BLUE, BROWN, CREAM, DARK, GRAY, GREEN,
    ORANGE, PINK, PURPLE, RED, SKY, TEAL, WHITE, YELLOW,
};
use crate::Done;

pub const SIZES: [u32; 3] = [16, 32, 48];

fn folder(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (3.0, 8.0),
            (5.0, 5.0),
            (12.0, 5.0),
            (14.0, 8.0),
            (28.0, 8.0),
            (28.0, 26.0),
            (3.0, 26.0),
        ],
        dark(color),
    );
    p.block(3.0, 11.0, 25.0, 15.0, color);
}

fn open_folder(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (3.0, 8.0),
            (5.0, 5.0),
            (12.0, 5.0),
            (14.0, 8.0),
            (25.0, 8.0),
            (25.0, 26.0),
            (3.0, 26.0),
        ],
        dark(color),
    );
    p.shape(
        &[(8.0, 14.0), (30.0, 14.0), (25.0, 26.0), (3.0, 26.0)],
        color,
    );
    p.line(&[(9.0, 15.0), (28.0, 15.0)], light(color), 1.0);
}

fn page(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (6.0, 3.0),
            (20.0, 3.0),
            (26.0, 9.0),
            (26.0, 29.0),
            (6.0, 29.0),
        ],
        color,
    );
    p.shape(&[(20.0, 3.0), (20.0, 9.0), (26.0, 9.0)], dark(color));
}

fn text_page(p: &mut Pen, ink: Rgb) {
    page(p, WHITE);
    for (y, end) in [
        (12.0, 22.0),
        (15.0, 20.0),
        (18.0, 22.0),
        (21.0, 17.0),
        (24.0, 21.0),
    ] {
        p.line(&[(9.0, y), (end, y)], ink, 1.0);
    }
}

fn window(p: &mut Pen, title: Rgb) {
    p.block(3.0, 5.0, 26.0, 22.0, GRAY);
    p.fill(5.0, 7.0, 23.0, 4.0, title);
    p.fill(24.0, 8.0, 3.0, 2.0, GRAY);
    p.fill(5.0, 12.0, 23.0, 14.0, WHITE);
}

fn screen(p: &mut Pen, color: Rgb) {
    p.block(3.0, 4.0, 26.0, 19.0, GRAY);
    p.shape(&[(6.0, 7.0), (26.0, 7.0), (26.0, 20.0), (6.0, 20.0)], color);
    p.line(&[(8.0, 9.0), (13.0, 9.0)], light(color), 1.0);
    p.block(12.0, 23.0, 8.0, 3.0, GRAY);
    p.block(8.0, 26.0, 16.0, 3.0, GRAY);
}

fn computer(p: &mut Pen, _: Rgb) {
    p.block(6.0, 2.0, 20.0, 16.0, GRAY);
    p.shape(&[(9.0, 5.0), (23.0, 5.0), (23.0, 15.0), (9.0, 15.0)], TEAL);
    p.line(&[(11.0, 7.0), (15.0, 7.0)], WHITE, 1.0);
    p.block(3.0, 19.0, 26.0, 9.0, GRAY);
    p.line(&[(18.0, 22.0), (26.0, 22.0)], BLACK, 1.0);
    p.fill(6.0, 24.0, 2.0, 2.0, GREEN);
}

fn laptop(p: &mut Pen, color: Rgb) {
    p.block(6.0, 5.0, 20.0, 14.0, DARK);
    p.fill(8.0, 7.0, 17.0, 11.0, color);
    p.shape(
        &[(6.0, 20.0), (26.0, 20.0), (30.0, 27.0), (2.0, 27.0)],
        GRAY,
    );
    p.line(&[(8.0, 22.0), (24.0, 22.0)], DARK, 1.0);
    p.line(&[(7.0, 24.0), (25.0, 24.0)], DARK, 1.0);
}

fn drive(p: &mut Pen, color: Rgb) {
    p.shape(
        &[(3.0, 14.0), (8.0, 8.0), (30.0, 8.0), (28.0, 14.0)],
        light(color),
    );
    p.shape(
        &[(28.0, 14.0), (30.0, 8.0), (30.0, 18.0), (28.0, 24.0)],
        dark(color),
    );
    p.block(3.0, 14.0, 25.0, 10.0, color);
    p.fill(6.0, 20.0, 3.0, 2.0, GREEN);
    p.line(&[(13.0, 18.0), (25.0, 18.0)], BLACK, 1.0);
}

fn optical(p: &mut Pen, color: Rgb) {
    drive(p, GRAY);
    p.oval(12.0, 2.0, 16.0, 12.0, color);
    p.oval(18.0, 6.0, 4.0, 3.0, WHITE);
}

fn stick(p: &mut Pen, color: Rgb) {
    p.block(12.0, 3.0, 8.0, 8.0, GRAY);
    p.fill(14.0, 6.0, 2.0, 2.0, BLACK);
    p.fill(17.0, 6.0, 2.0, 2.0, BLACK);
    p.block(9.0, 11.0, 14.0, 18.0, color);
    p.fill(14.0, 23.0, 4.0, 3.0, GREEN);
}

fn floppy(p: &mut Pen, color: Rgb) {
    p.block(4.0, 4.0, 24.0, 24.0, color);
    p.fill(9.0, 5.0, 14.0, 9.0, GRAY);
    p.fill(18.0, 6.0, 3.0, 7.0, DARK);
    p.shape(
        &[(8.0, 17.0), (24.0, 17.0), (24.0, 28.0), (8.0, 28.0)],
        WHITE,
    );
    p.line(&[(10.0, 20.0), (22.0, 20.0)], GRAY, 1.0);
    p.line(&[(10.0, 23.0), (22.0, 23.0)], GRAY, 1.0);
}

fn disc(p: &mut Pen, color: Rgb) {
    p.oval(3.0, 3.0, 26.0, 26.0, color);
    p.flat(&[(16.0, 16.0), (8.0, 5.0), (14.0, 3.0)], WHITE);
    p.flat(&[(16.0, 16.0), (24.0, 27.0), (18.0, 29.0)], WHITE);
    p.oval(11.0, 11.0, 10.0, 10.0, GRAY);
    p.oval(14.0, 14.0, 4.0, 4.0, WHITE);
}

fn printer(p: &mut Pen, _: Rgb) {
    p.shape(&[(9.0, 3.0), (23.0, 3.0), (23.0, 13.0), (9.0, 13.0)], WHITE);
    for y in [6.0, 8.0, 10.0] {
        p.line(&[(11.0, y), (20.0, y)], BLUE, 1.0);
    }
    p.shape(
        &[(3.0, 13.0), (7.0, 10.0), (25.0, 10.0), (29.0, 13.0)],
        light(GRAY),
    );
    p.block(3.0, 13.0, 26.0, 11.0, GRAY);
    p.fill(24.0, 16.0, 3.0, 2.0, GREEN);
    p.shape(
        &[(8.0, 20.0), (24.0, 20.0), (26.0, 28.0), (6.0, 28.0)],
        WHITE,
    );
}

fn shredder(p: &mut Pen, full: Rgb) {
    p.shape(
        &[(10.0, 2.0), (22.0, 2.0), (22.0, 10.0), (10.0, 10.0)],
        WHITE,
    );
    p.line(&[(12.0, 5.0), (19.0, 5.0)], BLUE, 1.0);
    p.line(&[(12.0, 7.0), (20.0, 7.0)], BLUE, 1.0);
    p.block(4.0, 10.0, 24.0, 7.0, GRAY);
    p.line(&[(8.0, 12.0), (24.0, 12.0)], BLACK, 1.0);
    p.fill(24.0, 14.0, 2.0, 2.0, RED);
    let strips = if full == WHITE { 7 } else { 9 };
    for strip in 0..strips {
        let x = 7.0 + strip as f32 * 18.0 / strips as f32;
        let end = 24.0 + (strip * 7 % 5) as f32;
        p.line(&[(x, 18.0), (x, end)], BLACK, 2.0);
        p.line(
            &[(x, 18.0), (x, end)],
            if strip % 2 == 0 { WHITE } else { full },
            1.0,
        );
    }
    p.line(&[(5.0, 18.0), (5.0, 29.0)], DARK, 1.0);
    p.line(&[(27.0, 18.0), (27.0, 29.0)], DARK, 1.0);
    if full != WHITE {
        p.shape(
            &[
                (5.0, 29.0),
                (9.0, 25.0),
                (16.0, 27.0),
                (23.0, 25.0),
                (27.0, 29.0),
            ],
            WHITE,
        );
    }
}

fn keyboard(p: &mut Pen, _: Rgb) {
    p.block(2.0, 9.0, 28.0, 14.0, GRAY);
    for (row, y) in [12.0, 15.0].into_iter().enumerate() {
        for key in 0..8 {
            p.fill(5.0 + key as f32 * 3.0 + row as f32, y, 2.0, 2.0, WHITE);
        }
    }
    p.fill(9.0, 18.0, 14.0, 2.0, WHITE);
}

fn mouse(p: &mut Pen, _: Rgb) {
    p.line(
        &[(16.0, 9.0), (16.0, 5.0), (22.0, 5.0), (22.0, 2.0)],
        BLACK,
        1.0,
    );
    p.oval(8.0, 9.0, 16.0, 20.0, GRAY);
    p.line(&[(16.0, 9.0), (16.0, 17.0)], BLACK, 1.0);
    p.line(&[(8.0, 17.0), (24.0, 17.0)], BLACK, 1.0);
    p.disc(11.0, 11.0, 4.0, 5.0, WHITE);
}

fn speaker(p: &mut Pen, waves: Rgb) {
    p.shape(
        &[
            (3.0, 12.0),
            (9.0, 12.0),
            (16.0, 5.0),
            (16.0, 27.0),
            (9.0, 20.0),
            (3.0, 20.0),
        ],
        GRAY,
    );
    p.line(&[(9.0, 12.0), (9.0, 20.0)], BLACK, 1.0);
    if waves == RED {
        p.line(&[(20.0, 12.0), (28.0, 20.0)], RED, 2.0);
        p.line(&[(28.0, 12.0), (20.0, 20.0)], RED, 2.0);
        return;
    }
    let count = if waves == GRAY {
        1
    } else if waves == SKY {
        2
    } else {
        3
    };
    for wave in 0..count {
        let (x, reach) = (19.0 + wave as f32 * 4.0, 3.0 + wave as f32 * 3.0);
        p.line(
            &[(x, 16.0 - reach), (x + 2.0, 16.0), (x, 16.0 + reach)],
            BLUE,
            1.5,
        );
    }
}

fn microphone(p: &mut Pen, color: Rgb) {
    p.oval(12.0, 3.0, 8.0, 15.0, color);
    p.line(&[(12.0, 8.0), (20.0, 8.0)], BLACK, 1.0);
    p.line(
        &[
            (8.0, 13.0),
            (8.0, 18.0),
            (12.0, 22.0),
            (20.0, 22.0),
            (24.0, 18.0),
            (24.0, 13.0),
        ],
        BLACK,
        1.5,
    );
    p.line(&[(16.0, 22.0), (16.0, 27.0)], BLACK, 1.5);
    p.block(10.0, 27.0, 12.0, 2.0, GRAY);
}

fn network(p: &mut Pen, color: Rgb) {
    p.small(0.0, 0.0, 0.62, |p| screen(p, color));
    p.small(12.0, 12.0, 0.62, |p| screen(p, color));
    p.line(&[(9.0, 19.0), (9.0, 25.0), (13.0, 25.0)], BLACK, 1.0);
    p.line(&[(22.0, 7.0), (26.0, 7.0), (26.0, 13.0)], YELLOW, 1.5);
}

fn radio_waves(p: &mut Pen, color: Rgb) {
    for (reach, strong) in [(13.0, color == GREEN), (9.0, color != RED), (5.0, true)] {
        let ink = if strong { color } else { GRAY };
        p.line(
            &[
                (16.0 - reach, 24.0 - reach),
                (16.0, 20.0 - reach * 1.3),
                (16.0 + reach, 24.0 - reach),
            ],
            ink,
            2.5,
        );
    }
    p.oval(13.0, 22.0, 6.0, 6.0, color);
}

fn globe(p: &mut Pen, color: Rgb) {
    p.oval(3.0, 3.0, 26.0, 26.0, color);
    p.flat(
        &[
            (8.0, 7.0),
            (15.0, 6.0),
            (16.0, 11.0),
            (11.0, 17.0),
            (6.0, 13.0),
        ],
        GREEN,
    );
    p.flat(
        &[
            (19.0, 12.0),
            (26.0, 11.0),
            (26.0, 19.0),
            (21.0, 24.0),
            (18.0, 18.0),
        ],
        GREEN,
    );
    p.flat(
        &[(10.0, 21.0), (14.0, 22.0), (13.0, 27.0), (10.0, 25.0)],
        GREEN,
    );
    p.ring(3.0, 3.0, 26.0, 26.0, BLACK, 1.0);
}

fn gear(p: &mut Pen, color: Rgb) {
    let mut points = Vec::new();
    for tooth in 0..8 {
        for (turn, reach) in [(0.0, 9.5), (0.18, 13.0), (0.42, 13.0), (0.6, 9.5)] {
            let angle = (tooth as f32 + turn) * std::f32::consts::TAU / 8.0;
            points.push((16.0 + reach * angle.cos(), 16.0 + reach * angle.sin()));
        }
    }
    p.shape(&points, color);
    p.disc(9.0, 9.0, 14.0, 14.0, light(color));
    p.oval(12.0, 12.0, 8.0, 8.0, WHITE);
}

fn wrench(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (4.0, 25.0),
            (15.0, 14.0),
            (14.0, 8.0),
            (19.0, 3.0),
            (22.0, 3.0),
            (19.0, 8.0),
            (24.0, 13.0),
            (29.0, 10.0),
            (29.0, 13.0),
            (24.0, 18.0),
            (18.0, 17.0),
            (7.0, 28.0),
        ],
        color,
    );
}

fn clock(p: &mut Pen, color: Rgb) {
    p.oval(3.0, 3.0, 26.0, 26.0, color);
    p.oval(6.0, 6.0, 20.0, 20.0, WHITE);
    for (x, y) in [(16.0, 8.0), (24.0, 16.0), (16.0, 24.0), (8.0, 16.0)] {
        p.fill(x, y, 1.5, 1.5, BLACK);
    }
    p.line(&[(16.0, 10.0), (16.0, 16.0), (21.0, 19.0)], BLACK, 1.5);
}

fn calendar(p: &mut Pen, color: Rgb) {
    p.block(4.0, 6.0, 24.0, 22.0, WHITE);
    p.fill(5.0, 7.0, 23.0, 5.0, color);
    for x in [9.0, 16.0, 23.0] {
        p.line(&[(x, 3.0), (x, 8.0)], BLACK, 1.5);
    }
    for row in 0..3 {
        for day in 0..5 {
            let ink = if (row, day) == (1, 2) { RED } else { DARK };
            p.fill(
                7.0 + day as f32 * 4.0,
                15.0 + row as f32 * 4.0,
                2.0,
                2.0,
                ink,
            );
        }
    }
}

fn battery(p: &mut Pen, color: Rgb) {
    p.block(26.0, 13.0, 3.0, 6.0, DARK);
    p.block(3.0, 9.0, 23.0, 14.0, GRAY);
    let width = if color == RED {
        4.0
    } else if color == YELLOW {
        11.0
    } else {
        18.0
    };
    p.fill(6.0, 12.0, width, 9.0, color);
}

fn bolt(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (18.0, 2.0),
            (7.0, 18.0),
            (14.0, 18.0),
            (12.0, 30.0),
            (25.0, 13.0),
            (17.0, 13.0),
            (22.0, 2.0),
        ],
        color,
    );
}

fn lock(p: &mut Pen, color: Rgb) {
    p.line(
        &[
            (10.0, 15.0),
            (10.0, 8.0),
            (13.0, 4.0),
            (19.0, 4.0),
            (22.0, 8.0),
            (22.0, 15.0),
        ],
        BLACK,
        4.0,
    );
    p.line(
        &[
            (10.0, 15.0),
            (10.0, 8.0),
            (13.0, 4.0),
            (19.0, 4.0),
            (22.0, 8.0),
            (22.0, 15.0),
        ],
        GRAY,
        2.0,
    );
    p.block(6.0, 14.0, 20.0, 15.0, color);
    p.disc(14.0, 18.0, 4.0, 4.0, BLACK);
    p.line(&[(16.0, 21.0), (16.0, 25.0)], BLACK, 2.0);
}

fn key(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (12.0, 14.0),
            (29.0, 14.0),
            (29.0, 21.0),
            (26.0, 21.0),
            (26.0, 18.0),
            (23.0, 18.0),
            (23.0, 21.0),
            (20.0, 21.0),
            (20.0, 18.0),
            (12.0, 18.0),
        ],
        color,
    );
    p.oval(2.0, 9.0, 14.0, 14.0, color);
    p.oval(6.0, 13.0, 5.0, 5.0, WHITE);
}

fn person(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (5.0, 29.0),
            (6.0, 21.0),
            (12.0, 18.0),
            (20.0, 18.0),
            (26.0, 21.0),
            (27.0, 29.0),
        ],
        color,
    );
    p.oval(10.0, 3.0, 12.0, 15.0, (244, 200, 160));
    p.flat(
        &[
            (10.0, 9.0),
            (11.0, 4.0),
            (16.0, 3.0),
            (21.0, 4.0),
            (22.0, 9.0),
            (16.0, 6.0),
        ],
        BROWN,
    );
}

fn people(p: &mut Pen, _: Rgb) {
    p.small(10.0, 0.0, 0.7, |p| person(p, GREEN));
    p.small(0.0, 6.0, 0.8, |p| person(p, BLUE));
}

fn book(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (5.0, 6.0),
            (9.0, 3.0),
            (27.0, 3.0),
            (27.0, 25.0),
            (23.0, 29.0),
            (5.0, 29.0),
        ],
        WHITE,
    );
    p.block(5.0, 6.0, 18.0, 23.0, color);
    p.line(&[(8.0, 7.0), (8.0, 28.0)], dark(color), 1.0);
}

fn question(p: &mut Pen, color: Rgb) {
    p.line(
        &[
            (11.0, 11.0),
            (11.0, 8.0),
            (14.0, 6.0),
            (18.0, 6.0),
            (21.0, 8.0),
            (21.0, 12.0),
            (16.0, 16.0),
            (16.0, 20.0),
        ],
        color,
        3.5,
    );
    p.fill(14.5, 24.0, 4.0, 4.0, color);
}

fn help(p: &mut Pen, color: Rgb) {
    book(p, color);
    p.small(3.0, 7.0, 0.68, |p| question(p, YELLOW));
}

fn round_sign(p: &mut Pen, color: Rgb) {
    p.oval(3.0, 3.0, 26.0, 26.0, color);
    p.ring(5.0, 5.0, 22.0, 22.0, light(color), 1.0);
}

fn info_sign(p: &mut Pen, color: Rgb) {
    round_sign(p, color);
    p.fill(14.5, 8.0, 4.0, 4.0, WHITE);
    p.fill(14.5, 14.0, 4.0, 11.0, WHITE);
}

fn question_sign(p: &mut Pen, color: Rgb) {
    round_sign(p, color);
    p.small(3.5, 3.5, 0.78, |p| question(p, WHITE));
}

fn stop_sign(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (10.0, 3.0),
            (22.0, 3.0),
            (29.0, 10.0),
            (29.0, 22.0),
            (22.0, 29.0),
            (10.0, 29.0),
            (3.0, 22.0),
            (3.0, 10.0),
        ],
        color,
    );
    p.line(&[(11.0, 11.0), (21.0, 21.0)], WHITE, 3.5);
    p.line(&[(21.0, 11.0), (11.0, 21.0)], WHITE, 3.5);
}

fn warning_sign(p: &mut Pen, color: Rgb) {
    p.shape(&[(16.0, 3.0), (30.0, 28.0), (2.0, 28.0)], color);
    p.fill(14.5, 11.0, 4.0, 9.0, BLACK);
    p.fill(14.5, 22.0, 4.0, 3.0, BLACK);
}

fn magnifier(p: &mut Pen, color: Rgb) {
    p.line(&[(19.0, 19.0), (27.0, 27.0)], BLACK, 5.0);
    p.line(&[(20.0, 20.0), (27.0, 27.0)], BROWN, 3.0);
    p.oval(3.0, 3.0, 19.0, 19.0, GRAY);
    p.oval(5.0, 5.0, 15.0, 15.0, color);
    p.line(&[(9.0, 10.0), (12.0, 7.0)], WHITE, 1.5);
}

/// Points right. The others get turned.
fn arrow(p: &mut Pen, color: Rgb, turn: impl Fn(f32, f32) -> (f32, f32)) {
    let points = [
        (3.0, 12.0),
        (16.0, 12.0),
        (16.0, 5.0),
        (28.0, 16.0),
        (16.0, 27.0),
        (16.0, 20.0),
        (3.0, 20.0),
    ];
    p.shape(&points.map(|(x, y)| turn(x, y)), color);
}

fn right(p: &mut Pen, color: Rgb) {
    arrow(p, color, |x, y| (x, y));
}

fn left(p: &mut Pen, color: Rgb) {
    arrow(p, color, |x, y| (31.0 - x, y));
}

fn up(p: &mut Pen, color: Rgb) {
    arrow(p, color, |x, y| (y, 31.0 - x));
}

fn down(p: &mut Pen, color: Rgb) {
    arrow(p, color, |x, y| (y, x));
}

fn up_folder(p: &mut Pen, color: Rgb) {
    folder(p, YELLOW);
    p.small(8.0, 9.0, 0.56, |p| up(p, color));
}

fn first(p: &mut Pen, color: Rgb) {
    p.block(3.0, 5.0, 4.0, 22.0, color);
    p.small(6.0, 3.0, 0.8, |p| left(p, color));
}

fn last(p: &mut Pen, color: Rgb) {
    p.block(25.0, 5.0, 4.0, 22.0, color);
    p.small(0.0, 3.0, 0.8, |p| right(p, color));
}

fn turn_back(p: &mut Pen, color: Rgb) {
    p.line(
        &[
            (10.0, 11.0),
            (20.0, 11.0),
            (26.0, 16.0),
            (24.0, 24.0),
            (14.0, 26.0),
        ],
        BLACK,
        5.5,
    );
    p.line(
        &[
            (10.0, 11.0),
            (20.0, 11.0),
            (26.0, 16.0),
            (24.0, 24.0),
            (14.0, 26.0),
        ],
        color,
        3.5,
    );
    p.shape(&[(3.0, 11.0), (13.0, 3.0), (13.0, 19.0)], color);
}

fn turn_forward(p: &mut Pen, color: Rgb) {
    p.line(
        &[
            (21.0, 11.0),
            (11.0, 11.0),
            (5.0, 16.0),
            (7.0, 24.0),
            (17.0, 26.0),
        ],
        BLACK,
        5.5,
    );
    p.line(
        &[
            (21.0, 11.0),
            (11.0, 11.0),
            (5.0, 16.0),
            (7.0, 24.0),
            (17.0, 26.0),
        ],
        color,
        3.5,
    );
    p.shape(&[(28.0, 11.0), (18.0, 3.0), (18.0, 19.0)], color);
}

fn refresh(p: &mut Pen, color: Rgb) {
    p.line(
        &[(6.0, 17.0), (6.0, 11.0), (11.0, 6.0), (20.0, 6.0)],
        color,
        3.0,
    );
    p.shape(&[(19.0, 1.0), (28.0, 7.0), (19.0, 13.0)], color);
    p.line(
        &[(25.0, 15.0), (25.0, 21.0), (20.0, 26.0), (11.0, 26.0)],
        color,
        3.0,
    );
    p.shape(&[(12.0, 19.0), (3.0, 25.0), (12.0, 31.0)], color);
}

fn plus(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (12.0, 4.0),
            (20.0, 4.0),
            (20.0, 12.0),
            (28.0, 12.0),
            (28.0, 20.0),
            (20.0, 20.0),
            (20.0, 28.0),
            (12.0, 28.0),
            (12.0, 20.0),
            (4.0, 20.0),
            (4.0, 12.0),
            (12.0, 12.0),
        ],
        color,
    );
}

fn minus(p: &mut Pen, color: Rgb) {
    p.block(4.0, 12.0, 24.0, 8.0, color);
}

fn cross(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (4.0, 9.0),
            (9.0, 4.0),
            (16.0, 11.0),
            (23.0, 4.0),
            (28.0, 9.0),
            (21.0, 16.0),
            (28.0, 23.0),
            (23.0, 28.0),
            (16.0, 21.0),
            (9.0, 28.0),
            (4.0, 23.0),
            (11.0, 16.0),
        ],
        color,
    );
}

fn check(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (3.0, 17.0),
            (8.0, 12.0),
            (13.0, 18.0),
            (25.0, 4.0),
            (29.0, 9.0),
            (13.0, 28.0),
        ],
        color,
    );
}

fn pencil(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (4.0, 28.0),
            (6.0, 20.0),
            (22.0, 4.0),
            (28.0, 10.0),
            (12.0, 26.0),
        ],
        color,
    );
    p.shape(&[(4.0, 28.0), (6.0, 20.0), (12.0, 26.0)], CREAM);
    p.shape(&[(22.0, 4.0), (24.0, 2.0), (30.0, 8.0), (28.0, 10.0)], PINK);
}

fn scissors(p: &mut Pen, color: Rgb) {
    p.line(&[(8.0, 3.0), (20.0, 21.0)], BLACK, 3.5);
    p.line(&[(24.0, 3.0), (12.0, 21.0)], BLACK, 3.5);
    p.line(&[(8.0, 3.0), (20.0, 21.0)], GRAY, 1.5);
    p.line(&[(24.0, 3.0), (12.0, 21.0)], GRAY, 1.5);
    for x in [5.0, 18.0] {
        p.ring(x, 20.0, 8.0, 8.0, BLACK, 4.0);
        p.ring(x, 20.0, 8.0, 8.0, color, 2.0);
    }
}

fn copies(p: &mut Pen, _: Rgb) {
    p.small(-2.0, 0.0, 0.72, |p| text_page(p, BLUE));
    p.small(9.0, 9.0, 0.72, |p| text_page(p, BLUE));
}

fn clipboard(p: &mut Pen, color: Rgb) {
    p.block(5.0, 5.0, 22.0, 24.0, color);
    p.shape(&[(8.0, 9.0), (24.0, 9.0), (24.0, 26.0), (8.0, 26.0)], WHITE);
    p.block(11.0, 3.0, 10.0, 5.0, GRAY);
    for y in [13.0, 16.0, 19.0, 22.0] {
        p.line(&[(10.0, y), (21.0, y)], DARK, 1.0);
    }
}

fn note_paper(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (4.0, 5.0),
            (28.0, 5.0),
            (28.0, 20.0),
            (20.0, 28.0),
            (4.0, 28.0),
        ],
        color,
    );
    p.shape(&[(28.0, 20.0), (20.0, 20.0), (20.0, 28.0)], dark(color));
    for y in [10.0, 14.0, 18.0] {
        p.line(&[(8.0, y), (23.0, y)], BLUE, 1.0);
    }
}

fn palette(p: &mut Pen, color: Rgb) {
    p.oval(2.0, 5.0, 28.0, 22.0, color);
    p.oval(18.0, 18.0, 6.0, 5.0, WHITE);
    for (x, y, dot) in [
        (7.0, 12.0, RED),
        (12.0, 8.0, YELLOW),
        (18.0, 8.0, GREEN),
        (23.0, 12.0, BLUE),
        (9.0, 18.0, PURPLE),
    ] {
        p.oval(x, y, 4.0, 4.0, dot);
    }
}

fn letter(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (3.0, 28.0),
            (13.0, 4.0),
            (19.0, 4.0),
            (29.0, 28.0),
            (23.0, 28.0),
            (20.5, 22.0),
            (11.5, 22.0),
            (9.0, 28.0),
        ],
        color,
    );
    p.shape(&[(13.0, 17.0), (16.0, 10.0), (19.0, 17.0)], WHITE);
}

fn letters(p: &mut Pen, _: Rgb) {
    p.small(0.0, 0.0, 0.7, |p| letter(p, BLUE));
    p.small(14.0, 14.0, 0.56, |p| letter(p, RED));
}

fn camera(p: &mut Pen, color: Rgb) {
    p.block(10.0, 5.0, 12.0, 5.0, DARK);
    p.block(3.0, 9.0, 26.0, 18.0, color);
    p.oval(10.0, 11.0, 13.0, 13.0, GRAY);
    p.oval(13.0, 14.0, 7.0, 7.0, SKY);
    p.fill(5.0, 11.0, 3.0, 2.0, YELLOW);
}

fn film(p: &mut Pen, color: Rgb) {
    p.block(4.0, 4.0, 24.0, 24.0, DARK);
    p.fill(9.0, 6.0, 15.0, 9.0, color);
    p.fill(9.0, 18.0, 15.0, 9.0, color);
    for hole in 0..6 {
        let y = 6.0 + hole as f32 * 3.7;
        p.fill(5.5, y, 2.0, 2.0, WHITE);
        p.fill(25.5, y, 2.0, 2.0, WHITE);
    }
}

fn music(p: &mut Pen, color: Rgb) {
    p.shape(
        &[(11.0, 6.0), (27.0, 3.0), (27.0, 8.0), (11.0, 11.0)],
        color,
    );
    p.line(&[(12.0, 9.0), (12.0, 25.0)], BLACK, 2.0);
    p.line(&[(26.0, 6.0), (26.0, 22.0)], BLACK, 2.0);
    p.oval(4.0, 22.0, 9.0, 7.0, color);
    p.oval(18.0, 19.0, 9.0, 7.0, color);
}

fn play(p: &mut Pen, color: Rgb) {
    p.shape(&[(8.0, 4.0), (27.0, 16.0), (8.0, 28.0)], color);
}

fn pause(p: &mut Pen, color: Rgb) {
    p.block(7.0, 5.0, 7.0, 22.0, color);
    p.block(18.0, 5.0, 7.0, 22.0, color);
}

fn halt(p: &mut Pen, color: Rgb) {
    p.block(6.0, 6.0, 20.0, 20.0, color);
}

fn record(p: &mut Pen, color: Rgb) {
    p.oval(5.0, 5.0, 22.0, 22.0, color);
}

fn skip(p: &mut Pen, color: Rgb) {
    p.shape(&[(4.0, 6.0), (14.0, 16.0), (4.0, 26.0)], color);
    p.shape(&[(14.0, 6.0), (24.0, 16.0), (14.0, 26.0)], color);
    p.block(24.0, 6.0, 4.0, 20.0, color);
}

fn skip_back(p: &mut Pen, color: Rgb) {
    p.shape(&[(27.0, 6.0), (17.0, 16.0), (27.0, 26.0)], color);
    p.shape(&[(17.0, 6.0), (7.0, 16.0), (17.0, 26.0)], color);
    p.block(3.0, 6.0, 4.0, 20.0, color);
}

fn envelope(p: &mut Pen, color: Rgb) {
    p.block(3.0, 7.0, 26.0, 18.0, color);
    p.line(&[(3.0, 8.0), (16.0, 18.0), (29.0, 8.0)], BLACK, 1.0);
    p.line(&[(4.0, 24.0), (12.0, 16.0)], DARK, 1.0);
    p.line(&[(28.0, 24.0), (20.0, 16.0)], DARK, 1.0);
}

fn calculator(p: &mut Pen, color: Rgb) {
    p.block(6.0, 3.0, 20.0, 26.0, color);
    p.fill(9.0, 6.0, 15.0, 5.0, (180, 220, 180));
    for row in 0..4 {
        for column in 0..4 {
            let ink = if column == 3 { ORANGE } else { WHITE };
            p.fill(
                9.0 + column as f32 * 4.0,
                13.0 + row as f32 * 4.0,
                3.0,
                3.0,
                ink,
            );
        }
    }
}

fn terminal(p: &mut Pen, color: Rgb) {
    p.block(3.0, 5.0, 26.0, 22.0, GRAY);
    p.fill(5.0, 7.0, 23.0, 19.0, BLACK);
    p.line(&[(8.0, 11.0), (12.0, 14.0), (8.0, 17.0)], color, 1.5);
    p.line(&[(14.0, 19.0), (20.0, 19.0)], color, 1.5);
}

fn chart(p: &mut Pen, color: Rgb) {
    p.block(3.0, 5.0, 26.0, 22.0, GRAY);
    p.fill(5.0, 7.0, 23.0, 19.0, BLACK);
    p.line(
        &[
            (6.0, 20.0),
            (10.0, 18.0),
            (12.0, 10.0),
            (15.0, 22.0),
            (18.0, 14.0),
            (21.0, 17.0),
            (26.0, 9.0),
        ],
        color,
        1.5,
    );
}

fn bluetooth(p: &mut Pen, color: Rgb) {
    p.oval(6.0, 2.0, 20.0, 28.0, color);
    p.line(
        &[
            (11.0, 11.0),
            (21.0, 20.0),
            (16.0, 25.0),
            (16.0, 7.0),
            (21.0, 12.0),
            (11.0, 21.0),
        ],
        WHITE,
        2.0,
    );
}

fn moon(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (18.0, 3.0),
            (10.0, 6.0),
            (5.0, 13.0),
            (6.0, 21.0),
            (12.0, 27.0),
            (20.0, 28.0),
            (27.0, 23.0),
            (20.0, 22.0),
            (15.0, 17.0),
            (14.0, 10.0),
        ],
        color,
    );
}

fn sun(p: &mut Pen, color: Rgb) {
    for ray in 0..8 {
        let angle = ray as f32 * std::f32::consts::TAU / 8.0;
        let at = |reach: f32| (15.5 + reach * angle.cos(), 15.5 + reach * angle.sin());
        p.line(&[at(10.0), at(14.0)], BLACK, 3.5);
        p.line(&[at(10.0), at(14.0)], color, 2.0);
    }
    p.oval(8.0, 8.0, 15.0, 15.0, color);
}

fn power(p: &mut Pen, color: Rgb) {
    round_sign(p, color);
    p.line(
        &[
            (11.0, 11.0),
            (9.0, 16.0),
            (11.0, 21.0),
            (16.0, 23.0),
            (21.0, 21.0),
            (23.0, 16.0),
            (21.0, 11.0),
        ],
        WHITE,
        2.5,
    );
    p.line(&[(16.0, 8.0), (16.0, 15.0)], WHITE, 2.5);
}

fn door(p: &mut Pen, color: Rgb) {
    p.block(5.0, 3.0, 16.0, 26.0, color);
    p.shape(
        &[(5.0, 3.0), (15.0, 7.0), (15.0, 31.0), (5.0, 29.0)],
        light(color),
    );
    p.fill(12.0, 17.0, 2.0, 2.0, BLACK);
    p.small(15.0, 9.0, 0.5, |p| right(p, GREEN));
}

fn access(p: &mut Pen, color: Rgb) {
    round_sign(p, color);
    p.disc(14.0, 6.0, 4.0, 4.0, WHITE);
    p.line(&[(9.0, 13.0), (23.0, 13.0)], WHITE, 2.0);
    p.line(&[(16.0, 13.0), (16.0, 18.0), (12.0, 25.0)], WHITE, 2.0);
    p.line(&[(16.0, 18.0), (20.0, 25.0)], WHITE, 2.0);
}

fn gamepad(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (6.0, 9.0),
            (26.0, 9.0),
            (30.0, 23.0),
            (26.0, 26.0),
            (21.0, 20.0),
            (11.0, 20.0),
            (6.0, 26.0),
            (2.0, 23.0),
        ],
        color,
    );
    p.line(&[(7.0, 14.0), (13.0, 14.0)], BLACK, 2.0);
    p.line(&[(10.0, 11.0), (10.0, 17.0)], BLACK, 2.0);
    p.oval(19.0, 14.0, 3.0, 3.0, RED);
    p.oval(23.0, 11.0, 3.0, 3.0, GREEN);
}

fn star(p: &mut Pen, color: Rgb) {
    let points: Vec<(f32, f32)> = (0..10)
        .map(|point| {
            let reach = if point % 2 == 0 { 14.0 } else { 6.0 };
            let angle = (point as f32 / 10.0 - 0.25) * std::f32::consts::TAU;
            (15.5 + reach * angle.cos(), 16.5 + reach * angle.sin())
        })
        .collect();
    p.shape(&points, color);
}

fn bubble(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (3.0, 5.0),
            (29.0, 5.0),
            (29.0, 21.0),
            (15.0, 21.0),
            (8.0, 28.0),
            (9.0, 21.0),
            (3.0, 21.0),
        ],
        color,
    );
    p.line(&[(7.0, 10.0), (25.0, 10.0)], DARK, 1.0);
    p.line(&[(7.0, 14.0), (20.0, 14.0)], DARK, 1.0);
}

fn phone(p: &mut Pen, color: Rgb) {
    p.block(9.0, 2.0, 14.0, 28.0, DARK);
    p.fill(11.0, 5.0, 11.0, 19.0, color);
    p.oval(14.0, 25.0, 3.0, 3.0, GRAY);
}

fn package(p: &mut Pen, color: Rgb) {
    p.shape(
        &[(3.0, 10.0), (16.0, 4.0), (29.0, 10.0), (16.0, 16.0)],
        light(color),
    );
    p.shape(
        &[(3.0, 10.0), (16.0, 16.0), (16.0, 29.0), (3.0, 23.0)],
        color,
    );
    p.shape(
        &[(29.0, 10.0), (16.0, 16.0), (16.0, 29.0), (29.0, 23.0)],
        dark(color),
    );
    p.line(&[(9.0, 7.0), (22.0, 13.0), (22.0, 18.0)], CREAM, 2.0);
}

fn picture(p: &mut Pen, color: Rgb) {
    p.block(3.0, 5.0, 26.0, 22.0, BROWN);
    p.fill(6.0, 8.0, 21.0, 17.0, color);
    p.disc(20.0, 9.0, 4.0, 4.0, YELLOW);
    p.flat(&[(5.5, 25.0), (12.0, 14.0), (18.0, 25.0)], GREEN);
    p.flat(&[(14.0, 25.0), (20.0, 18.0), (26.5, 25.0)], dark(GREEN));
}

fn sheet(p: &mut Pen, color: Rgb) {
    page(p, WHITE);
    p.fill(9.0, 11.0, 15.0, 3.0, color);
    for y in [11.0, 14.0, 17.0, 20.0, 23.0, 26.0] {
        p.line(&[(9.0, y), (23.0, y)], DARK, 1.0);
    }
    for x in [9.0, 14.0, 19.0, 23.0] {
        p.line(&[(x, 11.0), (x, 26.0)], DARK, 1.0);
    }
}

fn slides(p: &mut Pen, color: Rgb) {
    p.block(3.0, 4.0, 26.0, 18.0, WHITE);
    p.fill(8.0, 14.0, 3.0, 6.0, color);
    p.fill(13.0, 10.0, 3.0, 10.0, RED);
    p.fill(18.0, 7.0, 3.0, 13.0, GREEN);
    p.line(&[(16.0, 23.0), (8.0, 29.0)], BLACK, 1.5);
    p.line(&[(16.0, 23.0), (24.0, 29.0)], BLACK, 1.5);
}

fn puzzle(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (4.0, 10.0),
            (11.0, 10.0),
            (10.0, 5.0),
            (16.0, 3.0),
            (18.0, 7.0),
            (17.0, 10.0),
            (24.0, 10.0),
            (24.0, 16.0),
            (29.0, 15.0),
            (30.0, 21.0),
            (24.0, 22.0),
            (24.0, 29.0),
            (4.0, 29.0),
        ],
        color,
    );
}

fn house(p: &mut Pen, color: Rgb) {
    p.block(7.0, 14.0, 18.0, 15.0, CREAM);
    p.shape(&[(2.0, 16.0), (16.0, 3.0), (30.0, 16.0)], color);
    p.block(13.0, 19.0, 6.0, 10.0, BROWN);
}

fn plug(p: &mut Pen, color: Rgb) {
    p.line(&[(11.0, 3.0), (11.0, 9.0)], BLACK, 2.5);
    p.line(&[(20.0, 3.0), (20.0, 9.0)], BLACK, 2.5);
    p.shape(
        &[
            (6.0, 10.0),
            (25.0, 10.0),
            (25.0, 17.0),
            (19.0, 22.0),
            (12.0, 22.0),
            (6.0, 17.0),
        ],
        color,
    );
    p.line(&[(16.0, 23.0), (16.0, 26.0), (22.0, 29.0)], BLACK, 2.0);
}

fn grid(p: &mut Pen, color: Rgb) {
    for (x, y) in [(4.0, 4.0), (18.0, 4.0), (4.0, 18.0), (18.0, 18.0)] {
        p.block(x, y, 10.0, 10.0, color);
    }
}

fn rows(p: &mut Pen, color: Rgb) {
    p.block(3.0, 4.0, 26.0, 24.0, WHITE);
    for y in [8.0, 13.0, 18.0, 23.0] {
        p.fill(6.0, y, 3.0, 3.0, color);
        p.line(&[(11.0, y + 1.0), (25.0, y + 1.0)], DARK, 1.0);
    }
}

fn tree(p: &mut Pen, color: Rgb) {
    p.line(&[(7.0, 9.0), (7.0, 26.0), (14.0, 26.0)], BLACK, 1.0);
    p.line(&[(7.0, 17.0), (14.0, 17.0)], BLACK, 1.0);
    p.block(3.0, 3.0, 9.0, 7.0, color);
    p.block(14.0, 13.0, 9.0, 7.0, color);
    p.block(14.0, 22.0, 9.0, 7.0, color);
}

fn templates(p: &mut Pen, color: Rgb) {
    p.shape(
        &[(8.0, 3.0), (28.0, 3.0), (28.0, 23.0), (8.0, 23.0)],
        dark(color),
    );
    p.shape(&[(6.0, 5.0), (26.0, 5.0), (26.0, 25.0), (6.0, 25.0)], color);
    p.shape(
        &[
            (3.0, 8.0),
            (23.0, 8.0),
            (23.0, 22.0),
            (17.0, 29.0),
            (3.0, 29.0),
        ],
        light(color),
    );
    p.shape(&[(23.0, 22.0), (17.0, 22.0), (17.0, 29.0)], WHITE);
}

fn rocket(p: &mut Pen, color: Rgb) {
    p.shape(&[(10.0, 20.0), (4.0, 25.0), (11.0, 25.0)], RED);
    p.shape(&[(21.0, 20.0), (27.0, 25.0), (20.0, 25.0)], RED);
    p.shape(
        &[
            (16.0, 1.0),
            (22.0, 9.0),
            (21.0, 24.0),
            (10.0, 24.0),
            (9.0, 9.0),
        ],
        color,
    );
    p.oval(12.0, 9.0, 7.0, 7.0, SKY);
    p.shape(&[(12.0, 25.0), (19.0, 25.0), (15.5, 31.0)], ORANGE);
}

fn stacked(p: &mut Pen, color: Rgb) {
    for (x, y) in [(3.0, 4.0), (9.0, 10.0), (15.0, 16.0)] {
        p.block(x, y, 14.0, 11.0, GRAY);
        p.fill(x + 2.0, y + 2.0, 11.0, 3.0, color);
    }
}

fn toolbox(p: &mut Pen, color: Rgb) {
    p.line(
        &[(11.0, 11.0), (11.0, 6.0), (20.0, 6.0), (20.0, 11.0)],
        BLACK,
        2.0,
    );
    p.block(3.0, 11.0, 26.0, 17.0, color);
    p.line(&[(3.0, 18.0), (29.0, 18.0)], BLACK, 1.0);
    p.block(13.0, 16.0, 6.0, 5.0, GRAY);
}

fn tux(p: &mut Pen, _: Rgb) {
    // Our own penguin: just an egg, a belly, a beak and two feet.
    p.oval(6.0, 3.0, 20.0, 25.0, (40, 44, 60));
    p.disc(10.0, 11.0, 12.0, 16.0, WHITE);
    p.disc(11.0, 6.0, 4.0, 5.0, WHITE);
    p.disc(17.0, 6.0, 4.0, 5.0, WHITE);
    p.fill(13.0, 8.0, 2.0, 2.0, BLACK);
    p.fill(18.0, 8.0, 2.0, 2.0, BLACK);
    p.shape(&[(13.0, 11.0), (19.0, 11.0), (16.0, 15.0)], ORANGE);
    p.shape(&[(5.0, 29.0), (9.0, 25.0), (14.0, 29.0)], ORANGE);
    p.shape(&[(18.0, 29.0), (23.0, 25.0), (27.0, 29.0)], ORANGE);
}

fn hourglass(p: &mut Pen, color: Rgb) {
    p.shape(
        &[
            (8.0, 5.0),
            (24.0, 5.0),
            (24.0, 9.0),
            (18.0, 16.0),
            (24.0, 23.0),
            (24.0, 27.0),
            (8.0, 27.0),
            (8.0, 23.0),
            (14.0, 16.0),
            (8.0, 9.0),
        ],
        WHITE,
    );
    p.flat(&[(11.0, 10.0), (21.0, 10.0), (16.0, 15.0)], color);
    p.flat(&[(10.0, 26.0), (16.0, 20.0), (22.0, 26.0)], color);
    p.block(6.0, 2.0, 20.0, 3.0, BROWN);
    p.block(6.0, 27.0, 20.0, 3.0, BROWN);
}

fn broken(p: &mut Pen, color: Rgb) {
    page(p, WHITE);
    p.line(
        &[
            (6.0, 18.0),
            (11.0, 14.0),
            (16.0, 20.0),
            (21.0, 14.0),
            (26.0, 18.0),
        ],
        color,
        2.0,
    );
}

fn dots(p: &mut Pen, color: Rgb) {
    p.block(4.0, 4.0, 24.0, 24.0, color);
    for (x, y) in [
        (9.0, 9.0),
        (20.0, 9.0),
        (14.5, 14.5),
        (9.0, 20.0),
        (20.0, 20.0),
    ] {
        p.oval(x, y, 3.0, 3.0, BLACK);
    }
}

fn cloud(p: &mut Pen, color: Rgb) {
    p.oval(3.0, 14.0, 12.0, 11.0, color);
    p.oval(17.0, 13.0, 12.0, 12.0, color);
    p.oval(8.0, 7.0, 15.0, 15.0, color);
    p.disc(6.0, 13.0, 20.0, 10.0, color);
    p.line(&[(8.0, 25.0), (24.0, 25.0)], BLACK, 1.0);
}

type Draw = fn(&mut Pen, Rgb);
/// Names, the picture, its color, and an emblem for the bottom right corner.
type Row = (&'static str, Draw, Rgb, Option<(Draw, Rgb)>);

/// Names with a space in between all get the same picture.
#[rustfmt::skip]
const APPS: &[Row] = &[
    ("tp-system", toolbox, BLUE, Some((gear, GRAY))),
    ("tp-programs system-run application-x-desktop", stacked, BLUE, None),
    ("tp-connections", network, TEAL, None),
    ("tp-assistance tp-help system-help help-browser", help, BLUE, None),
    ("tp-drives", drive, GRAY, None),
    ("tp-templates", templates, YELLOW, None),
    ("tp-startup", rocket, WHITE, None),
    ("tp-information", book, GREEN, Some((info_sign, BLUE))),
    ("tp-shredder user-trash", shredder, WHITE, None),
    ("tp-shredder-full user-trash-full", shredder, SKY, None),
    ("tp-minimized", stacked, TEAL, Some((down, YELLOW))),
    ("tp-prompts", terminal, GREEN, Some((terminal, YELLOW))),
    ("tp-terminal utilities-terminal org.gnome.Terminal kitty foot xterm Alacritty org.kde.konsole", terminal, GREEN, None),
    ("tp-root-terminal", terminal, RED, Some((key, YELLOW))),
    ("tp-tasks utilities-system-monitor org.gnome.SystemMonitor", window, BLUE, Some((chart, GREEN))),
    ("tp-pulse", chart, GREEN, None),
    ("tp-clock preferences-system-time", clock, GRAY, None),
    ("tp-date", calendar, RED, Some((clock, GRAY))),
    ("tp-era", window, TEAL, Some((window, BLUE))),
    ("tp-scheme-palette preferences-desktop-theme", palette, CREAM, Some((window, BLUE))),
    ("tp-color-palette applications-graphics gimp org.gimp.GIMP", palette, CREAM, None),
    ("tp-font-palette preferences-desktop-font", letters, BLUE, None),
    ("tp-mouse preferences-desktop-mouse", mouse, GRAY, None),
    ("tp-keyboard preferences-desktop-keyboard", keyboard, GRAY, None),
    ("tp-sound multimedia-volume-control", speaker, BLUE, None),
    ("tp-screen preferences-desktop-display", screen, BLUE, None),
    ("tp-desktop user-desktop", screen, TEAL, None),
    ("tp-windows preferences-system-windows", stacked, PURPLE, None),
    ("tp-panels", window, GRAY, Some((grid, YELLOW))),
    ("tp-computer", computer, GRAY, None),
    ("tp-power preferences-system-power", bolt, YELLOW, None),
    ("tp-lockup system-lock-screen preferences-desktop-screensaver", lock, YELLOW, None),
    ("tp-network preferences-system-network", network, BLUE, None),
    ("tp-bluetooth bluetooth preferences-system-bluetooth", bluetooth, BLUE, None),
    ("tp-printers", printer, GRAY, Some((gear, GRAY))),
    ("tp-default-apps preferences-desktop-default-applications", window, BLUE, Some((star, YELLOW))),
    ("tp-users system-users", people, BLUE, None),
    ("tp-access preferences-desktop-accessibility", access, BLUE, None),
    ("tp-about tp-logo start-here", tux, WHITE, None),
    ("tp-home user-home", house, RED, None),
    ("tp-tour", rocket, YELLOW, Some((question_sign, BLUE))),
    ("tp-note", note_paper, YELLOW, None),
    ("tp-shadow-broken", broken, RED, None),
    ("tp-window-list", rows, BLUE, None),
    ("tp-find system-search", magnifier, SKY, None),
    ("tp-drawer", toolbox, YELLOW, None),
    ("accessories-calculator org.gnome.Calculator", calculator, GRAY, None),
    ("accessories-character-map", letter, PURPLE, None),
    ("accessories-dictionary", book, RED, Some((letter, BLUE))),
    ("accessories-text-editor org.gnome.TextEditor gedit", text_page, BLUE, Some((pencil, YELLOW))),
    ("web-browser firefox org.mozilla.firefox", globe, SKY, None),
    ("chromium google-chrome", globe, SKY, Some((gear, YELLOW))),
    ("internet-mail thunderbird", envelope, CREAM, None),
    ("internet-chat", bubble, SKY, None),
    ("system-file-manager org.gnome.Nautilus org.kde.dolphin", folder, YELLOW, Some((magnifier, SKY))),
    ("system-software-install", package, BROWN, Some((down, GREEN))),
    ("system-software-update", package, BROWN, Some((refresh, BLUE))),
    ("multimedia-player rhythmbox vlc", film, SKY, Some((play, GREEN))),
    ("preferences-system applications-system preferences-other", wrench, GRAY, None),
    ("preferences-desktop preferences-desktop-personal", toolbox, RED, None),
    ("preferences-desktop-locale", globe, SKY, Some((letter, RED))),
    ("preferences-desktop-wallpaper", picture, SKY, None),
    ("preferences-desktop-notification", bubble, YELLOW, None),
    ("preferences-desktop-remote-desktop", screen, BLUE, Some((right, GREEN))),
    ("libreoffice-startcenter", page, WHITE, Some((grid, GREEN))),
    ("libreoffice-writer", text_page, BLUE, None),
    ("libreoffice-calc", sheet, GREEN, None),
    ("libreoffice-impress", slides, BLUE, None),
    ("libreoffice-draw", page, WHITE, Some((palette, CREAM))),
    ("libreoffice-base", drive, TEAL, None),
    ("libreoffice-math", page, WHITE, Some((plus, RED))),
    ("simple-scan", printer, GRAY, Some((magnifier, SKY))),
    ("steam", gamepad, SKY, None),
];

#[rustfmt::skip]
const CATEGORIES: &[Row] = &[
    ("applications-accessories applications-utilities", scissors, RED, None),
    ("applications-development", wrench, SKY, Some((terminal, GREEN))),
    ("applications-engineering", gear, SKY, None),
    ("applications-games", dots, WHITE, None),
    ("applications-internet", globe, SKY, Some((network, BLUE))),
    ("applications-multimedia", film, SKY, Some((music, BLUE))),
    ("applications-office", text_page, BLUE, Some((sheet, GREEN))),
    ("applications-other", puzzle, GREEN, None),
    ("applications-science", magnifier, GREEN, None),
];

#[rustfmt::skip]
const PLACES: &[Row] = &[
    ("folder inode-directory", folder, YELLOW, None),
    ("folder-documents", folder, YELLOW, Some((text_page, BLUE))),
    ("folder-download", folder, YELLOW, Some((down, GREEN))),
    ("folder-music", folder, YELLOW, Some((music, BLUE))),
    ("folder-pictures", folder, YELLOW, Some((picture, SKY))),
    ("folder-publicshare", folder, YELLOW, Some((people, BLUE))),
    ("folder-remote network-workgroup", folder, SKY, None),
    ("folder-saved-search", folder, YELLOW, Some((magnifier, SKY))),
    ("folder-templates", folder, YELLOW, Some((templates, SKY))),
    ("folder-videos", folder, YELLOW, Some((film, SKY))),
    ("network-server", computer, GRAY, Some((network, BLUE))),
    ("user-bookmarks", folder, YELLOW, Some((star, YELLOW))),
];

#[rustfmt::skip]
const DEVICES: &[Row] = &[
    ("computer", computer, GRAY, None),
    ("laptop", laptop, SKY, None),
    ("phone", phone, SKY, None),
    ("tablet input-tablet", phone, WHITE, Some((pencil, YELLOW))),
    ("video-display", screen, BLUE, None),
    ("drive-harddisk", drive, GRAY, None),
    ("drive-harddisk-usb drive-removable-media", drive, GRAY, Some((stick, BLUE))),
    ("drive-optical", optical, SKY, None),
    ("media-flash media-removable", stick, BLUE, None),
    ("media-floppy", floppy, BLUE, None),
    ("media-optical media-optical-cd media-optical-dvd", disc, SKY, None),
    ("media-optical-audio", disc, SKY, Some((music, BLUE))),
    ("media-tape", film, GRAY, None),
    ("printer", printer, GRAY, None),
    ("printer-network", printer, GRAY, Some((network, BLUE))),
    ("scanner", printer, SKY, None),
    ("input-keyboard", keyboard, GRAY, None),
    ("input-mouse", mouse, GRAY, None),
    ("input-touchpad", laptop, GRAY, Some((mouse, GRAY))),
    ("input-gaming", gamepad, GRAY, None),
    ("audio-card audio-speakers", speaker, BLUE, None),
    ("audio-headphones audio-headset", speaker, SKY, Some((person, BLUE))),
    ("audio-input-microphone", microphone, GRAY, None),
    ("camera-photo", camera, DARK, None),
    ("camera-video camera-web", camera, BLUE, Some((record, RED))),
    ("multimedia-player-device", phone, GREEN, Some((music, BLUE))),
    ("network-wired", plug, SKY, None),
    ("network-wireless", radio_waves, GREEN, None),
    ("modem", computer, GRAY, Some((bolt, YELLOW))),
    ("battery", battery, GREEN, None),
];

#[rustfmt::skip]
const MIMES: &[Row] = &[
    ("application-x-generic unknown", page, WHITE, None),
    ("application-x-executable", window, BLUE, Some((gear, GRAY))),
    ("application-x-addon", puzzle, GREEN, None),
    ("application-x-firmware", keyboard, GRAY, Some((bolt, YELLOW))),
    ("application-x-appliance", computer, GRAY, Some((gear, SKY))),
    ("application-certificate", page, CREAM, Some((star, RED))),
    ("application-pdf", text_page, RED, None),
    ("audio-x-generic", page, WHITE, Some((music, BLUE))),
    ("video-x-generic", page, WHITE, Some((film, SKY))),
    ("image-x-generic", page, WHITE, Some((picture, SKY))),
    ("font-x-generic", page, WHITE, Some((letter, BLUE))),
    ("package-x-generic application-zip", package, BROWN, None),
    ("text-x-generic text-plain", text_page, BLUE, None),
    ("text-x-generic-template", text_page, GRAY, Some((templates, YELLOW))),
    ("text-html", page, WHITE, Some((globe, SKY))),
    ("text-x-script text-x-csrc text-x-python", text_page, GREEN, Some((gear, GRAY))),
    ("x-office-address-book", book, BROWN, Some((person, BLUE))),
    ("x-office-calendar", calendar, RED, None),
    ("x-office-document", text_page, BLUE, Some((letter, RED))),
    ("x-office-drawing", page, WHITE, Some((palette, CREAM))),
    ("x-office-presentation", slides, BLUE, None),
    ("x-office-spreadsheet", sheet, GREEN, None),
];

#[rustfmt::skip]
const ACTIONS: &[Row] = &[
    ("go-up", up_folder, GREEN, None),
    ("go-top", up, BLUE, None),
    ("go-down go-bottom", down, GREEN, None),
    ("go-previous", left, GREEN, None),
    ("go-next go-jump", right, GREEN, None),
    ("go-first", first, GREEN, None),
    ("go-last", last, GREEN, None),
    ("go-home", house, RED, None),
    ("edit-undo", turn_back, BLUE, None),
    ("edit-redo", turn_forward, BLUE, None),
    ("edit-cut", scissors, RED, None),
    ("edit-copy", copies, WHITE, None),
    ("edit-paste", clipboard, BROWN, None),
    ("edit-delete", shredder, WHITE, None),
    ("edit-clear", pencil, PINK, None),
    ("edit-find", magnifier, SKY, None),
    ("edit-find-replace", magnifier, SKY, Some((pencil, YELLOW))),
    ("edit-select-all", rows, GREEN, None),
    ("document-new", page, WHITE, Some((star, YELLOW))),
    ("document-open", open_folder, YELLOW, None),
    ("document-open-recent", open_folder, YELLOW, Some((clock, GRAY))),
    ("document-save", floppy, BLUE, None),
    ("document-save-as", floppy, BLUE, Some((pencil, YELLOW))),
    ("document-print", printer, GRAY, None),
    ("document-print-preview", printer, GRAY, Some((magnifier, SKY))),
    ("document-properties", text_page, BLUE, Some((wrench, GRAY))),
    ("document-revert", page, WHITE, Some((turn_back, BLUE))),
    ("document-send", envelope, WHITE, Some((right, GREEN))),
    ("document-page-setup", page, WHITE, Some((gear, GRAY))),
    ("folder-new", folder, YELLOW, Some((star, YELLOW))),
    ("list-add", plus, GREEN, None),
    ("list-remove", minus, RED, None),
    ("zoom-in", magnifier, SKY, Some((plus, GREEN))),
    ("zoom-out", magnifier, SKY, Some((minus, RED))),
    ("zoom-original", magnifier, WHITE, None),
    ("zoom-fit-best view-fullscreen", screen, SKY, Some((plus, GREEN))),
    ("view-restore", stacked, GREEN, None),
    ("view-refresh", refresh, GREEN, None),
    ("view-grid view-app-grid", grid, SKY, None),
    ("view-list", rows, BLUE, None),
    ("view-list-tree", tree, YELLOW, None),
    ("view-sort-ascending", rows, GREEN, Some((up, BLUE))),
    ("view-sort-descending", rows, GREEN, Some((down, BLUE))),
    ("window-close process-stop", cross, RED, None),
    ("window-new", window, BLUE, Some((star, YELLOW))),
    ("media-playback-start", play, GREEN, None),
    ("media-playback-pause", pause, BLUE, None),
    ("media-playback-stop", halt, RED, None),
    ("media-record", record, RED, None),
    ("media-skip-forward media-seek-forward", skip, BLUE, None),
    ("media-skip-backward media-seek-backward", skip_back, BLUE, None),
    ("media-eject", up, GRAY, None),
    ("system-shutdown", power, RED, None),
    ("system-reboot", refresh, ORANGE, None),
    ("system-suspend weather-clear-night", moon, YELLOW, None),
    ("system-log-out", door, BROWN, None),
    ("help-about", info_sign, BLUE, None),
    ("help-contents", help, BLUE, None),
    ("help-faq", question_sign, GREEN, None),
    ("mail-message-new", envelope, WHITE, Some((star, YELLOW))),
    ("mail-forward mail-send", envelope, WHITE, Some((right, BLUE))),
    ("mail-reply-sender", envelope, WHITE, Some((left, BLUE))),
    ("call-start", phone, GREEN, None),
    ("call-stop", phone, RED, None),
    ("contact-new", person, BLUE, Some((plus, GREEN))),
    ("bookmark-new", star, YELLOW, None),
    ("format-text-bold", letter, BLACK, None),
    ("format-text-italic", letter, BLUE, None),
    ("format-text-underline", letter, GREEN, None),
    ("insert-image", picture, SKY, Some((plus, GREEN))),
    ("insert-link", globe, SKY, Some((plus, GREEN))),
    ("tools-check-spelling", letter, BLUE, Some((check, GREEN))),
];

#[rustfmt::skip]
const STATUS: &[Row] = &[
    ("dialog-error", stop_sign, RED, None),
    ("dialog-information", info_sign, BLUE, None),
    ("dialog-question", question_sign, GREEN, None),
    ("dialog-warning", warning_sign, YELLOW, None),
    ("dialog-password", key, YELLOW, None),
    ("audio-volume-high", speaker, BLUE, None),
    ("audio-volume-medium", speaker, SKY, None),
    ("audio-volume-low", speaker, GRAY, None),
    ("audio-volume-muted", speaker, RED, None),
    ("microphone-sensitivity-high", microphone, GREEN, None),
    ("microphone-sensitivity-muted", microphone, RED, None),
    ("battery-full", battery, GREEN, None),
    ("battery-good battery-low", battery, YELLOW, None),
    ("battery-caution battery-empty", battery, RED, None),
    ("battery-full-charging battery-good-charging battery-low-charging", battery, GREEN, Some((bolt, YELLOW))),
    ("battery-missing", battery, RED, Some((cross, RED))),
    ("display-brightness", sun, YELLOW, None),
    ("weather-clear", sun, YELLOW, None),
    ("weather-overcast weather-few-clouds", cloud, WHITE, None),
    ("network-idle network-transmit-receive network-wired-connected", network, SKY, None),
    ("network-offline network-error", network, DARK, Some((cross, RED))),
    ("network-wireless-connected network-wireless-signal-excellent network-wireless-signal-good", radio_waves, GREEN, None),
    ("network-wireless-signal-ok network-wireless-signal-weak", radio_waves, ORANGE, None),
    ("network-wireless-signal-none", radio_waves, RED, None),
    ("network-vpn", lock, GREEN, None),
    ("bluetooth-active", bluetooth, BLUE, None),
    ("bluetooth-disabled", bluetooth, DARK, None),
    ("folder-open", open_folder, YELLOW, None),
    ("folder-drag-accept", open_folder, GREEN, None),
    ("image-loading", hourglass, YELLOW, None),
    ("image-missing", broken, RED, None),
    ("mail-unread", envelope, YELLOW, None),
    ("mail-read", envelope, WHITE, None),
    ("mail-attachment", envelope, WHITE, Some((page, WHITE))),
    ("security-high", lock, GREEN, None),
    ("security-medium", lock, YELLOW, None),
    ("security-low", lock, RED, None),
    ("software-update-available", package, BROWN, Some((star, YELLOW))),
    ("software-update-urgent", package, RED, Some((warning_sign, YELLOW))),
    ("task-due", calendar, RED, Some((warning_sign, YELLOW))),
    ("user-available", person, GREEN, None),
    ("user-away user-idle", person, ORANGE, None),
    ("user-offline avatar-default", person, BLUE, None),
    ("appointment-soon", clock, YELLOW, None),
    ("changes-prevent", lock, YELLOW, None),
    ("changes-allow", key, YELLOW, None),
];

const CONTEXTS: [(&str, &str, &[Row]); 8] = [
    ("actions", "Actions", ACTIONS),
    ("apps", "Applications", APPS),
    ("categories", "Categories", CATEGORIES),
    ("devices", "Devices", DEVICES),
    ("mimetypes", "MimeTypes", MIMES),
    ("places", "Places", PLACES),
    ("status", "Status", STATUS),
    ("emblems", "Emblems", EMBLEMS),
];

#[rustfmt::skip]
const EMBLEMS: &[Row] = &[
    ("emblem-default", check, GREEN, None),
    ("emblem-documents", text_page, BLUE, None),
    ("emblem-downloads", down, GREEN, None),
    ("emblem-favorite", star, YELLOW, None),
    ("emblem-important", warning_sign, YELLOW, None),
    ("emblem-mail", envelope, WHITE, None),
    ("emblem-photos", picture, SKY, None),
    ("emblem-readonly", lock, YELLOW, None),
    ("emblem-shared", people, BLUE, None),
    ("emblem-symbolic-link", turn_forward, BLUE, None),
    ("emblem-synchronizing", refresh, BLUE, None),
    ("emblem-system", gear, GRAY, None),
    ("emblem-unreadable", stop_sign, RED, None),
    ("emblem-web", globe, SKY, None),
];

fn draw(row: &Row, size: u32) -> Pen {
    let (_, base, color, emblem) = row;
    let mut pen = Pen::new(size);
    base(&mut pen, *color);
    if let Some((emblem, color)) = emblem {
        // On tiny icons the emblem has to be bigger, or nobody could tell what it is.
        let scale = if size <= 16 { 0.62 } else { 0.52 };
        let start = 32.0 - 32.0 * scale;
        pen.small(start, start, scale, |pen| emblem(pen, *color));
    }
    pen
}

fn index(name: &str, comment: &str, inherits: &str) -> String {
    let mut directories = Vec::new();
    let mut sections = String::new();
    for size in SIZES {
        for (dir, context, _) in CONTEXTS {
            let path = format!("{size}x{size}/{dir}");
            write!(
                sections,
                "\n[{path}]\nSize={size}\nContext={context}\nType=Fixed\n"
            )
            .expect("writing to a string always works");
            directories.push(path);
        }
    }
    format!(
        "[Icon Theme]\nName={name}\nComment={comment}\nInherits={inherits}\nExample=folder\nDirectories={}\n{sections}",
        directories.join(",")
    )
}

pub fn write(dir: &Path) -> Done {
    type Finish = fn(&tiny_skia::Pixmap) -> tiny_skia::Pixmap;
    let themes: [(&str, &str, &str, Finish); 2] = [
        (
            "Tuxplace",
            "The Era 4 icons, with dotted shading",
            "Adwaita,hicolor",
            finish_era4,
        ),
        (
            "TuxplaceEra3",
            "The Era 3 icons, with 16 colors",
            "Tuxplace,Adwaita,hicolor",
            finish_era3,
        ),
    ];
    let mut seen = BTreeMap::new();
    for (theme, comment, inherits, finish) in themes {
        let home = dir.join(theme);
        for size in SIZES {
            for (context, _, rows) in CONTEXTS {
                let folder = home.join(format!("{size}x{size}/{context}"));
                fs::create_dir_all(&folder)?;
                for row in rows {
                    let png = finish(&draw(row, size).map).encode_png()?;
                    for name in row.0.split(' ') {
                        fs::write(folder.join(format!("{name}.png")), &png)?;
                        *seen.entry(name).or_insert(0) += 1;
                    }
                }
            }
        }
        fs::write(home.join("index.theme"), index(theme, comment, inherits))?;
    }
    println!("{} icons in {} sizes and 2 looks", seen.len(), SIZES.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_nothing_is_empty() {
        let mut names = std::collections::BTreeSet::new();
        for (_, _, rows) in CONTEXTS {
            for row in rows {
                for name in row.0.split(' ') {
                    assert!(names.insert(name), "{name} is in the table twice");
                }
                let pen = draw(row, 16);
                let inked = pen.map.pixels().iter().filter(|p| p.alpha() > 0).count();
                assert!(inked > 20, "{} is almost empty", row.0);
            }
        }
        assert!(names.len() >= 250, "there are only {}", names.len());
    }
}
