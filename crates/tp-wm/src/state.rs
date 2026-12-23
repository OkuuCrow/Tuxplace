//! Everything the compositor remembers.

use std::collections::HashMap;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use smithay::desktop::{layer_map_for_output, PopupGrab, PopupManager, WindowSurfaceType};
use smithay::input::keyboard::{Keysym, XkbConfig};
use smithay::input::pointer::{CursorImageStatus, PointerHandle};
use smithay::input::{Seat, SeatState};
use smithay::output::Output;
use smithay::reexports::calloop::generic::Generic;
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::reexports::calloop::{Interest, LoopHandle, LoopSignal, Mode, PostAction};
use smithay::reexports::wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration_manager::Mode as KdeMode;
use smithay::reexports::wayland_server::backend::{ClientData, ClientId, DisconnectReason, GlobalId};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::{Client, Display, DisplayHandle};
use smithay::utils::{Clock, IsAlive, Logical, Monotonic, Physical, Point, Rectangle, Size};
use smithay::wayland::compositor::{CompositorClientState, CompositorState};
use smithay::wayland::cursor_shape::CursorShapeManagerState;
use smithay::wayland::dmabuf::{DmabufGlobal, DmabufState};
use smithay::wayland::foreign_toplevel_list::ForeignToplevelListState;
use smithay::wayland::fractional_scale::FractionalScaleManagerState;
use smithay::wayland::idle_inhibit::IdleInhibitManagerState;
use smithay::wayland::idle_notify::IdleNotifierState;
use smithay::wayland::input_method::InputMethodManagerState;
use smithay::wayland::keyboard_shortcuts_inhibit::KeyboardShortcutsInhibitState;
use smithay::wayland::output::OutputManagerState;
use smithay::wayland::pointer_constraints::PointerConstraintsState;
use smithay::wayland::pointer_gestures::PointerGesturesState;
use smithay::wayland::presentation::PresentationState;
use smithay::wayland::relative_pointer::RelativePointerManagerState;
use smithay::wayland::selection::data_device::DataDeviceState;
use smithay::wayland::selection::ext_data_control::DataControlState as ExtDataControlState;
use smithay::wayland::selection::primary_selection::PrimarySelectionState;
use smithay::wayland::selection::wlr_data_control::DataControlState;
use smithay::wayland::session_lock::{LockSurface, SessionLockManagerState, SessionLocker};
use smithay::wayland::shell::kde::decoration::KdeDecorationState;
use smithay::wayland::shell::wlr_layer::{Layer, WlrLayerShellState};
use smithay::wayland::shell::xdg::decoration::XdgDecorationState;
use smithay::wayland::shell::xdg::XdgShellState;
use smithay::wayland::shm::ShmState;
use smithay::wayland::single_pixel_buffer::SinglePixelBufferState;
use smithay::wayland::socket::ListeningSocketSource;
use smithay::wayland::text_input::TextInputManagerState;
use smithay::wayland::viewporter::ViewporterState;
use smithay::wayland::virtual_keyboard::VirtualKeyboardManagerState;
use smithay::wayland::xdg_activation::XdgActivationState;
use smithay::wayland::xdg_foreign::XdgForeignState;
use smithay::wayland::xwayland_shell::XWaylandShellState;
use smithay::xwayland::X11Wm;
use tp_common::{spawn, Config, Era, EraFile, Skin};
use tp_draw::Fonts;

use crate::backend::Backend;
use crate::cursor::Cursors;
use crate::dbus::Bus;
use crate::input::Grab;
use crate::menu::Menu;
use crate::protocols::foreign_toplevel::ForeignToplevels;
use crate::protocols::output_management::OutputManagement;
use crate::protocols::screencopy::{Capture, Screencopy};
use crate::windows::Win;

#[derive(Default)]
pub struct ClientState {
    pub compositor: CompositorClientState,
}

impl ClientData for ClientState {
    fn initialized(&self, _: ClientId) {}
    fn disconnected(&self, _: ClientId, reason: DisconnectReason) {
        // Apps come and go all the time, but this one got thrown out for breaking a rule.
        if let DisconnectReason::ProtocolError(error) = reason {
            tracing::warn!("I had to drop an app: {error}");
        }
    }
}

/// One screen.
pub struct Screen {
    pub output: Output,
    pub global: Option<GlobalId>,
    /// The size in real pixels. In Retro Mode the output pretends to be smaller than this.
    pub real_size: Size<i32, Physical>,
    /// Something changed, so it has to be drawn again.
    pub dirty: bool,
    /// The last picture isn't on the screen yet, so there's no point in drawing more.
    pub waiting: bool,
    pub lock_surface: Option<LockSurface>,
}

