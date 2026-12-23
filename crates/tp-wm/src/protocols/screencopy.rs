//! `wlr-screencopy`: screenshots and screen sharing. The desktop portal uses this too.

use std::fs::File;
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::Mutex;

use smithay::output::Output;
use smithay::reexports::wayland_protocols_wlr::screencopy::v1::server::zwlr_screencopy_frame_v1::{
    self as frame, Flags, ZwlrScreencopyFrameV1,
};
use smithay::reexports::wayland_protocols_wlr::screencopy::v1::server::zwlr_screencopy_manager_v1::{
    self as manager, ZwlrScreencopyManagerV1,
};
use smithay::reexports::wayland_server::protocol::wl_buffer::WlBuffer;
use smithay::reexports::wayland_server::protocol::wl_output::WlOutput;
use smithay::reexports::wayland_server::protocol::wl_shm::Format;
use smithay::reexports::wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
};
use smithay::utils::{Physical, Rectangle};
use smithay::wayland::shm::with_buffer_contents_mut;

use crate::state::State;

/// Where a picture should go once the screen gets drawn.
pub enum Target {
    Client {
        frame: ZwlrScreencopyFrameV1,
        buffer: WlBuffer,
        with_damage: bool,
    },
    File(PathBuf, mpsc::Sender<Result<(), String>>),
}

pub struct Capture {
    pub output: Output,
    pub region: Rectangle<i32, Physical>,
    pub with_pointer: bool,
    pub target: Target,
}

pub struct Screencopy;

impl Screencopy {
    pub fn new(dh: &DisplayHandle) -> Self {
        dh.create_global::<State, ZwlrScreencopyManagerV1, ()>(3, ());
        Self
    }
}

pub struct FrameData {
    output: Output,
    region: Rectangle<i32, Physical>,
    with_pointer: bool,
    used: Mutex<bool>,
}

impl Capture {
    /// Hands over the finished picture.
    pub fn finish(self, state: &State, picture: Result<Vec<u8>, String>) {
        let size = self.region.size;
        match self.target {
            Target::File(path, reply) => {
                let result = picture.and_then(|pixels| save_png(&path, pixels, size.w, size.h));
                let _ = reply.send(result);
            }
            Target::Client {
                frame,
                buffer,
                with_damage,
            } => {
                let copied =
                    picture.is_ok_and(|pixels| copy_to_buffer(&buffer, &pixels, size.w, size.h));
                if !frame.is_alive() {
                    return;
                }
                if !copied {
                    frame.failed();
                    return;
                }
                frame.flags(Flags::empty());
                if with_damage {
                    frame.damage(0, 0, size.w as u32, size.h as u32);
                }
                let now: std::time::Duration = state.clock.now().into();
                let seconds = now.as_secs();
                frame.ready(
                    (seconds >> 32) as u32,
                    (seconds & 0xffff_ffff) as u32,
                    now.subsec_nanos(),
                );
            }
        }
    }
}

fn save_png(path: &PathBuf, mut pixels: Vec<u8>, width: i32, height: i32) -> Result<(), String> {
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    let picture = image::RgbaImage::from_raw(width as u32, height as u32, pixels)
        .ok_or("the picture has the wrong size")?;
    let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let mut file = File::create(path).map_err(|e| fail(&e))?;
    picture
        .write_to(&mut file, image::ImageFormat::Png)
        .map_err(|e| fail(&e))
}

fn copy_to_buffer(buffer: &WlBuffer, pixels: &[u8], width: i32, height: i32) -> bool {
    let row = width as usize * 4;
    if pixels.len() < row * height as usize {
        return false;
    }
    with_buffer_contents_mut(buffer, |start, length, info| {
        let fits = info.width == width
            && info.height == height
            && info.stride >= width * 4
            && info.offset >= 0
            && matches!(info.format, Format::Argb8888 | Format::Xrgb8888)
            && info.offset as usize + info.stride as usize * height as usize <= length;
        if !fits {
            return false;
        }
        for y in 0..height as usize {
            let to = info.offset as usize + y * info.stride as usize;
            // Safety: I just checked that every row fits inside the client's memory. I copy
            // through raw pointers because the client could write to it at the same time.
            #[allow(unsafe_code)]
            unsafe {
                std::ptr::copy_nonoverlapping(pixels[y * row..].as_ptr(), start.add(to), row);
            }
        }
        true
    })
    .unwrap_or(false)
}

