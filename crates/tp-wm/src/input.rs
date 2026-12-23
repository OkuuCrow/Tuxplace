//! Turns mouse and keyboard events into things that happen.

use std::time::{Duration, Instant};

use smithay::backend::input::{
    AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, GestureBeginEvent,
    GestureEndEvent, GesturePinchUpdateEvent as _, GestureSwipeUpdateEvent as _, InputBackend,
    InputEvent, KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent,
    PointerMotionEvent, TouchEvent,
};
use smithay::desktop::{layer_map_for_output, WindowSurfaceType};
use smithay::input::keyboard::{keysyms, FilterResult, Keycode, Keysym, ModifiersState};
use smithay::input::pointer::{
    AxisFrame, ButtonEvent, GestureHoldBeginEvent, GestureHoldEndEvent, GesturePinchBeginEvent,
    GesturePinchEndEvent, GesturePinchUpdateEvent, GestureSwipeBeginEvent, GestureSwipeEndEvent,
    GestureSwipeUpdateEvent, MotionEvent, RelativeMotionEvent,
};
use smithay::input::touch::{DownEvent, MotionEvent as TouchMotion, UpEvent};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Point, Rectangle, SERIAL_COUNTER};
use smithay::wayland::keyboard_shortcuts_inhibit::KeyboardShortcutsInhibitorSeat;
use smithay::wayland::pointer_constraints::{with_pointer_constraint, PointerConstraint};
use smithay::wayland::seat::WaylandFocus;
use smithay::wayland::shell::wlr_layer::Layer;

use crate::focus::KeyFocus;
use crate::frame::{self, Edges, Part};
use crate::menu::{Action, Kind};
use crate::state::{run_ctl, State};
use crate::windows::{Anchor, WinId};
use tp_common::skin::TitleButton;
use tp_common::spawn;

pub const BTN_LEFT: u32 = 0x110;
pub const BTN_RIGHT: u32 = 0x111;
pub const BTN_MIDDLE: u32 = 0x112;

/// What the mouse or arrow keys are busy with.
#[derive(Clone, Copy, Debug)]
pub enum Grab {
    None,
    /// The offset is from the pointer to the window's corner.
    Move {
        id: WinId,
        offset: Point<f64, Logical>,
    },
    Resize {
        id: WinId,
        edges: Edges,
        from: Point<f64, Logical>,
        start: Rectangle<i32, Logical>,
    },
    TitleButton {
        id: WinId,
        button: TitleButton,
    },
    Keys {
        id: WinId,
        resize: bool,
        start: Rectangle<i32, Logical>,
    },
}

/// What's under the pointer.
pub enum Hit {
    /// A window's own content, if there's an id, or a panel or the desktop if there isn't.
    Surface(WlSurface, Point<f64, Logical>, Option<WinId>, Option<Layer>),
    Frame(WinId, Part),
    Nothing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shortcut {
    Do(Action),
    WindowList,
    Switch(isize),
    NextWindow,
    Lock,
    Drives,
    QuickMenu,
    Snap(Edges),
    Desktop(u32),
    DesktopStep(i32),
    Screenshot,
    Terminal,
    Media(&'static [&'static str]),
    Console(i32),
    MenuStep(isize),
    MenuPick,
    MenuClose,
    KeyGrab(i32, i32),
    KeyGrabEnd(bool),
    Nothing,
}

impl State {
    pub fn hit_test(&self, point: Point<f64, Logical>) -> Hit {
        let Some(screen) = self.screen_at(point) else {
            return Hit::Nothing;
        };
        if self.locked {
            return match &screen.lock_surface {
                Some(lock) => Hit::Surface(
                    lock.wl_surface().clone(),
                    screen.area().loc.to_f64(),
                    None,
                    None,
                ),
                None => Hit::Nothing,
            };
        }
        let on_layer = |layer: Layer| {
            let map = layer_map_for_output(&screen.output);
            let found = map.layers_on(layer).rev().find_map(|surface| {
                let origin = (map.layer_geometry(surface)?.loc + screen.area().loc).to_f64();
                let (found, offset) =
                    surface.surface_under(point - origin, WindowSurfaceType::ALL)?;
                Some(Hit::Surface(
                    found,
                    origin + offset.to_f64(),
                    None,
                    Some(layer),
                ))
            });
            found
        };
        let covered = self.is_covered(screen);
        if let Some(hit) = on_layer(Layer::Overlay) {
            return hit;
        }
        if !covered {
            if let Some(hit) = on_layer(Layer::Top) {
                return hit;
            }
        }
        for win in self.visible_windows().rev() {
            let origin = (win.loc - win.window.geometry().loc).to_f64();
            if let Some((surface, offset)) = win
                .window
                .surface_under(point - origin, WindowSurfaceType::ALL)
            {
                return Hit::Surface(surface, origin + offset.to_f64(), Some(win.id), None);
            }
            if win.has_frame() {
                let outside = frame::outer(&self.skin, win.inside());
                let spot = point.to_i32_floor() - outside.loc;
                if !win.inside().contains(point.to_i32_floor()) {
                    if let Some(part) =
                        frame::part_at(&self.skin, outside.size, spot, win.can_resize())
                    {
                        return Hit::Frame(win.id, part);
                    }
                } else {
                    // The app's content doesn't take clicks here, but the window is in
                    // the way, so nothing below it should get them.
                    return Hit::Nothing;
                }
            }
        }
        on_layer(Layer::Bottom)
            .or_else(|| on_layer(Layer::Background))
            .unwrap_or(Hit::Nothing)
    }

