//! Answers what apps ask for over the Wayland protocols.

use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use smithay::backend::allocator::dmabuf::Dmabuf;
use smithay::backend::input::TabletToolDescriptor;
use smithay::backend::renderer::utils::{on_commit_buffer_handler, with_renderer_surface_state};
use smithay::desktop::{
    find_popup_root_surface, get_popup_toplevel_coords, layer_map_for_output, LayerMap, LayerSurface,
    PopupKeyboardGrab, PopupKind, PopupManager, PopupPointerGrab, PopupUngrabStrategy, Window,
    WindowSurfaceType,
};
use smithay::input::keyboard::LedState;
use smithay::input::pointer::{CursorImageStatus, CursorImageSurfaceData, Focus, PointerHandle};
use smithay::input::{Seat, SeatHandler, SeatState};
use smithay::output::Output;
use smithay::reexports::calloop::Interest;
use smithay::reexports::wayland_protocols::ext::session_lock::v1::server::ext_session_lock_manager_v1::{
    self, ExtSessionLockManagerV1,
};
use smithay::reexports::wayland_protocols::ext::session_lock::v1::server::ext_session_lock_surface_v1::ExtSessionLockSurfaceV1;
use smithay::reexports::wayland_protocols::ext::session_lock::v1::server::ext_session_lock_v1::ExtSessionLockV1;
use smithay::reexports::wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as DecorationMode;
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::ResizeEdge;
use smithay::reexports::wayland_server::protocol::wl_buffer::WlBuffer;
use smithay::reexports::wayland_server::protocol::wl_data_source::WlDataSource;
use smithay::reexports::wayland_server::protocol::wl_output::WlOutput;
use smithay::reexports::wayland_server::protocol::wl_seat::WlSeat;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource};
use smithay::utils::{Logical, Point, Rectangle, Serial, Size, SERIAL_COUNTER};
use smithay::wayland::buffer::BufferHandler;
use smithay::wayland::compositor::{
    add_blocker, add_pre_commit_hook, get_parent, is_sync_subsurface, with_states,
    BufferAssignment, CompositorClientState, CompositorHandler, CompositorState, SurfaceAttributes,
};
use smithay::wayland::dmabuf::{get_dmabuf, DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier};
use smithay::wayland::foreign_toplevel_list::{ForeignToplevelListHandler, ForeignToplevelListState};
use smithay::wayland::fractional_scale::{with_fractional_scale, FractionalScaleHandler};
use smithay::wayland::idle_inhibit::IdleInhibitHandler;
use smithay::wayland::idle_notify::{IdleNotifierHandler, IdleNotifierState};
use smithay::wayland::input_method::{InputMethodHandler, PopupSurface as InputPopup};
use smithay::wayland::keyboard_shortcuts_inhibit::{
    KeyboardShortcutsInhibitHandler, KeyboardShortcutsInhibitState, KeyboardShortcutsInhibitor,
};
use smithay::wayland::output::OutputHandler;
use smithay::wayland::pointer_constraints::{with_pointer_constraint, PointerConstraintsHandler};
use smithay::wayland::seat::WaylandFocus;
use smithay::wayland::selection::data_device::{
    set_data_device_focus, ClientDndGrabHandler, DataDeviceHandler, DataDeviceState,
    ServerDndGrabHandler,
};
use smithay::wayland::selection::ext_data_control::{
    DataControlHandler as ExtDataControlHandler, DataControlState as ExtDataControlState,
};
use smithay::wayland::selection::primary_selection::{
    set_primary_focus, PrimarySelectionHandler, PrimarySelectionState,
};
use smithay::wayland::selection::wlr_data_control::{DataControlHandler, DataControlState};
use smithay::wayland::selection::{SelectionHandler, SelectionSource, SelectionTarget};
use smithay::wayland::session_lock::{
    ExtLockSurfaceUserData, SessionLockManagerGlobalData, SessionLockState,
    LockSurface, SessionLockHandler, SessionLockManagerState, SessionLocker,
};
use smithay::wayland::shell::kde::decoration::{KdeDecorationHandler, KdeDecorationState};
use smithay::wayland::shell::wlr_layer::{
    ExclusiveZone, Layer, LayerSurface as WlrLayerSurface, LayerSurfaceCachedState,
    LayerSurfaceData, WlrLayerShellHandler,
    WlrLayerShellState,
};
use smithay::wayland::shell::xdg::decoration::XdgDecorationHandler;
use smithay::wayland::shell::xdg::{
    PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
};
use smithay::wayland::shm::{ShmHandler, ShmState};
use smithay::wayland::tablet_manager::TabletSeatHandler;
use smithay::wayland::xdg_activation::{
    XdgActivationHandler, XdgActivationState, XdgActivationToken, XdgActivationTokenData,
};
use smithay::wayland::xdg_foreign::{XdgForeignHandler, XdgForeignState};
use smithay::xwayland::XWaylandClientData;

