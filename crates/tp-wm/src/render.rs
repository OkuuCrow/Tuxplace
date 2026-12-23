//! Puts the picture of the whole desktop together, from the pointer down to the wallpaper.

use std::time::Duration;

use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::damage::OutputDamageTracker;
use smithay::backend::renderer::element::memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement};
use smithay::backend::renderer::element::surface::{
    render_elements_from_surface_tree, WaylandSurfaceRenderElement,
};
use smithay::backend::renderer::element::utils::{
    CropRenderElement, Relocate, RelocateRenderElement, RescaleRenderElement,
};
use smithay::backend::renderer::element::{render_elements, AsRenderElements, Kind};
use smithay::backend::renderer::{
    Color32F, ExportMem, ImportAll, ImportMem, Offscreen, Renderer, Texture,
};
use smithay::desktop::layer_map_for_output;
use smithay::desktop::utils::{send_frames_surface_tree, OutputPresentationFeedback};
use smithay::input::pointer::{CursorImageStatus, CursorImageSurfaceData};
use smithay::reexports::wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::Kind as Presented;
use smithay::utils::{IsAlive, Logical, Physical, Point, Rectangle, Scale, Size, Transform};
use smithay::wayland::compositor::with_states;
use smithay::wayland::presentation::Refresh;
use smithay::wayland::shell::wlr_layer::Layer;

use crate::state::{Screen, State};

render_elements! {
    pub Part<R> where R: ImportAll + ImportMem;
    Surface=WaylandSurfaceRenderElement<R>,
    Picture=MemoryRenderBufferRenderElement<R>,
}

type Zoomed<R> = CropRenderElement<RelocateRenderElement<RescaleRenderElement<Part<R>>>>;

render_elements! {
    pub Piece<R> where R: ImportAll + ImportMem;
    Plain=Part<R>,
    Retro=Zoomed<R>,
}

pub const BACKGROUND: Color32F = Color32F::new(0.0, 0.0, 0.0, 1.0);

/// How a screen's picture sits on the real hardware. Outside of Retro Mode it's just the
/// same size. In Retro Mode it's a small picture, blown up by a whole number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub zoom: i32,
    pub offset: Point<i32, Physical>,
    pub size: Size<i32, Physical>,
}

impl View {
    pub fn of(screen: &Screen) -> Self {
        let shown = screen
            .output
            .current_mode()
            .map_or(screen.real_size, |mode| mode.size);
        Self::fit(screen.real_size, shown)
    }

    fn fit(real: Size<i32, Physical>, shown: Size<i32, Physical>) -> Self {
        let zoom = (real.w / shown.w.max(1))
            .min(real.h / shown.h.max(1))
            .max(1);
        Self {
            zoom,
            offset: ((real.w - shown.w * zoom) / 2, (real.h - shown.h * zoom) / 2).into(),
            size: shown,
        }
    }

    pub fn is_plain(&self) -> bool {
        self.zoom == 1 && self.offset == Point::from((0, 0))
    }

    /// Turns a spot on the real screen into a spot on the desktop.
    pub fn to_desktop(self, screen: &Screen, x: f64, y: f64) -> Point<f64, Logical> {
        let area = screen.area();
        let scale = screen.output.current_scale().fractional_scale();
        let zoom = f64::from(self.zoom) * scale;
        let x = (x - f64::from(self.offset.x)) / zoom;
        let y = (y - f64::from(self.offset.y)) / zoom;
        Point::from((
            f64::from(area.loc.x) + x.clamp(0.0, f64::from(area.size.w) - 1.0),
            f64::from(area.loc.y) + y.clamp(0.0, f64::from(area.size.h) - 1.0),
        ))
    }
}

/// Puts one of our own drawings on the screen. They're already as big as the scale needs, so
/// every pixel has to land on exactly one pixel. Without telling Smithay how much of the
/// drawing to use, it would only show the corner.
fn drawing<R>(
    renderer: &mut R,
    spot: Point<i32, Physical>,
    picture: &MemoryRenderBuffer,
    size: Size<i32, Logical>,
    scale: f64,
) -> Option<Part<R>>
where
    R: Renderer + ImportAll + ImportMem,
    R::TextureId: Texture + Clone + Send + 'static,
{
    let pixels = |n: i32| (f64::from(n) * scale).round();
    let made = MemoryRenderBufferRenderElement::from_buffer(
        renderer,
        spot.to_f64(),
        picture,
        None,
        Some(Rectangle::from_size(
            (pixels(size.w), pixels(size.h)).into(),
        )),
        Some(size),
        Kind::Unspecified,
    );
    made.ok().map(Part::from)
}