    /// Tells apps where the pointer is, after a menu closed or a window moved.
    pub fn refresh_pointer(&mut self) {
        let location = self.pointer.current_location();
        self.pointer_moved(location, self.clock.now().as_millis());
    }

    pub fn pointer_moved(&mut self, location: Point<f64, Logical>, time: u32) {
        let location = self.clamp(location);
        self.redraw();
        let mut focus = None;
        if let Some(menu) = &mut self.menu {
            let hover = menu.item_at(location);
            if hover.is_some() || menu.kind == Kind::System {
                menu.set_hover(hover);
            }
            self.frame_cursor = Some("default");
        } else {
            match self.grab {
                Grab::Move { id, offset } => self.drag_window(id, location - offset),
                Grab::Resize {
                    id,
                    edges,
                    from,
                    start,
                } => {
                    self.resize_window(id, edges, start, (location - from).to_i32_round());
                }
                Grab::TitleButton { id, button } => {
                    let over = matches!(
                        self.hit_test(location),
                        Hit::Frame(hit, Part::Button(under)) if hit == id && under == button
                    );
                    if let Some(win) = self.win_mut(id) {
                        win.pressed = over.then_some(button);
                    }
                }
                Grab::Keys { .. } => {}
                Grab::None => match self.hit_test(location) {
                    Hit::Surface(surface, origin, _, _) => {
                        self.frame_cursor = None;
                        focus = Some((surface, origin));
                    }
                    Hit::Frame(_, Part::Edge(edges)) => self.frame_cursor = Some(edges.cursor()),
                    Hit::Frame(..) | Hit::Nothing => self.frame_cursor = Some("default"),
                },
            }
        }
        let event = MotionEvent {
            location,
            serial: SERIAL_COUNTER.next_serial(),
            time,
        };
        let pointer = self.pointer.clone();
        // Smithay throws away the first move after an app's menu closed. A mouse sends the
        // next one right away, but a tablet doesn't, and then a click lands in the old spot.
        if let Some(grab) = self.popup_grab.take_if(|grab| grab.has_ended()) {
            if pointer.has_grab(grab.serial()) {
                pointer.unset_grab(self, event.serial, time);
            }
        }
        pointer.motion(self, focus, &event);
        pointer.frame(self);
        self.activate_constraint();
    }

    /// Games lock the pointer in place. That starts once the pointer is over them.
    fn activate_constraint(&mut self) {
        let Some(surface) = self.pointer.current_focus() else {
            return;
        };
        let pointer = self.pointer.clone();
        with_pointer_constraint(&surface, &pointer, |constraint| {
            if let Some(constraint) = constraint {
                if !constraint.is_active() {
                    constraint.activate();
                }
            }
        });
    }

