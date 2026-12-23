//! Starts the compositor without a screen and talks to it like a real app would.

use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::client::globals::{registry_queue_init, GlobalList};
use smithay_client_toolkit::reexports::client::protocol::{
    wl_keyboard, wl_keyboard::WlKeyboard, wl_output, wl_output::WlOutput, wl_pointer,
    wl_pointer::WlPointer, wl_seat, wl_seat::WlSeat, wl_shm, wl_surface::WlSurface,
};
use smithay_client_toolkit::reexports::client::{Connection, Dispatch, EventQueue, QueueHandle};
use smithay_client_toolkit::reexports::protocols::xdg::shell::client::xdg_positioner::{
    Anchor as Edge, Gravity,
};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::registry_handlers;
use smithay_client_toolkit::session_lock::{
    SessionLock, SessionLockHandler, SessionLockState, SessionLockSurface,
    SessionLockSurfaceConfigure,
};
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
};
use smithay_client_toolkit::shell::xdg::popup::{Popup, PopupConfigure, PopupHandler};
use smithay_client_toolkit::shell::xdg::window::{
    DecorationMode, Window, WindowConfigure, WindowDecorations, WindowHandler,
};
use smithay_client_toolkit::shell::xdg::{XdgPositioner, XdgShell, XdgSurface};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};

const PATIENCE: Duration = Duration::from_secs(20);

/// One running compositor with its own temporary folder.
struct Desktop {
    process: Child,
    folder: PathBuf,
    display: String,
}

