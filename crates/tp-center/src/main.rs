//! TuxCenter, the Era 4 panel: one bar across the whole screen.
#![forbid(unsafe_code)]

use std::process::ExitCode;

use tp_common::i18n::tr;
use tp_common::Config;
use tp_panel_core::host::{Host, Placement};
use tp_panel_core::{object, widgets};
use tp_ui::bus::{self, or_complain};
use tp_ui::carry::{self, Cargo, Item};
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, gdk, glib};
use tp_ui::{icon, menu, Look};

fn placement(look: &Look) -> Placement {
    let center = &look.config.center;
    Placement {
        edge: center.edge,
        stretch: true,
        reserve: true,
        on_top: true,
        autohide: center.autohide,
        screens: center.screens,
        offset: 0,
    }
}

/// Runs an entry of the main menu or the Quick Menu.
fn pick(action: &str) {
    let action = action.to_owned();
    match action.split_once(' ') {
        Some(("open", id)) => object::open(id),
        Some(("show", what)) => {
            let what = what.to_owned();
            bus::shell(move |shell| shell.show(&what), or_complain);
        }
        _ if action == "lock" => bus::session_control(|session| session.lock(), or_complain),
        _ if action == "windows" => bus::windows(|wm| wm.show_window_list(), or_complain),
        _ => {}
    }
}

const MENU: &[(&str, &str)] = &[
    ("open tp:programs", "Programs"),
    ("open tp:system", "System"),
    ("open tp:drives", "Drives"),
    ("open tp:connections", "Connections"),
    ("open tp:assistance", "Assistance Center"),
    ("-", "-"),
    ("show find", "Find..."),
    ("show run", "Run..."),
    ("windows", "Window list"),
    ("-", "-"),
    ("open tp:setting/panels", "Panel settings"),
    ("lock", "Lockup now"),
    ("show shutdown", "Shut down..."),
];

const QUICK_MENU: &[(&str, &str)] = &[
    ("open tp:setting/about", "Info|About Tuxplace"),
    ("open tp:information", "Info|Information"),
    ("open tp:assistance", "Info|Assistance Center"),
    ("open tp:system", "System|System"),
    ("open tp:setting/computer", "System|Computer"),
    ("open tp:prompts", "System|Command Prompts"),
    ("open tp:connections", "Network Connections|Connections"),
    ("open tp:setting/network", "Network Connections|Network"),
    ("open tp:setting/bluetooth", "Network Connections|Bluetooth"),
    ("open tp:programs", "Applications"),
    ("open tp:tasks", "Task List"),
    ("open tp:drives", "Disk"),
    ("show find", "Find..."),
    ("show run", "Run..."),
    ("-", "-"),
    ("open tp:setting/era", "Preferences|Look Era"),
    ("open tp:setting/scheme", "Preferences|Scheme Palette"),
    ("open tp:setting/screen", "Preferences|Screen"),
    ("open tp:setting/sound", "Preferences|Sound"),
    ("lock", "Quit|Lockup now"),
    ("show shutdown", "Quit|Shut down..."),
];

fn logo() -> gtk::Widget {
    let button = icon::button("tp-logo", &tr("Menu"), 16);
    button.connect_clicked(|button| {
        let bottom = f64::from(button.height());
        menu::pop_up(button, 0.0, bottom, &menu::entries(MENU), pick);
    });
    let weak = button.downgrade();
    bus::listen(
        |send| {
            let wm = tp_common::bus::WindowManagerProxyBlocking::new(bus::session()?)
                .map_err(bus::message)?;
            for _ in wm.receive_quick_menu().map_err(bus::message)? {
                send(());
            }
            Ok(())
        },
        move |()| {
            let on = tp_ui::look::current().config.center.quick_menu;
            if let (Some(button), true) = (weak.upgrade(), on) {
                let bottom = f64::from(button.height());
                menu::pop_up(&button, 0.0, bottom, &menu::entries(QUICK_MENU), pick);
            }
        },
    );
    button.upcast()
}

