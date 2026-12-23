//! The panel's window. It uses the layer-shell protocol, which lets a program stick to a
//! screen edge and keep other windows from covering it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk4_layer_shell::{Edge as Side, KeyboardMode, Layer, LayerShell};
use tp_common::config::{Edge, Screens};
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, gdk, glib};
use tp_ui::Look;

#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub edge: Edge,
    /// Full width or only as big as it needs to be.
    pub stretch: bool,
    /// Whether windows leave room for it.
    pub reserve: bool,
    pub on_top: bool,
    pub autohide: bool,
    pub screens: Screens,
    /// How far it sits from the middle of its edge.
    pub offset: i32,
}

pub fn side(edge: Edge) -> Side {
    match edge {
        Edge::Bottom => Side::Bottom,
        Edge::Top => Side::Top,
        Edge::Left => Side::Left,
        Edge::Right => Side::Right,
    }
}

fn is_upright(edge: Edge) -> bool {
    matches!(edge, Edge::Left | Edge::Right)
}

struct Panel {
    window: gtk::Window,
    monitor: gdk::Monitor,
}

/// Makes one panel per screen and rebuilds them when the settings or the screens change.
pub struct Host {
    name: &'static str,
    placement: Box<dyn Fn(&Look) -> Placement>,
    content: Box<dyn Fn(&Look) -> gtk::Widget>,
    panels: RefCell<Vec<Panel>>,
    /// The settings that the panels on screen were built from.
    built: RefCell<String>,
}

impl Host {
    /// Starts showing the panel. This keeps running until the program ends.
    pub fn start(
        name: &'static str,
        placement: impl Fn(&Look) -> Placement + 'static,
        content: impl Fn(&Look) -> gtk::Widget + 'static,
    ) -> Rc<Self> {
        let host = Rc::new(Self {
            name,
            placement: Box::new(placement),
            content: Box::new(content),
            panels: RefCell::default(),
            built: RefCell::default(),
        });
        // `follow` needs a widget to hang on to. This one is never shown.
        let anchor = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let (keep, me) = (anchor.clone(), host.clone());
        tp_ui::look::follow(&anchor, move |_, look| {
            let _ = &keep;
            me.refresh(look, false);
        });
        if let Some(display) = gdk::Display::default() {
            let me = host.clone();
            display.monitors().connect_items_changed(move |_, _, _, _| {
                let look = tp_ui::look::current();
                me.refresh(&look, true);
            });
        }
        host
    }

    fn refresh(&self, look: &Look, force: bool) {
        // The clock format, the widget list and so on all live in here. The position is
        // part of it too, so comparing the whole text catches everything.
        let wanted = format!(
            "{:?}{:?}{:?}{:?}{:?}",
            look.era, look.config.pad, look.config.center, look.config.access, look.config.look
        );
        if !force && *self.built.borrow() == wanted {
            return;
        }
        self.built.replace(wanted);
        let old = self.panels.take();
        let placement = (self.placement)(look);
        let display = gdk::Display::default();
        let monitors: Vec<gdk::Monitor> = display
            .map(|display| {
                display
                    .monitors()
                    .iter::<gdk::Monitor>()
                    .flatten()
                    .collect()
            })
            .unwrap_or_default();
        let count = match placement.screens {
            Screens::Primary => 1,
            Screens::All => monitors.len(),
        };
        let new = monitors
            .into_iter()
            .take(count)
            .map(|monitor| Panel {
                window: self.build(&monitor, &placement, look),
                monitor,
            })
            .collect();
        self.panels.replace(new);
        for panel in old {
            tracing::debug!("replacing the panel on {:?}", panel.monitor.connector());
            panel.window.destroy();
        }
    }

    fn build(&self, monitor: &gdk::Monitor, placement: &Placement, look: &Look) -> gtk::Window {
        let window = gtk::Window::builder().title("Tuxplace panel").build();
        window.init_layer_shell();
        window.set_namespace(Some(self.name));
        window.set_monitor(Some(monitor));
        window.set_layer(if placement.on_top {
            Layer::Top
        } else {
            Layer::Bottom
        });
        window.set_keyboard_mode(KeyboardMode::OnDemand);
        let edge = side(placement.edge);
        window.set_anchor(edge, true);
        if placement.stretch {
            let ends = if is_upright(placement.edge) {
                [Side::Top, Side::Bottom]
            } else {
                [Side::Left, Side::Right]
            };
            for end in ends {
                window.set_anchor(end, true);
            }
        }
        if placement.reserve && !placement.autohide {
            window.auto_exclusive_zone_enable();
        }
        let content = (self.content)(look);
        window.set_child(Some(&content));
        window.add_css_class("panel-window");
        if !placement.stretch {
            keep_offset(&window, placement, monitor);
        }
        if placement.autohide {
            hide_when_left(&window, edge, is_upright(placement.edge));
        }
        window.present();
        // Nothing should look picked before someone uses the keyboard.
        gtk::prelude::GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
        window
    }
}

/// Moves a floating panel along its edge. Layer-shell centers it, and then I measure how
/// big it got, because margins count from a corner.
fn keep_offset(window: &gtk::Window, placement: &Placement, monitor: &gdk::Monitor) {
    if placement.offset == 0 {
        return;
    }
    let (upright, offset, area) = (
        is_upright(placement.edge),
        placement.offset,
        monitor.geometry(),
    );
    let start = if upright { Side::Top } else { Side::Left };
    let (_, natural) = window.preferred_size();
    let (room, size) = if upright {
        (area.height(), natural.height())
    } else {
        (area.width(), natural.width())
    };
    window.set_anchor(start, true);
    window.set_margin(
        start,
        ((room - size) / 2 + offset).clamp(0, (room - size).max(0)),
    );
}

fn hide_when_left(window: &gtk::Window, edge: Side, upright: bool) {
    let inside = Rc::new(Cell::new(false));
    let hide = {
        let (weak, inside) = (window.downgrade(), inside.clone());
        move || {
            let Some(window) = weak.upgrade() else { return };
            // An open menu belongs to the panel, so leaving for it doesn't count.
            if inside.get() || has_open_menu(window.upcast_ref()) {
                return;
            }
            let size = if upright {
                window.width()
            } else {
                window.height()
            };
            // Two pixels stay, so there's something to point at.
            window.set_margin(edge, 2 - size);
        }
    };
    let motion = gtk::EventControllerMotion::new();
    let (weak, on) = (window.downgrade(), inside.clone());
    motion.connect_enter(move |_, _, _| {
        on.set(true);
        if let Some(window) = weak.upgrade() {
            window.set_margin(edge, 0);
        }
    });
    let later = hide.clone();
    motion.connect_leave(move |_| {
        inside.set(false);
        glib::timeout_add_local_once(Duration::from_millis(500), later.clone());
    });
    window.add_controller(motion);
    glib::timeout_add_local_once(Duration::from_secs(2), hide);
}

fn has_open_menu(widget: &gtk::Widget) -> bool {
    let mut child = widget.first_child();
    while let Some(current) = child {
        if current.is::<gtk::Popover>() && current.is_visible() || has_open_menu(&current) {
            return true;
        }
        child = current.next_sibling();
    }
    false
}
