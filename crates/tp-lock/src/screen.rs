//! Talks to the compositor: one covering surface per screen, and the keyboard.

use std::process::Command;
use std::time::Duration;

use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::channel::{self, Sender};
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::calloop::{EventLoop, LoopHandle};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::{
    wl_keyboard::WlKeyboard, wl_output, wl_output::WlOutput, wl_seat::WlSeat, wl_shm,
    wl_surface::WlSurface,
};
use smithay_client_toolkit::reexports::client::{Connection, QueueHandle};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::registry_handlers;
use smithay_client_toolkit::seat::keyboard::{
    KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers,
};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::session_lock::{
    SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface,
    SessionLockSurfaceConfigure,
};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use tp_common::audio;

use crate::draw::{Look, State};
use crate::password::{self, Answer, Secret};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Unlocked,
    /// Someone else locked the screen already.
    Refused,
}

struct Cover {
    output: WlOutput,
    surface: SessionLockSurface,
    size: (u32, u32),
    scale: i32,
}

struct App {
    handle: LoopHandle<'static, App>,
    connection: Connection,
    compositor: CompositorState,
    outputs: OutputState,
    registry: RegistryState,
    seats: SeatState,
    shm: Shm,
    pool: SlotPool,
    lock: Option<SessionLock>,
    covers: Vec<Cover>,
    keyboard: Option<WlKeyboard>,
    look: Look,
    state: State,
    password: Secret,
    answers: Sender<Answer>,
    end: Option<End>,
}

fn now(format: &str) -> String {
    // `date` knows the time zone and the language, so I don't need a library for that.
    Command::new("date")
        .arg(format!("+{format}"))
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
        .unwrap_or_default()
}

pub fn run(user: String) -> Result<End, String> {
    let text = |error: &dyn std::fmt::Display| error.to_string();
    let connection = Connection::connect_to_env().map_err(|e| text(&e))?;
    let (globals, queue) = registry_queue_init(&connection).map_err(|e| text(&e))?;
    let handle: QueueHandle<App> = queue.handle();
    let mut events: EventLoop<App> = EventLoop::try_new().map_err(|e| text(&e))?;
    let shm = Shm::bind(&globals, &handle).map_err(|e| text(&e))?;
    let (send, answers) = channel::channel();
    let mut app = App {
        handle: events.handle(),
        connection: connection.clone(),
        compositor: CompositorState::bind(&globals, &handle).map_err(|e| text(&e))?,
        outputs: OutputState::new(&globals, &handle),
        registry: RegistryState::new(&globals),
        seats: SeatState::new(&globals, &handle),
        pool: SlotPool::new(1024 * 768 * 4, &shm).map_err(|e| text(&e))?,
        shm,
        lock: None,
        covers: Vec::new(),
        keyboard: None,
        look: Look::load()?,
        state: State {
            user,
            ..State::default()
        },
        password: Secret::default(),
        answers: send,
        end: None,
    };
    app.update_time();
    let lock = SessionLockState::new(&globals, &handle)
        .lock(&handle)
        .map_err(|_| "this compositor can't lock the screen")?;
    app.lock = Some(lock);
    WaylandSource::new(connection, queue)
        .insert(events.handle())
        .map_err(|e| text(&e))?;
    events
        .handle()
        .insert_source(answers, |event, _, app| {
            if let channel::Event::Msg(answer) = event {
                app.answered(answer);
            }
        })
        .map_err(|e| text(&e))?;
    events
        .handle()
        .insert_source(Timer::from_duration(Duration::from_secs(1)), |_, _, app| {
            if app.update_time() {
                app.draw_all();
            }
            TimeoutAction::ToDuration(Duration::from_secs(5))
        })
        .map_err(|e| text(&e))?;
    loop {
        events
            .dispatch(None, &mut app)
            .map_err(|e| format!("the compositor is gone: {e}"))?;
        if let Some(end) = app.end {
            return Ok(end);
        }
    }
}

impl App {
    fn update_time(&mut self) -> bool {
        let (time, date) = (now(self.look.clock), now("%A, %x"));
        let changed = time != self.state.time || date != self.state.date;
        (self.state.time, self.state.date) = (time, date);
        changed
    }

    fn cover(&mut self, handle: &QueueHandle<Self>, output: WlOutput) {
        let Some(lock) = &self.lock else { return };
        if self.covers.iter().any(|cover| cover.output == output) {
            return;
        }
        let surface = self.compositor.create_surface(handle);
        let scale = self
            .outputs
            .info(&output)
            .map_or(1, |info| info.scale_factor.max(1));
        self.covers.push(Cover {
            surface: lock.create_lock_surface(surface, &output, handle),
            output,
            size: (0, 0),
            scale,
        });
    }

    fn draw_all(&mut self) {
        for index in 0..self.covers.len() {
            if let Err(error) = self.draw(index) {
                tracing::error!("couldn't draw: {error}");
            }
        }
    }

