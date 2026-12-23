//! Where the picture goes and where the input comes from.

mod headless;
pub mod kms;
mod winit;

use std::env;
use std::error::Error;
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use smithay::backend::allocator::dmabuf::Dmabuf;
use smithay::backend::renderer::{ExportMem, ImportAll, ImportMem, Offscreen, Renderer, Texture};
use smithay::input::keyboard::LedState;
use smithay::output::{Mode, Output, PhysicalProperties, Scale, Subpixel};
use smithay::reexports::calloop::channel::{channel, Event};
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::reexports::calloop::EventLoop;
use smithay::reexports::wayland_server::Display;
use smithay::utils::Transform;
use tp_common::config::Mouse;
use tp_common::paths;

use crate::state::{Screen, State};
use crate::{Args, BackendKind};

pub enum Backend {
    /// Only while a screen is being drawn, or before everything is set up.
    None,
    Winit(Box<winit::Winit>),
    Kms(Box<kms::Kms>),
    Headless(Box<headless::Headless>),
}

/// What happened when a screen got drawn.
pub enum Drawn {
    /// The backend will say when it's really on the screen.
    WaitForScreen,
    /// Nobody will tell us, so a timer has to do.
    WaitForTimer,
}

impl Backend {
    pub fn import_dmabuf(&mut self, dmabuf: &Dmabuf) -> bool {
        match self {
            Self::Winit(winit) => winit.import_dmabuf(dmabuf),
            Self::Kms(kms) => kms.import_dmabuf(dmabuf),
            _ => false,
        }
    }

    pub fn set_leds(&mut self, leds: LedState) {
        if let Self::Kms(kms) = self {
            kms.set_leds(leds);
        }
    }

    pub fn apply_mouse(&mut self, mouse: &Mouse) {
        if let Self::Kms(kms) = self {
            kms.apply_mouse(mouse);
        }
    }

    pub fn set_power(&mut self, on: bool) {
        if let Self::Kms(kms) = self {
            kms.set_power(on);
        }
    }

    pub fn switch_console(&mut self, number: i32) {
        if let Self::Kms(kms) = self {
            kms.switch_console(number);
        }
    }
}

pub fn run(args: &Args) -> Result<(), Box<dyn Error>> {
    let kind = match args.backend {
        BackendKind::Auto => {
            let nested = ["WAYLAND_DISPLAY", "DISPLAY"]
                .iter()
                .any(|name| env::var_os(name).is_some());
            if nested {
                BackendKind::Winit
            } else {
                BackendKind::Kms
            }
        }
        kind => kind,
    };
    let mut events = EventLoop::try_new()?;
    let display = Display::new()?;
    let seat = if kind == BackendKind::Kms {
        kms::seat_name()
    } else {
        "seat0".to_owned()
    };
    let mut state = State::new(
        display,
        events.handle(),
        events.get_signal(),
        Backend::None,
        &seat,
    )?;
    match kind {
        BackendKind::Winit => winit::start(&mut state)?,
        BackendKind::Kms => kms::start(&mut state)?,
        _ => headless::start(&mut state, args)?,
    }
    if state.screens.is_empty() {
        tracing::warn!("no screen is plugged in yet");
    }
    let middle = state.screens.first().map(|screen| {
        let area = screen.area();
        (
            f64::from(area.loc.x + area.size.w / 2),
            f64::from(area.loc.y + area.size.h / 2),
        )
    });
    if let Some(middle) = middle {
        state.pointer.set_location(middle.into());
    }
    env::set_var("WAYLAND_DISPLAY", &state.socket_name);
    env::remove_var("DISPLAY");
    watch_settings(&state);
    state.start_idle_timer();

    let command = args.command.clone();
    let ready = move |state: &mut State| start_command(state, &command);
    if args.no_xwayland {
        ready(&mut state);
    } else {
        state.start_xwayland(ready);
    }
    events.run(None, &mut state, State::after_dispatch)?;
    Ok(())
}

