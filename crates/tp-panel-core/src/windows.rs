//! The window list and the switch for virtual desktops.

use std::cell::RefCell;
use std::rc::Rc;

use tp_common::bus::WindowInfo;
use tp_common::i18n::tr;
use tp_ui::bus::{self, or_complain};
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, gdk, pango};
use tp_ui::{icon, menu};

fn tab(window: &WindowInfo) -> gtk::ToggleButton {
    let button = gtk::ToggleButton::new();
    button.add_css_class("window-tab");
    button.set_active(window.active);
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    content.append(&icon::image(&icon_for(&window.app_id), 16));
    let title = if window.minimized {
        format!("({})", window.title)
    } else {
        window.title.clone()
    };
    let label = gtk::Label::builder()
        .label(title)
        .ellipsize(pango::EllipsizeMode::End)
        .xalign(0.0)
        .width_chars(6)
        .max_width_chars(18)
        .build();
    content.append(&label);
    button.set_child(Some(&content));
    button.set_tooltip_text(Some(&window.title));
    let (id, active) = (window.id, window.active);
    button.connect_clicked(move |button| {
        // The compositor decides which one is active, so the button stays how it was.
        button.set_active(active);
        bus::windows(
            move |wm| {
                if active {
                    wm.minimize(id)
                } else {
                    wm.activate(id)
                }
            },
            or_complain,
        );
    });
    let click = gtk::GestureClick::builder().button(0).build();
    click.connect_released(move |gesture, _, x, y| match gesture.current_button() {
        gdk::BUTTON_MIDDLE => bus::windows(move |wm| wm.close(id), or_complain),
        gdk::BUTTON_SECONDARY => {
            let Some(widget) = gesture.widget() else {
                return;
            };
            // Without this, the bar's own menu opens too.
            gesture.set_state(gtk::EventSequenceState::Claimed);
            let entries = menu::entries(&[
                ("activate", "Restore"),
                ("minimize", "Minimize"),
                ("-", "-"),
                ("close", "Close"),
            ]);
            menu::pop_up(&widget, x, y, &entries, move |action| {
                let action = action.to_owned();
                bus::windows(
                    move |wm| match action.as_str() {
                        "activate" => wm.activate(id),
                        "minimize" => wm.minimize(id),
                        _ => wm.close(id),
                    },
                    or_complain,
                );
            });
        }
        _ => {}
    });
    button.add_controller(click);
    button
}

fn icon_for(app_id: &str) -> String {
    if app_id.starts_with("org.tuxplace.folder") {
        return "folder".into();
    }
    if app_id.starts_with("org.tuxplace") {
        return "tp-system".into();
    }
    tp_common::desktop_entry::find(&format!("{app_id}.desktop"))
        .map(|entry| entry.icon)
        .filter(|icon| !icon.is_empty())
        .unwrap_or_else(|| "application-x-executable".into())
}

pub fn list() -> gtk::Widget {
    let holder = gtk::Box::new(gtk::Orientation::Horizontal, 2);
    let scroller = gtk::ScrolledWindow::builder()
        .child(&holder)
        .hexpand(true)
        .vscrollbar_policy(gtk::PolicyType::Never)
        .hscrollbar_policy(gtk::PolicyType::External)
        .propagate_natural_height(true)
        .build();
    let weak = holder.downgrade();
    bus::on_windows_changed(move |windows| {
        let Some(holder) = weak.upgrade() else { return };
        while let Some(old) = holder.first_child() {
            holder.remove(&old);
        }
        for window in &windows {
            holder.append(&tab(window));
        }
    });
    scroller.upcast()
}

/// One small button per virtual desktop.
pub fn pager() -> gtk::Widget {
    let holder = gtk::Box::new(gtk::Orientation::Horizontal, 1);
    let shown = Rc::new(RefCell::new((0, 0)));
    let weak = holder.downgrade();
    bus::listen(
        |send| {
            let wm = tp_common::bus::WindowManagerProxyBlocking::new(bus::session()?)
                .map_err(bus::message)?;
            let changes = wm.receive_windows_changed().map_err(bus::message)?;
            send(wm.desktops().map_err(bus::message)?);
            for _ in changes {
                send(wm.desktops().map_err(bus::message)?);
            }
            Ok(())
        },
        move |(current, count): (u32, u32)| {
            let Some(holder) = weak.upgrade() else { return };
            if shown.replace((current, count)) == (current, count) {
                return;
            }
            while let Some(old) = holder.first_child() {
                holder.remove(&old);
            }
            holder.set_visible(count > 1);
            for index in 0..count {
                let number = (index + 1).to_string();
                let button = gtk::ToggleButton::with_label(&number);
                button.add_css_class("pager-button");
                button.set_active(index == current);
                button.set_tooltip_text(Some(&tr("Desktop %1").replace("%1", &number)));
                button.connect_clicked(move |button| {
                    button.set_active(index == current);
                    bus::windows(move |wm| wm.switch_desktop(index), or_complain);
                });
                holder.append(&button);
            }
        },
    );
    holder.upcast()
}
