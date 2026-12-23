//! Old X11 apps. XWayland does the hard part, and this treats their windows like ours.

use std::os::fd::OwnedFd;
use std::process::Stdio;
use std::time::Duration;

use smithay::desktop::Window;
use smithay::utils::{Logical, Rectangle};
use smithay::wayland::compositor::CompositorHandler;
use smithay::wayland::selection::data_device::{
    clear_data_device_selection, current_data_device_selection_userdata,
    request_data_device_client_selection, set_data_device_selection,
};
use smithay::wayland::selection::primary_selection::{
    clear_primary_selection, current_primary_selection_userdata, request_primary_client_selection,
    set_primary_selection,
};
use smithay::wayland::selection::SelectionTarget;
use smithay::wayland::xwayland_shell::{XWaylandShellHandler, XWaylandShellState};
use smithay::xwayland::xwm::{Reorder, ResizeEdge, WmWindowProperty, WmWindowType, XwmId};
use smithay::xwayland::{X11Surface, X11Wm, XWayland, XWaylandEvent, XwmHandler};

use crate::focus::KeyFocus;
use crate::frame::Edges;
use crate::state::State;
use crate::windows::WinId;

impl State {
    /// Starts XWayland. `ready` runs once apps can use it, or once we know they can't.
    pub fn start_xwayland(&mut self, ready: impl FnOnce(&mut State) + 'static) {
        let spawned = XWayland::spawn(
            &self.dh,
            None,
            std::iter::empty::<(String, String)>(),
            true,
            Stdio::null(),
            Stdio::null(),
            |_| (),
        );
        let (source, client) = match spawned {
            Ok(pair) => pair,
            Err(error) => {
                tracing::warn!("X11 apps won't work, because XWayland didn't start: {error}");
                ready(self);
                return;
            }
        };
        let mut ready = Some(ready);
        let added = self.handle.insert_source(source, move |event, (), state| {
            match event {
                XWaylandEvent::Ready {
                    x11_socket,
                    display_number,
                } => {
                    state.client_compositor_state(&client).set_client_scale(1.0);
                    match X11Wm::start_wm(state.handle.clone(), x11_socket, client.clone()) {
                        Ok(mut wm) => {
                            let arrow = state.cursors.get("default", 1, Duration::ZERO);
                            let _ = wm.set_cursor(
                                &arrow.bgra,
                                (arrow.size.0 as u16, arrow.size.1 as u16).into(),
                                (arrow.hotspot.0 as u16, arrow.hotspot.1 as u16).into(),
                            );
                            state.xwm = Some(wm);
                            state.xdisplay = Some(display_number);
                        }
                        Err(error) => tracing::error!("couldn't manage X11 windows: {error}"),
                    }
                }
                XWaylandEvent::Error => tracing::warn!("XWayland stopped while starting"),
            }
            if let Some(ready) = ready.take() {
                ready(state);
            }
        });
        if let Err(error) = added {
            tracing::error!("couldn't watch XWayland: {error}");
        }
    }

    fn x11_id(&self, surface: &X11Surface) -> Option<WinId> {
        self.windows
            .iter()
            .find(|win| win.is_x11(surface))
            .map(|win| win.id)
    }

    fn x11_has_focus(&self) -> bool {
        let focus = self.seat.get_keyboard().and_then(|k| k.current_focus());
        matches!(focus, Some(KeyFocus::X11(_)))
    }
}

impl XWaylandShellHandler for State {
    fn xwayland_shell_state(&mut self) -> &mut XWaylandShellState {
        &mut self.xwayland_shell_state
    }
}

impl XwmHandler for State {
    fn xwm_state(&mut self, _: XwmId) -> &mut X11Wm {
        self.xwm
            .as_mut()
            .expect("X11 events only come while it runs")
    }

    fn new_window(&mut self, _: XwmId, _: X11Surface) {}

    fn new_override_redirect_window(&mut self, _: XwmId, _: X11Surface) {}

    fn map_window_request(&mut self, _: XwmId, surface: X11Surface) {
        if let Err(error) = surface.set_mapped(true) {
            tracing::warn!("couldn't show an X11 window: {error}");
            return;
        }
        if let Some(id) = self.x11_id(&surface) {
            self.activate(id);
            return;
        }
        // Splash screens look wrong with a frame.
        let splash = surface.window_type() == Some(WmWindowType::Splash);
        let geometry = surface.geometry();
        let id = self.add_window(Window::new_x11_window(surface), splash);
        if splash {
            if let Some(win) = self.win_mut(id) {
                win.loc = geometry.loc;
                win.placed = true;
            }
        } else {
            self.place_window(id);
        }
    }

    fn mapped_override_redirect_window(&mut self, _: XwmId, surface: X11Surface) {
        let loc = surface.geometry().loc;
        let id = self.add_window(Window::new_x11_window(surface), true);
        if let Some(win) = self.win_mut(id) {
            win.loc = loc;
            win.placed = true;
        }
        self.redraw();
    }

    fn unmapped_window(&mut self, _: XwmId, surface: X11Surface) {
        let was_active = self
            .x11_id(&surface)
            .is_some_and(|id| self.active_id() == Some(id));
        self.windows.retain(|win| !win.is_x11(&surface));
        if !surface.is_override_redirect() {
            let _ = surface.set_mapped(false);
        }
        if was_active {
            self.focus_top();
        }
        self.windows_changed();
        self.redraw();
    }

    fn destroyed_window(&mut self, _: XwmId, surface: X11Surface) {
        self.windows.retain(|win| !win.is_x11(&surface));
        self.windows_changed();
        self.redraw();
    }