/// Tells whoever started us that apps can connect now, and starts the first one.
fn start_command(state: &mut State, command: &[String]) {
    match state.xdisplay {
        Some(number) => env::set_var("DISPLAY", format!(":{number}")),
        None => env::remove_var("DISPLAY"),
    }
    let ready_file = paths::runtime_dir().join("wm-ready");
    let display = env::var("DISPLAY").unwrap_or_default();
    let text = format!("WAYLAND_DISPLAY={}\nDISPLAY={display}\n", state.socket_name);
    if let Err(error) = paths::write_atomic(&ready_file, text.as_bytes()) {
        tracing::warn!("{}: {error}", ready_file.display());
    }
    let Some((program, args)) = command.split_first() else {
        return;
    };
    match Command::new(program).args(args).spawn() {
        Ok(mut child) => {
            let signal = state.signal.clone();
            thread::spawn(move || {
                let _ = child.wait();
                signal.stop();
                signal.wakeup();
            });
        }
        Err(error) => {
            eprintln!("tp-wm: couldn't start {program}: {error}");
            state.signal.stop();
        }
    }
}

/// Reloads by itself when the settings file or the era changes.
fn watch_settings(state: &State) {
    let (sender, source) = channel();
    let (raw, inbox) = mpsc::channel();
    let mut watcher = match notify::recommended_watcher(move |event| {
        let _ = raw.send(event);
    }) {
        Ok(watcher) => watcher,
        Err(error) => {
            tracing::warn!("settings won't update by themselves: {error}");
            return;
        }
    };
    for dir in [paths::config_dir(), paths::runtime_dir()] {
        let _ = std::fs::create_dir_all(&dir);
        if let Err(error) = watcher.watch(&dir, RecursiveMode::NonRecursive) {
            tracing::warn!("{}: {error}", dir.display());
        }
    }
    thread::spawn(move || {
        let _keep = watcher;
        while let Ok(event) = inbox.recv() {
            let interesting = |event: notify::Result<notify::Event>| {
                event.is_ok_and(|event| {
                    !event.kind.is_access()
                        && event.paths.iter().any(|path| {
                            path.file_name()
                                .is_some_and(|name| name == "config.toml" || name == "era")
                        })
                })
            };
            let mut reload = interesting(event);
            // One save makes a few events in a row.
            while let Ok(event) = inbox.recv_timeout(Duration::from_millis(20)) {
                reload |= interesting(event);
            }
            if reload && sender.send(()).is_err() {
                return;
            }
        }
    });
    let added = state.handle.insert_source(source, |event, (), state| {
        if let Event::Msg(()) = event {
            state.reload();
        }
    });
    if let Err(error) = added {
        tracing::warn!("settings won't update by themselves: {error}");
    }
}

/// Draws every screen that changed and isn't still busy with the last picture.
pub fn draw_dirty_screens(state: &mut State) {
    for index in 0..state.screens.len() {
        let screen = &mut state.screens[index];
        if !screen.dirty || screen.waiting {
            continue;
        }
        screen.dirty = false;
        if !state.screens_on && !state.locked {
            continue;
        }
        let mut backend = std::mem::replace(&mut state.backend, Backend::None);
        let drawn = match &mut backend {
            Backend::None => Ok(Drawn::WaitForTimer),
            Backend::Winit(winit) => winit.draw(state, index),
            Backend::Kms(kms) => kms.draw(state, index),
            Backend::Headless(headless) => headless.draw(state, index),
        };
        state.backend = backend;
        state.screens[index].waiting = true;
        state.frame_shown(index);
        if state.locked && state.screens.iter().all(|screen| !screen.dirty) {
            if let Some(locker) = state.locker.take() {
                locker.lock();
            }
        }
        match drawn {
            Ok(Drawn::WaitForScreen) => {}
            Ok(Drawn::WaitForTimer) => wait_with_timer(state, index),
            Err(error) => {
                tracing::error!("couldn't draw a screen: {error}");
                state.screens[index].dirty = true;
                wait_with_timer(state, index);
            }
        }
    }
}

