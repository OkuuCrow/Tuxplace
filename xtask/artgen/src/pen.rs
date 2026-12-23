//! A tiny drawing tool for icons. Every icon is drawn on a 32 by 32 grid and then scaled.
//! There's no smoothing, because hard pixel edges are the whole look.

use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect, Shader, Stroke,
    Transform,
};

/// Red, green and blue.
pub type Rgb = (u8, u8, u8);

pub const BLACK: Rgb = (0, 0, 0);
pub const WHITE: Rgb = (255, 255, 255);
pub const GRAY: Rgb = (192, 192, 192);
pub const DARK: Rgb = (110, 110, 118);
pub const YELLOW: Rgb = (250, 214, 90);
pub const BLUE: Rgb = (60, 96, 200);
pub const SKY: Rgb = (130, 190, 240);
pub const RED: Rgb = (210, 56, 48);
pub const GREEN: Rgb = (62, 160, 80);
pub const TEAL: Rgb = (0, 150, 150);
pub const PURPLE: Rgb = (138, 82, 180);
pub const ORANGE: Rgb = (236, 140, 50);
pub const BROWN: Rgb = (150, 100, 60);
pub const PINK: Rgb = (236, 140, 180);
pub const CREAM: Rgb = (255, 250, 220);

pub fn mix(a: Rgb, b: Rgb, amount: f32) -> Rgb {
    let part = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * amount) as u8;
    (part(a.0, b.0), part(a.1, b.1), part(a.2, b.2))
}

pub fn light(color: Rgb) -> Rgb {
    mix(color, WHITE, 0.5)
}

pub fn dark(color: Rgb) -> Rgb {
    mix(color, BLACK, 0.4)
}

pub struct Pen {
    pub map: Pixmap,
    at: Transform,
}

fn paint(color: Rgb) -> Paint<'static> {
    Paint {
        shader: Shader::SolidColor(Color::from_rgba8(color.0, color.1, color.2, 255)),
        anti_alias: false,
        ..Paint::default()
    }
}

impl Pen {
    pub fn new(size: u32) -> Self {
        let scale = size as f32 / 32.0;
        Self {
            map: Pixmap::new(size, size).expect("icon sizes are never zero"),
            at: Transform::from_scale(scale, scale),
        }
    }

    /// Draws something smaller, starting at a spot. Emblems use this.
    pub fn small(&mut self, x: f32, y: f32, scale: f32, draw: impl FnOnce(&mut Self)) {
        let before = self.at;
        self.at = before.pre_translate(x, y).pre_scale(scale, scale);
        draw(self);
        self.at = before;
    }

    fn fill_path(&mut self, path: &Path, color: Rgb) {
        self.map
            .fill_path(path, &paint(color), FillRule::Winding, self.at, None);
    }

    fn outline(&mut self, path: &Path, color: Rgb, width: f32) {
        // Thinner than a pixel would leave holes in the line.
        let least = 1.0 / self.at.sx.max(0.01);
        let stroke = Stroke {
            width: width.max(least),
            line_cap: LineCap::Square,
            line_join: LineJoin::Miter,
            ..Stroke::default()
        };
        self.map
            .stroke_path(path, &paint(color), &stroke, self.at, None);
    }

    fn polygon(points: &[(f32, f32)], close: bool) -> Option<Path> {
        let mut builder = PathBuilder::new();
        let (first, rest) = points.split_first()?;
        builder.move_to(first.0 + 0.5, first.1 + 0.5);
        for (x, y) in rest {
            builder.line_to(x + 0.5, y + 0.5);
        }
        if close {
            builder.close();
        }
        builder.finish()
    }

    /// A filled shape with a black edge.
    pub fn shape(&mut self, points: &[(f32, f32)], color: Rgb) {
        if let Some(path) = Self::polygon(points, true) {
            self.fill_path(&path, color);
            self.outline(&path, BLACK, 1.0);
        }
    }

    /// A filled shape without an edge.
    pub fn flat(&mut self, points: &[(f32, f32)], color: Rgb) {
        if let Some(path) = Self::polygon(points, true) {
            self.fill_path(&path, color);
        }
    }

    pub fn line(&mut self, points: &[(f32, f32)], color: Rgb, width: f32) {
        if let Some(path) = Self::polygon(points, false) {
            self.outline(&path, color, width);
        }
    }

