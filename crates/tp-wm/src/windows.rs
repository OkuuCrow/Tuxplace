//! Keeps track of windows: where they are, which one is active and which are hidden.

use smithay::desktop::{layer_map_for_output, Window};
use smithay::output::Output;
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State as XdgState;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::Resource;
use smithay::utils::{IsAlive, Logical, Point, Rectangle, Size, SERIAL_COUNTER};
use smithay::wayland::compositor::with_states;
use smithay::wayland::foreign_toplevel_list::ForeignToplevelHandle;
use smithay::wayland::seat::WaylandFocus;
use smithay::wayland::shell::xdg::{SurfaceCachedState, XdgToplevelSurfaceData};
use smithay::xwayland::X11Surface;
use tp_common::bus::WindowInfo;
use tp_common::skin::TitleButton;

use crate::focus::KeyFocus;
use crate::frame::{self, Edges, Frame, Look};
use crate::state::State;

pub type WinId = u32;

/// A window's left or top side is being dragged, so the other side has to stay put.
#[derive(Clone, Copy, Debug)]
pub struct Anchor {
    pub edges: Edges,
    pub right: i32,
    pub bottom: i32,
}

pub struct Win {
    pub id: WinId,
    pub window: Window,
    /// The top left corner of the inside, not of the frame.
    pub loc: Point<i32, Logical>,
    pub desktop: u32,
    /// It has a picture and a place on the desktop.
    pub placed: bool,
    pub minimized: bool,
    pub maximized: bool,
    /// Which half or quarter of the screen it's snapped to.
    pub snapped: Option<Rectangle<i32, Logical>>,
    pub fullscreen: Option<Output>,
    /// Where it was before it got maximized.
    pub restore: Option<Rectangle<i32, Logical>>,
    pub anchor: Option<Anchor>,
    /// Menus and tooltips from X11 apps. They have no frame and can't be managed.
    pub unmanaged: bool,
    pub title: String,
    pub app_id: String,
    pub pressed: Option<TitleButton>,
    pub frame: Frame,
    pub list_handle: Option<ForeignToplevelHandle>,
}

impl Win {
    pub fn new(id: WinId, window: Window, desktop: u32, unmanaged: bool) -> Self {
        Self {
            id,
            window,
            loc: (0, 0).into(),
            desktop,
            placed: false,
            minimized: false,
            maximized: false,
            snapped: None,
            fullscreen: None,
            restore: None,
            anchor: None,
            unmanaged,
            title: String::new(),
            app_id: String::new(),
            pressed: None,
            frame: Frame::default(),
            list_handle: None,
        }
    }

    pub fn size(&self) -> Size<i32, Logical> {
        self.window.geometry().size
    }

    /// The area of the window without its frame.
    pub fn inside(&self) -> Rectangle<i32, Logical> {
        Rectangle::new(self.loc, self.size())
    }

    pub fn has_frame(&self) -> bool {
        !self.unmanaged && self.fullscreen.is_none()
    }

    pub fn focus(&self) -> Option<KeyFocus> {
        match self.window.x11_surface() {
            Some(surface) => Some(KeyFocus::X11(surface.clone())),
            None => Some(KeyFocus::Wayland(self.window.wl_surface()?.into_owned())),
        }
    }

    pub fn is_surface(&self, surface: &WlSurface) -> bool {
        self.window.wl_surface().as_deref() == Some(surface)
    }

    pub fn is_x11(&self, surface: &X11Surface) -> bool {
        self.window.x11_surface() == Some(surface)
    }

    /// The smallest and largest size it allows. 0 means there's no limit.
    pub fn limits(&self) -> (Size<i32, Logical>, Size<i32, Logical>) {
        if let Some(surface) = self.window.x11_surface() {
            return (
                surface.min_size().unwrap_or_default(),
                surface.max_size().unwrap_or_default(),
            );
        }
        self.window
            .wl_surface()
            .map(|surface| {
                with_states(&surface, |states| {
                    let mut cached = states.cached_state.get::<SurfaceCachedState>();
                    let state = cached.current();
                    (state.min_size, state.max_size)
                })
            })
            .unwrap_or_default()
    }