impl Desktop {
    fn start() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let folder = std::env::temp_dir().join(format!(
            "tp-wm-test-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&folder).unwrap();
        let process = Command::new(env!("CARGO_BIN_EXE_tp-wm"))
            .args(["--backend", "headless", "--no-xwayland"])
            .env("XDG_RUNTIME_DIR", &folder)
            .env("HOME", &folder)
            .env("TUXPLACE_CONTROL", folder.join("control"))
            .env(
                "TUXPLACE_DATA_DIR",
                concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"),
            )
            // The test must never touch the desktop that it's running on.
            .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent")
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DISPLAY")
            .spawn()
            .unwrap();
        let mut desktop = Self {
            process,
            folder,
            display: String::new(),
        };
        let ready = desktop.folder.join("tuxplace/wm-ready");
        let start = Instant::now();
        while desktop.display.is_empty() {
            assert!(start.elapsed() < PATIENCE, "the compositor didn't start");
            sleep(Duration::from_millis(20));
            desktop.display = fs::read_to_string(&ready)
                .unwrap_or_default()
                .lines()
                .find_map(|line| line.strip_prefix("WAYLAND_DISPLAY="))
                .unwrap_or_default()
                .to_owned();
        }
        desktop
    }

    fn control(&self, line: &str) -> String {
        let mut stream = UnixStream::connect(self.folder.join("control")).unwrap();
        writeln!(stream, "{line}").unwrap();
        let mut answer = String::new();
        BufReader::new(stream).read_line(&mut answer).unwrap();
        answer.trim_end().to_owned()
    }

    fn app(&self) -> App {
        let stream = UnixStream::connect(self.folder.join(&self.display)).unwrap();
        App::new(&Connection::from_socket(stream).unwrap())
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// Everything the compositor told us.
struct Heard {
    registry: RegistryState,
    outputs: OutputState,
    shm: Shm,
    window: Option<(DecorationMode, bool)>,
    close: bool,
    layer: Option<(u32, u32)>,
    layer_closed: bool,
    locked: bool,
    refused: bool,
    popup: bool,
    popup_done: bool,
    /// What gets the keys right now, and the number of that message.
    keys: Option<(WlSurface, u32)>,
    pressed: u32,
    mouse: Option<(f64, f64)>,
}

struct App {
    globals: GlobalList,
    queue: EventQueue<Heard>,
    handle: QueueHandle<Heard>,
    compositor: CompositorState,
    pool: SlotPool,
    heard: Heard,
}

impl App {
    fn new(connection: &Connection) -> Self {
        let (globals, queue) = registry_queue_init(connection).unwrap();
        let handle = queue.handle();
        let shm = Shm::bind(&globals, &handle).unwrap();
        Self {
            compositor: CompositorState::bind(&globals, &handle).unwrap(),
            pool: SlotPool::new(1024 * 768 * 4, &shm).unwrap(),
            heard: Heard {
                registry: RegistryState::new(&globals),
                outputs: OutputState::new(&globals, &handle),
                shm,
                window: None,
                close: false,
                layer: None,
                layer_closed: false,
                locked: false,
                refused: false,
                popup: false,
                popup_done: false,
                keys: None,
                pressed: 0,
                mouse: None,
            },
            globals,
            queue,
            handle,
        }
    }

    /// Any protocol error makes this panic, because then the connection is gone.
    fn wait_for(&mut self, what: &str, ready: impl Fn(&Heard) -> bool) {
        let start = Instant::now();
        loop {
            self.queue.roundtrip(&mut self.heard).unwrap();
            if ready(&self.heard) {
                return;
            }
            assert!(start.elapsed() < PATIENCE, "waited too long for {what}");
            sleep(Duration::from_millis(10));
        }
    }

    fn paint(&mut self, surface: &WlSurface, width: i32, height: i32) {
        let (buffer, bytes) = self
            .pool
            .create_buffer(width, height, width * 4, wl_shm::Format::Xrgb8888)
            .unwrap();
        bytes.fill(0x80);
        buffer.attach_to(surface).unwrap();
        surface.damage_buffer(0, 0, width, height);
        surface.commit();
    }

    fn window(&mut self, title: &str) -> Window {
        let shell = XdgShell::bind(&self.globals, &self.handle).unwrap();
        let surface = self.compositor.create_surface(&self.handle);
        // It asks for its own frame on purpose, and shouldn't get it.
        let window = shell.create_window(surface, WindowDecorations::RequestClient, &self.handle);
        window.set_title(title);
        window.set_app_id("test");
        window.commit();
        self.wait_for("the window's size", |heard| heard.window.is_some());
        self.paint(window.wl_surface(), 300, 200);
        window
    }

    /// Opens a menu that wants the keyboard.
    fn menu(&mut self, window: &Window, seat: &WlSeat, serial: u32) -> Popup {
        let shell = XdgShell::bind(&self.globals, &self.handle).unwrap();
        let position = XdgPositioner::new(&shell).unwrap();
        position.set_size(80, 60);
        position.set_anchor_rect(10, 10, 1, 1);
        position.set_anchor(Edge::BottomRight);
        position.set_gravity(Gravity::BottomRight);
        let surface = self.compositor.create_surface(&self.handle);
        let menu = Popup::from_surface(
            Some(window.xdg_surface()),
            &position,
            &self.handle,
            surface,
            &shell,
        )
        .unwrap();
        menu.xdg_popup().grab(seat, serial);
        menu.wl_surface().commit();
        menu
    }

    fn lock(&mut self) -> SessionLock {
        SessionLockState::new(&self.globals, &self.handle)
            .lock(&self.handle)
            .unwrap()
    }
}

#[test]
fn offers_every_protocol() {
    let desktop = Desktop::start();
    let app = desktop.app();
    let offered: BTreeSet<String> = app
        .globals
        .contents()
        .with_list(|list| list.iter().map(|global| global.interface.clone()).collect());
    for name in [
        "ext_data_control_manager_v1",
        "ext_foreign_toplevel_list_v1",
        "ext_idle_notifier_v1",
        "ext_session_lock_manager_v1",
        "org_kde_kwin_server_decoration_manager",
        "wl_compositor",
        "wl_data_device_manager",
        "wl_output",
        "wl_seat",
        "wl_shm",
        "wl_subcompositor",
        "wp_cursor_shape_manager_v1",
        "wp_fractional_scale_manager_v1",
        "wp_presentation",
        "wp_single_pixel_buffer_manager_v1",
        "wp_viewporter",
        "xdg_activation_v1",
        "xdg_wm_base",
        "zwlr_data_control_manager_v1",
        "zwlr_foreign_toplevel_manager_v1",
        "zwlr_layer_shell_v1",
        "zwlr_output_manager_v1",
        "zwlr_screencopy_manager_v1",
        "zwp_idle_inhibit_manager_v1",
        "zwp_input_method_manager_v2",
        "zwp_keyboard_shortcuts_inhibit_manager_v1",
        "zwp_pointer_constraints_v1",
        "zwp_pointer_gestures_v1",
        "zwp_primary_selection_device_manager_v1",
        "zwp_relative_pointer_manager_v1",
        "zwp_text_input_manager_v3",
        "zwp_virtual_keyboard_manager_v1",
        "zxdg_decoration_manager_v1",
        "zxdg_exporter_v2",
        "zxdg_importer_v2",
        "zxdg_output_manager_v1",
    ] {
        assert!(offered.contains(name), "{name} is missing");
    }
}

#[test]
fn windows_get_our_frame_and_can_be_closed() {
    let desktop = Desktop::start();
    let mut app = desktop.app();
    let window = app.window("Hello");
    app.wait_for("focus", |heard| {
        heard.window == Some((DecorationMode::Server, true))
    });
    let list = desktop.control("windows");
    assert!(list.contains("|test|Hello|"), "{list}");

    window.set_maximized();
    app.wait_for("the bigger size", |_| {
        desktop.control("windows").contains("|ax|")
    });

    // Alt+F4
    for key in ["56 down", "62 down", "62 up", "56 up"] {
        assert_eq!(desktop.control(&format!("key {key}")), "ok");
    }
    app.wait_for("the wish to close", |heard| heard.close);
    drop(window);
    app.wait_for("an empty list", |_| desktop.control("windows").is_empty());
}

#[test]
fn panels_can_hide_and_come_back() {
    let desktop = Desktop::start();
    let mut app = desktop.app();
    let shell = LayerShell::bind(&app.globals, &app.handle).unwrap();
    let surface = app.compositor.create_surface(&app.handle);
    let panel = shell.create_layer_surface(&app.handle, surface, Layer::Top, Some("panel"), None);
    panel.set_anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT);
    panel.set_size(0, 24);
    panel.set_exclusive_zone(24);
    for _ in 0..3 {
        app.heard.layer = None;
        panel.commit();
        app.wait_for("the panel's size", |heard| heard.layer.is_some());
        assert_eq!(app.heard.layer, Some((1024, 24)));
        app.paint(panel.wl_surface(), 1024, 24);
        app.wait_for("nothing", |_| true);
        // An empty picture means hiding it. This once got apps thrown out.
        panel.attach(None, 0, 0);
        panel.commit();
        app.wait_for("nothing", |_| true);
        panel.set_anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT);
        panel.set_size(0, 24);
    }
    assert!(!app.heard.layer_closed);
}

#[test]
fn a_crashed_lock_screen_stays_locked() {
    let desktop = Desktop::start();
    let mut first = desktop.app();
    let lock = first.lock();
    first.wait_for("the lock", |heard| heard.locked);
    assert_eq!(desktop.control("locked"), "true");

    let mut second = desktop.app();
    let refused = second.lock();
    second.wait_for("the refusal", |heard| heard.refused);
    assert!(!second.heard.locked);
    drop(refused);

    // Closing the connection without unlocking is what a crash looks like.
    std::mem::forget(lock);
    drop(first);
    sleep(Duration::from_millis(200));
    assert_eq!(desktop.control("locked"), "true");

    let mut third = desktop.app();
    let lock = third.lock();
    third.wait_for("the new lock", |heard| heard.locked);
    lock.unlock();
    third.wait_for("the end of the lock", |_| {
        desktop.control("locked") == "false"
    });
}

#[test]
fn an_open_menu_cannot_keep_the_keyboard_from_the_lock_screen() {
    let desktop = Desktop::start();
    let mut app = desktop.app();
    let seat: WlSeat = app.globals.bind(&app.handle, 1..=5, ()).unwrap();
    let _keyboard = seat.get_keyboard(&app.handle, ());
    let window = app.window("Hello");
    let on = |heard: &Heard, surface: &WlSurface| {
        heard.keys.as_ref().is_some_and(|keys| keys.0 == *surface)
    };
    app.wait_for("the keyboard", |heard| on(heard, window.wl_surface()));
    let serial = app.heard.keys.as_ref().unwrap().1;
    let menu = app.menu(&window, &seat, serial);
    app.wait_for("the menu's place", |heard| heard.popup);
    app.paint(menu.wl_surface(), 80, 60);
    app.wait_for("the menu's keyboard", |heard| on(heard, menu.wl_surface()));

    let lock = app.lock();
    let output = app.heard.outputs.outputs().next().unwrap();
    let surface = app.compositor.create_surface(&app.handle);
    let screen = lock.create_lock_surface(surface, &output, &app.handle);
    app.wait_for("the end of the menu", |heard| heard.popup_done);
    app.wait_for("the lock screen's keyboard", |heard| {
        on(heard, screen.wl_surface())
    });
    let before = app.heard.pressed;
    desktop.control("key 30 down");
    desktop.control("key 30 up");
    app.wait_for("the key", |heard| heard.pressed == before + 1);
    assert!(on(&app.heard, screen.wl_surface()));
    drop(menu);

    // Opening one now doesn't work either.
    app.heard.popup_done = false;
    let serial = app.heard.keys.as_ref().unwrap().1;
    let menu = app.menu(&window, &seat, serial);
    app.wait_for("the refusal", |heard| heard.popup_done);
    assert!(on(&app.heard, screen.wl_surface()));
    drop(menu);

    app.wait_for("the lock", |heard| heard.locked);
    lock.unlock();
    app.wait_for("the window's keyboard", |heard| {
        on(heard, window.wl_surface())
    });
}

#[test]
fn the_first_move_after_a_menu_counts() {
    let desktop = Desktop::start();
    let mut app = desktop.app();
    let seat: WlSeat = app.globals.bind(&app.handle, 1..=5, ()).unwrap();
    let _keyboard = seat.get_keyboard(&app.handle, ());
    let _pointer = seat.get_pointer(&app.handle, ());
    let window = app.window("Hello");
    app.wait_for("the keyboard", |heard| heard.keys.is_some());
    let list = desktop.control("windows");
    let place: Vec<i32> = list
        .split('|')
        .nth(3)
        .unwrap()
        .split(',')
        .map(|number| number.parse().unwrap())
        .collect();
    let go = |x: i32, y: i32| {
        desktop.control(&format!("move {} {}", place[0] + x, place[1] + y));
    };
    go(150, 150);
    app.wait_for("the mouse", |heard| heard.mouse == Some((150.0, 150.0)));

    let serial = app.heard.keys.as_ref().unwrap().1;
    let menu = app.menu(&window, &seat, serial);
    app.wait_for("the menu's place", |heard| heard.popup);
    app.paint(menu.wl_surface(), 80, 60);
    app.wait_for("the menu's keyboard", |heard| {
        heard
            .keys
            .as_ref()
            .is_some_and(|keys| keys.0 == *menu.wl_surface())
    });
    drop(menu);
    app.wait_for("nothing", |_| true);
    go(200, 120);
    app.wait_for("the mouse", |heard| heard.mouse == Some((200.0, 120.0)));
}

impl PopupHandler for Heard {
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Popup, _: PopupConfigure) {
        self.popup = true;
    }