use crate::focus::KeyFocus;
use crate::frame::Edges;
use crate::state::{ClientState, State};

fn root_of(surface: &WlSurface) -> WlSurface {
    let mut root = surface.clone();
    while let Some(parent) = get_parent(&root) {
        root = parent;
    }
    root
}

impl BufferHandler for State {
    fn buffer_destroyed(&mut self, _: &WlBuffer) {}
}

/// Marks a surface whose layer role was taken away.
///
/// GTK hides a layer window by destroying the role and then committing an empty picture.
/// Smithay 0.7 forgets the size at the first step, and at the second one it throws the app
/// out because the size is zero. So I put a harmless size back in between.
#[derive(Default)]
struct LayerGone(AtomicBool);

fn mark_layer(surface: &WlSurface, gone: bool) {
    with_states(surface, |states| {
        states
            .data_map
            .get_or_insert_threadsafe(LayerGone::default)
            .0
            .store(gone, Ordering::Relaxed);
        if !gone {
            let mut cached = states.cached_state.get::<LayerSurfaceCachedState>();
            cached.pending().size = Size::default();
        }
    });
}

fn keep_size_of_gone_layer(surface: &WlSurface) {
    with_states(surface, |states| {
        let gone = states.data_map.get::<LayerGone>();
        if gone.is_some_and(|gone| gone.0.load(Ordering::Relaxed)) {
            let mut cached = states.cached_state.get::<LayerSurfaceCachedState>();
            cached.pending().size = (1, 1).into();
        }
    });
}

/// Whether a layer is on the screen. After hiding it, an app has to ask for its size again,
/// and Smithay 0.7 leaves the answer to us.
#[derive(Clone, Copy, Default, PartialEq)]
enum LayerLife {
    #[default]
    New,
    Shown,
    Hidden,
}

/// Says if this commit is the one that asks for a size after hiding.
fn layer_asks_again(surface: &WlSurface) -> bool {
    let has_content =
        with_renderer_surface_state(surface, |state| state.buffer().is_some()).unwrap_or(false);
    with_states(surface, |states| {
        let life = states
            .data_map
            .get_or_insert_threadsafe(Mutex::<LayerLife>::default);
        let mut life = life.lock().unwrap_or_else(|e| e.into_inner());
        let before = *life;
        *life = match (before, has_content) {
            (_, true) => LayerLife::Shown,
            (LayerLife::Shown, false) => LayerLife::Hidden,
            (_, false) => LayerLife::New,
        };
        before == LayerLife::Hidden && !has_content
    })
}

