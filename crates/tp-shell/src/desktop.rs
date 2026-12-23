//! The desktop: one see-through-nothing window per screen that sits below everything else.
//! Icons live on the first screen, and the others just show the background.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use tp_common::i18n::tr;
use tp_ui::background::{Background, Painter};
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, gdk};
use tp_ui::look;

use crate::pane::{Pane, DESKTOP};

struct Screen {
    monitor: gdk::Monitor,
    window: gtk::Window,
    /// The first screen's icons live as long as this does.
    _pane: Option<Rc<Pane>>,
}

thread_local! {
    static SCREENS: RefCell<Vec<Screen>> = const { RefCell::new(Vec::new()) };
}

fn cover(monitor: &gdk::Monitor, first: bool) -> Screen {
    let window = gtk::Window::builder().title(tr("Desktop")).build();
    window.init_layer_shell();
    window.set_namespace(Some("tuxplace-desktop"));
    window.set_layer(Layer::Background);
    window.set_monitor(Some(monitor));
    for edge in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        window.set_anchor(edge, true);
    }
    let pane = if first {
        // Icons shouldn't hide below a panel, so the compositor gets to shrink this one.
        window.set_exclusive_zone(-1);
        window.set_keyboard_mode(KeyboardMode::OnDemand);
        let pane = Pane::new(DESKTOP);
        window.set_child(Some(&pane.widget));
        Some(pane)
    } else {
        window.set_exclusive_zone(-1);
        let painter = Painter::default();
        let copy = painter.clone();
        look::follow(&painter.widget, move |_, look| {
            copy.set(Background::for_desktop(look));
        });
        window.set_child(Some(&painter.widget));
        None
    };
    window.present();
    Screen {
        monitor: monitor.clone(),
        window,
        _pane: pane,
    }
}

fn refresh(display: &gdk::Display) {
    let monitors: Vec<gdk::Monitor> = display
        .monitors()
        .iter::<gdk::Monitor>()
        .flatten()
        .collect();
    SCREENS.with_borrow_mut(|screens| {
        // If the first screen is gone, its icons have to move, so everything starts over.
        let same_first = screens.first().map(|screen| &screen.monitor) == monitors.first();
        let old = std::mem::take(screens);
        let (keep, gone): (Vec<_>, Vec<_>) = old
            .into_iter()
            .partition(|screen| same_first && monitors.contains(&screen.monitor));
        for screen in gone {
            screen.window.destroy();
        }
        *screens = keep;
        for (index, monitor) in monitors.iter().enumerate() {
            if !screens.iter().any(|screen| screen.monitor == *monitor) {
                screens.push(cover(monitor, index == 0));
            }
        }
    });
}

pub fn start() {
    let Some(display) = gdk::Display::default() else {
        return;
    };
    refresh(&display);
    let monitors = display.monitors();
    monitors.connect_items_changed(move |_, _, _, _| refresh(&display));
}