impl Screen {
    pub fn new(output: Output, global: Option<GlobalId>, real_size: Size<i32, Physical>) -> Self {
        Self {
            output,
            global,
            real_size,
            dirty: true,
            waiting: false,
            lock_surface: None,
        }
    }

    /// The part of the desktop this screen shows.
    pub fn area(&self) -> Rectangle<i32, Logical> {
        let size = self.output.current_mode().map_or((1, 1).into(), |mode| {
            self.output
                .current_transform()
                .transform_size(mode.size)
                .to_f64()
                .to_logical(self.output.current_scale().fractional_scale())
                .to_i32_round()
        });
        Rectangle::new(self.output.current_location(), size)
    }

    /// Same, but without the space that panels reserve.
    pub fn usable(&self) -> Rectangle<i32, Logical> {
        let mut area = layer_map_for_output(&self.output).non_exclusive_zone();
        area.loc += self.output.current_location();
        area
    }
}

/// These only have to stay alive. Nothing ever reads them.
pub struct Globals {
    _items: Vec<Box<dyn std::any::Any>>,
}

pub struct State {
    pub dh: DisplayHandle,
    pub handle: LoopHandle<'static, State>,
    pub signal: LoopSignal,
    pub clock: Clock<Monotonic>,
    pub socket_name: String,
    pub backend: Backend,

    pub config: Config,
    pub era: EraFile,
    pub skin: Skin,
    pub fonts: Fonts,
    pub cursors: Cursors,

    pub screens: Vec<Screen>,
    /// From the bottom one to the top one.
    pub windows: Vec<Win>,
    pub next_window: u32,
    pub desktop: u32,
    pub popups: PopupManager,
    /// The app menu that's holding on to the keyboard and the mouse, if there is one.
    pub popup_grab: Option<PopupGrab<Self>>,
    /// Where windows should show up, by app id. The shell uses this for folders.
    pub placements: HashMap<String, Point<i32, Logical>>,
    pub cascade: i32,

    pub seat: Seat<State>,
    pub pointer: PointerHandle<State>,
    pub cursor_status: CursorImageStatus,
    /// Our own pointer picture, for when it's over a frame.
    pub frame_cursor: Option<&'static str>,
    pub dnd_icon: Option<(WlSurface, Point<i32, Logical>)>,
    pub grab: Grab,
    pub menu: Option<Menu>,
    pub last_click: Option<(Instant, u32, Point<f64, Logical>)>,
    pub suppressed_keys: Vec<Keysym>,
    pub touches: usize,

    pub locked: bool,
    pub locker: Option<SessionLocker>,
    /// The program that wants to lock the screen, and the one that did.
    pub lock_asker: Option<Client>,
    pub lock_holder: Option<Client>,
    pub inhibitors: Vec<WlSurface>,
    pub last_input: Instant,
    pub idle_lock_sent: bool,
    pub idle_suspend_sent: bool,
    pub screens_on: bool,

    pub captures: Vec<Capture>,
    pub bus: Option<Bus>,

    pub compositor_state: CompositorState,
    pub data_device_state: DataDeviceState,
    pub primary_selection_state: PrimarySelectionState,
    pub data_control_state: DataControlState,
    pub ext_data_control_state: ExtDataControlState,
    pub seat_state: SeatState<State>,
    pub shm_state: ShmState,
    pub dmabuf: Option<(DmabufState, DmabufGlobal)>,
    pub xdg_shell_state: XdgShellState,
    pub layer_shell_state: WlrLayerShellState,
    pub xdg_activation_state: XdgActivationState,
    pub xdg_foreign_state: XdgForeignState,
    pub kde_decoration_state: KdeDecorationState,
    pub shortcuts_inhibit_state: KeyboardShortcutsInhibitState,
    pub idle_notifier_state: IdleNotifierState<State>,
    pub session_lock_state: SessionLockManagerState,
    pub toplevel_list_state: ForeignToplevelListState,
    pub foreign: ForeignToplevels,
    pub output_management: OutputManagement,
    pub xwayland_shell_state: XWaylandShellState,
    pub xwm: Option<X11Wm>,
    pub xdisplay: Option<u32>,
    pub _globals: Globals,
}

