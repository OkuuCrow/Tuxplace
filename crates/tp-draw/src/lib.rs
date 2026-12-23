//! Draws bevels, buttons and text without a toolkit. The compositor and the lock screen
//! use this, because neither of them can have GTK inside.
#![forbid(unsafe_code)]

mod text;

pub use text::{Fonts, TextStyle};
pub use tiny_skia::Pixmap;

use tiny_skia::{FillRule, Paint, PathBuilder, PixmapPaint, Rect, Transform};
use tp_common::skin::{Colors, TitleButton};
use tp_common::Color;

/// A picture that you draw on in logical pixels. The scale turns those into real ones.
pub struct Canvas {
    pixmap: Pixmap,
    scale: f32,
}

fn paint(color: Color) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color.r, color.g, color.b, 255);
    paint.anti_alias = false;
    paint
}

impl Canvas {
    /// The size is in logical pixels. It's at least one pixel each way.
    pub fn new(width: i32, height: i32, scale: f64) -> Self {
        let real = |n: i32| (f64::from(n.max(1)) * scale).round().max(1.0) as u32;
        Self {
            pixmap: Pixmap::new(real(width), real(height)).expect("the size is never zero"),
            scale: scale as f32,
        }
    }

    pub fn into_pixmap(self) -> Pixmap {
        self.pixmap
    }

    /// Rounds to whole pixels, so edges stay sharp at scales like 1.25.
    fn snap(&self, n: f32) -> f32 {
        (n * self.scale).round()
    }

