//! The brightness of a laptop's screen.

use std::fs;
use std::path::PathBuf;

use zbus::blocking::Connection;

struct Light {
    device: PathBuf,
    now: i64,
    most: i64,
}

fn find() -> Result<Light, String> {
    let device = fs::read_dir("/sys/class/backlight")
        .ok()
        .and_then(|mut entries| entries.next()?.ok())
        .map(|entry| entry.path())
        .ok_or("this screen's brightness can't be changed")?;
    let read = |name: &str| -> Result<i64, String> {
        fs::read_to_string(device.join(name))
            .map_err(|e| e.to_string())?
            .trim()
            .parse()
            .map_err(|_| "the screen gave back nonsense".to_owned())
    };
    let (now, most) = (read("brightness")?, read("max_brightness")?.max(1));
    Ok(Light { device, now, most })
}

/// In percent. `None` means there's no screen that can do this.
pub fn level() -> Option<u32> {
    let light = find().ok()?;
    Some((light.now * 100 / light.most) as u32)
}

/// Sets the brightness and gives back what it really is now. logind does the writing, so
/// this works without admin rights.
pub fn set_level(percent: i64) -> Result<u32, String> {
    let light = find()?;
    // All the way down would look like the screen is off.
    let new = (light.most * percent / 100).clamp((light.most / 100).max(1), light.most);
    let name = light
        .device
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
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
    Ok((new * 100 / light.most) as u32)
}

pub fn change_level(amount: i64) -> Result<u32, String> {
    let light = find()?;
    set_level(light.now * 100 / light.most + amount)
}