    fn pointer_moved_by(
        &mut self,
        delta: Point<f64, Logical>,
        raw: Point<f64, Logical>,
        time: Duration,
    ) {
        let pointer = self.pointer.clone();
        let old = pointer.current_location();
        let hit = match self.hit_test(old) {
            Hit::Surface(surface, origin, _, _) => Some((surface, origin)),
            _ => None,
        };
        let mut locked = false;
        let mut confined = None;
        if let Some((surface, origin)) = &hit {
            with_pointer_constraint(surface, &pointer, |constraint| {
                let Some(constraint) = constraint.filter(|c| c.is_active()) else {
                    return;
                };
                let inside = constraint
                    .region()
                    .is_none_or(|region| region.contains((old - *origin).to_i32_round()));
                if !inside {
                    return;
                }
                match &*constraint {
                    PointerConstraint::Locked(_) => locked = true,
                    PointerConstraint::Confined(limits) => {
                        confined = Some(limits.region().cloned());
                    }
                }
            });
        }
        pointer.relative_motion(
            self,
            hit.clone(),
            &RelativeMotionEvent {
                delta,
                delta_unaccel: raw,
                utime: time.as_micros() as u64,
            },
        );
        if locked {
            pointer.frame(self);
            return;
        }
        let new = self.clamp(old + delta);
        if let (Some(region), Some((surface, origin))) = (confined, &hit) {
            let stays = matches!(self.hit_test(new), Hit::Surface(other, ..) if other == *surface);
            let allowed =
                region.is_none_or(|region| region.contains((new - *origin).to_i32_round()));
            if !stays || !allowed {
                pointer.frame(self);
                return;
            }
        }
        self.pointer_moved(new, time.as_millis() as u32);
    }

    pub fn button(&mut self, code: u32, pressed: bool, time: u32) {
        let pointer = self.pointer.clone();
        let location = pointer.current_location();
        if pressed {
            // A click also ends moving a window with the arrow keys.
            if matches!(self.grab, Grab::Keys { .. }) {
                self.grab = Grab::None;
            }
            if let Some(menu) = &self.menu {
                if menu.item_at(location).is_some() {
                    return;
                }
                self.close_menu();
            }
            if self.press(code, location) {
                // Apps with an open popup still have to hear about it, so they close it.
                if pointer.is_grabbed() {
                    self.forward_button(code, true, time);
                    self.forward_button(code, false, time);
                }
                return;
            }
        } else {
            if let Some(menu) = &self.menu {
                if menu.item_at(location).is_some() {
                    self.choose_menu_item();
                    self.refresh_pointer();
                    return;
                }
            }
            if self.release() {
                self.refresh_pointer();
                return;
            }
        }
        self.forward_button(code, pressed, time);
    }

    fn forward_button(&mut self, code: u32, pressed: bool, time: u32) {
        let pointer = self.pointer.clone();
        let event = ButtonEvent {
            button: code,
            state: if pressed {
                ButtonState::Pressed
            } else {
                ButtonState::Released
            },
            serial: SERIAL_COUNTER.next_serial(),
            time,
        };
        pointer.button(self, &event);
        pointer.frame(self);
    }

    fn is_double_click(&mut self, code: u32, location: Point<f64, Logical>) -> bool {
        let limit = Duration::from_millis(u64::from(self.config.mouse.double_click_ms));
        let double = self.last_click.take().is_some_and(|(when, button, spot)| {
            button == code
                && when.elapsed() < limit
                && (spot.x - location.x).abs() < 5.0
                && (spot.y - location.y).abs() < 5.0
        });
        if !double {
            self.last_click = Some((Instant::now(), code, location));
        }
        double
    }

    /// Handles a mouse press. Returns true if the app shouldn't get it.
    fn press(&mut self, code: u32, location: Point<f64, Logical>) -> bool {
        if self.locked {
            return false;
        }
        match self.hit_test(location) {
            Hit::Surface(_, _, Some(id), _) => {
                if self.win(id).is_some_and(|win| !win.unmanaged) && self.active_id() != Some(id) {
                    self.activate(id);
                }
                false
            }
            Hit::Surface(surface, _, None, layer) => {
                let desktop = matches!(layer, Some(Layer::Background | Layer::Bottom));
                if desktop && code == BTN_MIDDLE && self.config.windows.middle_click_list {
                    self.open_window_list(Some(location.to_i32_round()), Kind::List);
                    return true;
                }
                self.focus_layer(&surface);
                false
            }
            Hit::Frame(id, part) => {
                let double = self.is_double_click(code, location);
                if self.active_id() != Some(id) {
                    self.activate(id);
                }
                self.press_frame(id, part, code, location, double);
                true
            }
            Hit::Nothing => false,
        }
    }

    fn focus_layer(&mut self, surface: &WlSurface) {
        let wants = self.screens.iter().find_map(|screen| {
            let map = layer_map_for_output(&screen.output);
            let layer = map.layer_for_surface(surface, WindowSurfaceType::ALL)?;
            layer
                .can_receive_keyboard_focus()
                .then(|| layer.wl_surface().clone())
        });
        // When a popup is open, the popup keeps the keyboard.
        let grabbed = self.seat.get_keyboard().is_some_and(|k| k.is_grabbed());
        if let Some(surface) = wants.filter(|_| !grabbed) {
            self.set_key_focus(Some(KeyFocus::Wayland(surface)));
        }
    }