    pub fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        let (left, top) = (self.snap(x), self.snap(y));
        let (right, bottom) = (self.snap(x + w), self.snap(y + h));
        if let Some(rect) = Rect::from_ltrb(left, top, right, bottom) {
            if rect.width() > 0.0 && rect.height() > 0.0 {
                self.pixmap
                    .fill_rect(rect, &paint(color), Transform::identity(), None);
            }
        }
    }

    pub fn clear(&mut self, color: Color) {
        self.pixmap
            .fill(tiny_skia::Color::from_rgba8(color.r, color.g, color.b, 255));
    }

    /// Light on the top and left, dark on the bottom and right.
    pub fn bevel(&mut self, area: [f32; 4], width: f32, light: Color, dark: Color) {
        let [x, y, w, h] = area;
        self.fill(x, y, w, width, light);
        self.fill(x, y, width, h, light);
        self.fill(x, y + h - width, w, width, dark);
        self.fill(x + w - width, y, width, h, dark);
    }

    pub fn raised(&mut self, area: [f32; 4], colors: &Colors) {
        let [x, y, w, h] = area;
        self.fill(x, y, w, h, colors.face);
        self.bevel(area, 1.0, colors.light, colors.dark);
        self.bevel(
            [x + 1.0, y + 1.0, w - 2.0, h - 2.0],
            1.0,
            colors.light,
            colors.shadow,
        );
    }

    pub fn sunken(&mut self, area: [f32; 4], fill: Color, colors: &Colors) {
        let [x, y, w, h] = area;
        self.fill(x, y, w, h, fill);
        self.bevel(area, 1.0, colors.shadow, colors.light);
    }

    /// Fills a shape. The points are in logical pixels.
    pub fn polygon(&mut self, points: &[(f32, f32)], color: Color) {
        let mut path = PathBuilder::new();
        for (index, &(x, y)) in points.iter().enumerate() {
            let (x, y) = (x * self.scale, y * self.scale);
            if index == 0 {
                path.move_to(x, y);
            } else {
                path.line_to(x, y);
            }
        }
        path.close();
        if let Some(path) = path.finish() {
            self.pixmap.fill_path(
                &path,
                &paint(color),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    /// Copies another picture on top. The spot is in logical pixels.
    pub fn picture(&mut self, x: f32, y: f32, picture: &Pixmap) {
        self.pixmap.draw_pixmap(
            self.snap(x) as i32,
            self.snap(y) as i32,
            picture.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }

    /// Draws a line of text, centered up and down inside the area. Text that's too long
    /// gets cut off with dots.
    pub fn text(&mut self, area: [f32; 4], text: &str, style: &TextStyle, fonts: &mut Fonts) {
        let [x, y, w, h] = area;
        if let Some((picture, width)) = fonts.render(text, style, w, h, self.scale) {
            let left = if style.center {
                x + ((w - width) / 2.0).max(0.0)
            } else {
                x
            };
            self.picture(left, y, &picture);
        }
    }

    /// One of the square buttons on a title bar.
    pub fn title_button(
        &mut self,
        area: [f32; 4],
        which: TitleButton,
        state: ButtonState,
        colors: &Colors,
    ) {
        let [x, y, w, h] = area;
        self.raised(area, colors);
        let mut push = 0.0;
        if state.pressed {
            self.fill(x, y, w, h, colors.face);
            self.bevel(area, 1.0, colors.dark, colors.light);
            self.bevel(
                [x + 1.0, y + 1.0, w - 2.0, h - 2.0],
                1.0,
                colors.shadow,
                colors.face,
            );
            push = 1.0;
        }
        // Everything is drawn on a 16 pixel grid and moved to the middle.
        let left = x + (w - 16.0) / 2.0 + push;
        let top = y + (h - 16.0) / 2.0 + push;
        let ink = colors.text;
        match which {
            TitleButton::Minimize => {
                self.sunken([left + 5.0, top + 5.0, 6.0, 6.0], colors.face, colors);
                self.bevel([left + 5.0, top + 5.0, 6.0, 6.0], 1.0, ink, ink);
            }
            TitleButton::Maximize if state.maximized => {
                self.fill(left + 4.0, top + 2.0, 1.0, 12.0, ink);
                self.fill(left + 11.0, top + 2.0, 1.0, 12.0, ink);
                self.bevel([left + 6.0, top + 5.0, 4.0, 6.0], 1.0, ink, ink);
            }
            TitleButton::Maximize => {
                self.bevel([left + 2.0, top + 2.0, 12.0, 12.0], 1.0, ink, ink);
                self.fill(left + 2.0, top + 3.0, 12.0, 1.0, ink);
            }
            TitleButton::Close => {
                for step in 0..8 {
                    let step = step as f32;
                    self.fill(left + 4.0 + step, top + 4.0 + step, 2.0, 1.0, ink);
                    self.fill(left + 11.0 - step, top + 4.0 + step, 2.0, 1.0, ink);
                }
            }
        }
    }

    /// The little picture on the left side of a title bar.
    pub fn system_icon(&mut self, x: f32, y: f32, size: f32, colors: &Colors) {
        let unit = size / 16.0;
        let area =
            |a: f32, b: f32, c: f32, d: f32| [x + a * unit, y + b * unit, c * unit, d * unit];
        let [a, b, c, d] = area(1.0, 2.0, 14.0, 12.0);
        self.fill(a, b, c, d, colors.dark);
        let [a, b, c, d] = area(2.0, 3.0, 12.0, 10.0);
        self.fill(a, b, c, d, colors.field);
        let [a, b, c, d] = area(2.0, 3.0, 12.0, 3.0);
        self.fill(a, b, c, d, colors.selection);
        let [a, b, c, d] = area(4.0, 8.0, 8.0, 1.0);
        self.fill(a, b, c, d, colors.shadow);
        let [a, b, c, d] = area(4.0, 10.0, 6.0, 1.0);
        self.fill(a, b, c, d, colors.shadow);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ButtonState {
    pub pressed: bool,
    pub maximized: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use tp_common::Skin;

    fn pixel(canvas: &Canvas, x: u32, y: u32) -> Color {
        let p = canvas.pixmap.pixel(x, y).unwrap();
        Color::new(p.red(), p.green(), p.blue())
    }

    #[test]
    fn raised_boxes_are_light_on_top_and_dark_below() {
        let colors = Skin::load("skin-era3").unwrap().colors;
        for scale in [1.0, 1.25, 2.0] {
            let mut canvas = Canvas::new(40, 20, scale);
            canvas.raised([0.0, 0.0, 40.0, 20.0], &colors);
            let (w, h) = (canvas.pixmap.width(), canvas.pixmap.height());
            assert_eq!(pixel(&canvas, w / 2, 0), colors.light);
            assert_eq!(pixel(&canvas, w / 2, h - 1), colors.dark);
            assert_eq!(pixel(&canvas, w / 2, h / 2), colors.face);
        }
    }

    #[test]
    fn tiny_sizes_do_not_crash() {
        let colors = Skin::load("skin-era4").unwrap().colors;
        let mut canvas = Canvas::new(0, -5, 1.0);
        canvas.raised([0.0, 0.0, 0.0, 0.0], &colors);
        canvas.fill(3.0, 3.0, -4.0, -4.0, Color::BLACK);
    }
}