impl State {
    pub fn new(
        display: Display<State>,
        handle: LoopHandle<'static, State>,
        signal: LoopSignal,
        backend: Backend,
        seat_name: &str,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let dh = display.handle();
        let config = Config::load();
        let era = Era::current().load()?;
        let skin = Skin::for_user(era.number, &config)?;
        let clock = Clock::<Monotonic>::new();

        let socket = ListeningSocketSource::new_auto()?;
        let socket_name = socket.socket_name().to_string_lossy().into_owned();
        handle.insert_source(socket, |stream, (), state| {
            state.add_client(stream);
        })?;
        handle.insert_source(
            Generic::new(display, Interest::READ, Mode::Level),
            |_, display, state| {
                // Safety: the display is never dropped while the event loop still has it.
                #[allow(unsafe_code)]
                unsafe {
                    display.get_mut().dispatch_clients(state)?;
                }
                Ok(PostAction::Continue)
            },
        )?;

        let compositor_state = CompositorState::new::<Self>(&dh);
        let primary_selection_state = PrimarySelectionState::new::<Self>(&dh);
        let data_control_state =
            DataControlState::new::<Self, _>(&dh, Some(&primary_selection_state), |_| true);
        let ext_data_control_state =
            ExtDataControlState::new::<Self, _>(&dh, Some(&primary_selection_state), |_| true);
        let globals = Globals {
            _items: vec![
                Box::new(OutputManagerState::new_with_xdg_output::<Self>(&dh)),
                Box::new(ViewporterState::new::<Self>(&dh)),
                Box::new(XdgDecorationState::new::<Self>(&dh)),
                Box::new(PresentationState::new::<Self>(&dh, clock.id() as u32)),
                Box::new(FractionalScaleManagerState::new::<Self>(&dh)),
                Box::new(SinglePixelBufferState::new::<Self>(&dh)),
                Box::new(IdleInhibitManagerState::new::<Self>(&dh)),
                Box::new(CursorShapeManagerState::new::<Self>(&dh)),
                Box::new(TextInputManagerState::new::<Self>(&dh)),
                Box::new(InputMethodManagerState::new::<Self, _>(&dh, |_| true)),
                Box::new(VirtualKeyboardManagerState::new::<Self, _>(&dh, |_| true)),
                Box::new(RelativePointerManagerState::new::<Self>(&dh)),
                Box::new(PointerConstraintsState::new::<Self>(&dh)),
                Box::new(PointerGesturesState::new::<Self>(&dh)),
                Box::new(Screencopy::new(&dh)),
            ],
        };

        let mut seat_state = SeatState::new();
        let mut seat = seat_state.new_wl_seat(&dh, seat_name);
        let pointer = seat.add_pointer();
        let keys = &config.keyboard;
        let xkb = XkbConfig {
            layout: &keys.layout,
            variant: &keys.variant,
            options: (!keys.options.is_empty()).then(|| keys.options.clone()),
            ..XkbConfig::default()
        };
        if let Err(error) = seat.add_keyboard(xkb, keys.repeat_delay, keys.repeat_rate) {
            tracing::error!("the keyboard layout doesn't work, using the default: {error}");
            seat.add_keyboard(XkbConfig::default(), keys.repeat_delay, keys.repeat_rate)?;
        }
        let bus = Bus::connect(&handle);

        Ok(Self {
            clock,
            socket_name,
            backend,
            fonts: Fonts::new(&font_family(&era, &config)),
            cursors: Cursors::new(config.access.large_cursor),
            config,
            era,
            skin,
            screens: Vec::new(),
            windows: Vec::new(),
            next_window: 1,
            desktop: 0,
            popups: PopupManager::default(),
            popup_grab: None,
            placements: HashMap::new(),
            cascade: 0,
            seat,
            pointer,
            cursor_status: CursorImageStatus::default_named(),
            frame_cursor: None,
            dnd_icon: None,
            grab: Grab::None,
            menu: None,
            last_click: None,
            suppressed_keys: Vec::new(),
            touches: 0,
            locked: false,
            locker: None,
            lock_asker: None,
            lock_holder: None,
            inhibitors: Vec::new(),
            last_input: Instant::now(),
            idle_lock_sent: false,
            idle_suspend_sent: false,
            screens_on: true,
            captures: Vec::new(),
            bus,
            compositor_state,
            data_device_state: DataDeviceState::new::<Self>(&dh),
            primary_selection_state,
            data_control_state,
            ext_data_control_state,
            seat_state,
            shm_state: ShmState::new::<Self>(&dh, Vec::new()),
            dmabuf: None,
            xdg_shell_state: XdgShellState::new::<Self>(&dh),
            layer_shell_state: WlrLayerShellState::new::<Self>(&dh),
            xdg_activation_state: XdgActivationState::new::<Self>(&dh),
            xdg_foreign_state: XdgForeignState::new::<Self>(&dh),
            kde_decoration_state: KdeDecorationState::new::<Self>(&dh, KdeMode::Server),
            shortcuts_inhibit_state: KeyboardShortcutsInhibitState::new::<Self>(&dh),
            idle_notifier_state: IdleNotifierState::new(&dh, handle.clone()),
            session_lock_state: SessionLockManagerState::new::<Self, _>(&dh, |_| true),
            toplevel_list_state: ForeignToplevelListState::new::<Self>(&dh),
            foreign: ForeignToplevels::new(&dh),
            output_management: OutputManagement::new(&dh),
            xwayland_shell_state: XWaylandShellState::new::<Self>(&dh),
            xwm: None,
            xdisplay: None,
            _globals: globals,
            dh,
            handle,
            signal,
        })
    }