    fn press_frame(
        &mut self,
        id: WinId,
        part: Part,
        code: u32,
        location: Point<f64, Logical>,
        double: bool,
    ) {
        let Some(win) = self.win(id) else { return };
        let (loc, inside, maximized) = (win.loc, win.inside(), win.maximized);
        match (code, part) {
            (BTN_LEFT, Part::Icon) if double => self.close_window(id),
            (BTN_LEFT, Part::Icon) | (BTN_RIGHT, Part::Icon) => {
                self.open_system_menu(id, loc);
            }
            (BTN_LEFT, Part::Title) if double => self.set_maximized(id, !maximized),
            (BTN_LEFT, Part::Title) if !maximized => {
                self.grab = Grab::Move {
                    id,
                    offset: location - loc.to_f64(),
                };
            }
            (BTN_LEFT, Part::Button(button)) => {
                self.grab = Grab::TitleButton { id, button };
                if let Some(win) = self.win_mut(id) {
                    win.pressed = Some(button);
                }
            }
            (BTN_LEFT, Part::Edge(edges)) => {
                self.begin_resize(id, edges);
                self.grab = Grab::Resize {
                    id,
                    edges,
                    from: location,
                    start: inside,
                };
            }
            (BTN_RIGHT, _) => self.open_system_menu(id, location.to_i32_round()),
            _ => {}
        }
        self.redraw();
    }

    /// Handles letting go of a button. Returns true if a frame was using it.
    fn release(&mut self) -> bool {
        let grab = std::mem::replace(&mut self.grab, Grab::None);
        match grab {
            Grab::None => {
                // The press might have opened a menu, and then no app ever saw it.
                return !self.pointer.is_grabbed() && self.menu.is_some();
            }
            Grab::Keys { .. } => {
                self.grab = grab;
                return false;
            }
            Grab::TitleButton { id, button } => {
                let pressed = self.win_mut(id).and_then(|win| win.pressed.take());
                if pressed == Some(button) {
                    self.press_title_button(id, button);
                }
            }
            Grab::Move { .. } => self.windows_changed(),
            Grab::Resize { .. } => self.windows_changed(),
        }
        self.redraw();
        true
    }

    fn begin_resize(&mut self, id: WinId, edges: Edges) {
        if let Some(win) = self.win_mut(id) {
            let inside = win.inside();
            win.snapped = None;
            win.restore = None;
            win.anchor = Some(Anchor {
                edges,
                right: inside.loc.x + inside.size.w,
                bottom: inside.loc.y + inside.size.h,
            });
        }
    }

    /// An app asked to be moved or resized with the mouse button that's already down.
    pub fn start_client_grab(&mut self, id: WinId, edges: Option<Edges>) {
        let location = self.pointer.current_location();
        let Some(win) = self.win(id) else { return };
        let (loc, inside) = (win.loc, win.inside());
        if win.maximized || win.fullscreen.is_some() {
            return;
        }
        let pointer = self.pointer.clone();
        let time = self.clock.now().as_millis();
        pointer.unset_grab(self, SERIAL_COUNTER.next_serial(), time);
        self.grab = match edges {
            None => Grab::Move {
                id,
                offset: location - loc.to_f64(),
            },
            Some(edges) => {
                self.begin_resize(id, edges);
                Grab::Resize {
                    id,
                    edges,
                    from: location,
                    start: inside,
                }
            }
        };
    }

    pub fn start_keyboard_grab(&mut self, id: WinId, resize: bool) {
        let Some(win) = self.win(id) else { return };
        if win.maximized || win.fullscreen.is_some() || (resize && !win.can_resize()) {
            return;
        }
        let start = win.inside();
        if resize {
            let edges = Edges {
                right: true,
                bottom: true,
                ..Edges::default()
            };
            self.begin_resize(id, edges);
        }
        self.grab = Grab::Keys { id, resize, start };
        self.redraw();
    }

    fn drag_window(&mut self, id: WinId, to: Point<f64, Logical>) {
        let Some(usable) = self.current_screen().map(|screen| screen.usable()) else {
            return;
        };
        let (_, top, _, _) = frame::margins(&self.skin);
        let Some(win) = self.win_mut(id) else { return };
        let mut to: Point<i32, Logical> = to.to_i32_round();
        // The title bar can't go under a panel at the top, or you'd never get it back.
        to.y = to.y.max(usable.loc.y + top);
        win.loc = to;
        win.anchor = None;
        win.snapped = None;
        win.restore = None;
        if win.window.is_x11() {
            win.configure(Some(win.size()));
        }
        self.redraw();
    }

