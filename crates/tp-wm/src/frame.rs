//! The frame around a window. It's four strips, so the middle doesn't waste memory.

use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::memory::MemoryRenderBuffer;
use smithay::utils::{Logical, Point, Rectangle, Size, Transform};
use tp_common::skin::{Align, TitleButton};
use tp_common::{Color, Skin};
use tp_draw::{ButtonState, Canvas, Fonts, Pixmap, TextStyle};

/// Which sides of a window are being dragged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

impl Edges {
    pub fn cursor(self) -> &'static str {
        match self {
            Self {
                left: true,
                top: true,
                ..
            }
            | Self {
                right: true,
                bottom: true,
                ..
            } => "nwse-resize",
            Self {
                right: true,
                top: true,
                ..
            }
            | Self {
                left: true,
                bottom: true,
                ..
            } => "nesw-resize",
            Self { left: true, .. } | Self { right: true, .. } => "ew-resize",
            _ => "ns-resize",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Icon,
    Title,
    Button(TitleButton),
    Edge(Edges),
}

/// Everything that changes how a frame looks. If this is the same, so is the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub size: Size<i32, Logical>,
    pub title: String,
    pub active: bool,
    pub maximized: bool,
    pub pressed: Option<TitleButton>,
    pub title_color: Option<Color>,
    pub title_font: Option<String>,
    pub scale: f64,
}

type Strip = (Point<i32, Logical>, Size<i32, Logical>, MemoryRenderBuffer);

#[derive(Debug, Default)]
pub struct Frame {
    look: Option<Look>,
    /// Pictures and where they go, counted from the frame's top left corner.
    pub strips: Vec<Strip>,
}

pub fn to_buffer(pixmap: &Pixmap) -> MemoryRenderBuffer {
    MemoryRenderBuffer::from_slice(
        pixmap.data(),
        Fourcc::Abgr8888,
        (pixmap.width() as i32, pixmap.height() as i32),
        1,
        Transform::Normal,
        None,
    )
}

/// The space around the inside of a window: (left, top, right, bottom).
pub fn margins(skin: &Skin) -> (i32, i32, i32, i32) {
    let border = skin.border;
    (border, border + skin.title_height, border, border)
}

/// Makes a window's inside bigger by its frame.
pub fn outer(skin: &Skin, inside: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
    let (left, top, right, bottom) = margins(skin);
    Rectangle::new(
        inside.loc - Point::from((left, top)),
        (inside.size.w + left + right, inside.size.h + top + bottom).into(),
    )
}

/// The opposite of `outer`.
pub fn inner(skin: &Skin, outside: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
    let (left, top, right, bottom) = margins(skin);
    Rectangle::new(
        outside.loc + Point::from((left, top)),
        (
            (outside.size.w - left - right).max(1),
            (outside.size.h - top - bottom).max(1),
        )
            .into(),
    )
}

/// Where each title button goes, counted from the frame's top left corner.
fn buttons(skin: &Skin, width: i32) -> Vec<(TitleButton, i32, i32)> {
    let top = skin.border + (skin.title_height - skin.button_size) / 2;
    let count = skin.buttons.len() as i32;
    let first = width - skin.border - count * skin.button_size - 1;
    skin.buttons
        .iter()
        .enumerate()
        .map(|(index, &button)| (button, first + index as i32 * skin.button_size, top))
        .collect()
}

/// Finds the part of the frame under a point. The point is counted from the frame's top
/// left corner.
pub fn part_at(
    skin: &Skin,
    size: Size<i32, Logical>,
    point: Point<i32, Logical>,
    can_resize: bool,
) -> Option<Part> {
    let (x, y) = (point.x, point.y);
    if x < 0 || y < 0 || x >= size.w || y >= size.h {
        return None;
    }
    let border = skin.border;
    let bar = border..border + skin.title_height;
    // Corners get a bigger area than the border, because 4 pixels is hard to hit.
    let corner = 18;
    let on_edge = x < border || y < border || x >= size.w - border || y >= size.h - border;
    if on_edge && can_resize {
        let near_x = y < border || y >= size.h - border;
        let near_y = x < border || x >= size.w - border;
        return Some(Part::Edge(Edges {
            left: x < border || (near_x && x < corner),
            right: x >= size.w - border || (near_x && x >= size.w - corner),
            top: y < border || (near_y && y < corner),
            bottom: y >= size.h - border || (near_y && y >= size.h - corner),
        }));
    }
    if !bar.contains(&y) {
        return Some(Part::Title);
    }
    if x < border + skin.title_height {
        return Some(Part::Icon);
    }
    let button = buttons(skin, size.w)
        .into_iter()
        .find(|&(_, left, _)| (left..left + skin.button_size).contains(&x));
    Some(button.map_or(Part::Title, |(button, _, _)| Part::Button(button)))
}

