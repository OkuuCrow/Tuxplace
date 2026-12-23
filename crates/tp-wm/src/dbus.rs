//! The `org.tuxplace.WindowManager` interface. It lives on its own thread, so a slow bus
//! can never make the pointer stutter.

use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;

use smithay::output::Mode;
use smithay::reexports::calloop::channel::{channel, Event, Sender};
use smithay::reexports::calloop::LoopHandle;
use tp_common::bus::{ScreenInfo, WindowInfo, WINDOW_MANAGER};
use tp_common::{Color, Config};
use zbus::object_server::SignalEmitter;

use crate::backend::transform_name;
use crate::input::Hit;
use crate::menu::Kind;
use crate::state::{Screen, State};

const PATH: &str = "/org/tuxplace/WindowManager";

#[derive(Default)]
struct Shared {
    windows: Vec<WindowInfo>,
    /// The current desktop and how many there are.
    desktops: (u32, u32),
}

enum Request {
    Activate(u32),
    Minimize(u32),
    Close(u32),
    SwitchDesktop(u32),
    WindowList,
    Reload,
    Screens(mpsc::Sender<Vec<ScreenInfo>>),
    Screenshot(PathBuf, mpsc::Sender<Result<(), String>>),
    ScreensOn(bool),
    DropColor(Color, mpsc::Sender<bool>),
    DropFont(String, mpsc::Sender<bool>),
    Place(String, i32, i32),
}

enum Note {
    Windows,
    QuickMenu,
}

pub struct Bus {
    shared: Arc<Mutex<Shared>>,
    notes: mpsc::Sender<Note>,
}

struct Interface {
    shared: Arc<Mutex<Shared>>,
    requests: Sender<Request>,
}

impl Interface {
    fn send(&self, request: Request) -> zbus::fdo::Result<()> {
        self.requests
            .send(request)
            .map_err(|_| zbus::fdo::Error::Failed("the compositor is shutting down".into()))
    }
}

#[zbus::interface(name = "org.tuxplace.WindowManager")]
impl Interface {
    fn windows(&self) -> Vec<WindowInfo> {
        self.shared.lock().unwrap().windows.clone()
    }

    fn activate(&self, id: u32) -> zbus::fdo::Result<()> {
        self.send(Request::Activate(id))
    }

    fn minimize(&self, id: u32) -> zbus::fdo::Result<()> {
        self.send(Request::Minimize(id))
    }

    fn close(&self, id: u32) -> zbus::fdo::Result<()> {
        self.send(Request::Close(id))
    }

    fn desktops(&self) -> (u32, u32) {
        self.shared.lock().unwrap().desktops
    }

    fn switch_desktop(&self, index: u32) -> zbus::fdo::Result<()> {
        self.send(Request::SwitchDesktop(index))
    }

    fn show_window_list(&self) -> zbus::fdo::Result<()> {
        self.send(Request::WindowList)
    }

    fn reload(&self) -> zbus::fdo::Result<()> {
        self.send(Request::Reload)
    }

    fn screens(&self) -> zbus::fdo::Result<Vec<ScreenInfo>> {
        let (reply, answer) = mpsc::channel();
        self.send(Request::Screens(reply))?;
        Ok(answer.recv().unwrap_or_default())
    }

    fn screenshot(&self, path: &str) -> zbus::fdo::Result<()> {
        let (reply, answer) = mpsc::channel();
        self.send(Request::Screenshot(path.into(), reply))?;
        match answer.recv() {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(zbus::fdo::Error::Failed(error)),
            Err(_) => Err(zbus::fdo::Error::Failed("there is no screen".into())),
        }
    }

    fn set_screens_on(&self, on: bool) -> zbus::fdo::Result<()> {
        self.send(Request::ScreensOn(on))
    }

    /// Colors the title bar under the pointer. The Color Palette uses this, because title
    /// bars belong to us and normal drag and drop can't reach them.
    fn drop_color(&self, color: &str) -> zbus::fdo::Result<bool> {
        let color = color.parse().map_err(zbus::fdo::Error::InvalidArgs)?;
        let (reply, answer) = mpsc::channel();
        self.send(Request::DropColor(color, reply))?;
        Ok(answer.recv().unwrap_or(false))
    }

    /// The same for the Font Palette. A font looks like "DejaVu Serif 10".
    fn drop_font(&self, font: String) -> zbus::fdo::Result<bool> {
        let (reply, answer) = mpsc::channel();
        self.send(Request::DropFont(font, reply))?;
        Ok(answer.recv().unwrap_or(false))
    }

    fn place(&self, app_id: &str, x: i32, y: i32) -> zbus::fdo::Result<()> {
        self.send(Request::Place(app_id.into(), x, y))
    }