impl State {
    /// Everything on one screen, with the top things first.
    pub fn scene<R>(&mut self, renderer: &mut R, index: usize, with_pointer: bool) -> Vec<Part<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Texture + Clone + Send + 'static,
    {
        let screen = &self.screens[index];
        let area = screen.area();
        let factor = screen.output.current_scale().fractional_scale();
        let scale = Scale::from(factor);
        let place = |spot: Point<i32, Logical>| -> Point<i32, Physical> {
            (spot - area.loc).to_physical_precise_round(scale)
        };
        self.update_frames(factor);
        let menu = self.menu_picture(factor);

        let mut parts = Vec::new();
        if with_pointer && self.screens_on {
            self.pointer_parts(renderer, area, scale, &mut parts);
        }
        let screen = &self.screens[index];
        if self.locked {
            if let Some(lock) = screen.lock_surface.as_ref().filter(|lock| lock.alive()) {
                parts.extend(render_elements_from_surface_tree(
                    renderer,
                    lock.wl_surface(),
                    (0, 0),
                    scale,
                    1.0,
                    Kind::Unspecified,
                ));
            }
            return parts;
        }
        if let Some((spot, picture)) = menu {
            parts.extend(drawing(
                renderer,
                place(spot.loc),
                &picture,
                spot.size,
                factor,
            ));
        }
        let covered = self.is_covered(screen);
        let add_layer = |renderer: &mut R, parts: &mut Vec<Part<R>>, which: Layer| {
            let map = layer_map_for_output(&screen.output);
            for layer in map.layers_on(which).rev() {
                if let Some(geometry) = map.layer_geometry(layer) {
                    let spot = geometry.loc.to_physical_precise_round(scale);
                    parts.extend(layer.render_elements(renderer, spot, scale, 1.0));
                }
            }
        };
        add_layer(renderer, &mut parts, Layer::Overlay);
        if !covered {
            add_layer(renderer, &mut parts, Layer::Top);
        }
        for win in self.visible_windows().rev() {
            let outside = crate::frame::outer(&self.skin, win.window.bbox_with_popups());
            let shifted = Rectangle::new(
                outside.loc + win.loc - win.window.geometry().loc,
                outside.size,
            );
            if !shifted.overlaps(area) {
                continue;
            }
            let spot = place(win.loc - win.window.geometry().loc);
            parts.extend(win.window.render_elements(renderer, spot, scale, 1.0));
            if win.has_frame() {
                let corner = crate::frame::outer(&self.skin, win.inside()).loc;
                for (offset, size, picture) in &win.frame.strips {
                    let spot = place(corner + *offset);
                    parts.extend(drawing(renderer, spot, picture, *size, factor));
                }
            }
        }
        add_layer(renderer, &mut parts, Layer::Bottom);
        add_layer(renderer, &mut parts, Layer::Background);
        parts
    }

    fn pointer_parts<R>(
        &mut self,
        renderer: &mut R,
        area: Rectangle<i32, Logical>,
        scale: Scale<f64>,
        parts: &mut Vec<Part<R>>,
    ) where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Texture + Clone + Send + 'static,
    {
        let location = self.pointer.current_location();
        if !area.to_f64().contains(location) {
            return;
        }
        let spot = location - area.loc.to_f64();
        if matches!(&self.cursor_status, CursorImageStatus::Surface(surface) if !surface.alive()) {
            self.cursor_status = CursorImageStatus::default_named();
        }
        let name = match (&self.cursor_status, self.frame_cursor) {
            (_, Some(name)) => Some(name),
            (CursorImageStatus::Named(icon), None) => Some(icon.name()),
            _ => None,
        };
        if let Some(name) = name {
            // Whole numbers only, so the pointer never gets blurry.
            let whole = scale.x.round().max(1.0) as u32;
            let picture = self.cursors.get(name, whole, self.clock.now().into());
            let shrink = |n: i32| (f64::from(n) / f64::from(whole)).round() as i32;
            let hotspot = Point::<f64, Physical>::from((
                f64::from(picture.hotspot.0),
                f64::from(picture.hotspot.1),
            ));
            let made = MemoryRenderBufferRenderElement::from_buffer(
                renderer,
                (spot.to_physical(scale) - hotspot)
                    .to_i32_round::<i32>()
                    .to_f64(),
                &picture.buffer,
                None,
                Some(Rectangle::from_size(Size::from(picture.size)).to_f64()),
                Some((shrink(picture.size.0), shrink(picture.size.1)).into()),
                Kind::Cursor,
            );
            parts.extend(made.ok().map(Part::from));
        } else if let CursorImageStatus::Surface(surface) = &self.cursor_status {
            let hotspot = with_states(surface, |states| {
                states
                    .data_map
                    .get::<CursorImageSurfaceData>()
                    .map(|data| data.lock().unwrap().hotspot)
                    .unwrap_or_default()
            });
            let at = (spot - hotspot.to_f64()).to_physical(scale).to_i32_round();
            parts.extend(render_elements_from_surface_tree(
                renderer,
                surface,
                at,
                scale,
                1.0,
                Kind::Cursor,
            ));
        }
        if let Some((surface, offset)) = &self.dnd_icon {
            if surface.alive() {
                let at = (spot + offset.to_f64()).to_physical(scale).to_i32_round();
                parts.extend(render_elements_from_surface_tree(
                    renderer,
                    surface,
                    at,
                    scale,
                    1.0,
                    Kind::Unspecified,
                ));
            }
        }
    }