    pub fn can_resize(&self) -> bool {
        let (min, max) = self.limits();
        !self.maximized && (max.w == 0 || max.h == 0 || min != max)
    }

    /// Asks the app for a new size, and moves X11 windows right away.
    pub fn configure(&self, size: Option<Size<i32, Logical>>) {
        if let Some(toplevel) = self.window.toplevel() {
            toplevel.with_pending_state(|state| {
                state.size = size;
                let set =
                    |state: &mut smithay::wayland::shell::xdg::ToplevelStateSet, which, on| {
                        if on {
                            state.set(which);
                        } else {
                            state.unset(which);
                        }
                    };
                set(&mut state.states, XdgState::Maximized, self.maximized);
                set(
                    &mut state.states,
                    XdgState::Fullscreen,
                    self.fullscreen.is_some(),
                );
                // Tiled windows don't draw their own shadows and round corners, and those
                // would look silly inside our frame.
                for side in [
                    XdgState::TiledLeft,
                    XdgState::TiledRight,
                    XdgState::TiledTop,
                    XdgState::TiledBottom,
                ] {
                    set(&mut state.states, side, true);
                }
            });
            if toplevel.is_initial_configure_sent() {
                toplevel.send_pending_configure();
            }
        } else if let Some(surface) = self.window.x11_surface() {
            let size = size.unwrap_or_else(|| surface.geometry().size);
            let _ = surface.set_maximized(self.maximized);
            let _ = surface.set_fullscreen(self.fullscreen.is_some());
            if let Err(error) = surface.configure(Rectangle::new(self.loc, size)) {
                tracing::warn!("couldn't move an X11 window: {error}");
            }
        }
    }
}

impl State {
    pub fn win(&self, id: WinId) -> Option<&Win> {
        self.windows.iter().find(|win| win.id == id)
    }

    pub fn win_mut(&mut self, id: WinId) -> Option<&mut Win> {
        self.windows.iter_mut().find(|win| win.id == id)
    }

    pub fn win_for_surface(&self, surface: &WlSurface) -> Option<&Win> {
        self.windows.iter().find(|win| win.is_surface(surface))
    }

    /// Windows you can see right now, from bottom to top.
    pub fn visible_windows(&self) -> impl DoubleEndedIterator<Item = &Win> {
        let desktop = self.desktop;
        self.windows.iter().filter(move |win| {
            win.placed && !win.minimized && (win.unmanaged || win.desktop == desktop)
        })
    }

    pub fn active_id(&self) -> Option<WinId> {
        let focus = self.seat.get_keyboard()?.current_focus()?;
        self.windows
            .iter()
            .find(|win| !win.unmanaged && win.focus().as_ref() == Some(&focus))
            .map(|win| win.id)
    }

    /// Windows for lists and switchers, with the most recent one first.
    pub fn listed_windows(&self) -> impl Iterator<Item = &Win> {
        self.windows
            .iter()
            .rev()
            .filter(|win| win.placed && !win.unmanaged)
    }

    pub fn add_window(&mut self, window: Window, unmanaged: bool) -> WinId {
        let id = self.next_window;
        self.next_window += 1;
        let win = Win::new(id, window, self.desktop, unmanaged);
        if win.window.is_wayland() {
            win.configure(None);
        }
        self.windows.push(win);
        id
    }

