//! Paints the picture behind the desktop icons, or behind the ones in a folder.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{gdk, graphene};
use tp_common::{paths, Color};

use crate::Look;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Background {
    pub color: Color,
    /// A small picture that gets repeated.
    pub tile: Option<PathBuf>,
    pub picture: Option<PathBuf>,
    /// "center", "tile", "scale" or "fill".
    pub mode: String,
}

pub fn wallpaper_path(name: &str) -> PathBuf {
    if name.starts_with('/') {
        name.into()
    } else {
        paths::shared_dir().join("wallpapers").join(name)
    }
}

impl Background {
    pub fn for_desktop(look: &Look) -> Self {
        let (era, user) = (&look.file.desktop, &look.config.desktop);
        let picture = match user.wallpaper.as_str() {
            "" => era.wallpaper.clone(),
            "none" => None,
            chosen => Some(chosen.to_owned()),
        };
        Self {
            color: user.color.unwrap_or(era.color),
            // The tile belongs to the era's own color, so another color turns it off.
            tile: era
                .tile
                .as_deref()
                .filter(|_| user.color.is_none())
                .map(wallpaper_path),
            picture: picture.as_deref().map(wallpaper_path),
            mode: match user.wallpaper_mode.as_str() {
                "" if user.wallpaper.is_empty() => era.wallpaper_mode.clone(),
                "" => "fill".into(),
                chosen => chosen.into(),
            },
        }
    }
}

fn load(path: Option<&PathBuf>) -> Option<gdk::Texture> {
    let path = path?;
    gdk::Texture::from_filename(path)
        .inspect_err(|error| tracing::warn!("{}: {}", path.display(), error.message()))
        .ok()
}

#[derive(Default)]
struct Loaded {
    wanted: Background,
    tile: Option<gdk::Texture>,
    picture: Option<gdk::Texture>,
}

/// The widget that shows a background.
#[derive(Clone)]
pub struct Painter {
    pub widget: gtk4::DrawingArea,
    loaded: Rc<RefCell<Loaded>>,
}

impl Default for Painter {
    fn default() -> Self {
        let widget = gtk4::DrawingArea::new();
        widget.set_can_target(false);
        let loaded = Rc::<RefCell<Loaded>>::default();
        let state = loaded.clone();
        widget.set_draw_func(move |_, context, width, height| {
            let snapshot = gtk4::Snapshot::new();
            paint(&snapshot, &state.borrow(), width as f32, height as f32);
            if let Some(node) = snapshot.to_node() {
                node.draw(context);
            }
        });
        Self { widget, loaded }
    }
}

impl Painter {
    pub fn set(&self, wanted: Background) {
        if self.loaded.borrow().wanted == wanted {
            return;
        }
        *self.loaded.borrow_mut() = Loaded {
            tile: load(wanted.tile.as_ref()),
            picture: load(wanted.picture.as_ref()),
            wanted,
        };
        self.widget.queue_draw();
    }
}

fn repeat(snapshot: &gtk4::Snapshot, texture: &gdk::Texture, area: &graphene::Rect) {
    let one = graphene::Rect::new(0.0, 0.0, texture.width() as f32, texture.height() as f32);
    snapshot.push_repeat(area, Some(&one));
    snapshot.append_texture(texture, &one);
    snapshot.pop();
}

fn paint(snapshot: &gtk4::Snapshot, loaded: &Loaded, width: f32, height: f32) {
    let area = graphene::Rect::new(0.0, 0.0, width, height);
    let Color { r, g, b, .. } = loaded.wanted.color;
    let part = |value: u8| f32::from(value) / 255.0;
    snapshot.append_color(&gdk::RGBA::new(part(r), part(g), part(b), 1.0), &area);
    if let Some(tile) = &loaded.tile {
        repeat(snapshot, tile, &area);
    }
    let Some(picture) = &loaded.picture else {
        return;
    };
    let (w, h) = (picture.width() as f32, picture.height() as f32);
    let factor = match loaded.wanted.mode.as_str() {
        "tile" => return repeat(snapshot, picture, &area),
        "fill" => (width / w).max(height / h),
        "scale" => (width / w).min(height / h),
        // Shrink a centered picture that doesn't fit, but never blow it up.
        _ => (width / w).min(height / h).min(1.0),
    };
    let (w, h) = ((w * factor).round(), (h * factor).round());
    let place = graphene::Rect::new(
        ((width - w) / 2.0).round(),
        ((height - h) / 2.0).round(),
        w,
        h,
    );
    snapshot.append_scaled_texture(picture, gtk4::gsk::ScalingFilter::Trilinear, &place);
}