    fn draw(&mut self, index: usize) -> Result<(), String> {
        let cover = &self.covers[index];
        let (width, height) = (cover.size.0 as i32, cover.size.1 as i32);
        if width == 0 || height == 0 {
            return Ok(());
        }
        let scale = cover.scale;
        let picture = self.look.draw(width, height, scale, &self.state);
        let (real_width, real_height) = (width * scale, height * scale);
        let (buffer, bytes) = self
            .pool
            .create_buffer(
                real_width,
                real_height,
                real_width * 4,
                wl_shm::Format::Xrgb8888,
            )
            .map_err(|e| e.to_string())?;
        for (to, from) in bytes.chunks_exact_mut(4).zip(picture.pixels()) {
            // The bytes are in the order blue, green, red.
            to.copy_from_slice(&[from.blue(), from.green(), from.red(), 255]);
        }
        let surface = cover.surface.wl_surface();
        surface.set_buffer_scale(scale);
        buffer.attach_to(surface).map_err(|e| e.to_string())?;
        surface.damage_buffer(0, 0, real_width, real_height);
        surface.commit();
        Ok(())
    }

    fn key(&mut self, event: &KeyEvent) {
        if self.state.checking {
            return;
        }
        match event.keysym {
            Keysym::Return | Keysym::KP_Enter => {
                if self.password.letters() > 0 {
                    self.state.checking = true;
                    let password = std::mem::take(&mut self.password);
                    password::start(&self.state.user, password, self.answers.clone());
                }
            }
            Keysym::BackSpace => self.password.pop(),
            Keysym::Escape => self.password.clear(),
            _ => {
                let text = event.utf8.as_deref().unwrap_or_default();
                if text.is_empty() || text.chars().any(char::is_control) {
                    return;
                }
                self.password.push(text);
            }
        }
        self.state.status.clear();
        self.state.letters = self.password.letters();
        self.draw_all();
    }

    fn answered(&mut self, answer: Answer) {
        self.state.checking = false;
        match answer {
            Answer::Right => {
                if let Some(lock) = self.lock.take() {
                    lock.unlock();
                }
                // The compositor has to hear about it before I'm gone, or it would think
                // that I crashed and stay locked.
                if let Err(error) = self.connection.roundtrip() {
                    tracing::error!("couldn't unlock: {error}");
                }
                self.end = Some(End::Unlocked);
            }
            Answer::Wrong(reason) => {
                self.state.status = reason;
                self.state.letters = 0;
                audio::play("error");
                self.draw_all();
            }
        }
    }
}

impl SessionLockHandler for App {
    fn locked(&mut self, _: &Connection, handle: &QueueHandle<Self>, _: SessionLock) {
        for output in self.outputs.outputs().collect::<Vec<_>>() {
            self.cover(handle, output);
        }
        audio::play("lock");
    }

    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.end = Some(End::Refused);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _: u32,
    ) {
        let index = self
            .covers
            .iter()
            .position(|cover| cover.surface.wl_surface() == surface.wl_surface());
        if let Some(index) = index {
            self.covers[index].size = configure.new_size;
            if let Err(error) = self.draw(index) {
                tracing::error!("couldn't draw: {error}");
            }
        }
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &WlSurface,
        factor: i32,
    ) {
        let index = self
            .covers
            .iter()
            .position(|cover| cover.surface.wl_surface() == surface);
        if let Some(index) = index {
            self.covers[index].scale = factor.max(1);
            if let Err(error) = self.draw(index) {
                tracing::error!("couldn't draw: {error}");
            }
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: u32) {}

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &WlOutput,
    ) {
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, handle: &QueueHandle<Self>, output: WlOutput) {
        // A screen that gets plugged in while we're locked needs a cover too.
        if self.lock.as_ref().is_some_and(SessionLock::is_locked) {
            self.cover(handle, output);
        }
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: WlOutput) {
        self.covers.retain(|cover| cover.output != output);
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        handle: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        if capability != Capability::Keyboard || self.keyboard.is_some() {
            return;
        }
        let keyboard = self.seats.get_keyboard_with_repeat(
            handle,
            &seat,
            None,
            self.handle.clone(),
            Box::new(|app, _, event| app.key(&event)),
        );
        match keyboard {
            Ok(keyboard) => self.keyboard = Some(keyboard),
            Err(error) => tracing::error!("no keyboard: {error}"),
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard {
            if let Some(keyboard) = self.keyboard.take() {
                keyboard.release();
            }
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: &WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: &WlSurface,
        _: u32,
    ) {
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.key(&event);
    }

    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        self.key(&event);
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        if self.state.caps_lock != modifiers.caps_lock {
            self.state.caps_lock = modifiers.caps_lock;
            self.draw_all();
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }

    registry_handlers![OutputState, SeatState];
}

smithay_client_toolkit::delegate_compositor!(App);
smithay_client_toolkit::delegate_output!(App);
smithay_client_toolkit::delegate_seat!(App);
smithay_client_toolkit::delegate_keyboard!(App);
smithay_client_toolkit::delegate_session_lock!(App);
smithay_client_toolkit::delegate_shm!(App);
smithay_client_toolkit::delegate_registry!(App);