    fn configure_request(
        &mut self,
        _: XwmId,
        surface: X11Surface,
        x: Option<i32>,
        y: Option<i32>,
        w: Option<u32>,
        h: Option<u32>,
        _: Option<Reorder>,
    ) {
        let mut geometry = surface.geometry();
        if let Some(w) = w {
            geometry.size.w = w as i32;
        }
        if let Some(h) = h {
            geometry.size.h = h as i32;
        }
        // Once a window is on the desktop, only the user gets to move it.
        match self.x11_id(&surface).and_then(|id| self.win(id)) {
            Some(win) if win.maximized || win.fullscreen.is_some() => geometry = win.inside(),
            Some(win) if !win.unmanaged => geometry.loc = win.loc,
            _ => {
                geometry.loc.x = x.unwrap_or(geometry.loc.x);
                geometry.loc.y = y.unwrap_or(geometry.loc.y);
            }
        }
        let _ = surface.configure(geometry);
    }

    fn configure_notify(
        &mut self,
        _: XwmId,
        surface: X11Surface,
        geometry: Rectangle<i32, Logical>,
        _: Option<u32>,
    ) {
        if let Some(win) = self.x11_id(&surface).and_then(|id| self.win_mut(id)) {
            if win.unmanaged {
                win.loc = geometry.loc;
            }
        }
        self.redraw();
    }

    fn property_notify(&mut self, _: XwmId, surface: X11Surface, property: WmWindowProperty) {
        if matches!(property, WmWindowProperty::Title | WmWindowProperty::Class) {
            if let Some(id) = self.x11_id(&surface) {
                self.refresh_name(id);
            }
        }
    }

    fn maximize_request(&mut self, _: XwmId, surface: X11Surface) {
        if let Some(id) = self.x11_id(&surface) {
            self.set_maximized(id, true);
        }
    }

    fn unmaximize_request(&mut self, _: XwmId, surface: X11Surface) {
        if let Some(id) = self.x11_id(&surface) {
            self.set_maximized(id, false);
        }
    }

    fn fullscreen_request(&mut self, _: XwmId, surface: X11Surface) {
        if let Some(id) = self.x11_id(&surface) {
            self.set_fullscreen(id, None);
        }
    }

    fn unfullscreen_request(&mut self, _: XwmId, surface: X11Surface) {
        if let Some(id) = self.x11_id(&surface) {
            self.unset_fullscreen(id);
        }
    }

    fn minimize_request(&mut self, _: XwmId, surface: X11Surface) {
        if let Some(id) = self.x11_id(&surface) {
            self.set_minimized(id, true);
        }
    }

    fn unminimize_request(&mut self, _: XwmId, surface: X11Surface) {
        if let Some(id) = self.x11_id(&surface) {
            self.activate(id);
        }
    }

    fn resize_request(&mut self, _: XwmId, surface: X11Surface, _: u32, edge: ResizeEdge) {
        use ResizeEdge as E;
        let edges = Edges {
            left: matches!(edge, E::Left | E::TopLeft | E::BottomLeft),
            right: matches!(edge, E::Right | E::TopRight | E::BottomRight),
            top: matches!(edge, E::Top | E::TopLeft | E::TopRight),
            bottom: matches!(edge, E::Bottom | E::BottomLeft | E::BottomRight),
        };
        if let Some(id) = self.x11_id(&surface).filter(|_| self.pointer.is_grabbed()) {
            self.start_client_grab(id, Some(edges));
        }
    }

    fn move_request(&mut self, _: XwmId, surface: X11Surface, _: u32) {
        if let Some(id) = self.x11_id(&surface).filter(|_| self.pointer.is_grabbed()) {
            self.start_client_grab(id, None);
        }
    }

    /// X11 apps can only read the clipboard while you're using one of them.
    fn allow_selection_access(&mut self, _: XwmId, _: SelectionTarget) -> bool {
        self.x11_has_focus()
    }

    fn send_selection(&mut self, _: XwmId, which: SelectionTarget, mime_type: String, fd: OwnedFd) {
        let result = match which {
            SelectionTarget::Clipboard => {
                request_data_device_client_selection(&self.seat, mime_type, fd)
                    .map_err(|e| e.to_string())
            }
            SelectionTarget::Primary => request_primary_client_selection(&self.seat, mime_type, fd)
                .map_err(|e| e.to_string()),
        };
        if let Err(error) = result {
            tracing::warn!("couldn't give the clipboard to an X11 app: {error}");
        }
    }

    fn new_selection(&mut self, _: XwmId, which: SelectionTarget, mime_types: Vec<String>) {
        if !self.x11_has_focus() {
            return;
        }
        match which {
            SelectionTarget::Clipboard => {
                set_data_device_selection(&self.dh, &self.seat, mime_types, ());
            }
            SelectionTarget::Primary => {
                set_primary_selection(&self.dh, &self.seat, mime_types, ());
            }
        }
    }

    fn cleared_selection(&mut self, _: XwmId, which: SelectionTarget) {
        match which {
            SelectionTarget::Clipboard => {
                if current_data_device_selection_userdata(&self.seat).is_some() {
                    clear_data_device_selection(&self.dh, &self.seat);
                }
            }
            SelectionTarget::Primary => {
                if current_primary_selection_userdata(&self.seat).is_some() {
                    clear_primary_selection(&self.dh, &self.seat);
                }
            }
        }
    }

    fn disconnected(&mut self, _: XwmId) {
        tracing::warn!("XWayland stopped, so X11 apps are gone");
        self.xwm = None;
        self.xdisplay = None;
        self.windows.retain(|win| win.window.is_wayland());
        self.focus_top();
    }
}
