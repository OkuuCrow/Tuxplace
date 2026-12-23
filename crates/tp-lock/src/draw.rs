//! What the locked screen looks like.

use tp_common::i18n::tr;
use tp_common::{Color, Config, Era, Skin};
use tp_draw::{Canvas, Fonts, Pixmap, TextStyle};

pub struct Look {
    skin: Skin,
    desktop: Color,
    message: String,
    /// How `date` should write the time.
    pub clock: &'static str,
    fonts: Fonts,
}

/// Everything that can change while the screen is locked.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub user: String,
    pub letters: usize,
    pub status: String,
    pub checking: bool,
    pub caps_lock: bool,
    pub time: String,
    pub date: String,
}

const WIDTH: f32 = 380.0;
const HEIGHT: f32 = 236.0;

impl Look {
    pub fn load() -> Result<Self, String> {
        let config = Config::load();
        let era = Era::current();
        let file = era.load()?;
        let family = match config.look.font.as_str() {
            "" => file.font.family.clone(),
            chosen => format!("{chosen}, {}", file.font.family),
        };
        Ok(Self {
            skin: Skin::for_user(era, &config)?,
            desktop: config.desktop.color.unwrap_or(file.desktop.color),
            clock: if config.center.clock_24h {
                "%H:%M"
            } else {
                "%I:%M %p"
            },
            message: config.lock.message,
            fonts: Fonts::new(&family),
        })
    }

    pub fn draw(&mut self, width: i32, height: i32, scale: i32, state: &State) -> Pixmap {
        let colors = self.skin.colors.clone();
        let mut canvas = Canvas::new(width, height, f64::from(scale));
        canvas.clear(self.desktop.mix(Color::BLACK, 0.35));
        let left = ((width as f32 - WIDTH) / 2.0).round();
        let top = ((height as f32 - HEIGHT) / 2.0).round();
        let mut write = |canvas: &mut Canvas, area: [f32; 4], text: &str, size, bold, center| {
            let style = TextStyle {
                size,
                color: colors.text,
                bold,
                center,
            };
            canvas.text(area, text, &style, &mut self.fonts);
        };

        canvas.raised([left, top, WIDTH, HEIGHT], &colors);
        let title = [left + 4.0, top + 4.0, WIDTH - 8.0, 20.0];
        canvas.fill(title[0], title[1], title[2], title[3], colors.active_title);
        let style = TextStyle {
            size: self.skin.title_font_size,
            color: colors.active_title_text,
            bold: true,
            center: true,
        };
        write(
            &mut canvas,
            [left, top + 34.0, WIDTH, 44.0],
            &state.time,
            26.0,
            true,
            true,
        );
        write(
            &mut canvas,
            [left, top + 78.0, WIDTH, 18.0],
            &state.date,
            9.0,
            false,
            true,
        );
        padlock(&mut canvas, left + 24.0, top + 112.0);

        let (x, w) = (left + 84.0, WIDTH - 108.0);
        let who = tr("%1's password:").replace("%1", &state.user);
        write(
            &mut canvas,
            [x, top + 106.0, w, 18.0],
            &who,
            9.0,
            false,
            false,
        );
        canvas.sunken([x, top + 126.0, w, 24.0], colors.field, &colors);
        // The number of dots stops growing at some point, so it doesn't give much away.
        for dot in 0..state.letters.min(24) {
            let spot = x + 8.0 + dot as f32 * 10.0;
            canvas.fill(spot, top + 135.0, 6.0, 6.0, colors.text);
        }
        if !state.checking {
            let spot = x + 7.0 + state.letters.min(24) as f32 * 10.0;
            canvas.fill(spot, top + 130.0, 1.0, 16.0, colors.text);
        }
        let status = if state.checking {
            tr("Checking...")
        } else if !state.status.is_empty() {
            state.status.clone()
        } else if state.caps_lock {
            tr("Caps Lock is on.")
        } else {
            tr("Type your password and press Enter.")
        };
        write(
            &mut canvas,
            [x, top + 154.0, w, 18.0],
            &status,
            9.0,
            false,
            false,
        );
        let line = top + HEIGHT - 48.0;
        canvas.fill(left + 12.0, line, WIDTH - 24.0, 1.0, colors.shadow);
        canvas.fill(left + 12.0, line + 1.0, WIDTH - 24.0, 1.0, colors.light);
        let message = if self.message.is_empty() {
            tr("This computer is locked.")
        } else {
            self.message.clone()
        };
        let area = [left + 16.0, line + 12.0, WIDTH - 32.0, 22.0];
        write(&mut canvas, area, &message, 9.0, false, true);
        canvas.text(title, &tr("Lockup"), &style, &mut self.fonts);
        canvas.into_pixmap()
    }
}

/// A chunky padlock.
fn padlock(canvas: &mut Canvas, x: f32, y: f32) {
    let (gold, light, dark) = (
        Color::new(0xE0, 0xB0, 0x20),
        Color::new(0xFF, 0xE8, 0x80),
        Color::new(0x80, 0x58, 0x00),
    );
    let (steel, black) = (Color::new(0xA0, 0xA0, 0xA8), Color::BLACK);
    for (inset, color) in [(0.0, black), (1.0, steel), (5.0, black)] {
        let area = [x + 7.0 + inset, y + inset, 26.0 - 2.0 * inset, 30.0];
        canvas.fill(area[0], area[1], area[2], area[3], color);
    }
    canvas.fill(x + 13.0, y + 6.0, 14.0, 18.0, Color::new(0xC0, 0xC0, 0xC0));
    canvas.fill(x, y + 20.0, 40.0, 30.0, black);
    canvas.fill(x + 1.0, y + 21.0, 38.0, 28.0, gold);
    canvas.bevel([x + 1.0, y + 21.0, 38.0, 28.0], 2.0, light, dark);
    canvas.fill(x + 17.0, y + 29.0, 6.0, 6.0, black);
    canvas.fill(x + 19.0, y + 34.0, 2.0, 7.0, black);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_the_whole_screen() {
        let mut look = Look::load().unwrap();
        let state = State {
            user: "ada".into(),
            letters: 99,
            time: "12:00".into(),
            ..State::default()
        };
        // A phone-sized screen is smaller than the box, and that still has to work.
        for (width, height, scale) in [(1024, 768, 1), (640, 480, 2), (300, 200, 1)] {
            let picture = look.draw(width, height, scale, &state);
            assert_eq!(picture.width(), (width * scale) as u32);
            assert!(picture.pixels().iter().all(|pixel| pixel.alpha() == 255));
        }
    }
}