impl Frame {
    /// Redraws the frame, but only if something about it changed.
    pub fn update(&mut self, look: Look, skin: &Skin, fonts: &mut Fonts) {
        if self.look.as_ref() == Some(&look) {
            return;
        }
        let (w, h) = (look.size.w, look.size.h);
        let border = skin.border;
        let top_height = border + skin.title_height;
        let side_height = (h - top_height - border).max(1);
        let strip = |x: i32, y: i32, w: i32, h: i32, picture: Pixmap| {
            ((x, y).into(), (w, h).into(), to_buffer(&picture))
        };
        // Moving the starting point lets every strip draw the same big box and only keep
        // its own piece.
        let piece = |x: i32, y: i32, width: i32, height: i32| {
            let mut canvas = Canvas::new(width, height, look.scale);
            draw_border(&mut canvas, (-x, -y), (w, h), skin);
            canvas
        };
        let mut top = piece(0, 0, w, top_height);
        draw_title(&mut top, &look, skin, fonts);
        self.strips = vec![
            strip(0, 0, w, top_height, top.into_pixmap()),
            strip(
                0,
                top_height,
                border,
                side_height,
                piece(0, top_height, border, side_height).into_pixmap(),
            ),
            strip(
                w - border,
                top_height,
                border,
                side_height,
                piece(w - border, top_height, border, side_height).into_pixmap(),
            ),
            strip(
                0,
                h - border,
                w,
                border,
                piece(0, h - border, w, border).into_pixmap(),
            ),
        ];
        self.look = Some(look);
    }

    pub fn forget(&mut self) {
        self.look = None;
    }
}

fn draw_border(canvas: &mut Canvas, start: (i32, i32), size: (i32, i32), skin: &Skin) {
    let (x, y) = (start.0 as f32, start.1 as f32);
    let (w, h) = (size.0 as f32, size.1 as f32);
    let colors = &skin.colors;
    let inset = skin.border as f32 - 1.0;
    canvas.raised([x, y, w, h], colors);
    canvas.bevel(
        [x + inset, y + inset, w - 2.0 * inset, h - 2.0 * inset],
        1.0,
        colors.shadow,
        colors.light,
    );
}

/// Splits "DejaVu Serif Bold 10" into the family and the size. Titles are always bold, so I
/// don't need the words for the style.
fn split_font(font: &str) -> (Option<&str>, Option<f32>) {
    let (mut family, size) = match font.rsplit_once(' ') {
        Some((family, size)) if size.parse::<f32>().is_ok() => (family, size.parse().ok()),
        _ => (font, None),
    };
    while let Some((rest, "Bold" | "Italic" | "Oblique" | "Regular" | "Medium")) =
        family.rsplit_once(' ')
    {
        family = rest;
    }
    let family = family.trim_end_matches(',');
    ((!family.is_empty()).then_some(family), size)
}

fn draw_title(canvas: &mut Canvas, look: &Look, skin: &Skin, fonts: &mut Fonts) {
    let colors = &skin.colors;
    let border = skin.border as f32;
    let height = skin.title_height as f32;
    let width = look.size.w as f32 - 2.0 * border;
    let (bar, text) = match (look.active, look.title_color) {
        (true, Some(color)) if color.is_light() => (color, Color::BLACK),
        (true, Some(color)) => (color, Color::WHITE),
        (true, None) => (colors.active_title, colors.active_title_text),
        (false, _) => (colors.inactive_title, colors.inactive_title_text),
    };
    canvas.fill(border, border, width, height - 1.0, bar);
    canvas.fill(border, border + height - 1.0, width, 1.0, colors.shadow);
    canvas.fill(border, border, height, height - 1.0, colors.face);
    canvas.system_icon(border + 2.0, border + 1.0, 16.0, colors);
    let buttons = buttons(skin, look.size.w);
    let end = buttons
        .first()
        .map_or(look.size.w as f32 - border, |button| button.1 as f32);
    let start = border + height + 4.0;
    let (family, size) = match &look.title_font {
        Some(font) => split_font(font),
        None => (None, None),
    };
    // A huge font would only show the middle of its letters.
    let most = (height * 0.6).max(skin.title_font_size);
    let style = TextStyle {
        size: size.map_or(skin.title_font_size, |size| size.clamp(6.0, most)),
        color: text,
        bold: true,
        center: skin.title_align == Align::Center,
    };
    let area = [start, border, end - start - 4.0, height - 1.0];
    fonts.with_family(family, |fonts| {
        canvas.text(area, &look.title, &style, fonts);
    });
    let size = skin.button_size as f32;
    for (button, x, y) in buttons {
        let state = ButtonState {
            pressed: look.pressed == Some(button),
            maximized: look.maximized,
        };
        canvas.title_button([x as f32, y as f32, size, size], button, state, colors);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_every_part() {
        let skin = Skin::load("skin-era4").unwrap();
        let size = Size::from((300, 200));
        let part = |x, y| part_at(&skin, size, (x, y).into(), true);
        assert_eq!(part(10, 10), Some(Part::Icon));
        assert_eq!(part(100, 10), Some(Part::Title));
        assert_eq!(part(290, 12), Some(Part::Button(TitleButton::Close)));
        assert_eq!(part(270, 12), Some(Part::Button(TitleButton::Maximize)));
        assert!(matches!(part(0, 0), Some(Part::Edge(e)) if e.left && e.top));
        assert!(matches!(part(299, 100), Some(Part::Edge(e)) if e.right && !e.top && !e.bottom));
        assert_eq!(part(300, 10), None);
        assert_eq!(
            part_at(&skin, size, (0, 0).into(), false),
            Some(Part::Title)
        );
    }

    #[test]
    fn inner_undoes_outer() {
        let skin = Skin::load("skin-era3").unwrap();
        let inside = Rectangle::new((50, 60).into(), (300, 200).into());
        assert_eq!(inner(&skin, outer(&skin, inside)), inside);
    }

    #[test]
    fn splits_font_names() {
        assert_eq!(
            split_font("DejaVu Serif Bold 10"),
            (Some("DejaVu Serif"), Some(10.0))
        );
        assert_eq!(split_font("Terminus"), (Some("Terminus"), None));
        assert_eq!(split_font(""), (None, None));
    }
}