    /// A box with a black edge, a light top left and a dark bottom right.
    pub fn block(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgb) {
        self.shape(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)], color);
        self.line(
            &[
                (x + 1.0, y + h - 1.0),
                (x + 1.0, y + 1.0),
                (x + w - 1.0, y + 1.0),
            ],
            light(color),
            1.0,
        );
        self.line(
            &[
                (x + 2.0, y + h - 1.0),
                (x + w - 1.0, y + h - 1.0),
                (x + w - 1.0, y + 2.0),
            ],
            dark(color),
            1.0,
        );
    }

    pub fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgb) {
        if let Some(rect) = Rect::from_xywh(x, y, w, h) {
            self.fill_path(&PathBuilder::from_rect(rect), color);
        }
    }

    pub fn oval(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgb) {
        self.disc(x, y, w, h, color);
        self.ring(x, y, w, h, BLACK, 1.0);
    }

    pub fn disc(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgb) {
        let area = Rect::from_xywh(x + 0.5, y + 0.5, w, h);
        if let Some(path) = area.and_then(PathBuilder::from_oval) {
            self.fill_path(&path, color);
        }
    }

    pub fn ring(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgb, width: f32) {
        let area = Rect::from_xywh(x + 0.5, y + 0.5, w, h);
        if let Some(path) = area.and_then(PathBuilder::from_oval) {
            self.outline(&path, color, width);
        }
    }
}

/// The colors that Era 3 icons may use, like the 16 that old screens had.
const SIXTEEN: [Rgb; 16] = [
    (0, 0, 0),
    (128, 0, 0),
    (0, 128, 0),
    (128, 128, 0),
    (0, 0, 128),
    (128, 0, 128),
    (0, 128, 128),
    (128, 128, 128),
    (204, 204, 204),
    (255, 0, 0),
    (0, 255, 0),
    (255, 255, 0),
    (0, 0, 255),
    (255, 0, 255),
    (0, 255, 255),
    (255, 255, 255),
];

fn distance(a: Rgb, b: Rgb) -> i32 {
    let part = |a: u8, b: u8| (i32::from(a) - i32::from(b)).pow(2);
    2 * part(a.0, b.0) + 4 * part(a.1, b.1) + 3 * part(a.2, b.2)
}

fn nearest(color: Rgb) -> Rgb {
    *SIXTEEN
        .iter()
        .min_by_key(|other| distance(color, **other))
        .expect("there are sixteen of them")
}

fn pixel(map: &Pixmap, x: i32, y: i32) -> Option<Rgb> {
    let inside = |value: i32, size: u32| (0..size as i32).contains(&value);
    if !inside(x, map.width()) || !inside(y, map.height()) {
        return None;
    }
    let found = map.pixel(x as u32, y as u32)?;
    (found.alpha() > 127).then(|| (found.red(), found.green(), found.blue()))
}

fn put(map: &mut Pixmap, x: i32, y: i32, color: Rgb) {
    let index = y as usize * map.width() as usize + x as usize;
    map.pixels_mut()[index] =
        tiny_skia::ColorU8::from_rgba(color.0, color.1, color.2, 255).premultiply();
}

/// Era 3: sixteen colors and a thicker edge.
pub fn finish_era3(map: &Pixmap) -> Pixmap {
    let mut out = Pixmap::new(map.width(), map.height()).expect("same size as before");
    for y in 0..map.height() as i32 {
        for x in 0..map.width() as i32 {
            if let Some(color) = pixel(map, x, y) {
                put(&mut out, x, y, nearest(color));
            } else if map.width() > 16 {
                let around = [(1, 0), (-1, 0), (0, 1), (0, -1)];
                if around
                    .iter()
                    .any(|(dx, dy)| pixel(map, x + dx, y + dy).is_some())
                {
                    put(&mut out, x, y, BLACK);
                }
            }
        }
    }
    out
}

/// Era 4: shading that gets darker toward the bottom, made of dots like in old print.
pub fn finish_era4(map: &Pixmap) -> Pixmap {
    const PATTERN: [[f32; 4]; 4] = [
        [0.0, 8.0, 2.0, 10.0],
        [12.0, 4.0, 14.0, 6.0],
        [3.0, 11.0, 1.0, 9.0],
        [15.0, 7.0, 13.0, 5.0],
    ];
    let mut out = Pixmap::new(map.width(), map.height()).expect("same size as before");
    let size = map.height() as f32;
    for y in 0..map.height() as i32 {
        for x in 0..map.width() as i32 {
            let Some(color) = pixel(map, x, y) else {
                continue;
            };
            let dots = PATTERN[(y % 4) as usize][(x % 4) as usize] / 16.0;
            let deep = (x as f32 * 0.4 + y as f32) / (size * 1.4);
            let color = if color == BLACK {
                color
            } else if deep > 0.45 && (deep - 0.45) * 1.5 > dots {
                mix(color, BLACK, 0.16)
            } else if deep < 0.35 && (0.35 - deep) * 1.6 > dots {
                mix(color, WHITE, 0.3)
            } else {
                color
            };
            put(&mut out, x, y, color);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn era3_only_uses_its_colors() {
        let mut pen = Pen::new(32);
        pen.oval(4.0, 4.0, 20.0, 20.0, ORANGE);
        let map = finish_era3(&pen.map);
        for y in 0..32 {
            for x in 0..32 {
                assert!(pixel(&map, x, y).is_none_or(|color| SIXTEEN.contains(&color)));
            }
        }
    }
}
