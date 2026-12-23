//! The mouse pointer.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::time::Duration;

use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::memory::MemoryRenderBuffer;
use smithay::utils::Transform;
use tp_common::{paths, Color};
use tp_draw::Canvas;
use xcursor::parser::parse_xcursor;
use xcursor::CursorTheme;

#[derive(Clone, Debug)]
pub struct Picture {
    pub buffer: MemoryRenderBuffer,
    pub hotspot: (i32, i32),
    pub size: (i32, i32),
    pub bgra: Vec<u8>,
    delay: Duration,
}

pub struct Cursors {
    theme: CursorTheme,
    size: u32,
    cache: HashMap<(String, u32), Vec<Picture>>,
}

/// Themes don't agree on names, so here are the other names to try.
fn other_names(name: &str) -> &'static [&'static str] {
    match name {
        "default" => &["left_ptr"],
        "pointer" => &["hand2", "hand1"],
        "text" => &["xterm"],
        "wait" => &["watch"],
        "progress" => &["left_ptr_watch", "watch"],
        "move" | "all-scroll" | "grabbing" => &["fleur"],
        "ew-resize" | "col-resize" | "e-resize" | "w-resize" => &["sb_h_double_arrow", "ew-resize"],
        "ns-resize" | "row-resize" | "n-resize" | "s-resize" => &["sb_v_double_arrow", "ns-resize"],
        "nwse-resize" | "nw-resize" | "se-resize" => &["bottom_right_corner", "nwse-resize"],
        "nesw-resize" | "ne-resize" | "sw-resize" => &["bottom_left_corner", "nesw-resize"],
        "not-allowed" | "no-drop" => &["crossed_circle", "circle"],
        "crosshair" => &["cross"],
        "help" => &["question_arrow"],
        _ => &[],
    }
}

/// The parser calls these pixels RGBA, but they're really in the file's order: B, G, R, A.
fn picture(image: &xcursor::parser::Image) -> Picture {
    Picture {
        buffer: MemoryRenderBuffer::from_slice(
            &image.pixels_rgba,
            Fourcc::Argb8888,
            (image.width as i32, image.height as i32),
            1,
            Transform::Normal,
            None,
        ),
        hotspot: (image.xhot as i32, image.yhot as i32),
        size: (image.width as i32, image.height as i32),
        bgra: image.pixels_rgba.clone(),
        delay: Duration::from_millis(u64::from(image.delay)),
    }
}

/// A plain arrow, for when there's no cursor theme at all.
fn built_in(scale: u32) -> Picture {
    let mut canvas = Canvas::new(16, 20, f64::from(scale));
    let arrow = [
        (0., 0.),
        (0., 16.),
        (4., 12.5),
        (7., 19.),
        (10., 17.5),
        (7., 11.5),
        (12., 11.),
    ];
    let inside = [
        (1., 2.5),
        (1., 13.5),
        (4.2, 10.8),
        (7.5, 17.4),
        (8.6, 16.8),
        (5.5, 10.5),
        (9.6, 10.2),
    ];
    canvas.polygon(&arrow, Color::BLACK);
    canvas.polygon(&inside, Color::WHITE);
    let pixmap = canvas.into_pixmap();
    let size = (pixmap.width() as i32, pixmap.height() as i32);
    Picture {
        buffer: crate::frame::to_buffer(&pixmap),
        hotspot: (0, 0),
        size,
        bgra: pixmap
            .data()
            .chunks_exact(4)
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect(),
        delay: Duration::ZERO,
    }
}

impl Cursors {
    pub fn new(large: bool) -> Self {
        let name = env::var("XCURSOR_THEME").unwrap_or_else(|_| "Tuxplace".into());
        // The parser looks for themes here. This helps when running from the source folder.
        let ours = paths::shared_dir().join("cursors");
        if ours.is_dir() && env::var_os("XCURSOR_PATH").is_none() {
            let dirs = paths::xdg_data_dirs();
            let all = [ours, paths::home().join(".icons")]
                .into_iter()
                .chain(dirs.iter().map(|dir| dir.join("icons")));
            if let Ok(list) = env::join_paths(all) {
                env::set_var("XCURSOR_PATH", list);
            }
        }
        let size = env::var("XCURSOR_SIZE")
            .ok()
            .and_then(|size| size.parse().ok())
            .unwrap_or(24);
        Self {
            theme: CursorTheme::load(&name),
            size: if large { size * 2 } else { size },
            cache: HashMap::new(),
        }
    }

    /// The picture for a cursor name, at this point in its animation.
    pub fn get(&mut self, name: &str, scale: u32, time: Duration) -> Picture {
        let key = (name.to_owned(), scale);
        if !self.cache.contains_key(&key) {
            let frames = self.load(name, scale);
            self.cache.insert(key.clone(), frames);
        }
        let frames = &self.cache[&key];
        let total: Duration = frames.iter().map(|frame| frame.delay).sum();
        if total.is_zero() {
            return frames[0].clone();
        }
        let mut left = Duration::from_millis((time.as_millis() % total.as_millis()) as u64);
        for frame in frames {
            if left < frame.delay {
                return frame.clone();
            }
            left -= frame.delay;
        }
        frames[0].clone()
    }

    pub fn is_animated(&self, name: &str, scale: u32) -> bool {
        self.cache
            .get(&(name.to_owned(), scale))
            .is_some_and(|frames| frames.len() > 1)
    }

    fn load(&self, name: &str, scale: u32) -> Vec<Picture> {
        let names = std::iter::once(name)
            .chain(other_names(name).iter().copied())
            .chain(["default", "left_ptr"]);
        let wanted = self.size * scale;
        for name in names {
            let Some(images) = self
                .theme
                .load_icon(name)
                .and_then(|path| parse_xcursor(&fs::read(path).ok()?))
            else {
                continue;
            };
            let Some(best) = images
                .iter()
                .map(|image| image.size)
                .min_by_key(|size| size.abs_diff(wanted))
            else {
                continue;
            };
            return images
                .iter()
                .filter(|image| image.size == best)
                .map(picture)
                .collect();
        }
        vec![built_in(scale)]
    }
}
