//! Brightness, and showing people what changed.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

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

fn backlight() -> Option<PathBuf> {
    fs::read_dir("/sys/class/backlight")
        .ok()?
        .flatten()
        .next()
        .map(|entry| entry.path())
}

/// Changes the brightness and gives back the new one in percent. logind does the writing,
/// so this works without admin rights.
pub fn change_brightness(amount: i64) -> Result<u32, String> {
    let device = backlight().ok_or("this screen's brightness can't be changed")?;
    let read = |name: &str| -> Result<i64, String> {
        fs::read_to_string(device.join(name))
            .map_err(|e| e.to_string())?
            .trim()
            .parse()
            .map_err(|_| "the screen gave back nonsense".to_owned())
    };
    let most = read("max_brightness")?.max(1);
    // All the way down would look like the screen is off.
    let new = (read("brightness")? + most * amount / 100).clamp((most / 100).max(1), most);
    let name = device.file_name().unwrap_or_default().to_string_lossy();
    Connection::system()
        .and_then(|connection| {
            connection.call_method(
                Some("org.freedesktop.login1"),
                "/org/freedesktop/login1/session/auto",
                Some("org.freedesktop.login1.Session"),
                "SetBrightness",
                &("backlight", name.as_ref(), new as u32),
            )
        })
        .map_err(|e| e.to_string())?;
    Ok((new * 100 / most) as u32)
}