    fn add_client(&mut self, stream: UnixStream) {
        if let Err(error) = self
            .dh
            .insert_client(stream, Arc::new(ClientState::default()))
        {
            tracing::warn!("couldn't add a client: {error}");
        }
    }

    /// Reads the settings and the skin again, then redraws everything with them.
    pub fn reload(&mut self) {
        let config = Config::load();
        let era = match Era::current().load() {
            Ok(era) => era,
            Err(error) => {
                tracing::error!("keeping the old era: {error}");
                return;
            }
        };
        if let Ok(skin) = Skin::for_user(era.number, &config) {
            self.skin = skin;
        }
        let family = font_family(&era, &config);
        if family != font_family(&self.era, &self.config) {
            self.fonts = Fonts::new(&family);
        }
        if config.access != self.config.access {
            self.cursors = Cursors::new(config.access.large_cursor);
        }
        if config.keyboard != self.config.keyboard {
            self.apply_keyboard(&config);
        }
        let screens_changed = config.screen != self.config.screen;
        let old_screens = std::mem::replace(&mut self.config, config).screen.outputs;
        self.era = era;
        self.backend.apply_mouse(&self.config.mouse);
        if screens_changed {
            crate::backend::kms::settings_changed(self, &old_screens);
            self.apply_screen_config();
        }
        self.desktop = self.desktop.min(self.config.windows.desktops.max(1) - 1);
        for win in &mut self.windows {
            win.frame.forget();
        }
        self.refit_windows();
        self.windows_changed();
        self.redraw();
    }

    fn apply_keyboard(&mut self, config: &Config) {
        let keys = &config.keyboard;
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let xkb = XkbConfig {
            layout: &keys.layout,
            variant: &keys.variant,
            options: (!keys.options.is_empty()).then(|| keys.options.clone()),
            ..XkbConfig::default()
        };
        if let Err(error) = keyboard.set_xkb_config(self, xkb) {
            tracing::error!("the keyboard layout doesn't work: {error}");
        }
        keyboard.change_repeat_info(keys.repeat_rate, keys.repeat_delay);
    }

    pub fn redraw(&mut self) {
        for screen in &mut self.screens {
            screen.dirty = true;
        }
    }

    pub fn screen_at(&self, point: Point<f64, Logical>) -> Option<&Screen> {
        self.screens
            .iter()
            .find(|screen| screen.area().to_f64().contains(point))
    }

    /// The screen with the pointer on it.
    pub fn current_screen(&self) -> Option<&Screen> {
        self.screen_at(self.pointer.current_location())
            .or_else(|| self.screens.first())
    }

    /// Keeps the pointer from leaving the screens.
    pub fn clamp(&self, point: Point<f64, Logical>) -> Point<f64, Logical> {
        if self.screen_at(point).is_some() {
            return point;
        }
        let distance = |a: Point<f64, Logical>| (a.x - point.x).powi(2) + (a.y - point.y).powi(2);
        self.screens
            .iter()
            .map(|screen| {
                let area = screen.area().to_f64();
                Point::from((
                    point.x.clamp(area.loc.x, area.loc.x + area.size.w - 1.0),
                    point.y.clamp(area.loc.y, area.loc.y + area.size.h - 1.0),
                ))
            })
            .min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
            .unwrap_or(point)
    }

    pub fn screen_for_output(&mut self, output: &Output) -> Option<&mut Screen> {
        self.screens.iter_mut().find(|s| s.output == *output)
    }

    /// Finds the layer (a panel or the desktop) that a surface belongs to.
    pub fn is_layer(&self, surface: &WlSurface) -> bool {
        self.screens.iter().any(|screen| {
            layer_map_for_output(&screen.output)
                .layer_for_surface(surface, WindowSurfaceType::ALL)
                .is_some()
        })
    }