    /// Picks a spot for a new window and gives it the keyboard.
    pub fn place_window(&mut self, id: WinId) {
        self.refresh_name(id);
        let Some(screen) = self.current_screen() else {
            return;
        };
        let (usable, desktop) = (screen.usable(), self.desktop);
        let Some(win) = self.win(id) else { return };
        let outside = frame::outer(&self.skin, Rectangle::from_size(win.size())).size;
        let parent = self
            .parent_of(win)
            .map(|parent| frame::outer(&self.skin, parent.inside()));
        let remembered = self.placements.get(&win.app_id).copied();
        let mut spot = if let Some(spot) = remembered {
            spot
        } else if let Some(parent) = parent {
            parent.loc
                + Point::from((
                    (parent.size.w - outside.w) / 2,
                    (parent.size.h - outside.h) / 2,
                ))
        } else {
            let step = self.skin.border + self.skin.title_height + 4;
            let offset = 24 + self.cascade * step;
            self.cascade += 1;
            let fits = offset + step + outside.w.min(usable.size.w / 2) < usable.size.w
                && offset + step + outside.h.min(usable.size.h / 2) < usable.size.h;
            if !fits {
                self.cascade = 0;
            }
            usable.loc + Point::from((offset, offset))
        };
        // The title bar always has to be reachable.
        spot.x = spot
            .x
            .min(usable.loc.x + usable.size.w - outside.w)
            .max(usable.loc.x);
        spot.y = spot
            .y
            .min(usable.loc.y + usable.size.h - outside.h)
            .max(usable.loc.y);
        let (left, top, _, _) = frame::margins(&self.skin);
        let handle = {
            let win = self.win(id).expect("it was here a moment ago");
            self.toplevel_list_state
                .new_toplevel::<Self>(win.title.clone(), win.app_id.clone())
        };
        let Some(win) = self.win_mut(id) else { return };
        win.loc = spot + Point::from((left, top));
        win.desktop = desktop;
        win.placed = true;
        win.list_handle = Some(handle);
        let (maximized, fullscreen) = (win.maximized, win.fullscreen.clone());
        if win.window.is_x11() {
            win.configure(Some(win.size()));
        }
        if let Some(output) = fullscreen {
            self.set_fullscreen(id, Some(output));
        } else if maximized {
            if let Some(win) = self.win_mut(id) {
                win.maximized = false;
            }
            self.set_maximized(id, true);
        }
        self.activate(id);
    }

    fn parent_of(&self, win: &Win) -> Option<&Win> {
        if let Some(toplevel) = win.window.toplevel() {
            let parent = toplevel.parent()?;
            return self.win_for_surface(&parent);
        }
        let parent = win.window.x11_surface()?.is_transient_for()?;
        self.windows.iter().find(|win| {
            win.window
                .x11_surface()
                .is_some_and(|s| s.window_id() == parent)
        })
    }

    /// Asks the app what its window is called.
    pub fn refresh_name(&mut self, id: WinId) {
        let Some(win) = self.win_mut(id) else { return };
        let (title, app_id) = if let Some(surface) = win.window.x11_surface() {
            (surface.title(), surface.class())
        } else if let Some(surface) = win.window.wl_surface() {
            with_states(&surface, |states| {
                let data = states.data_map.get::<XdgToplevelSurfaceData>();
                data.map(|data| {
                    let data = data.lock().unwrap();
                    (
                        data.title.clone().unwrap_or_default(),
                        data.app_id.clone().unwrap_or_default(),
                    )
                })
            })
            .unwrap_or_default()
        } else {
            return;
        };
        if win.title == title && win.app_id == app_id {
            return;
        }
        win.title = title;
        win.app_id = app_id;
        if let Some(handle) = &win.list_handle {
            handle.send_title(&win.title);
            handle.send_app_id(&win.app_id);
            handle.send_done();
        }
        self.windows_changed();
        self.redraw();
    }

    /// Raises a window, shows it if it was hidden, and gives it the keyboard.
    pub fn activate(&mut self, id: WinId) {
        if self.locked {
            return;
        }
        let Some(index) = self.windows.iter().position(|win| win.id == id) else {
            return;
        };
        if !self.windows[index].placed {
            return;
        }
        self.desktop = self.windows[index].desktop;
        self.set_minimized(id, false);
        let win = self.windows.remove(index);
        // Dialogs stay above the window they belong to.
        self.windows.push(win);
        let parent = self.windows.last().and_then(|win| win.focus());
        let children: Vec<WinId> = self
            .windows
            .iter()
            .filter(|win| {
                win.id != id
                    && self
                        .parent_of(win)
                        .is_some_and(|other| other.focus() == parent)
            })
            .map(|win| win.id)
            .collect();
        for child in children {
            if let Some(index) = self.windows.iter().position(|win| win.id == child) {
                let win = self.windows.remove(index);
                self.windows.push(win);
            }
        }
        if let Some(wm) = &mut self.xwm {
            if let Some(surface) = self
                .windows
                .iter()
                .find(|win| win.id == id)
                .and_then(|win| win.window.x11_surface())
            {
                let _ = wm.raise_window(surface);
            }
        }
        self.focus_window(Some(id));
    }

