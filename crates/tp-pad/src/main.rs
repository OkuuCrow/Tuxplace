//! TuxPad, the Era 3 panel: a floating box with four text buttons and icons with drawers.
#![forbid(unsafe_code)]

use std::process::ExitCode;

use tp_common::config::{Edge, PadDrawer};
use tp_common::i18n::tr;
use tp_common::Config;
use tp_panel_core::host::{Host, Placement};
use tp_panel_core::object;
use tp_ui::bus::{self, or_complain};
use tp_ui::carry::{self, Cargo, Item};
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, gdk, glib};
use tp_ui::{menu, Look};

fn placement(look: &Look) -> Placement {
    let pad = &look.config.pad;
    Placement {
        edge: pad.edge,
        stretch: false,
        reserve: false,
        on_top: pad.on_top,
        autohide: pad.autohide,
        screens: pad.screens,
        offset: pad.offset,
    }
}

fn change(change: impl FnOnce(&mut tp_common::config::Pad)) {
    or_complain(Config::update(|config| change(&mut config.pad)));
}

fn text_buttons(upright: bool) -> gtk::Grid {
    let grid = gtk::Grid::builder().column_homogeneous(true).build();
    let buttons: [(&str, fn()); 4] = [
        ("Lockup", || {
            bus::session_control(|session| session.lock(), or_complain)
        }),
        ("Find", || {
            bus::shell(|shell| shell.show("find"), or_complain)
        }),
        ("Shut down", || {
            bus::shell(|shell| shell.show("shutdown"), or_complain)
        }),
        ("Window list", || {
            bus::windows(|wm| wm.show_window_list(), or_complain)
        }),
    ];
    for (index, (label, act)) in buttons.into_iter().enumerate() {
        let button = gtk::Button::with_label(&tr(label));
        button.add_css_class("pad-text");
        button.set_vexpand(true);
        button.connect_clicked(move |_| act());
        let index = index as i32;
        let (column, row) = if upright {
            (0, index)
        } else {
            (index % 2, index / 2)
        };
        grid.attach(&button, column, row, 1, 1);
    }
    grid
}

/// Puts dropped objects into the list, right before `spot` or at the end.
fn add_drawers(items: Vec<Item>, spot: Option<&str>) {
    change(|pad| {
        for item in items {
            // Moving one that's already on the pad keeps what's in its drawer.
            let old = pad
                .drawers
                .iter()
                .position(|drawer| drawer.object == item.id);
            let drawer = old.map_or_else(
                || PadDrawer {
                    object: item.id.clone(),
                    items: Vec::new(),
                },
                |index| pad.drawers.remove(index),
            );
            let index = spot
                .and_then(|spot| pad.drawers.iter().position(|drawer| drawer.object == spot))
                .unwrap_or(pad.drawers.len());
            pad.drawers.insert(index, drawer);
        }
    });
}

fn drawer(drawer: &PadDrawer, look: &Look) -> gtk::Box {
    let pad = &look.config.pad;
    let (side, arrow) = match pad.edge {
        Edge::Bottom => (gtk::PositionType::Top, "▲"),
        Edge::Top => (gtk::PositionType::Bottom, "▼"),
        Edge::Left => (gtk::PositionType::Right, "►"),
        Edge::Right => (gtk::PositionType::Left, "◄"),
    };
    let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
    // `with_label` would make a screen reader say "black up-pointing triangle".
    let tab = gtk::Button::builder()
        .child(&gtk::Label::new(Some(arrow)))
        .build();
    tab.add_css_class("drawer-tab");
    let tip = tr("Open the drawer");
    tab.set_tooltip_text(Some(&tip));
    tab.update_property(&[gtk::accessible::Property::Label(&tip)]);
    let (owner, items) = (drawer.object.clone(), drawer.items.clone());
    tab.connect_clicked(move |tab| {
        let owner = owner.clone();
        object::open_drawer(tab, side, &items, move |id| {
            change(|pad| {
                for drawer in pad
                    .drawers
                    .iter_mut()
                    .filter(|drawer| drawer.object == owner)
                {
                    drawer.items.retain(|item| item != id);
                }
            });
        });
    });
    let owner = drawer.object.clone();
    // Dropping on the tab fills the drawer. Dropping on the icon uses the object.
    carry::catch(&tab, &[carry::OBJECTS], move |cargo, _, _| {
        let Cargo::Objects { items, .. } = cargo else {
            return;
        };
        change(|pad| {
            for drawer in pad
                .drawers
                .iter_mut()
                .filter(|drawer| drawer.object == owner)
            {
                for item in &items {
                    if !drawer.items.contains(&item.id) && item.id != owner {
                        drawer.items.push(item.id.clone());
                    }
                }
            }
        });
    });
    let (owner, spot) = (drawer.object.clone(), drawer.object.clone());
    let there: Vec<String> = pad
        .drawers
        .iter()
        .map(|drawer| drawer.object.clone())
        .collect();
    let icon = object::button(
        &drawer.object,
        pad.icon_size,
        &[("remove", "Take it off TuxPad")],
        move |_| change(|pad| pad.drawers.retain(|drawer| drawer.object != owner)),
        move |items| {
            let (new, files) = object::launchers(items, &there);
            if !new.is_empty() {
                add_drawers(new, Some(&spot));
            }
            files
        },
    );
    icon.add_css_class("pad-icon");
    column.append(&tab);
    column.append(&icon);
    column
}

