//! Volume, battery and network.

use std::collections::HashMap;

use tp_common::audio;
use tp_common::i18n::tr;
use tp_ui::bus::{self, or_complain};
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, gdk, glib};
use tp_ui::icon;
use zbus::blocking::fdo::PropertiesProxy;
use zbus::blocking::Proxy;
use zbus::zvariant::OwnedValue;

use crate::object;
use crate::system::{on_click, picture};

fn show_volume(image: &gtk::Image) {
    let weak = image.downgrade();
    bus::ask(
        || Ok(audio::level(false)),
        move |level| {
            let Some(image) = weak.upgrade() else { return };
            image.set_visible(matches!(level, Ok(Some(_))));
            if let Ok(Some(level)) = level {
                icon::set(&image, level.icon(), 16);
                let tip = if level.muted {
                    tr("Sound is off")
                } else {
                    tr("Volume: %1%").replace("%1", &level.percent.to_string())
                };
                image.set_tooltip_text(Some(&tip));
            }
        },
    );
}

pub fn volume() -> gtk::Widget {
    let image = picture("audio-volume-high");
    show_volume(&image);
    let weak = image.downgrade();
    glib::timeout_add_seconds_local(5, move || match weak.upgrade() {
        Some(image) => {
            show_volume(&image);
            glib::ControlFlow::Continue
        }
        None => glib::ControlFlow::Break,
    });
    let change = |image: &gtk::Image, job: fn() -> Result<(), String>| {
        let weak = image.downgrade();
        bus::ask(job, move |answer| {
            or_complain(answer);
            if let Some(image) = weak.upgrade() {
                show_volume(&image);
            }
        });
    };
    let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    let weak = image.downgrade();
    wheel.connect_scroll(move |_, _, dy| {
        if let Some(image) = weak.upgrade() {
            change(
                &image,
                if dy < 0.0 {
                    || audio::change_level(5)
                } else {
                    || audio::change_level(-5)
                },
            );
        }
        glib::Propagation::Stop
    });
    image.add_controller(wheel);
    let click = gtk::GestureClick::builder().button(0).build();
    let weak = image.downgrade();
    click.connect_released(move |gesture, _, _, _| {
        let Some(image) = weak.upgrade() else { return };
        match gesture.current_button() {
            gdk::BUTTON_PRIMARY => slider(&image),
            gdk::BUTTON_MIDDLE => change(&image, || audio::toggle_mute(false)),
            _ => object::open("tp:setting/sound"),
        }
    });
    image.add_controller(click);
    image.upcast()
}

fn slider(over: &gtk::Image) {
    let scale = gtk::Scale::with_range(gtk::Orientation::Vertical, 0.0, 100.0, 5.0);
    scale.set_inverted(true);
    scale.set_height_request(120);
    let start = audio::level(false).unwrap_or_default();
    scale.set_value(f64::from(start.percent));
    let image = over.clone();
    scale.connect_value_changed(move |scale| {
        let (percent, image) = (scale.value() as u32, image.clone());
        bus::ask(
            move || audio::set_level(false, percent),
            move |_| show_volume(&image),
        );
    });
    let popover = gtk::Popover::builder()
        .child(&scale)
        .has_arrow(false)
        .build();
    popover.set_parent(over);
    popover.connect_closed(|popover| {
        let popover = popover.clone();
        glib::idle_add_local_once(move || popover.unparent());
    });
    popover.popup();
}

type Values = HashMap<String, OwnedValue>;

/// Reads all of an object's properties now and after every change.
fn follow(
    service: &'static str,
    path: &'static str,
    interface: &'static str,
    heard: impl Fn(Values) + 'static,
) {
    bus::listen(
        move |send| {
            let properties = PropertiesProxy::builder(bus::system()?)
                .destination(service)
                .and_then(|builder| builder.path(path))
                .and_then(zbus::blocking::proxy::Builder::build)
                .map_err(bus::message)?;
            let changes = properties
                .receive_properties_changed()
                .map_err(bus::message)?;
            let read = || {
                let name = interface.try_into().map_err(|_| "a bad name".to_owned())?;
                properties.get_all(name).map_err(|e| e.to_string())
            };
            send(read()?);
            for _ in changes {
                send(read()?);
            }
            Ok(())
        },
        heard,
    );
}

fn number(values: &Values, key: &str) -> f64 {
    let Some(value) = values.get(key) else {
        return 0.0;
    };
    f64::try_from(value)
        .or_else(|_| u32::try_from(value).map(f64::from))
        .or_else(|_| i64::try_from(value).map(|value| value as f64))
        .unwrap_or(0.0)
}