    /// Gives the keyboard to a window without raising it.
    pub fn focus_window(&mut self, id: Option<WinId>) {
        let focus = id.and_then(|id| self.win(id)?.focus());
        self.set_key_focus(focus);
    }

    pub fn set_key_focus(&mut self, focus: Option<KeyFocus>) {
        let focus = if self.locked {
            self.screens
                .iter()
                .find_map(|screen| screen.lock_surface.as_ref())
                .map(|surface| KeyFocus::Wayland(surface.wl_surface().clone()))
        } else {
            self.exclusive_layer().map(KeyFocus::Wayland).or(focus)
        };
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        for win in &self.windows {
            let active = focus.is_some() && win.focus() == focus;
            if win.window.set_activated(active) {
                if let Some(toplevel) = win.window.toplevel() {
                    if toplevel.is_initial_configure_sent() {
                        toplevel.send_pending_configure();
                    }
                }
            }
        }
        keyboard.set_focus(self, focus, SERIAL_COUNTER.next_serial());
        self.windows_changed();
        self.redraw();
    }

    /// Picks the next window after the active one went away.
    pub fn focus_top(&mut self) {
        let top = self
            .visible_windows()
            .rev()
            .find(|win| !win.unmanaged)
            .map(|win| win.id);
        match top {
            Some(id) => self.activate(id),
            None => self.set_key_focus(None),
        }
    }

    pub fn set_minimized(&mut self, id: WinId, minimized: bool) {
        let Some(win) = self.win_mut(id) else { return };
        if win.minimized == minimized || win.unmanaged {
            return;
        }
        win.minimized = minimized;
        if let Some(toplevel) = win.window.toplevel() {
            toplevel.with_pending_state(|state| {
                if minimized {
                    state.states.set(XdgState::Suspended);
                } else {
                    state.states.unset(XdgState::Suspended);
                }
            });
            toplevel.send_pending_configure();
        } else if let Some(surface) = win.window.x11_surface() {
            let _ = surface.set_suspended(minimized);
        }
        if minimized {
            self.focus_top();
        }
        self.windows_changed();
        self.redraw();
    }

    fn screen_of(&self, win: &Win) -> Option<&crate::state::Screen> {
        let middle = win.loc + Point::from((win.size().w / 2, win.size().h / 2));
        self.screen_at(middle.to_f64())
            .or_else(|| self.screen_at(win.loc.to_f64()))
            .or_else(|| self.current_screen())
    }

    /// Puts a window in an area, counting its frame.
    fn fill_area(&mut self, id: WinId, area: Rectangle<i32, Logical>) {
        let inside = frame::inner(&self.skin, area);
        if let Some(win) = self.win_mut(id) {
            win.loc = inside.loc;
            win.anchor = None;
            win.configure(Some(inside.size));
        }
        self.redraw();
    }

    pub fn set_maximized(&mut self, id: WinId, maximized: bool) {
        let Some(win) = self.win(id) else { return };
        if win.unmanaged || (win.maximized == maximized && win.snapped.is_none()) {
            if let Some(toplevel) = win.window.toplevel() {
                // The protocol wants an answer even when nothing changes.
                if toplevel.is_initial_configure_sent() {
                    toplevel.send_configure();
                }
            }
            return;
        }
        let area = self.screen_of(win).map(|screen| screen.usable());
        let Some(win) = self.win_mut(id) else { return };
        win.snapped = None;
        win.maximized = maximized;
        if !win.placed {
            return;
        }
        if maximized {
            if win.restore.is_none() {
                win.restore = Some(win.inside());
            }
            if let Some(area) = area {
                self.fill_area(id, area);
            }
        } else {
            self.put_back(id);
        }
        self.windows_changed();
    }

    fn put_back(&mut self, id: WinId) {
        let Some(win) = self.win_mut(id) else { return };
        win.anchor = None;
        let old = win.restore.take();
        if let Some(old) = old {
            win.loc = old.loc;
        }
        win.configure(old.map(|old| old.size));
        self.redraw();
    }