impl CompositorHandler for State {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        if let Some(data) = client.get_data::<XWaylandClientData>() {
            return &data.compositor_state;
        }
        &client
            .get_data::<ClientState>()
            .expect("every client is either XWayland or one of ours")
            .compositor
    }

    /// Waits until the graphics card finished an app's picture before showing it.
    fn new_surface(&mut self, surface: &WlSurface) {
        add_pre_commit_hook::<Self, _>(surface, |state, _, surface| {
            keep_size_of_gone_layer(surface);
            let dmabuf = with_states(surface, |states| {
                let mut attributes = states.cached_state.get::<SurfaceAttributes>();
                match attributes.pending().buffer.as_ref()? {
                    BufferAssignment::NewBuffer(buffer) => get_dmabuf(buffer).cloned().ok(),
                    BufferAssignment::Removed => None,
                }
            });
            let Some((blocker, source)) =
                dmabuf.and_then(|dmabuf| dmabuf.generate_blocker(Interest::READ).ok())
            else {
                return;
            };
            let Some(client) = surface.client() else {
                return;
            };
            let added = state.handle.insert_source(source, move |(), _, state| {
                let dh = state.dh.clone();
                state
                    .client_compositor_state(&client)
                    .blocker_cleared(state, &dh);
                Ok(())
            });
            if added.is_ok() {
                add_blocker(surface, blocker);
            }
        });
    }

    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        let root = root_of(surface);
        if !is_sync_subsurface(surface) {
            if let Some(win) = self.win_for_surface(&root) {
                let id = win.id;
                win.window.on_commit();
                if let Some(toplevel) = win.window.toplevel() {
                    if !toplevel.is_initial_configure_sent() {
                        toplevel.send_configure();
                    }
                }
                let has_content =
                    with_renderer_surface_state(&root, |state| state.buffer().is_some())
                        .unwrap_or(false);
                self.window_committed(id, has_content);
            }
        }
        self.popups.commit(surface);
        if let Some(PopupKind::Xdg(popup)) = self.popups.find_popup(surface) {
            if !popup.is_initial_configure_sent() {
                if let Err(error) = popup.send_configure() {
                    tracing::warn!("couldn't set up a popup: {error}");
                }
            }
        }
        self.commit_layer(&root);
        self.commit_cursor_offset(surface);
        self.redraw();
    }
}

/// Smithay hands out space in the order that layers showed up. A bar that starts after the
/// desktop would cover its icons, so everything that reserves space goes to the front.
fn bars_first(map: &mut LayerMap) {
    let reserves = |layer: &LayerSurface| {
        matches!(
            layer.cached_state().exclusive_zone,
            ExclusiveZone::Exclusive(_)
        )
    };
    let mut late: Vec<LayerSurface> = Vec::new();
    let mut in_order = true;
    for layer in map.layers() {
        if !reserves(layer) {
            late.push(layer.clone());
        } else if !late.is_empty() {
            in_order = false;
        }
    }
    if in_order {
        return;
    }
    for layer in late {
        map.unmap_layer(&layer);
        if let Err(error) = map.map_layer(&layer) {
            tracing::warn!("couldn't put a layer back: {error}");
        }
    }
}

impl State {
    fn commit_layer(&mut self, root: &WlSurface) {
        let mut changed = false;
        for screen in &self.screens {
            let mut map = layer_map_for_output(&screen.output);
            let Some(layer) = map
                .layer_for_surface(root, WindowSurfaceType::TOPLEVEL)
                .cloned()
            else {
                continue;
            };
            let before = map.non_exclusive_zone();
            bars_first(&mut map);
            map.arrange();
            changed = map.non_exclusive_zone() != before;
            let sent = with_states(root, |states| {
                states
                    .data_map
                    .get::<LayerSurfaceData>()
                    .is_some_and(|data| data.lock().unwrap().initial_configure_sent)
            });
            if layer_asks_again(root) || !sent {
                layer.layer_surface().send_configure();
            }
        }
        if changed {
            self.refit_windows();
        }
        if self.is_layer(root) {
            // A password box or a dialog might want the keyboard now, or be done with it.
            let exclusive = self.exclusive_layer().map(KeyFocus::Wayland);
            let current = self.seat.get_keyboard().and_then(|k| k.current_focus());
            if exclusive.is_some() && exclusive != current {
                self.set_key_focus(exclusive);
            }
        }
    }

    /// Some apps move their pointer or drag picture by attaching it with an offset.
    fn commit_cursor_offset(&mut self, surface: &WlSurface) {
        let take_offset = || {
            with_states(surface, |states| {
                states
                    .cached_state
                    .get::<SurfaceAttributes>()
                    .current()
                    .buffer_delta
                    .take()
            })
        };
        if matches!(&self.cursor_status, CursorImageStatus::Surface(cursor) if cursor == surface) {
            if let Some(offset) = take_offset() {
                with_states(surface, |states| {
                    if let Some(data) = states.data_map.get::<CursorImageSurfaceData>() {
                        data.lock().unwrap().hotspot -= offset;
                    }
                });
            }
        } else if let Some((icon, spot)) = &mut self.dnd_icon {
            if icon == surface {
                *spot += take_offset().unwrap_or_default();
            }
        }
    }