/// The strip on the left moves the whole pad.
fn handle(edge: Edge) -> gtk::Box {
    let strip = gtk::Box::new(gtk::Orientation::Vertical, 0);
    strip.add_css_class("pad-handle");
    strip.set_tooltip_text(Some(&tr("Drag this to move TuxPad")));
    strip.set_cursor_from_name(Some("move"));
    let drag = gtk::GestureDrag::builder().button(0).build();
    drag.connect_drag_end(move |gesture, dx, dy| {
        let Some(widget) = gesture.widget() else {
            return;
        };
        let area = widget
            .native()
            .and_then(|native| native.surface())
            .and_then(|surface| gdk::Display::default()?.monitor_at_surface(&surface))
            .map(|monitor| monitor.geometry());
        let Some(area) = area else { return };
        // Pulling it more than a third across the screen puts it on another edge.
        let across = |way: f64, room: i32| way.abs() > f64::from(room) / 3.0;
        let upright = matches!(edge, Edge::Left | Edge::Right);
        let new = match edge {
            Edge::Bottom if dy < 0.0 && across(dy, area.height()) => Edge::Top,
            Edge::Top if dy > 0.0 && across(dy, area.height()) => Edge::Bottom,
            Edge::Left if dx > 0.0 && across(dx, area.width()) => Edge::Right,
            Edge::Right if dx < 0.0 && across(dx, area.width()) => Edge::Left,
            other => other,
        };
        let way = if upright { dy } else { dx };
        change(|pad| {
            pad.edge = new;
            pad.offset += way as i32;
        });
    });
    strip.add_controller(drag);
    strip
}

fn content(look: &Look) -> gtk::Widget {
    let pad = &look.config.pad;
    let upright = pad.vertical || matches!(pad.edge, Edge::Left | Edge::Right);
    let way = if upright {
        gtk::Orientation::Vertical
    } else {
        gtk::Orientation::Horizontal
    };
    let all = gtk::Box::new(way, 2);
    all.add_css_class("panel");
    all.add_css_class("pad");
    all.append(&handle(pad.edge));
    all.append(&text_buttons(upright));
    for entry in &pad.drawers {
        all.append(&drawer(entry, look));
    }
    let click = gtk::GestureClick::builder()
        .button(gdk::BUTTON_SECONDARY)
        .build();
    click.connect_released(|gesture, _, x, y| {
        let Some(widget) = gesture.widget() else {
            return;
        };
        let entries = menu::entries(&[
            ("settings", "Settings"),
            ("era", "Look Era"),
            ("-", "-"),
            ("center", "Move to the middle"),
        ]);
        menu::pop_up(&widget, x, y, &entries, |action| match action {
            "settings" => object::open("tp:setting/panels"),
            "era" => object::open("tp:setting/era"),
            _ => change(|pad| pad.offset = 0),
        });
    });
    all.add_controller(click);
    let order: Vec<String> = pad
        .drawers
        .iter()
        .map(|drawer| drawer.object.clone())
        .collect();
    let weak = all.downgrade();
    carry::catch(&all, &[carry::OBJECTS], move |cargo, x, y| {
        let (Cargo::Objects { items, .. }, Some(all)) = (cargo, weak.upgrade()) else {
            return;
        };
        // Find the first drawer past the pointer. The first two children aren't drawers.
        let mut spot = None;
        let mut child = all.first_child();
        let mut index = 0;
        while let Some(widget) = child {
            if let Some(bounds) = widget.compute_bounds(&all).filter(|_| index >= 2) {
                let past = if upright {
                    f64::from(bounds.y() + bounds.height() / 2.0) > y
                } else {
                    f64::from(bounds.x() + bounds.width() / 2.0) > x
                };
                if past {
                    spot = order.get(index - 2).cloned();
                    break;
                }
            }
            child = widget.next_sibling();
            index += 1;
        }
        add_drawers(items, spot.as_deref());
    });
    all.upcast()
}

fn main() -> ExitCode {
    if std::env::args().len() > 1 {
        println!(
            "tp-pad {}\nThe Era 3 panel. tp-session starts it.",
            env!("CARGO_PKG_VERSION")
        );
        return ExitCode::SUCCESS;
    }
    if let Err(error) = tp_ui::start("tp-pad") {
        eprintln!("tp-pad: {error}");
        return ExitCode::FAILURE;
    }
    let _host = Host::start("tp-pad", placement, content);
    glib::MainLoop::new(None, false).run();
    ExitCode::SUCCESS
}