    /// Fits a window into half of the screen. Pushing it back the other way undoes that.
    pub fn snap(&mut self, id: WinId, side: Edges) {
        let Some(win) = self.win(id) else { return };
        let Some(area) = self.screen_of(win).map(|screen| screen.usable()) else {
            return;
        };
        if side.top {
            self.set_maximized(id, true);
            return;
        }
        if side.bottom {
            if win.maximized || win.snapped.is_some() {
                self.set_maximized(id, false);
            } else {
                self.set_minimized(id, true);
            }
            return;
        }
        let half = area.size.w / 2;
        let x = if side.left {
            area.loc.x
        } else {
            area.loc.x + half
        };
        let target = Rectangle::new((x, area.loc.y).into(), (half, area.size.h).into());
        let Some(win) = self.win_mut(id) else { return };
        if win.restore.is_none() {
            win.restore = Some(win.inside());
        }
        win.maximized = false;
        win.snapped = Some(target);
        self.fill_area(id, target);
        self.windows_changed();
    }

    pub fn set_fullscreen(&mut self, id: WinId, output: Option<Output>) {
        let Some(win) = self.win(id) else { return };
        let Some(output) = output.or_else(|| Some(self.screen_of(win)?.output.clone())) else {
            return;
        };
        let area = self.screen_for_output(&output).map(|screen| screen.area());
        let Some(win) = self.win_mut(id) else { return };
        if win.restore.is_none() && win.placed && !win.maximized {
            win.restore = Some(win.inside());
        }
        win.fullscreen = Some(output);
        win.anchor = None;
        if let Some(area) = area {
            win.loc = area.loc;
            win.configure(Some(area.size));
        }
        self.windows_changed();
        self.redraw();
    }

    pub fn unset_fullscreen(&mut self, id: WinId) {
        let Some(win) = self.win_mut(id) else { return };
        if win.fullscreen.take().is_none() {
            return;
        }
        if win.maximized {
            win.maximized = false;
            self.set_maximized(id, true);
        } else {
            self.put_back(id);
        }
        self.windows_changed();
        self.redraw();
    }

    pub fn close_window(&mut self, id: WinId) {
        let Some(win) = self.win(id) else { return };
        if let Some(toplevel) = win.window.toplevel() {
            toplevel.send_close();
        } else if let Some(surface) = win.window.x11_surface() {
            let _ = surface.close();
        }
    }

    pub fn switch_desktop(&mut self, index: u32) {
        let count = self.config.windows.desktops.max(1);
        if index >= count || index == self.desktop || self.locked {
            return;
        }
        self.desktop = index;
        self.focus_top();
        self.windows_changed();
        self.redraw();
    }

    pub fn move_to_desktop(&mut self, id: WinId, index: u32) {
        if index >= self.config.windows.desktops.max(1) {
            return;
        }
        if let Some(win) = self.win_mut(id) {
            win.desktop = index;
        }
        self.focus_top();
        self.windows_changed();
        self.redraw();
    }

    /// Makes maximized and fullscreen windows fit again after a panel or screen changed.
    pub fn refit_windows(&mut self) {
        let ids: Vec<WinId> = self.windows.iter().map(|win| win.id).collect();
        for id in ids {
            let Some(win) = self.win(id) else { continue };
            if !win.placed || win.unmanaged {
                continue;
            }
            if let Some(output) = win.fullscreen.clone() {
                if self.screen_for_output(&output).is_some() {
                    self.set_fullscreen(id, Some(output));
                } else {
                    self.unset_fullscreen(id);
                }
                continue;
            }
            let Some(usable) = self.screen_of(win).map(|screen| screen.usable()) else {
                continue;
            };
            if win.maximized {
                self.fill_area(id, usable);
            } else if self.screen_at(win.loc.to_f64()).is_none() {
                // Its screen is gone, so bring it back to one that's still here.
                let (left, top, _, _) = frame::margins(&self.skin);
                if let Some(win) = self.win_mut(id) {
                    win.loc = usable.loc + Point::from((left + 24, top + 24));
                    if win.window.is_x11() {
                        win.configure(Some(win.size()));
                    }
                }
            }
        }
    }