    /// Keeps a popup from going off the screen.
    fn fit_popup(&self, popup: &PopupSurface) {
        let kind = PopupKind::Xdg(popup.clone());
        let Ok(root) = find_popup_root_surface(&kind) else {
            return;
        };
        let (origin, area) = if let Some(win) = self.win_for_surface(&root) {
            let middle = win.loc + Point::from((win.size().w / 2, 0));
            let screen = self
                .screen_at(middle.to_f64())
                .or_else(|| self.current_screen());
            let Some(screen) = screen else { return };
            (win.loc, screen.area())
        } else if let Some(found) = self.layer_origin(&root) {
            found
        } else {
            return;
        };
        let mut target = area;
        target.loc -= origin + get_popup_toplevel_coords(&kind);
        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }

    fn popup_root_focus(&self, root: &WlSurface) -> Option<KeyFocus> {
        if let Some(win) = self.win_for_surface(root) {
            return win.focus();
        }
        self.is_layer(root).then(|| KeyFocus::Wayland(root.clone()))
    }
}

impl ShmHandler for State {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl DmabufHandler for State {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self
            .dmabuf
            .as_mut()
            .expect("the dmabuf global only exists together with its state")
            .0
    }

    fn dmabuf_imported(&mut self, _: &DmabufGlobal, dmabuf: Dmabuf, notifier: ImportNotifier) {
        if self.backend.import_dmabuf(&dmabuf) {
            let _ = notifier.successful::<Self>();
        } else {
            notifier.failed();
        }
    }
}

impl SeatHandler for State {
    type KeyboardFocus = KeyFocus;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seat_state
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, focus: Option<&KeyFocus>) {
        let client = focus
            .and_then(WaylandFocus::wl_surface)
            .and_then(|surface| self.dh.get_client(surface.id()).ok());
        set_data_device_focus(&self.dh, seat, client.clone());
        set_primary_focus(&self.dh, seat, client);
        self.windows_changed();
        self.redraw();
    }

    fn cursor_image(&mut self, _: &Seat<Self>, image: CursorImageStatus) {
        self.cursor_status = image;
        self.redraw();
    }

    fn led_state_changed(&mut self, _: &Seat<Self>, leds: LedState) {
        self.backend.set_leds(leds);
    }
}

impl TabletSeatHandler for State {
    fn tablet_tool_image(&mut self, _: &TabletToolDescriptor, image: CursorImageStatus) {
        self.cursor_status = image;
    }
}

impl SelectionHandler for State {
    type SelectionUserData = ();

    fn new_selection(
        &mut self,
        which: SelectionTarget,
        source: Option<SelectionSource>,
        _: Seat<Self>,
    ) {
        if let Some(wm) = &mut self.xwm {
            let types = source.map(|source| source.mime_types());
            if let Err(error) = wm.new_selection(which, types) {
                tracing::warn!("couldn't share the clipboard with X11: {error}");
            }
        }
    }

    fn send_selection(
        &mut self,
        which: SelectionTarget,
        mime_type: String,
        fd: OwnedFd,
        _: Seat<Self>,
        (): &(),
    ) {
        if let Some(wm) = &mut self.xwm {
            if let Err(error) = wm.send_selection(which, mime_type, fd, self.handle.clone()) {
                tracing::warn!("couldn't read the X11 clipboard: {error}");
            }
        }
    }
}

impl DataDeviceHandler for State {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device_state
    }
}

impl PrimarySelectionHandler for State {
    fn primary_selection_state(&self) -> &PrimarySelectionState {
        &self.primary_selection_state
    }
}

impl DataControlHandler for State {
    fn data_control_state(&self) -> &DataControlState {
        &self.data_control_state
    }
}

impl ExtDataControlHandler for State {
    fn data_control_state(&self) -> &ExtDataControlState {
        &self.ext_data_control_state
    }
}

impl ClientDndGrabHandler for State {
    fn started(&mut self, _: Option<WlDataSource>, icon: Option<WlSurface>, _: Seat<Self>) {
        self.dnd_icon = icon.map(|surface| (surface, (0, 0).into()));
        self.redraw();
    }

    fn dropped(&mut self, _: Option<WlSurface>, _: bool, _: Seat<Self>) {
        self.dnd_icon = None;
        self.redraw();
    }
}

