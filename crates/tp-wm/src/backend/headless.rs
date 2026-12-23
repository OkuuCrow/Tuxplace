//! A desktop without a screen, for tests. A small text protocol moves the mouse, presses
//! keys and takes screenshots.

use std::env;
use std::error::Error;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc;
use std::thread;

use smithay::backend::allocator::Fourcc;
use smithay::backend::input::{Axis, KeyState};
use smithay::backend::renderer::damage::OutputDamageTracker;
use smithay::backend::renderer::pixman::PixmanRenderer;
use smithay::backend::renderer::{Bind, Offscreen};
use smithay::input::pointer::AxisFrame;
use smithay::output::{Mode, Scale};
use smithay::reexports::calloop::channel::{channel, Event};
use smithay::reexports::pixman::Image;
use smithay::utils::Transform;

use super::{unknown_screen, Backend, Drawn};
use crate::input::{BTN_LEFT, BTN_MIDDLE, BTN_RIGHT};
use crate::render::BACKGROUND;
use crate::state::State;
use crate::Args;

struct Surface {
    image: Image<'static, 'static>,
    damage: OutputDamageTracker,
}

pub struct Headless {
    renderer: PixmanRenderer,
    surfaces: Vec<Surface>,
}

impl Headless {
    pub fn draw(&mut self, state: &mut State, index: usize) -> Result<Drawn, Box<dyn Error>> {
        let pieces = state.pieces(&mut self.renderer, index);
        let surface = &mut self.surfaces[index];
        let mut target = self.renderer.bind(&mut surface.image)?;
        surface
            .damage
            .render_output(&mut self.renderer, &mut target, 1, &pieces, BACKGROUND)?;
        drop(target);
        state.service_captures::<_, Image<'static, 'static>>(&mut self.renderer, index);
        Ok(Drawn::WaitForTimer)
    }
}

pub fn start(state: &mut State, args: &Args) -> Result<(), Box<dyn Error>> {
    let mut renderer = PixmanRenderer::new()?;
    let sizes = if args.size.is_empty() {
        vec![(1024, 768)]
    } else {
        args.size.clone()
    };
    let mut surfaces = Vec::new();
    for (index, (w, h)) in sizes.into_iter().enumerate() {
        let mode = Mode {
            size: (w, h).into(),
            refresh: 60_000,
        };
        let name = format!("HEADLESS-{}", index + 1);
        let output = state.add_screen(name, unknown_screen("Headless"), mode, &[mode]);
        output.change_current_state(None, None, Some(Scale::Fractional(args.scale)), None);
        surfaces.push(Surface {
            image: renderer.create_buffer(Fourcc::Argb8888, (w, h).into())?,
            damage: OutputDamageTracker::new((w, h), args.scale, Transform::Normal),
        });
    }
    state.backend = Backend::Headless(Box::new(Headless { renderer, surfaces }));
    state.apply_screen_config();
    if let Some(path) = env::var_os("TUXPLACE_CONTROL") {
        listen(state, UnixListener::bind(path)?)?;
    }
    Ok(())
}

type Line = (String, mpsc::Sender<String>);

fn serve(stream: &UnixStream, requests: &smithay::reexports::calloop::channel::Sender<Line>) {
    let mut writer = stream;
    for line in BufReader::new(stream).lines().map_while(Result::ok) {
        let (reply, answer) = mpsc::channel();
        if requests.send((line, reply)).is_err() {
            return;
        }
        let text = answer.recv().unwrap_or_else(|_| "error: no answer".into());
        if writeln!(writer, "{text}").is_err() {
            return;
        }
    }
}

fn listen(state: &State, listener: UnixListener) -> Result<(), Box<dyn Error>> {
    let (sender, source) = channel::<Line>();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let sender = sender.clone();
            thread::spawn(move || serve(&stream, &sender));
        }
    });
    state.handle.insert_source(source, |event, (), state| {
        if let Event::Msg((line, reply)) = event {
            state.activity();
            state.control(&line, reply);
        }
    })?;
    Ok(())
}

impl State {
    fn control(&mut self, line: &str, reply: mpsc::Sender<String>) {
        let mut words = line.split_whitespace();
        let time = self.clock.now().as_millis();
        let command = words.next().unwrap_or_default();
        let rest: Vec<&str> = words.collect();
        let number = |index: usize| rest.get(index).and_then(|word| word.parse::<f64>().ok());
        let button = match rest.first() {
            Some(&"right") => BTN_RIGHT,
            Some(&"middle") => BTN_MIDDLE,
            _ => BTN_LEFT,
        };
        let answer = match command {
            "move" => match (number(0), number(1)) {
                (Some(x), Some(y)) => {
                    self.pointer_moved((x, y).into(), time);
                    "ok".to_owned()
                }
                _ => "error: move needs x and y".to_owned(),
            },
            "down" => {
                self.button(button, true, time);
                "ok".to_owned()
            }
            "up" => {
                self.button(button, false, time);
                "ok".to_owned()
            }
            "scroll" => {
                let amount = number(0).unwrap_or(1.0);
                let frame = AxisFrame::new(time)
                    .value(Axis::Vertical, amount * 15.0)
                    .v120(Axis::Vertical, (amount * 120.0) as i32);
                self.axis(frame);
                "ok".to_owned()
            }
            // Key codes are the ones from the kernel, and XKB counts 8 higher.
            "key" => match (number(0), rest.get(1)) {
                (Some(code), Some(&("down" | "up"))) => {
                    let state = if rest[1] == "down" {
                        KeyState::Pressed
                    } else {
                        KeyState::Released
                    };
                    self.key((code as u32 + 8).into(), state, time);
                    "ok".to_owned()
                }
                _ => "error: key needs a code and down or up".to_owned(),
            },
            "windows" => {
                let list: Vec<String> = self
                    .window_infos()
                    .iter()
                    .map(|info| {
                        let win = self
                            .win(info.id)
                            .map(|win| win.inside())
                            .unwrap_or_default();
                        format!(
                            "{}|{}|{}|{},{},{},{}|{}{}{}|{}",
                            info.id,
                            info.app_id,
                            info.title,
                            win.loc.x,
                            win.loc.y,
                            win.size.w,
                            win.size.h,
                            if info.active { "a" } else { "" },
                            if info.minimized { "m" } else { "" },
                            if info.maximized { "x" } else { "" },
                            info.desktop,
                        )
                    })
                    .collect();
                list.join("\t")
            }
            "locked" => self.locked.to_string(),
            "shot" => {
                let Some(path) = rest.first() else {
                    let _ = reply.send("error: shot needs a file name".into());
                    return;
                };
                let (done, wait) = mpsc::channel();
                self.screenshot(path.into(), done);
                // The picture gets taken after this function returns, so someone else has
                // to wait for it.
                thread::spawn(move || {
                    let _ = reply.send(match wait.recv() {
                        Ok(Ok(())) => "ok".into(),
                        Ok(Err(error)) => format!("error: {error}"),
                        Err(_) => "error: no picture".into(),
                    });
                });
                return;
            }
            "quit" => {
                self.signal.stop();
                "ok".to_owned()
            }
            _ => format!("error: I don't know \"{command}\""),
        };
        let _ = reply.send(answer);
    }
}
