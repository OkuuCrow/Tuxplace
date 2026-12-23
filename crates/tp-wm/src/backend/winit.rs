//! A window inside another desktop, which is handy for trying things out.

use std::error::Error;

use smithay::backend::allocator::dmabuf::Dmabuf;
use smithay::backend::egl::EGLDevice;
use smithay::backend::renderer::damage::OutputDamageTracker;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::backend::renderer::{ImportDma, ImportMemWl};
use smithay::backend::winit::{self, WinitEvent, WinitGraphicsBackend};
use smithay::output::Mode;
use smithay::utils::Transform;
use smithay::wayland::dmabuf::{DmabufFeedbackBuilder, DmabufState};

use super::{unknown_screen, Backend, Drawn};
use crate::render::BACKGROUND;
use crate::state::State;

pub struct Winit {
    graphics: WinitGraphicsBackend<GlesRenderer>,
    damage: OutputDamageTracker,
}

impl Winit {
    pub fn import_dmabuf(&mut self, dmabuf: &Dmabuf) -> bool {
        self.graphics.renderer().import_dmabuf(dmabuf, None).is_ok()
    }

    pub fn draw(&mut self, state: &mut State, index: usize) -> Result<Drawn, Box<dyn Error>> {
        let pieces = state.pieces(self.graphics.renderer(), index);
        let age = self.graphics.buffer_age().unwrap_or(0);
        let damage = {
            let (renderer, mut target) = self.graphics.bind()?;
            let result =
                self.damage
                    .render_output(renderer, &mut target, age, &pieces, BACKGROUND)?;
            result.damage.cloned()
        };
        if let Some(damage) = damage {
            self.graphics.submit(Some(&damage))?;
        }
        state.service_captures::<_, GlesTexture>(self.graphics.renderer(), index);
        Ok(Drawn::WaitForTimer)
    }
}

/// OpenGL counts rows from the bottom, so the picture has to be flipped.
fn tracker(
    size: smithay::utils::Size<i32, smithay::utils::Physical>,
    scale: f64,
) -> OutputDamageTracker {
    OutputDamageTracker::new(size, scale, Transform::Flipped180)
}

pub fn start(state: &mut State) -> Result<(), Box<dyn Error>> {
    let (mut graphics, events) = winit::init::<GlesRenderer>()?;
    graphics.window().set_title("Tuxplace");
    graphics.window().set_cursor_visible(false);
    let mode = Mode {
        size: graphics.window_size(),
        refresh: 60_000,
    };
    let output = state.add_screen("WINIT-1".into(), unknown_screen("Window"), mode, &[mode]);

    state
        .shm_state
        .update_formats(graphics.renderer().shm_formats());
    let formats = graphics.renderer().dmabuf_formats();
    let node = EGLDevice::device_for_display(graphics.renderer().egl_context().display())
        .and_then(|device| device.try_get_render_node());
    let mut dmabuf = DmabufState::new();
    let feedback = node.ok().flatten().and_then(|node| {
        DmabufFeedbackBuilder::new(node.dev_id(), formats.clone())
            .build()
            .ok()
    });
    let global = match feedback {
        Some(feedback) => dmabuf.create_global_with_default_feedback::<State>(&state.dh, &feedback),
        None => dmabuf.create_global::<State>(&state.dh, formats),
    };
    state.dmabuf = Some((dmabuf, global));
    state.backend = Backend::Winit(Box::new(Winit {
        damage: tracker(mode.size, 1.0),
        graphics,
    }));
    state.apply_screen_config();

    state
        .handle
        .insert_source(events, move |event, (), state| match event {
            WinitEvent::Resized { size, .. } => {
                let mode = Mode {
                    size,
                    refresh: 60_000,
                };
                if let Some(screen) = state.screen_for_output(&output) {
                    screen.real_size = size;
                }
                output.change_current_state(Some(mode), None, None, None);
                output.set_preferred(mode);
                let scale = output.current_scale().fractional_scale();
                if let Backend::Winit(winit) = &mut state.backend {
                    winit.damage = tracker(size, scale);
                }
                state.apply_screen_config();
            }
            WinitEvent::Input(event) => state.handle_input(event),
            WinitEvent::Redraw => state.redraw(),
            WinitEvent::CloseRequested => state.signal.stop(),
            WinitEvent::Focus(_) => {}
        })?;
    Ok(())
}