impl ServerDndGrabHandler for State {}

impl OutputHandler for State {}

impl WlrLayerShellHandler for State {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.layer_shell_state
    }

    fn new_layer_surface(
        &mut self,
        surface: WlrLayerSurface,
        output: Option<WlOutput>,
        _: Layer,
        namespace: String,
    ) {
        let output = output
            .as_ref()
            .and_then(Output::from_resource)
            .or_else(|| self.current_screen().map(|screen| screen.output.clone()));
        let Some(output) = output else {
            surface.send_close();
            return;
        };
        mark_layer(surface.wl_surface(), false);
        let layer = LayerSurface::new(surface, namespace);
        let added = layer_map_for_output(&output).map_layer(&layer);
        if let Err(error) = added {
            tracing::warn!("couldn't add a layer: {error}");
        }
    }

    fn new_popup(&mut self, _: WlrLayerSurface, popup: PopupSurface) {
        self.fit_popup(&popup);
    }

    fn layer_destroyed(&mut self, surface: WlrLayerSurface) {
        mark_layer(surface.wl_surface(), true);
        for screen in &self.screens {
            let mut map = layer_map_for_output(&screen.output);
            let found = map
                .layers()
                .find(|layer| *layer.layer_surface() == surface)
                .cloned();
            if let Some(layer) = found {
                map.unmap_layer(&layer);
            }
        }
        self.refit_windows();
        let focus = self.seat.get_keyboard().and_then(|k| k.current_focus());
        if focus == Some(KeyFocus::Wayland(surface.wl_surface().clone())) {
            self.focus_top();
        }
        self.redraw();
    }
}

fn edges_from(edge: ResizeEdge) -> Edges {
    use ResizeEdge as E;
    Edges {
        left: matches!(edge, E::Left | E::TopLeft | E::BottomLeft),
        right: matches!(edge, E::Right | E::TopRight | E::BottomRight),
        top: matches!(edge, E::Top | E::TopLeft | E::TopRight),
        bottom: matches!(edge, E::Bottom | E::BottomLeft | E::BottomRight),
    }
}

