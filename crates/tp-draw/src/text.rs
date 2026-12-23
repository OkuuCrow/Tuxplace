//! Text. It goes through a tiny SVG, so letters and pictures use the same renderer.

use std::process::Command;
use std::sync::Arc;

use resvg::usvg::{self, fontdb};
use tiny_skia::{Pixmap, Transform};
use tp_common::Color;

pub struct Fonts {
    database: Arc<fontdb::Database>,
    family: String,
    loaded_all: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct TextStyle {
    /// In points, like everywhere else on a desktop.
    pub size: f32,
    pub color: Color,
    pub bold: bool,
    pub center: bool,
}

fn escape(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .map(|c| match c {
            '&' => "&amp;".to_owned(),
            '<' => "&lt;".to_owned(),
            '>' => "&gt;".to_owned(),
            '"' => "&quot;".to_owned(),
            c => c.to_string(),
        })
        .collect()
}

fn right_edge(tree: &usvg::Tree) -> f32 {
    tree.root().abs_bounding_box().map_or(0.0, |b| b.right())
}

impl Fonts {
    /// Loads the first family in the list that's installed. `fc-match` finds the file, so
    /// I don't have to read every font on the computer.
    pub fn new(families: &str) -> Self {
        let mut database = fontdb::Database::new();
        let mut family = String::new();
        for style in ["", ":bold"] {
            let Ok(output) = Command::new("fc-match")
                .args(["--format", "%{file}", &format!("{families}{style}")])
                .output()
            else {
                break;
            };
            let file = String::from_utf8_lossy(&output.stdout).into_owned();
            let known = database.len();
            if database.load_font_file(&file).is_ok() && family.is_empty() {
                if let Some(face) = database.faces().nth(known) {
                    family = face
                        .families
                        .first()
                        .map(|f| f.0.clone())
                        .unwrap_or_default();
                }
            }
        }
        let mut fonts = Self {
            database: Arc::new(database),
            family,
            loaded_all: false,
        };
        if fonts.family.is_empty() {
            fonts.load_all();
        }
        fonts
    }

    /// Uses another family for a moment. `None` keeps the usual one.
    pub fn with_family<T>(&mut self, family: Option<&str>, draw: impl FnOnce(&mut Self) -> T) -> T {
        let Some(family) = family.filter(|family| *family != self.family) else {
            return draw(self);
        };
        self.load_all();
        let usual = std::mem::replace(&mut self.family, family.to_owned());
        let result = draw(self);
        self.family = usual;
        result
    }

    /// Titles can be in any language. The other fonts only get loaded once one needs them.
    fn load_all(&mut self) {
        if !self.loaded_all {
            self.loaded_all = true;
            Arc::make_mut(&mut self.database).load_system_fonts();
        }
    }

    fn tree(&self, text: &str, style: &TextStyle, scale: f32, height: f32) -> Option<usvg::Tree> {
        let size = style.size * 96.0 / 72.0 * scale;
        let baseline = ((height * scale + size * 0.70) / 2.0).round();
        let weight = if style.bold { "bold" } else { "normal" };
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="16384" height="{}"><text xml:space="preserve" x="0" y="{baseline}" font-family="{}" font-size="{size}" font-weight="{weight}" fill="{}">{}</text></svg>"#,
            (height * scale).ceil().max(1.0),
            escape(&self.family),
            style.color,
            escape(text),
        );
        let options = usvg::Options {
            fontdb: self.database.clone(),
            font_family: self.family.clone(),
            ..usvg::Options::default()
        };
        usvg::Tree::from_str(&svg, &options).ok()
    }

    /// How wide some text is, in logical pixels.
    pub fn width(&mut self, text: &str, style: &TextStyle) -> f32 {
        self.prepare(text);
        self.tree(text, style, 1.0, 20.0)
            .map_or(0.0, |tree| right_edge(&tree).max(0.0).ceil())
    }

    fn prepare(&mut self, text: &str) {
        if text
            .chars()
            .any(|c| c > '\u{024f}' && !('\u{2010}'..='\u{2026}').contains(&c))
        {
            self.load_all();
        }
    }

    /// Draws text and says how wide it came out, in logical pixels.
    pub(crate) fn render(
        &mut self,
        text: &str,
        style: &TextStyle,
        max_width: f32,
        height: f32,
        scale: f32,
    ) -> Option<(Pixmap, f32)> {
        if text.trim().is_empty() || max_width < 1.0 {
            return None;
        }
        self.prepare(text);
        let limit = max_width * scale;
        // Nobody can see more than this, and web pages can have huge titles.
        let mut shown: String = text.chars().take(400).collect();
        let mut kept = shown.chars().count();
        let (tree, width) = loop {
            let tree = self.tree(&shown, style, scale, height)?;
            let width = right_edge(&tree);
            if width <= limit || kept == 0 {
                break (tree, width);
            }
            // Jump close to the right length, then go one letter at a time.
            let guess = (kept as f32 * limit / width) as usize;
            kept = guess.clamp(0, kept - 1);
            shown = text
                .chars()
                .take(kept)
                .collect::<String>()
                .trim_end()
                .to_owned()
                + "…";
        };
        let mut pixmap = Pixmap::new(
            width.min(limit).ceil().max(1.0) as u32 + 1,
            (height * scale).ceil().max(1.0) as u32,
        )?;
        resvg::render(&tree, Transform::identity(), &mut pixmap.as_mut());
        Some((pixmap, width / scale))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLE: TextStyle = TextStyle {
        size: 9.0,
        color: Color::BLACK,
        bold: false,
        center: false,
    };

    #[test]
    fn long_text_gets_cut() {
        let mut fonts = Fonts::new("DejaVu Sans");
        if fonts.database.is_empty() {
            return; // The build containers don't all have fonts.
        }
        let text = "a very long window title that can't possibly fit <&>";
        assert!(fonts.width(text, &STYLE) > 200.0);
        let (picture, width) = fonts.render(text, &STYLE, 80.0, 20.0, 1.0).unwrap();
        assert!(width <= 80.0 && picture.width() <= 82);
        assert!(fonts.render("", &STYLE, 80.0, 20.0, 1.0).is_none());
        assert!(fonts.render(text, &STYLE, 2.0, 20.0, 1.0).is_some());
    }
}