    /// Runs when an app shows new content in its window.
    pub fn window_committed(&mut self, id: WinId, has_content: bool) {
        let Some(win) = self.win_mut(id) else { return };
        if !has_content {
            if win.placed && win.window.is_wayland() {
                win.placed = false;
                win.list_handle = None;
                self.focus_top();
                self.windows_changed();
                self.redraw();
            }
            return;
        }
        if !win.placed {
            self.place_window(id);
            return;
        }
        let size = win.size();
        if let Some(anchor) = win.anchor {
            if anchor.edges.left {
                win.loc.x = anchor.right - size.w;
            }
            if anchor.edges.top {
                win.loc.y = anchor.bottom - size.h;
            }
        }
        self.redraw();
    }

    pub fn drop_dead_windows(&mut self) {
        let before = self.windows.len();
        self.windows.retain(|win| win.window.alive());
        if self.windows.len() != before {
            if self.active_id().is_none() {
                self.focus_top();
            }
            self.windows_changed();
            self.redraw();
        }
        for screen in &self.screens {
            layer_map_for_output(&screen.output).cleanup();
        }
    }

    pub fn window_infos(&self) -> Vec<WindowInfo> {
        let active = self.active_id();
        let (left, top, _, _) = frame::margins(&self.skin);
        let mut list: Vec<WindowInfo> = self
            .listed_windows()
            .map(|win| WindowInfo {
                id: win.id,
                title: win.title.clone(),
                app_id: win.app_id.clone(),
                active: active == Some(win.id),
                minimized: win.minimized,
                maximized: win.maximized,
                desktop: win.desktop,
                x: win.loc.x - left,
                y: win.loc.y - top,
            })
            .collect();
        // Buttons in a panel shouldn't jump around, so this order never changes.
        list.sort_by_key(|info| info.id);
        list
    }

    /// Tells everyone who shows a window list that it's different now.
    pub fn windows_changed(&mut self) {
        self.foreign.changed = true;
    }

    pub fn flush_window_changes(&mut self) {
        if !std::mem::take(&mut self.foreign.changed) {
            return;
        }
        let infos = self.window_infos();
        self.update_foreign_toplevels(&infos);
        let desktops = (self.desktop, self.config.windows.desktops.max(1));
        if let Some(bus) = &self.bus {
            bus.publish(infos, desktops);
        }
        self.update_output_membership();
    }

    /// Apps need to know which screens they're on, mostly to pick the right scale.
    fn update_output_membership(&self) {
        use smithay::desktop::space::SpaceElement;
        for win in self.windows.iter().filter(|win| win.placed) {
            for screen in &self.screens {
                let bounds = win.inside();
                match screen.area().intersection(bounds) {
                    Some(mut overlap) if !win.minimized => {
                        overlap.loc -= bounds.loc;
                        win.window.output_enter(&screen.output, overlap);
                    }
                    _ => win.window.output_leave(&screen.output),
                }
            }
            win.window.refresh();
        }
    }

    /// Redraws every frame that changed.
    pub fn update_frames(&mut self, scale: f64) {
        let active = self.active_id();
        for win in &mut self.windows {
            if !win.placed || win.minimized || !win.has_frame() {
                continue;
            }
            let look = Look {
                size: frame::outer(&self.skin, win.inside()).size,
                title: win.title.clone(),
                active: active == Some(win.id),
                maximized: win.maximized,
                pressed: win.pressed,
                title_color: self.config.windows.title_colors.get(&win.app_id).copied(),
                title_font: self.config.windows.title_fonts.get(&win.app_id).cloned(),
                scale,
            };
            win.frame.update(look, &self.skin, &mut self.fonts);
        }
    }

    /// Finds the client's process, for "end this program" in the window menu.
    pub fn is_same_client(&self, id: WinId, surface: &WlSurface) -> bool {
        self.win(id)
            .and_then(|win| win.window.wl_surface())
            .is_some_and(|own| own.id().same_client_as(&surface.id()))
    }
}