impl XdgShellHandler for State {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        surface.with_pending_state(|state| {
            state.decoration_mode = Some(DecorationMode::ServerSide);
        });
        self.add_window(Window::new_wayland_window(surface), false);
    }

    fn new_popup(&mut self, surface: PopupSurface, _: PositionerState) {
        self.fit_popup(&surface);
        if let Err(error) = self.popups.track_popup(PopupKind::Xdg(surface)) {
            tracing::warn!("couldn't add a popup: {error}");
        }
    }

    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        self.fit_popup(&surface);
        surface.send_repositioned(token);
    }

    fn grab(&mut self, surface: PopupSurface, _: WlSeat, serial: Serial) {
        // Only the lock screen may have the keyboard now.
        if self.locked {
            surface.send_popup_done();
            return;
        }
        let seat = self.seat.clone();
        let kind = PopupKind::Xdg(surface);
        let Some(root) = find_popup_root_surface(&kind)
            .ok()
            .and_then(|root| self.popup_root_focus(&root))
        else {
            return;
        };
        let Ok(mut grab) = self.popups.grab_popup(root, kind, &seat, serial) else {
            return;
        };
        let previous = grab.previous_serial().unwrap_or(serial);
        if let Some(keyboard) = seat.get_keyboard() {
            if keyboard.is_grabbed() && !(keyboard.has_grab(serial) || keyboard.has_grab(previous))
            {
                grab.ungrab(PopupUngrabStrategy::All);
                return;
            }
            keyboard.set_focus(self, grab.current_grab(), serial);
            keyboard.set_grab(self, PopupKeyboardGrab::new(&grab), serial);
        }
        let pointer = self.pointer.clone();
        if pointer.is_grabbed() && !(pointer.has_grab(serial) || pointer.has_grab(previous)) {
            grab.ungrab(PopupUngrabStrategy::All);
            return;
        }
        pointer.set_grab(self, PopupPointerGrab::new(&grab), serial, Focus::Keep);
        self.popup_grab = Some(grab);
    }

    fn move_request(&mut self, surface: ToplevelSurface, _: WlSeat, serial: Serial) {
        if !self.pointer.has_grab(serial) {
            return;
        }
        if let Some(id) = self.win_for_surface(surface.wl_surface()).map(|win| win.id) {
            self.start_client_grab(id, None);
        }
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        _: WlSeat,
        serial: Serial,
        edge: ResizeEdge,
    ) {
        if !self.pointer.has_grab(serial) {
            return;
        }
        if let Some(id) = self.win_for_surface(surface.wl_surface()).map(|win| win.id) {
            self.start_client_grab(id, Some(edges_from(edge)));
        }
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        if let Some(id) = self.win_for_surface(surface.wl_surface()).map(|win| win.id) {
            self.set_maximized(id, true);
        }
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        if let Some(id) = self.win_for_surface(surface.wl_surface()).map(|win| win.id) {
            self.set_maximized(id, false);
        }
    }

    fn fullscreen_request(&mut self, surface: ToplevelSurface, output: Option<WlOutput>) {
        let output = output.as_ref().and_then(Output::from_resource);
        if let Some(id) = self.win_for_surface(surface.wl_surface()).map(|win| win.id) {
            self.set_fullscreen(id, output);
        }
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        if let Some(id) = self.win_for_surface(surface.wl_surface()).map(|win| win.id) {
            self.unset_fullscreen(id);
        }
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        if let Some(id) = self.win_for_surface(surface.wl_surface()).map(|win| win.id) {
            self.set_minimized(id, true);
        }
    }

    fn show_window_menu(
        &mut self,
        surface: ToplevelSurface,
        _: WlSeat,
        _: Serial,
        location: Point<i32, Logical>,
    ) {
        if let Some((id, loc)) = self
            .win_for_surface(surface.wl_surface())
            .map(|win| (win.id, win.loc))
        {
            self.open_system_menu(id, loc + location);
        }
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        self.windows
            .retain(|win| win.window.toplevel() != Some(&surface));
        if self.active_id().is_none() {
            self.focus_top();
        }
        self.windows_changed();
        self.redraw();
    }

    fn app_id_changed(&mut self, surface: ToplevelSurface) {
        if let Some(id) = self.win_for_surface(surface.wl_surface()).map(|win| win.id) {
            self.refresh_name(id);
        }
    }

    fn title_changed(&mut self, surface: ToplevelSurface) {
        self.app_id_changed(surface);
    }
}

/// We always draw the frames. Apps can ask for something else, but the answer is no.
impl XdgDecorationHandler for State {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        toplevel.with_pending_state(|state| {
            state.decoration_mode = Some(DecorationMode::ServerSide);
        });
        if toplevel.is_initial_configure_sent() {
            toplevel.send_configure();
        }
    }

    fn request_mode(&mut self, toplevel: ToplevelSurface, _: DecorationMode) {
        XdgDecorationHandler::new_decoration(self, toplevel);
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        XdgDecorationHandler::new_decoration(self, toplevel);
    }
}

/// GTK only knows this older protocol. The default answers are already what we want.
impl KdeDecorationHandler for State {
    fn kde_decoration_state(&self) -> &KdeDecorationState {
        &self.kde_decoration_state
    }

    fn request_mode(
        &mut self,
        _: &WlSurface,
        decoration: &smithay::reexports::wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration::OrgKdeKwinServerDecoration,
        _: smithay::reexports::wayland_server::WEnum<
            smithay::reexports::wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration::Mode,
        >,
    ) {
        use smithay::reexports::wayland_protocols_misc::server_decoration::server::org_kde_kwin_server_decoration::Mode;
        decoration.mode(Mode::Server);
    }
}

impl InputMethodHandler for State {
    fn new_popup(&mut self, surface: InputPopup) {
        if let Err(error) = self.popups.track_popup(PopupKind::from(surface)) {
            tracing::warn!("couldn't add an input method popup: {error}");
        }
    }

    fn popup_repositioned(&mut self, _: InputPopup) {}

    fn dismiss_popup(&mut self, surface: InputPopup) {
        if let Some(parent) = surface.get_parent().map(|parent| parent.surface.clone()) {
            let _ = PopupManager::dismiss_popup(&parent, &PopupKind::from(surface));
        }
    }

