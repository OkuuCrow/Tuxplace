//! Brightness, and showing people what changed.

use std::collections::HashMap;

use tp_common::bus::OsdProxyBlocking;
use zbus::blocking::Connection;
use zbus::zvariant::Value;

/// Shows a bar in the middle of the screen. It's fine if nobody's there to draw it.
pub fn show_level(connection: &Connection, icon: &str, percent: u32) {
    let _ = OsdProxyBlocking::new(connection).and_then(|osd| osd.show_level(icon, percent));
}

pub fn notify(connection: &Connection, icon: &str, title: &str, text: &str) {
    let actions: [&str; 0] = [];
    let hints: HashMap<&str, Value<'_>> = HashMap::new();
    let _ = connection.call_method(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        Some("org.freedesktop.Notifications"),
        "Notify",
        &(
            "Tuxplace",
            0_u32,
            icon,
            title,
            text,
            &actions[..],
            hints,
            4000_i32,
        ),
    );
}