fn battery_icon(percent: f64, charging: bool) -> &'static str {
    match (percent, charging) {
        (_, true) => "battery-full-charging",
        (p, _) if p > 60.0 => "battery-full",
        (p, _) if p > 20.0 => "battery-good",
        _ => "battery-caution",
    }
}

pub fn battery() -> gtk::Widget {
    let image = picture("battery");
    image.set_visible(false);
    let weak = image.downgrade();
    follow(
        "org.freedesktop.UPower",
        "/org/freedesktop/UPower/devices/DisplayDevice",
        "org.freedesktop.UPower.Device",
        move |values| {
            let Some(image) = weak.upgrade() else { return };
            let present = values
                .get("IsPresent")
                .is_some_and(|v| bool::try_from(v) == Ok(true));
            image.set_visible(present);
            let (percent, state) = (number(&values, "Percentage"), number(&values, "State"));
            // 1 means charging, 4 means full and plugged in.
            let charging = state == 1.0 || state == 4.0;
            icon::set(&image, battery_icon(percent, charging), 16);
            let seconds = number(
                &values,
                if charging {
                    "TimeToFull"
                } else {
                    "TimeToEmpty"
                },
            );
            let mut tip = tr("Battery: %1%").replace("%1", &format!("{percent:.0}"));
            if seconds > 0.0 {
                let minutes = (seconds / 60.0) as u32;
                tip = format!("{tip}, {}:{:02}", minutes / 60, minutes % 60);
            }
            image.set_tooltip_text(Some(&tip));
        },
    );
    on_click(&image, |_| object::open("tp:setting/power"));
    image.upcast()
}

/// The connection's name and, for Wi-Fi, how strong it is.
fn connection() -> Result<(String, String, Option<u8>), zbus::Error> {
    const NM: &str = "org.freedesktop.NetworkManager";
    let bus = zbus::blocking::Connection::system()?;
    let manager = Proxy::new(&bus, NM, "/org/freedesktop/NetworkManager", NM)?;
    let path: zbus::zvariant::OwnedObjectPath = manager.get_property("PrimaryConnection")?;
    if path.as_str() == "/" {
        return Ok((String::new(), String::new(), None));
    }
    let active = Proxy::new(
        &bus,
        NM,
        path,
        "org.freedesktop.NetworkManager.Connection.Active",
    )?;
    let (name, kind): (String, String) = (active.get_property("Id")?, active.get_property("Type")?);
    let point: zbus::zvariant::OwnedObjectPath = active.get_property("SpecificObject")?;
    let strength = if kind.contains("wireless") && point.as_str() != "/" {
        Proxy::new(
            &bus,
            NM,
            point,
            "org.freedesktop.NetworkManager.AccessPoint",
        )?
        .get_property("Strength")
        .ok()
    } else {
        None
    };
    Ok((name, kind, strength))
}

pub fn network() -> gtk::Widget {
    let image = picture("network-offline");
    image.set_visible(false);
    let weak = image.downgrade();
    follow(
        "org.freedesktop.NetworkManager",
        "/org/freedesktop/NetworkManager",
        "org.freedesktop.NetworkManager",
        move |_| {
            let weak = weak.clone();
            bus::ask(
                || connection().map_err(bus::message),
                move |answer| {
                    let (Some(image), Ok((name, kind, strength))) = (weak.upgrade(), answer) else {
                        return;
                    };
                    image.set_visible(true);
                    let picture = match (kind.as_str(), strength) {
                        ("", _) => "network-offline",
                        (_, Some(0..=25)) => "network-wireless-signal-none",
                        (_, Some(26..=55)) => "network-wireless-signal-weak",
                        (_, Some(_)) => "network-wireless-connected",
                        ("vpn" | "wireguard", _) => "network-vpn",
                        _ => "network-wired-connected",
                    };
                    icon::set(&image, picture, 16);
                    let tip = if kind.is_empty() {
                        tr("Not connected")
                    } else {
                        name
                    };
                    image.set_tooltip_text(Some(&tip));
                },
            );
        },
    );
    on_click(&image, |_| object::open("tp:setting/network"));
    image.upcast()
}

#[cfg(test)]
mod tests {
    use super::battery_icon;

    #[test]
    fn battery_icons_fit() {
        assert_eq!(battery_icon(100.0, false), "battery-full");
        assert_eq!(battery_icon(30.0, false), "battery-good");
        assert_eq!(battery_icon(5.0, false), "battery-caution");
        assert_eq!(battery_icon(5.0, true), "battery-full-charging");
    }
}