impl State {
    pub fn screenshot(&mut self, path: PathBuf, reply: mpsc::Sender<Result<(), String>>) {
        let Some((output, size)) = self.current_screen().and_then(|screen| {
            let mode = screen.output.current_mode()?;
            let size = screen.output.current_transform().transform_size(mode.size);
            Some((screen.output.clone(), size))
        }) else {
            let _ = reply.send(Err("there is no screen".into()));
            return;
        };
        self.captures.push(Capture {
            output,
            region: Rectangle::from_size(size),
            with_pointer: false,
            target: Target::File(path, reply),
        });
        self.redraw();
    }

    fn new_frame(
        &mut self,
        id: New<ZwlrScreencopyFrameV1>,
        output: &WlOutput,
        with_pointer: bool,
        part: Option<[i32; 4]>,
        data: &mut DataInit<'_, Self>,
    ) {
        let output = Output::from_resource(output);
        let full = output.as_ref().and_then(|output| {
            let mode = output.current_mode()?;
            Some(Rectangle::from_size(
                output.current_transform().transform_size(mode.size),
            ))
        });
        let (Some(output), Some(full)) = (output, full) else {
            // The screen just went away. The frame still has to exist to say so.
            let frame = data.init(
                id,
                FrameData {
                    output: Output::new(
                        String::new(),
                        smithay::output::PhysicalProperties {
                            size: (0, 0).into(),
                            subpixel: smithay::output::Subpixel::Unknown,
                            make: String::new(),
                            model: String::new(),
                        },
                    ),
                    region: Rectangle::default(),
                    with_pointer,
                    used: Mutex::new(true),
                },
            );
            frame.failed();
            return;
        };
        let scale = output.current_scale().fractional_scale();
        let region = match part {
            None => Some(full),
            Some([x, y, w, h]) => Rectangle::<i32, smithay::utils::Logical>::new(
                (x, y).into(),
                (w.max(0), h.max(0)).into(),
            )
            .to_physical_precise_round(scale)
            .intersection(full),
        };
        let region = region.filter(|region| !region.is_empty());
        let frame = data.init(
            id,
            FrameData {
                output,
                region: region.unwrap_or_default(),
                with_pointer,
                used: Mutex::new(region.is_none()),
            },
        );
        let Some(region) = region else {
            frame.failed();
            return;
        };
        let (w, h) = (region.size.w as u32, region.size.h as u32);
        frame.buffer(Format::Xrgb8888, w, h, w * 4);
        if frame.version() >= 3 {
            frame.buffer_done();
        }
    }
}

impl GlobalDispatch<ZwlrScreencopyManagerV1, ()> for State {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        resource: New<ZwlrScreencopyManagerV1>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        data.init(resource, ());
    }
}

impl Dispatch<ZwlrScreencopyManagerV1, ()> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &ZwlrScreencopyManagerV1,
        request: manager::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            manager::Request::CaptureOutput {
                frame,
                overlay_cursor,
                output,
            } => state.new_frame(frame, &output, overlay_cursor != 0, None, data),
            manager::Request::CaptureOutputRegion {
                frame,
                overlay_cursor,
                output,
                x,
                y,
                width,
                height,
            } => {
                let part = Some([x, y, width, height]);
                state.new_frame(frame, &output, overlay_cursor != 0, part, data);
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwlrScreencopyFrameV1, FrameData> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        resource: &ZwlrScreencopyFrameV1,
        request: frame::Request,
        info: &FrameData,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let (buffer, with_damage) = match request {
            frame::Request::Copy { buffer } => (buffer, false),
            frame::Request::CopyWithDamage { buffer } => (buffer, true),
            _ => return,
        };
        if std::mem::replace(&mut *info.used.lock().unwrap(), true) {
            resource.post_error(frame::Error::AlreadyUsed, "this frame was already copied");
            return;
        }
        state.captures.push(Capture {
            output: info.output.clone(),
            region: info.region,
            with_pointer: info.with_pointer,
            target: Target::Client {
                frame: resource.clone(),
                buffer,
                with_damage,
            },
        });
        // Recorders that ask for damage only want a new picture once something moved.
        if !with_damage {
            state.redraw();
        }
    }
}