    fn done(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Popup) {
        self.popup_done = true;
    }
}

impl Dispatch<WlSeat, ()> for Heard {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: wl_seat::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlPointer, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter {
                surface_x,
                surface_y,
                ..
            }
            | wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => heard.mouse = Some((surface_x, surface_y)),
            wl_pointer::Event::Leave { .. } => heard.mouse = None,
            _ => {}
        }
    }
}

impl Dispatch<WlKeyboard, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Enter {
                surface, serial, ..
            } => heard.keys = Some((surface, serial)),
            wl_keyboard::Event::Leave { .. } => heard.keys = None,
            wl_keyboard::Event::Key { state, .. } => {
                if matches!(state.into_result(), Ok(wl_keyboard::KeyState::Pressed)) {
                    heard.pressed += 1;
                }
            }
            _ => {}
        }
    }
}

impl WindowHandler for Heard {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.close = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &Window,
        configure: WindowConfigure,
        _: u32,
    ) {
        self.window = Some((configure.decoration_mode, configure.is_activated()));
    }
}

impl LayerShellHandler for Heard {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.layer_closed = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        self.layer = Some(configure.new_size);
    }
}

impl SessionLockHandler for Heard {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.locked = true;
    }

    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        self.refused = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: SessionLockSurface,
        _: SessionLockSurfaceConfigure,
        _: u32,
    ) {
    }
}

impl CompositorHandler for Heard {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: i32,
    ) {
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

impl OutputHandler for Heard {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
}

impl ShmHandler for Heard {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Heard {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }

    registry_handlers![OutputState];
}

smithay_client_toolkit::delegate_compositor!(Heard);
smithay_client_toolkit::delegate_output!(Heard);
smithay_client_toolkit::delegate_shm!(Heard);
smithay_client_toolkit::delegate_xdg_shell!(Heard);
smithay_client_toolkit::delegate_xdg_popup!(Heard);
smithay_client_toolkit::delegate_xdg_window!(Heard);
smithay_client_toolkit::delegate_layer!(Heard);
smithay_client_toolkit::delegate_session_lock!(Heard);
smithay_client_toolkit::delegate_registry!(Heard);