    /// The scene, ready for the real screen.
    pub fn pieces<R>(&mut self, renderer: &mut R, index: usize) -> Vec<Piece<R>>
    where
        R: Renderer + ImportAll + ImportMem,
        R::TextureId: Texture + Clone + Send + 'static,
    {
        let view = View::of(&self.screens[index]);
        let scale = self.screens[index]
            .output
            .current_scale()
            .fractional_scale();
        let parts = self.scene(renderer, index, true);
        if view.is_plain() {
            return parts.into_iter().map(Piece::Plain).collect();
        }
        let window = Rectangle::new(
            view.offset,
            (view.size.w * view.zoom, view.size.h * view.zoom).into(),
        );
        parts
            .into_iter()
            .filter_map(|part| {
                let big =
                    RescaleRenderElement::from_element(part, (0, 0).into(), f64::from(view.zoom));
                let moved =
                    RelocateRenderElement::from_element(big, view.offset, Relocate::Relative);
                CropRenderElement::from_element(moved, scale, window).map(Piece::Retro)
            })
            .collect()
    }

    /// Draws a screen into memory and gives back its pixels as B, G, R, A.
    pub fn take_picture<R, T>(
        &mut self,
        renderer: &mut R,
        index: usize,
        region: Rectangle<i32, Physical>,
        with_pointer: bool,
    ) -> Result<Vec<u8>, String>
    where
        R: Renderer + ImportAll + ImportMem + Offscreen<T> + ExportMem,
        R::TextureId: Texture + Clone + Send + 'static,
    {
        let output = self.screens[index].output.clone();
        let mode = output.current_mode().ok_or("the screen has no mode")?;
        let transform = output.current_transform();
        let turned = transform.transform_size(mode.size);
        let scale = output.current_scale().fractional_scale();
        let parts = self.scene(renderer, index, with_pointer);
        let size = Size::from((turned.w, turned.h));
        let fail = |e: R::Error| e.to_string();
        let mut buffer = renderer
            .create_buffer(Fourcc::Argb8888, size)
            .map_err(fail)?;
        let mut target = renderer.bind(&mut buffer).map_err(fail)?;
        OutputDamageTracker::new(turned, scale, Transform::Normal)
            .render_output(renderer, &mut target, 0, &parts, BACKGROUND)
            .map_err(|e| e.to_string())?;
        let region = Rectangle::new(
            (region.loc.x, region.loc.y).into(),
            (region.size.w, region.size.h).into(),
        );
        let mapping = renderer
            .copy_framebuffer(&target, region, Fourcc::Argb8888)
            .map_err(fail)?;
        renderer
            .map_texture(&mapping)
            .map(<[u8]>::to_vec)
            .map_err(fail)
    }

    /// Tells the apps on a screen that their picture was shown, so they can draw the next.
    pub fn frame_shown(&mut self, index: usize) {
        let output = self.screens[index].output.clone();
        let now = self.clock.now();
        let time: Duration = now.into();
        let mut feedback = OutputPresentationFeedback::new(&output);
        for win in self.visible_windows() {
            win.window
                .send_frame(&output, time, Some(Duration::ZERO), |_, _| {
                    Some(output.clone())
                });
            win.window.take_presentation_feedback(
                &mut feedback,
                |_, _| Some(output.clone()),
                |_, _| Presented::Vsync,
            );
        }
        for layer in layer_map_for_output(&output).layers() {
            layer.send_frame(&output, time, Some(Duration::ZERO), |_, _| {
                Some(output.clone())
            });
            layer.take_presentation_feedback(
                &mut feedback,
                |_, _| Some(output.clone()),
                |_, _| Presented::Vsync,
            );
        }
        let mut others = Vec::new();
        others.extend(
            self.screens[index]
                .lock_surface
                .as_ref()
                .map(|l| l.wl_surface().clone()),
        );
        others.extend(self.dnd_icon.as_ref().map(|(surface, _)| surface.clone()));
        if let CursorImageStatus::Surface(surface) = &self.cursor_status {
            others.push(surface.clone());
        }
        for surface in others.iter().filter(|surface| surface.alive()) {
            send_frames_surface_tree(surface, &output, time, Some(Duration::ZERO), |_, _| {
                Some(output.clone())
            });
        }
        let refresh = output
            .current_mode()
            .map_or(60_000, |mode| mode.refresh.max(1));
        let length = Duration::from_secs_f64(1000.0 / f64::from(refresh));
        feedback.presented(now, Refresh::fixed(length), 0, Presented::Vsync);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retro_mode_uses_whole_numbers() {
        let view = View::fit((1920, 1080).into(), (640, 480).into());
        assert_eq!(view.zoom, 2);
        assert_eq!(view.offset, Point::from((320, 60)));
        let view = View::fit((800, 600).into(), (1024, 768).into());
        assert_eq!(view.zoom, 1);
        assert!(View::fit((800, 600).into(), (800, 600).into()).is_plain());
    }
}