fn wait_with_timer(state: &State, index: usize) {
    let output = state.screens[index].output.clone();
    let refresh = output
        .current_mode()
        .map_or(60_000, |mode| mode.refresh.max(1000));
    let timer = Timer::from_duration(Duration::from_secs_f64(1000.0 / f64::from(refresh)));
    let added = state.handle.insert_source(timer, move |_, (), state| {
        state.screen_ready(&output);
        TimeoutAction::Drop
    });
    if let Err(error) = added {
        tracing::error!("couldn't start a frame timer: {error}");
    }
}

impl State {
    /// The last picture is on the screen, so the next one can be drawn.
    pub fn screen_ready(&mut self, output: &Output) {
        let animated = self
            .frame_cursor
            .or(match &self.cursor_status {
                smithay::input::pointer::CursorImageStatus::Named(icon) => Some(icon.name()),
                _ => None,
            })
            .is_some_and(|name| self.cursors.is_animated(name, 1));
        if let Some(screen) = self.screen_for_output(output) {
            screen.waiting = false;
            screen.dirty |= animated;
        }
    }

    /// Takes every screenshot that's waiting for this screen.
    pub fn service_captures<R, T>(&mut self, renderer: &mut R, index: usize)
    where
        R: Renderer + ImportAll + ImportMem + Offscreen<T> + ExportMem,
        R::TextureId: Texture + Clone + Send + 'static,
    {
        let output = self.screens[index].output.clone();
        let (mine, others) = std::mem::take(&mut self.captures)
            .into_iter()
            .partition(|capture| capture.output == output);
        self.captures = others;
        let mine: Vec<crate::protocols::screencopy::Capture> = mine;
        for capture in mine {
            let picture =
                self.take_picture::<R, T>(renderer, index, capture.region, capture.with_pointer);
            if let Err(error) = &picture {
                tracing::warn!("couldn't take a picture of the screen: {error}");
            }
            capture.finish(self, picture);
        }
    }

    /// Adds a screen on the right side of the others.
    pub fn add_screen(
        &mut self,
        name: String,
        about: PhysicalProperties,
        mode: Mode,
        modes: &[Mode],
    ) -> Output {
        let output = Output::new(name, about);
        for &mode in modes {
            output.add_mode(mode);
        }
        output.set_preferred(mode);
        let right = self
            .screens
            .iter()
            .map(|screen| screen.area().loc.x + screen.area().size.w)
            .max()
            .unwrap_or(0);
        output.change_current_state(Some(mode), None, None, Some((right, 0).into()));
        let global = output.create_global::<State>(&self.dh);
        self.screens
            .push(Screen::new(output.clone(), Some(global), mode.size));
        output
    }

    pub fn remove_screen(&mut self, output: &Output) {
        self.screens.retain_mut(|screen| {
            if screen.output != *output {
                return true;
            }
            if let Some(global) = screen.global.take() {
                self.dh.remove_global::<State>(global);
            }
            for layer in smithay::desktop::layer_map_for_output(output).layers() {
                layer.layer_surface().send_close();
            }
            false
        });
    }

    /// Applies scale, position, rotation and Retro Mode from the settings.
    pub fn apply_screen_config(&mut self) {
        let retro = crate::parse_size(&self.config.screen.retro).ok();
        let mut next_x = 0;
        for index in 0..self.screens.len() {
            let screen = &self.screens[index];
            let setup = self
                .config
                .screen
                .outputs
                .get(&screen.output.name())
                .cloned()
                .unwrap_or_default();
            let refresh = screen
                .output
                .current_mode()
                .map_or(60_000, |mode| mode.refresh);
            let real = Mode {
                size: screen.real_size,
                refresh,
            };
            let fits = |&(w, h): &(i32, i32)| w <= real.size.w && h <= real.size.h;
            let mode = match retro.filter(fits) {
                Some((w, h)) => Mode {
                    size: (w, h).into(),
                    refresh,
                },
                None => real,
            };
            let scale = match (setup.scale, retro) {
                (_, Some(_)) => 1.0,
                (Some(scale), None) => scale.clamp(0.5, 4.0),
                (None, None) => screen.output.current_scale().fractional_scale(),
            };
            let transform = parse_transform(&setup.transform);
            let place = setup.position.unwrap_or((next_x, 0));
            screen.output.change_current_state(
                Some(mode),
                Some(transform),
                Some(Scale::Fractional(scale)),
                Some(place.into()),
            );
            let area = screen.area();
            next_x = next_x.max(area.loc.x + area.size.w);
        }
        self.arrange_layers();
        for screen in &self.screens {
            let size = screen.area().size;
            if let Some(lock) = &screen.lock_surface {
                lock.with_pending_state(|state| {
                    state.size = Some((size.w as u32, size.h as u32).into());
                });
                lock.send_configure();
            }
        }
        self.publish_outputs();
        let clamped = self.clamp(self.pointer.current_location());
        self.pointer.set_location(clamped);
        self.windows_changed();
    }
}

