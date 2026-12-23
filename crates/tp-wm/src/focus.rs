//! What the keyboard can be pointed at.

use std::borrow::Cow;

use smithay::backend::input::KeyState;
use smithay::desktop::PopupKind;
use smithay::input::keyboard::{KeyboardTarget, KeysymHandle, ModifiersState};
use smithay::input::Seat;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{IsAlive, Serial};
use smithay::wayland::seat::WaylandFocus;
use smithay::xwayland::X11Surface;

use crate::state::State;

/// X11 windows need extra messages when they get the keyboard, so they're separate.
#[derive(Clone, Debug, PartialEq)]
pub enum KeyFocus {
    Wayland(WlSurface),
    X11(X11Surface),
}

impl IsAlive for KeyFocus {
    fn alive(&self) -> bool {
        match self {
            Self::Wayland(surface) => surface.alive(),
            Self::X11(surface) => surface.alive(),
        }
    }
}

impl WaylandFocus for KeyFocus {
    fn wl_surface(&self) -> Option<Cow<'_, WlSurface>> {
        match self {
            Self::Wayland(surface) => Some(Cow::Borrowed(surface)),
            Self::X11(surface) => surface.wl_surface().map(Cow::Owned),
        }
    }
}

impl From<PopupKind> for KeyFocus {
    fn from(popup: PopupKind) -> Self {
        Self::Wayland(popup.wl_surface().clone())
    }
}

impl From<KeyFocus> for WlSurface {
    fn from(focus: KeyFocus) -> Self {
        // Popup grabs are the only place that needs this, and those are never X11.
        focus
            .wl_surface()
            .map(Cow::into_owned)
            .expect("popups always have a surface")
    }
}

macro_rules! forward {
    ($self:ident, $target:ident => $call:expr) => {
        match $self {
            KeyFocus::Wayland($target) => $call,
            KeyFocus::X11($target) => $call,
        }
    };
}

impl KeyboardTarget<State> for KeyFocus {
    fn enter(
        &self,
        seat: &Seat<State>,
        state: &mut State,
        keys: Vec<KeysymHandle<'_>>,
        serial: Serial,
    ) {
        forward!(self, t => KeyboardTarget::enter(t, seat, state, keys, serial));
    }

    fn leave(&self, seat: &Seat<State>, state: &mut State, serial: Serial) {
        forward!(self, t => KeyboardTarget::leave(t, seat, state, serial));
    }

    fn key(
        &self,
        seat: &Seat<State>,
        state: &mut State,
        key: KeysymHandle<'_>,
        key_state: KeyState,
        serial: Serial,
        time: u32,
    ) {
        forward!(self, t => KeyboardTarget::key(t, seat, state, key, key_state, serial, time));
    }

    fn modifiers(
        &self,
        seat: &Seat<State>,
        state: &mut State,
        modifiers: ModifiersState,
        serial: Serial,
    ) {
        forward!(self, t => KeyboardTarget::modifiers(t, seat, state, modifiers, serial));
    }
}