    #[zbus(signal)]
    async fn windows_changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn quick_menu(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

impl Bus {
    /// Everything still works without a session bus, except for the panels.
    pub fn connect(handle: &LoopHandle<'static, State>) -> Option<Self> {
        let (requests, source) = channel();
        let shared = Arc::new(Mutex::new(Shared::default()));
        let interface = Interface {
            shared: shared.clone(),
            requests,
        };
        let connection = zbus::blocking::connection::Builder::session()
            .and_then(|builder| builder.name(WINDOW_MANAGER))
            .and_then(|builder| builder.serve_at(PATH, interface))
            .and_then(zbus::blocking::connection::Builder::build);
        let connection = match connection {
            Ok(connection) => connection,
            Err(error) => {
                tracing::warn!("running without D-Bus: {error}");
                return None;
            }
        };
        handle
            .insert_source(source, |event, (), state| {
                if let Event::Msg(request) = event {
                    state.handle_request(request);
                }
            })
            .ok()?;
        let (notes, inbox) = mpsc::channel::<Note>();
        thread::spawn(move || {
            let Ok(emitter) = SignalEmitter::new(connection.inner(), PATH) else {
                return;
            };
            while let Ok(note) = inbox.recv() {
                // Lots of changes can pile up, and one signal is enough for all of them.
                let mut windows = matches!(note, Note::Windows);
                let mut menu = matches!(note, Note::QuickMenu);
                for note in inbox.try_iter() {
                    match note {
                        Note::Windows => windows = true,
                        Note::QuickMenu => menu = true,
                    }
                }
                if windows {
                    let _ = zbus::block_on(Interface::windows_changed(&emitter));
                }
                if menu {
                    let _ = zbus::block_on(Interface::quick_menu(&emitter));
                }
            }
        });
        Some(Self { shared, notes })
    }

    pub fn publish(&self, windows: Vec<WindowInfo>, desktops: (u32, u32)) {
        let mut shared = self.shared.lock().unwrap();
        if shared.windows != windows || shared.desktops != desktops {
            shared.windows = windows;
            shared.desktops = desktops;
            let _ = self.notes.send(Note::Windows);
        }
    }

    pub fn quick_menu(&self) {
        let _ = self.notes.send(Note::QuickMenu);
    }
}

fn mode_text(mode: Mode) -> String {
    let hertz = (f64::from(mode.refresh) / 1000.0).round();
    format!("{}x{}@{hertz}", mode.size.w, mode.size.h)
}

fn describe(screen: &Screen) -> ScreenInfo {
    let output = &screen.output;
    let mut modes: Vec<String> = output.modes().into_iter().map(mode_text).collect();
    modes.dedup();
    let place = output.current_location();
    ScreenInfo {
        name: output.name(),
        description: output.description(),
        mode: output.current_mode().map(mode_text).unwrap_or_default(),
        modes,
        scale: output.current_scale().fractional_scale(),
        transform: transform_name(output.current_transform()).into(),
        x: place.x,
        y: place.y,
    }
}

impl State {
    fn handle_request(&mut self, request: Request) {
        match request {
            Request::Activate(id) => self.activate(id),
            Request::Minimize(id) => self.set_minimized(id, true),
            Request::Close(id) => self.close_window(id),
            Request::SwitchDesktop(index) => self.switch_desktop(index),
            Request::WindowList => {
                if !self.locked {
                    self.open_window_list(None, Kind::List);
                }
            }
            Request::Reload => self.reload(),
            Request::Screens(reply) => {
                let _ = reply.send(self.screens.iter().map(describe).collect());
            }
            Request::Screenshot(path, reply) => self.screenshot(path, reply),
            Request::ScreensOn(on) => self.set_screens_on(on),
            Request::DropColor(color, reply) => {
                let _ = reply.send(self.drop_on_title(|config, app_id| {
                    config.windows.title_colors.insert(app_id, color);
                }));
            }
            Request::DropFont(font, reply) => {
                let _ = reply.send(self.drop_on_title(|config, app_id| {
                    config.windows.title_fonts.insert(app_id, font);
                }));
            }
            Request::Place(app_id, x, y) => {
                self.placements.insert(app_id, (x, y).into());
            }
        }
    }

    /// Changes the look of the title bar under the pointer. False means there isn't one.
    fn drop_on_title(&mut self, change: impl FnOnce(&mut Config, String)) -> bool {
        let Hit::Frame(id, _) = self.hit_test(self.pointer.current_location()) else {
            return false;
        };
        let Some(app_id) = self.win(id).map(|win| win.app_id.clone()) else {
            return false;
        };
        let saved = Config::update(|config| change(config, app_id));
        if let Err(error) = &saved {
            tracing::error!("couldn't save the title bar's look: {error}");
        }
        self.reload();
        saved.is_ok()
    }
}