    fn parent_geometry(&self, parent: &WlSurface) -> Rectangle<i32, Logical> {
        self.win_for_surface(parent)
            .map(|win| win.window.geometry())
            .unwrap_or_default()
    }
}

impl KeyboardShortcutsInhibitHandler for State {
    fn keyboard_shortcuts_inhibit_state(&mut self) -> &mut KeyboardShortcutsInhibitState {
        &mut self.shortcuts_inhibit_state
    }

    fn new_inhibitor(&mut self, inhibitor: KeyboardShortcutsInhibitor) {
        inhibitor.activate();
    }
}

impl PointerConstraintsHandler for State {
    fn new_constraint(&mut self, surface: &WlSurface, pointer: &PointerHandle<Self>) {
        if pointer.current_focus().as_ref() == Some(surface) {
            with_pointer_constraint(surface, pointer, |constraint| {
                if let Some(constraint) = constraint {
                    constraint.activate();
                }
            });
        }
    }

    fn cursor_position_hint(
        &mut self,
        surface: &WlSurface,
        pointer: &PointerHandle<Self>,
        location: Point<f64, Logical>,
    ) {
        let active = with_pointer_constraint(surface, pointer, |constraint| {
            constraint.is_some_and(|constraint| constraint.is_active())
        });
        if !active {
            return;
        }
        if let Some(win) = self.win_for_surface(surface) {
            let origin = win.loc - win.window.geometry().loc;
            pointer.set_location(origin.to_f64() + location);
        }
    }
}

impl XdgActivationHandler for State {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.xdg_activation_state
    }

    /// Only an app you're using can hand out these, so nothing steals the keyboard.
    fn token_created(&mut self, _: XdgActivationToken, data: XdgActivationTokenData) -> bool {
        let Some((serial, _)) = data.serial else {
            return false;
        };
        self.seat
            .get_keyboard()
            .and_then(|keyboard| keyboard.last_enter())
            .is_some_and(|last| serial.is_no_older_than(&last))
    }

    fn request_activation(
        &mut self,
        _: XdgActivationToken,
        data: XdgActivationTokenData,
        surface: WlSurface,
    ) {
        if data.timestamp.elapsed().as_secs() >= 10 {
            return;
        }
        if let Some(id) = self.win_for_surface(&surface).map(|win| win.id) {
            self.activate(id);
        }
    }
}

impl XdgForeignHandler for State {
    fn xdg_foreign_state(&mut self) -> &mut XdgForeignState {
        &mut self.xdg_foreign_state
    }
}

impl FractionalScaleHandler for State {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        let root = root_of(&surface);
        let screen = self
            .win_for_surface(&root)
            .filter(|win| win.placed)
            .and_then(|win| self.screen_at(win.loc.to_f64()))
            .or_else(|| self.current_screen());
        let Some(scale) = screen.map(|screen| screen.output.current_scale().fractional_scale())
        else {
            return;
        };
        with_states(&surface, |states| {
            with_fractional_scale(states, |fractional| fractional.set_preferred_scale(scale));
        });
    }
}

impl IdleInhibitHandler for State {
    fn inhibit(&mut self, surface: WlSurface) {
        self.inhibitors.push(surface);
        self.idle_notifier_state.set_is_inhibited(true);
    }

    fn uninhibit(&mut self, surface: WlSurface) {
        self.inhibitors.retain(|other| *other != surface);
        self.idle_notifier_state
            .set_is_inhibited(!self.inhibitors.is_empty());
    }
}

impl IdleNotifierHandler for State {
    fn idle_notifier_state(&mut self) -> &mut IdleNotifierState<Self> {
        &mut self.idle_notifier_state
    }
}

impl ForeignToplevelListHandler for State {
    fn foreign_toplevel_list_state(&mut self) -> &mut ForeignToplevelListState {
        &mut self.toplevel_list_state
    }
}

/// Smithay doesn't say who wants to lock the screen, so I write that down on the way.
impl Dispatch<ExtSessionLockManagerV1, ()> for State {
    fn request(
        state: &mut Self,
        client: &Client,
        manager: &ExtSessionLockManagerV1,
        request: ext_session_lock_manager_v1::Request,
        data: &(),
        dh: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        state.lock_asker = Some(client.clone());
        <SessionLockManagerState as Dispatch<ExtSessionLockManagerV1, (), Self>>::request(
            state, client, manager, request, data, dh, init,
        );
    }
}