    fn resize_window(
        &mut self,
        id: WinId,
        edges: Edges,
        start: Rectangle<i32, Logical>,
        moved: Point<i32, Logical>,
    ) {
        let Some(win) = self.win_mut(id) else { return };
        let (min, max) = win.limits();
        let mut size = start.size;
        if edges.left {
            size.w -= moved.x;
        } else if edges.right {
            size.w += moved.x;
        }
        if edges.top {
            size.h -= moved.y;
        } else if edges.bottom {
            size.h += moved.y;
        }
        let limit = |n: i32, min: i32, max: i32, least: i32| {
            let low = min.max(least);
            n.clamp(low, if max > 0 { max.max(low) } else { i32::MAX })
        };
        size.w = limit(size.w, min.w, max.w, 96);
        size.h = limit(size.h, min.h, max.h, 24);
        if win.window.is_x11() {
            // X11 windows don't wait for the app, so they move right away.
            if edges.left {
                win.loc.x = start.loc.x + start.size.w - size.w;
            }
            if edges.top {
                win.loc.y = start.loc.y + start.size.h - size.h;
            }
        }
        win.configure(Some(size));
        self.redraw();
    }

    pub fn axis(&mut self, frame: AxisFrame) {
        let pointer = self.pointer.clone();
        pointer.axis(self, frame);
        pointer.frame(self);
    }