const TRANSFORMS: [(&str, Transform); 8] = [
    ("normal", Transform::Normal),
    ("90", Transform::_90),
    ("180", Transform::_180),
    ("270", Transform::_270),
    ("flipped", Transform::Flipped),
    ("flipped-90", Transform::Flipped90),
    ("flipped-180", Transform::Flipped180),
    ("flipped-270", Transform::Flipped270),
];

fn parse_transform(name: &str) -> Transform {
    TRANSFORMS
        .iter()
        .find(|(known, _)| *known == name)
        .map_or(Transform::Normal, |(_, transform)| *transform)
}

pub fn transform_name(transform: Transform) -> &'static str {
    TRANSFORMS
        .iter()
        .find(|(_, known)| *known == transform)
        .map_or("normal", |(name, _)| name)
}

pub fn unknown_screen(model: &str) -> PhysicalProperties {
    PhysicalProperties {
        size: (0, 0).into(),
        subpixel: Subpixel::Unknown,
        make: "Tuxplace".into(),
        model: model.into(),
    }
}

/// High resolution screens get 2x by default, so text isn't tiny.
pub fn default_scale(mode: Mode, millimeters: (i32, i32)) -> f64 {
    let (_, height) = millimeters;
    if height <= 0 || mode.size.h < 1200 {
        return 1.0;
    }
    let dpi = f64::from(mode.size.h) * 25.4 / f64::from(height);
    if dpi >= 180.0 {
        2.0
    } else {
        1.0
    }
}

/// Reads "1920x1080@60" and finds the closest real mode.
pub fn pick_mode(text: &str, modes: &[Mode]) -> Option<Mode> {
    let (size, refresh) = text.split_once('@').unwrap_or((text, ""));
    let (w, h) = crate::parse_size(size).ok()?;
    let wanted = refresh.parse::<f64>().ok().map(|hz| (hz * 1000.0) as i32);
    modes
        .iter()
        .filter(|mode| mode.size.w == w && mode.size.h == h)
        .min_by_key(|mode| match wanted {
            Some(refresh) => (mode.refresh - refresh).abs(),
            None => i32::MAX - mode.refresh,
        })
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_closest_mode() {
        let mode = |w, h, refresh| Mode {
            size: (w, h).into(),
            refresh,
        };
        let modes = [
            mode(1920, 1080, 59_940),
            mode(1920, 1080, 144_000),
            mode(1280, 720, 60_000),
        ];
        assert_eq!(pick_mode("1920x1080@60", &modes), Some(modes[0]));
        assert_eq!(pick_mode("1920x1080", &modes), Some(modes[1]));
        assert_eq!(pick_mode("800x600", &modes), None);
        assert_eq!(pick_mode("junk", &modes), None);
    }

    #[test]
    fn transform_names_go_both_ways() {
        for (name, transform) in TRANSFORMS {
            assert_eq!(parse_transform(name), transform);
            assert_eq!(transform_name(transform), name);
        }
    }

    #[test]
    fn only_sharp_screens_get_doubled() {
        let mode = |w, h| Mode {
            size: (w, h).into(),
            refresh: 60_000,
        };
        assert_eq!(default_scale(mode(1920, 1080), (344, 194)), 1.0);
        assert_eq!(default_scale(mode(3840, 2160), (344, 194)), 2.0);
        assert_eq!(default_scale(mode(3840, 2160), (0, 0)), 1.0);
    }
}