    /// Runs after every round of events.
    pub fn after_dispatch(&mut self) {
        self.popups.cleanup();
        self.inhibitors.retain(IsAlive::alive);
        if self
            .dnd_icon
            .as_ref()
            .is_some_and(|(surface, _)| !surface.alive())
        {
            self.dnd_icon = None;
        }
        self.drop_dead_windows();
        self.flush_window_changes();
        crate::backend::draw_dirty_screens(self);
        if let Err(error) = self.dh.flush_clients() {
            tracing::warn!("couldn't send events: {error}");
        }
    }

    /// Someone used the mouse or keyboard.
    pub fn activity(&mut self) {
        self.last_input = Instant::now();
        self.idle_lock_sent = false;
        self.idle_suspend_sent = false;
        if !self.screens_on {
            self.set_screens_on(true);
        }
        let seat = self.seat.clone();
        self.idle_notifier_state.notify_activity(&seat);
    }

    pub fn set_screens_on(&mut self, on: bool) {
        if self.screens_on == on {
            return;
        }
        self.screens_on = on;
        self.backend.set_power(on);
        self.redraw();
    }

    /// Turns off the screen, locks or suspends when nobody has done anything for a while.
    pub fn start_idle_timer(&self) {
        let every = Duration::from_secs(10);
        let added = self
            .handle
            .insert_source(Timer::from_duration(every), move |_, (), state| {
                state.check_idle();
                TimeoutAction::ToDuration(every)
            });
        if let Err(error) = added {
            tracing::error!("couldn't start the idle timer: {error}");
        }
    }

    fn check_idle(&mut self) {
        let inhibited = !self.inhibitors.is_empty();
        self.idle_notifier_state.set_is_inhibited(inhibited);
        if inhibited {
            self.last_input = Instant::now();
            return;
        }
        let idle = self.last_input.elapsed();
        let passed =
            |minutes: u32| minutes > 0 && idle >= Duration::from_secs(60 * u64::from(minutes));
        if passed(self.config.power.blank_after) {
            self.set_screens_on(false);
        }
        if passed(self.config.lock.after) && !self.idle_lock_sent && !self.locked {
            self.idle_lock_sent = true;
            run_ctl(&["lock"]);
        }
        // In a window on another desktop, that one decides when to sleep.
        let guest = matches!(self.backend, Backend::Winit(_));
        if passed(self.config.power.suspend_after) && !self.idle_suspend_sent && !guest {
            self.idle_suspend_sent = true;
            run_ctl(&["power", "suspend"]);
        }
    }

    /// The size a layer's surface could cover, used for popups on panels.
    pub fn layer_origin(
        &self,
        surface: &WlSurface,
    ) -> Option<(Point<i32, Logical>, Rectangle<i32, Logical>)> {
        self.screens.iter().find_map(|screen| {
            let map = layer_map_for_output(&screen.output);
            let layer = map.layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)?;
            let area = map.layer_geometry(layer)?;
            Some((area.loc + screen.output.current_location(), screen.area()))
        })
    }

    /// Whether a fullscreen window covers a screen, which hides the panels there.
    pub fn is_covered(&self, screen: &Screen) -> bool {
        self.visible_windows()
            .last()
            .is_some_and(|win| win.fullscreen.as_ref() == Some(&screen.output))
    }

    pub fn arrange_layers(&mut self) {
        for screen in &self.screens {
            layer_map_for_output(&screen.output).arrange();
        }
        self.refit_windows();
        self.redraw();
    }

    /// Gives the keyboard to a layer that insists on having it, like a password box.
    pub fn exclusive_layer(&self) -> Option<WlSurface> {
        self.screens.iter().find_map(|screen| {
            let map = layer_map_for_output(&screen.output);
            let found = [Layer::Overlay, Layer::Top].iter().find_map(|&layer| {
                map.layers_on(layer).rev().find(|layer| {
                    use smithay::wayland::shell::wlr_layer::KeyboardInteractivity as Keys;
                    layer.cached_state().keyboard_interactivity == Keys::Exclusive
                })
            });
            found.map(|layer| layer.wl_surface().clone())
        })
    }
}

fn font_family(era: &EraFile, config: &Config) -> String {
    if config.look.font.is_empty() {
        era.font.family.clone()
    } else {
        format!("{}, {}", config.look.font, era.font.family)
    }
}

/// Runs one of our own command line actions.
pub fn run_ctl(args: &[&str]) {
    if let Err(error) = spawn::detached(spawn::own_program("tp-ctl").args(args)) {
        tracing::error!("couldn't start tp-ctl: {error}");
    }
}