    pub fn key(&mut self, code: Keycode, state: KeyState, time: u32) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let serial = SERIAL_COUNTER.next_serial();
        let inhibited = keyboard
            .current_focus()
            .and_then(|focus| focus.wl_surface().map(|s| s.into_owned()))
            .and_then(|surface| self.seat.keyboard_shortcuts_inhibitor_for_surface(&surface))
            .is_some_and(|inhibitor| inhibitor.is_active());
        let shortcut = keyboard.input(self, code, state, serial, time, |state, mods, handle| {
            let modified = handle.modified_sym();
            let raw = handle
                .raw_latin_sym_or_raw_current_sym()
                .unwrap_or(modified);
            if handle_state_is_release(state, raw) {
                return FilterResult::Intercept(Shortcut::Nothing);
            }
            let found = state.find_shortcut(mods, raw, modified, inhibited);
            match found {
                Some(shortcut) => FilterResult::Intercept(shortcut),
                None => FilterResult::Forward,
            }
        });
        if state == KeyState::Pressed {
            if let Some(shortcut) = shortcut {
                let sym = keyboard.with_xkb_state(self, |context| {
                    let xkb = context.xkb().lock().unwrap();
                    let layout = xkb.active_layout();
                    xkb.raw_syms_for_key_in_layout(code, layout)
                        .first()
                        .copied()
                });
                self.suppressed_keys.extend(sym);
                self.do_shortcut(shortcut);
            }
        }
        // Letting go of Alt picks the window in the switcher.
        let alt = keyboard.modifier_state().alt;
        if !alt
            && self
                .menu
                .as_ref()
                .is_some_and(|menu| menu.kind == Kind::Switcher)
        {
            self.choose_menu_item();
        }
    }

    fn find_shortcut(
        &self,
        mods: &ModifiersState,
        raw: Keysym,
        modified: Keysym,
        inhibited: bool,
    ) -> Option<Shortcut> {
        let console = modified.raw();
        if (keysyms::KEY_XF86Switch_VT_1..=keysyms::KEY_XF86Switch_VT_12).contains(&console) {
            return Some(Shortcut::Console(
                (console - keysyms::KEY_XF86Switch_VT_1 + 1) as i32,
            ));
        }
        let media: Option<&'static [&'static str]> = match modified {
            Keysym::XF86_AudioRaiseVolume => Some(&["volume", "up"]),
            Keysym::XF86_AudioLowerVolume => Some(&["volume", "down"]),
            Keysym::XF86_AudioMute => Some(&["volume", "mute"]),
            Keysym::XF86_MonBrightnessUp => Some(&["brightness", "up"]),
            Keysym::XF86_MonBrightnessDown => Some(&["brightness", "down"]),
            _ => None,
        };
        if let Some(args) = media {
            return Some(Shortcut::Media(args));
        }
        if self.locked {
            return None;
        }
        if let Some(menu) = &self.menu {
            let back = mods.shift;
            return Some(match raw {
                Keysym::Up => Shortcut::MenuStep(-1),
                Keysym::Down => Shortcut::MenuStep(1),
                Keysym::Tab | Keysym::ISO_Left_Tab => Shortcut::MenuStep(if back { -1 } else { 1 }),
                Keysym::Return | Keysym::KP_Enter | Keysym::space => Shortcut::MenuPick,
                Keysym::Escape if menu.kind == Kind::System || !mods.ctrl => Shortcut::MenuClose,
                // Modifiers still have to reach the keyboard state.
                Keysym::Alt_L
                | Keysym::Alt_R
                | Keysym::Control_L
                | Keysym::Control_R
                | Keysym::Shift_L
                | Keysym::Shift_R
                | Keysym::Super_L
                | Keysym::Super_R => {
                    return None;
                }
                _ => Shortcut::Nothing,
            });
        }
        if let Grab::Keys { .. } = self.grab {
            let step = if mods.ctrl { 1 } else { 10 };
            return Some(match raw {
                Keysym::Left => Shortcut::KeyGrab(-step, 0),
                Keysym::Right => Shortcut::KeyGrab(step, 0),
                Keysym::Up => Shortcut::KeyGrab(0, -step),
                Keysym::Down => Shortcut::KeyGrab(0, step),
                Keysym::Return | Keysym::KP_Enter => Shortcut::KeyGrabEnd(true),
                Keysym::Escape => Shortcut::KeyGrabEnd(false),
                _ => return None,
            });
        }
        if inhibited {
            return None;
        }
        let side = |left, right, top, bottom| {
            Some(Shortcut::Snap(Edges {
                left,
                right,
                top,
                bottom,
            }))
        };
        let on_active =
            |action: fn(WinId) -> Action| self.active_id().map(|id| Shortcut::Do(action(id)));
        if mods.logo {
            return match raw {
                Keysym::l => Some(Shortcut::Lock),
                Keysym::e => Some(Shortcut::Drives),
                Keysym::t => Some(Shortcut::Terminal),
                Keysym::space => Some(Shortcut::QuickMenu),
                Keysym::Left if self.config.windows.snap => side(true, false, false, false),
                Keysym::Right if self.config.windows.snap => side(false, true, false, false),
                Keysym::Up if self.config.windows.snap => side(false, false, true, false),
                Keysym::Down if self.config.windows.snap => side(false, false, false, true),
                _ => {
                    let digit = raw.key_char().and_then(|c| c.to_digit(10))?;
                    (1..=9)
                        .contains(&digit)
                        .then(|| Shortcut::Desktop(digit - 1))
                }
            };
        }
        if mods.ctrl && mods.alt {
            return match raw {
                Keysym::Left => Some(Shortcut::DesktopStep(-1)),
                Keysym::Right => Some(Shortcut::DesktopStep(1)),
                _ => None,
            };
        }
        if mods.alt {
            return match raw {
                Keysym::Tab | Keysym::ISO_Left_Tab => {
                    Some(Shortcut::Switch(if mods.shift { -1 } else { 1 }))
                }
                Keysym::Escape => Some(Shortcut::NextWindow),
                Keysym::F4 => on_active(Action::Close),
                Keysym::F5 => on_active(Action::Restore),
                Keysym::F7 => on_active(Action::Move),
                Keysym::F8 => on_active(Action::Resize),
                Keysym::F9 => on_active(Action::Minimize),
                Keysym::F10 => on_active(Action::Maximize),
                _ => None,
            };
        }
        if mods.ctrl && raw == Keysym::Escape {
            return Some(Shortcut::WindowList);
        }
        (raw == Keysym::Print).then_some(Shortcut::Screenshot)
    }

    fn do_shortcut(&mut self, shortcut: Shortcut) {
        match shortcut {
            Shortcut::Do(action) => self.do_action(action),
            Shortcut::WindowList => self.open_window_list(None, Kind::List),
            Shortcut::Switch(by) => {
                self.open_window_list(None, Kind::Switcher);
                // The first one is the window you're already in.
                if let Some(menu) = &mut self.menu {
                    menu.step(by);
                }
            }
            Shortcut::NextWindow => {
                let next = self
                    .visible_windows()
                    .find(|win| !win.unmanaged)
                    .map(|win| win.id);
                if let Some(id) = next {
                    self.activate(id);
                }
            }
            Shortcut::Lock => run_ctl(&["lock"]),
            Shortcut::Drives => run_ctl(&["open", "tp:drives"]),
            Shortcut::QuickMenu => {
                if self.era.quick_menu && self.config.center.quick_menu {
                    if let Some(bus) = &self.bus {
                        bus.quick_menu();
                    }
                }
            }
            Shortcut::Snap(side) => {
                if let Some(id) = self.active_id() {
                    self.snap(id, side);
                }
            }
            Shortcut::Desktop(index) => self.switch_desktop(index),
            Shortcut::DesktopStep(by) => {
                let count = self.config.windows.desktops.max(1) as i32;
                let next = (self.desktop as i32 + by).rem_euclid(count);
                self.switch_desktop(next as u32);
            }
            Shortcut::Screenshot => run_ctl(&["screenshot"]),
            Shortcut::Terminal => {
                if let Err(error) = spawn::words(&spawn::terminal(&[]), None) {
                    tracing::error!("couldn't open a terminal: {error}");
                }
            }
            Shortcut::Media(args) => run_ctl(args),
            Shortcut::Console(number) => self.backend.switch_console(number),
            Shortcut::MenuStep(by) => {
                if let Some(menu) = &mut self.menu {
                    menu.step(by);
                }
                self.redraw();
            }
            Shortcut::MenuPick => self.choose_menu_item(),
            Shortcut::MenuClose => self.close_menu(),
            Shortcut::KeyGrab(x, y) => self.keyboard_grab_step(x, y),
            Shortcut::KeyGrabEnd(keep) => self.end_keyboard_grab(keep),
            Shortcut::Nothing => {}
        }
    }

    fn keyboard_grab_step(&mut self, x: i32, y: i32) {
        let Grab::Keys { id, resize, .. } = self.grab else {
            return;
        };
        let Some(win) = self.win(id) else { return };
        if resize {
            let edges = Edges {
                right: true,
                bottom: true,
                ..Edges::default()
            };
            self.resize_window(id, edges, win.inside(), (x, y).into());
        } else {
            let to = win.loc + Point::from((x, y));
            self.drag_window(id, to.to_f64());
        }
    }

    fn end_keyboard_grab(&mut self, keep: bool) {
        let Grab::Keys { id, start, .. } = std::mem::replace(&mut self.grab, Grab::None) else {
            return;
        };
        if !keep {
            if let Some(win) = self.win_mut(id) {
                win.loc = start.loc;
                win.anchor = None;
                win.configure(Some(start.size));
            }
        }
        self.windows_changed();
        self.redraw();
    }

    /// Where an absolute position, like from a touchscreen, is on the desktop.
    fn absolute<B: InputBackend>(
        &self,
        event: &impl AbsolutePositionEvent<B>,
    ) -> Option<Point<f64, Logical>> {
        let screen = self.screens.first()?;
        let real = screen.real_size;
        let spot = event.position_transformed((real.w, real.h).into());
        Some(crate::render::View::of(screen).to_desktop(screen, spot.x, spot.y))
    }

    pub fn handle_input<B: InputBackend>(&mut self, event: InputEvent<B>) {
        self.activity();
        let pointer = self.pointer.clone();
        let serial = SERIAL_COUNTER.next_serial();
        match event {
            InputEvent::Keyboard { event } => {
                self.key(event.key_code(), event.state(), event.time_msec());
            }
            InputEvent::PointerMotion { event } => {
                let time = Duration::from_micros(event.time());
                self.pointer_moved_by(event.delta(), event.delta_unaccel(), time);
            }
            InputEvent::PointerMotionAbsolute { event } => {
                if let Some(location) = self.absolute(&event) {
                    self.pointer_moved(location, event.time_msec());
                }
            }
            InputEvent::PointerButton { event } => {
                self.button(
                    event.button_code(),
                    event.state() == ButtonState::Pressed,
                    event.time_msec(),
                );
            }
            InputEvent::PointerAxis { event } => self.axis(axis_frame::<B>(&event)),
            InputEvent::GestureSwipeBegin { event } => {
                let begin = GestureSwipeBeginEvent {
                    serial,
                    time: event.time_msec(),
                    fingers: event.fingers(),
                };
                pointer.gesture_swipe_begin(self, &begin);
            }
            InputEvent::GestureSwipeUpdate { event } => {
                let update = GestureSwipeUpdateEvent {
                    time: event.time_msec(),
                    delta: event.delta(),
                };
                pointer.gesture_swipe_update(self, &update);
            }
            InputEvent::GestureSwipeEnd { event } => {
                let end = GestureSwipeEndEvent {
                    serial,
                    time: event.time_msec(),
                    cancelled: event.cancelled(),
                };
                pointer.gesture_swipe_end(self, &end);
            }
            InputEvent::GesturePinchBegin { event } => {
                let begin = GesturePinchBeginEvent {
                    serial,
                    time: event.time_msec(),
                    fingers: event.fingers(),
                };
                pointer.gesture_pinch_begin(self, &begin);
            }
            InputEvent::GesturePinchUpdate { event } => {
                let update = GesturePinchUpdateEvent {
                    time: event.time_msec(),
                    delta: event.delta(),
                    scale: event.scale(),
                    rotation: event.rotation(),
                };
                pointer.gesture_pinch_update(self, &update);
            }
            InputEvent::GesturePinchEnd { event } => {
                let end = GesturePinchEndEvent {
                    serial,
                    time: event.time_msec(),
                    cancelled: event.cancelled(),
                };
                pointer.gesture_pinch_end(self, &end);
            }
            InputEvent::GestureHoldBegin { event } => {
                let begin = GestureHoldBeginEvent {
                    serial,
                    time: event.time_msec(),
                    fingers: event.fingers(),
                };
                pointer.gesture_hold_begin(self, &begin);
            }
            InputEvent::GestureHoldEnd { event } => {
                let end = GestureHoldEndEvent {
                    serial,
                    time: event.time_msec(),
                    cancelled: event.cancelled(),
                };
                pointer.gesture_hold_end(self, &end);
            }
            InputEvent::TouchDown { event } => self.touch_down::<B>(&event),
            InputEvent::TouchMotion { event } => {
                let (Some(touch), Some(location)) = (self.seat.get_touch(), self.absolute(&event))
                else {
                    return;
                };
                if self.touches == 1 && !matches!(self.grab, Grab::None) {
                    self.pointer_moved(location, event.time_msec());
                }
                let focus = match self.hit_test(location) {
                    Hit::Surface(surface, origin, _, _) => Some((surface, origin)),
                    _ => None,
                };
                let motion = TouchMotion {
                    slot: event.slot(),
                    location,
                    time: event.time_msec(),
                };
                touch.motion(self, focus, &motion);
            }
            InputEvent::TouchUp { event } => {
                self.touches = self.touches.saturating_sub(1);
                if !matches!(self.grab, Grab::None) {
                    self.release();
                }
                if let Some(touch) = self.seat.get_touch() {
                    let up = UpEvent {
                        slot: event.slot(),
                        serial,
                        time: event.time_msec(),
                    };
                    touch.up(self, &up);
                }
            }
            InputEvent::TouchFrame { .. } => {
                if let Some(touch) = self.seat.get_touch() {
                    touch.frame(self);
                }
            }
            InputEvent::TouchCancel { .. } => {
                self.touches = 0;
                if let Some(touch) = self.seat.get_touch() {
                    touch.cancel(self);
                }
            }
            _ => {}
        }
    }

    /// A finger on a frame works like the left mouse button.
    fn touch_down<B: InputBackend>(&mut self, event: &B::TouchDownEvent) {
        let (Some(touch), Some(location)) = (self.seat.get_touch(), self.absolute(event)) else {
            return;
        };
        self.touches += 1;
        if self.touches == 1 && self.menu.is_some() {
            self.pointer_moved(location, event.time_msec());
            self.choose_menu_item();
            return;
        }
        if self.touches == 1 && self.press(BTN_LEFT, location) {
            return;
        }
        let focus = match self.hit_test(location) {
            Hit::Surface(surface, origin, _, _) => Some((surface, origin)),
            _ => None,
        };
        let down = DownEvent {
            slot: event.slot(),
            location,
            serial: SERIAL_COUNTER.next_serial(),
            time: event.time_msec(),
        };
        touch.down(self, focus, &down);
    }
}

/// If we kept a key press to ourselves, the app shouldn't see the release either.
fn handle_state_is_release(state: &mut State, sym: Keysym) -> bool {
    if let Some(index) = state.suppressed_keys.iter().position(|&key| key == sym) {
        state.suppressed_keys.swap_remove(index);
        return true;
    }
    false
}

fn axis_frame<B: InputBackend>(event: &B::PointerAxisEvent) -> AxisFrame {
    let mut frame = AxisFrame::new(event.time_msec()).source(event.source());
    for axis in [Axis::Horizontal, Axis::Vertical] {
        let steps = event.amount_v120(axis);
        let amount = event
            .amount(axis)
            .unwrap_or_else(|| steps.unwrap_or(0.0) * 15.0 / 120.0);
        if amount != 0.0 {
            frame = frame
                .relative_direction(axis, event.relative_direction(axis))
                .value(axis, amount);
            if let Some(steps) = steps {
                frame = frame.v120(axis, steps as i32);
            }
        } else if event.source() == AxisSource::Finger && event.amount(axis) == Some(0.0) {
            frame = frame.stop(axis);
        }
    }
    frame
}