fn change_objects(change: impl FnOnce(&mut Vec<String>)) {
    or_complain(Config::update(|config| change(&mut config.center.objects)));
}

/// Puts dropped objects on the panel, before `spot` or at the end.
fn add_objects(items: Vec<Item>, spot: Option<&str>) {
    change_objects(|list| {
        for item in items {
            // Dropping one that's already there moves it.
            list.retain(|other| *other != item.id);
            let index = spot
                .and_then(|spot| list.iter().position(|other| other == spot))
                .unwrap_or(list.len());
            list.insert(index, item.id);
        }
    });
}

fn objects(look: &Look) -> gtk::Widget {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let all = &look.config.center.objects;
    for id in all {
        let (name, spot, there) = (id.clone(), id.clone(), all.clone());
        row.append(&object::button(
            id,
            16,
            &[("remove", "Take it off the panel")],
            move |_| change_objects(|list| list.retain(|other| *other != name)),
            move |items| {
                let (new, files) = object::launchers(items, &there);
                if !new.is_empty() {
                    add_objects(new, Some(&spot));
                }
                files
            },
        ));
    }
    row.upcast()
}

fn drawer(look: &Look) -> gtk::Widget {
    let button = icon::button("tp-drawer", &tr("Drawer"), 16);
    let side = match look.config.center.edge {
        tp_common::config::Edge::Bottom => gtk::PositionType::Top,
        _ => gtk::PositionType::Bottom,
    };
    // Both panels share what's in the drawers.
    let items: Vec<String> = look
        .config
        .pad
        .drawers
        .iter()
        .flat_map(|drawer| std::iter::once(&drawer.object).chain(&drawer.items))
        .cloned()
        .collect();
    button.connect_clicked(move |button| {
        object::open_drawer(button, side, &items, |id| {
            or_complain(Config::update(|config| {
                config.pad.drawers.retain(|drawer| drawer.object != id);
                for drawer in &mut config.pad.drawers {
                    drawer.items.retain(|item| item != id);
                }
            }));
        });
    });
    button.upcast()
}

fn content(look: &Look) -> gtk::Widget {
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 3);
    bar.add_css_class("panel");
    bar.add_css_class("center");
    let known = widgets();
    for name in &look.config.center.widgets {
        let widget = match name.as_str() {
            "logo" => Some(logo()),
            "objects" => Some(objects(look)),
            "drawer" => Some(drawer(look)),
            other => known
                .iter()
                .find(|widget| widget.name() == other)
                .and_then(|widget| widget.build()),
        };
        match widget {
            Some(widget) => bar.append(&widget),
            None => eprintln!("tp-center: there's no widget called {name}"),
        }
    }
    let click = gtk::GestureClick::builder()
        .button(gdk::BUTTON_SECONDARY)
        .build();
    click.connect_released(|gesture, _, x, y| {
        let Some(widget) = gesture.widget() else {
            return;
        };
        let entries = menu::entries(&[
            ("open tp:setting/panels", "Settings"),
            ("open tp:setting/era", "Look Era"),
            ("-", "-"),
            ("windows", "Window list"),
        ]);
        menu::pop_up(&widget, x, y, &entries, pick);
    });
    bar.add_controller(click);
    carry::catch(&bar, &[carry::OBJECTS], |cargo, _, _| {
        if let Cargo::Objects { items, .. } = cargo {
            add_objects(items, None);
        }
    });
    bar.upcast()
}

fn main() -> ExitCode {
    if std::env::args().len() > 1 {
        println!(
            "tp-center {}\nThe Era 4 panel. tp-session starts it.",
            env!("CARGO_PKG_VERSION")
        );
        return ExitCode::SUCCESS;
    }
    if let Err(error) = tp_ui::start("tp-center") {
        eprintln!("tp-center: {error}");
        return ExitCode::FAILURE;
    }
    let _host = Host::start("tp-center", placement, content);
    glib::MainLoop::new(None, false).run();
    ExitCode::SUCCESS
}