impl SessionLockHandler for State {
    fn lock_state(&mut self) -> &mut SessionLockManagerState {
        &mut self.session_lock_state
    }

    /// The desktop disappears right away. I only confirm once that's really on the screen.
    fn lock(&mut self, confirmation: SessionLocker) {
        // A second program could take over the lock and then simply unlock it. It only gets
        // the job if the first one is gone. Dropping the confirmation says no.
        let holds = |client: &Client| client.get_credentials(&self.dh).is_ok();
        if self.locked && self.lock_holder.as_ref().is_some_and(holds) {
            tracing::warn!("another program tried to take over the lock screen");
            return;
        }
        self.lock_holder = self.lock_asker.take();
        self.locked = true;
        self.locker = Some(confirmation);
        self.close_menu();
        self.grab = crate::input::Grab::None;
        for screen in &mut self.screens {
            screen.lock_surface = None;
        }
        // An open menu of an app keeps the keyboard for itself. If it stayed open, nobody
        // could type the password.
        if let Some(mut grab) = self.popup_grab.take() {
            if !grab.has_ended() {
                grab.ungrab(PopupUngrabStrategy::All);
            }
        }
        let time = self.clock.now().as_millis();
        self.pointer
            .clone()
            .unset_grab(self, SERIAL_COUNTER.next_serial(), time);
        self.set_key_focus(None);
        self.refresh_pointer();
        self.redraw();
    }

    fn unlock(&mut self) {
        self.locked = false;
        self.locker = None;
        self.lock_holder = None;
        for screen in &mut self.screens {
            screen.lock_surface = None;
        }
        self.focus_top();
        self.refresh_pointer();
        self.redraw();
    }

    fn new_surface(&mut self, surface: LockSurface, output: WlOutput) {
        let Some(screen) =
            Output::from_resource(&output).and_then(|output| self.screen_for_output(&output))
        else {
            return;
        };
        let size = screen.area().size;
        surface.with_pending_state(|state| {
            state.size = Some((size.w as u32, size.h as u32).into());
        });
        surface.send_configure();
        screen.lock_surface = Some(surface);
        self.set_key_focus(None);
        self.refresh_pointer();
        self.redraw();
    }
}

smithay::delegate_compositor!(State);
smithay::delegate_shm!(State);
smithay::delegate_dmabuf!(State);
smithay::delegate_seat!(State);
smithay::delegate_data_device!(State);
smithay::delegate_primary_selection!(State);
smithay::delegate_data_control!(State);
smithay::delegate_ext_data_control!(State);
smithay::delegate_output!(State);
smithay::delegate_layer_shell!(State);
smithay::delegate_xdg_shell!(State);
smithay::delegate_xdg_decoration!(State);
smithay::delegate_kde_decoration!(State);
smithay::delegate_xdg_activation!(State);
smithay::delegate_xdg_foreign!(State);
smithay::delegate_viewporter!(State);
smithay::delegate_fractional_scale!(State);
smithay::delegate_presentation!(State);
smithay::delegate_single_pixel_buffer!(State);
smithay::delegate_cursor_shape!(State);
smithay::delegate_text_input_manager!(State);
smithay::delegate_input_method_manager!(State);
smithay::delegate_virtual_keyboard_manager!(State);
smithay::delegate_relative_pointer!(State);
smithay::delegate_pointer_constraints!(State);
smithay::delegate_pointer_gestures!(State);
smithay::delegate_keyboard_shortcuts_inhibit!(State);
smithay::delegate_idle_inhibit!(State);
smithay::delegate_idle_notify!(State);
smithay::reexports::wayland_server::delegate_global_dispatch!(State: [
    ExtSessionLockManagerV1: SessionLockManagerGlobalData
] => SessionLockManagerState);
smithay::reexports::wayland_server::delegate_dispatch!(State: [
    ExtSessionLockV1: SessionLockState
] => SessionLockManagerState);
smithay::reexports::wayland_server::delegate_dispatch!(State: [
    ExtSessionLockSurfaceV1: ExtLockSurfaceUserData
] => SessionLockManagerState);
smithay::delegate_foreign_toplevel_list!(State);
smithay::delegate_xwayland_shell!(State);
