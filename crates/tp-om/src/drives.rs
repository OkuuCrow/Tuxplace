//! Drives, through UDisks2. That's the service that mounts USB sticks for every desktop.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use rustix::fs::statvfs;
use zbus::blocking::fdo::ObjectManagerProxy;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedValue, Value};

use crate::Result;

const SERVICE: &str = "org.freedesktop.UDisks2";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drive {
    /// Where UDisks2 keeps it. Empty for the system drive when UDisks2 isn't running.
    pub object: String,
    /// The last part of the device name, like "sda1".
    pub device: String,
    pub label: String,
    pub filesystem: String,
    pub size: u64,
    pub free: u64,
    pub mounted_at: Option<PathBuf>,
    pub removable: bool,
    pub optical: bool,
    /// The drive this partition is on, for ejecting.
    pub parent: String,
    /// Our own drive letter, just for looks.
    pub letter: char,
}

type Properties = HashMap<String, OwnedValue>;

fn text(properties: &Properties, key: &str) -> String {
    properties
        .get(key)
        .and_then(|value| match &**value {
            Value::Str(text) => Some(text.to_string()),
            Value::ObjectPath(path) => Some(path.to_string()),
            _ => None,
        })
        .unwrap_or_default()
}

fn flag(properties: &Properties, key: &str) -> bool {
    matches!(properties.get(key).map(|v| &**v), Some(Value::Bool(true)))
}

/// UDisks2 sends paths as bytes with a zero at the end.
fn byte_path(value: &Value<'_>) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let mut bytes = Vec::<u8>::try_from(value.try_clone().ok()?).ok()?;
    while bytes.last() == Some(&0) {
        bytes.pop();
    }
    Some(std::ffi::OsString::from_vec(bytes).into())
}

fn free_space(path: &std::path::Path) -> (u64, u64) {
    statvfs(path).map_or((0, 0), |info| {
        (info.f_blocks * info.f_frsize, info.f_bavail * info.f_frsize)
    })
}

fn system_drive() -> Drive {
    let (size, free) = free_space("/".as_ref());
    Drive {
        device: "root".into(),
        size,
        free,
        mounted_at: Some("/".into()),
        letter: 'C',
        ..Drive::default()
    }
}

fn connect() -> zbus::Result<Connection> {
    zbus::blocking::connection::Builder::system()?
        .method_timeout(Duration::from_secs(60))
        .build()
}

fn ask_udisks() -> zbus::Result<Vec<Drive>> {
    let connection = connect()?;
    let objects = ObjectManagerProxy::new(&connection, SERVICE, "/org/freedesktop/UDisks2")?
        .get_managed_objects()?;
    let owned = |properties: &HashMap<_, OwnedValue>| -> Properties {
        properties
            .iter()
            .filter_map(|(key, value): (&String, _)| Some((key.clone(), value.try_clone().ok()?)))
            .collect()
    };
    let mut hardware = HashMap::new();
    for (path, interfaces) in &objects {
        for (name, properties) in interfaces {
            if name.as_str() == "org.freedesktop.UDisks2.Drive" {
                hardware.insert(path.to_string(), owned(properties));
            }
        }
    }
    let mut drives = Vec::new();
    for (path, interfaces) in &objects {
        let find = |wanted: &str| {
            interfaces
                .iter()
                .find(|(name, _)| name.as_str() == wanted)
                .map(|(_, properties)| owned(properties))
        };
        let (Some(block), Some(filesystem)) = (
            find("org.freedesktop.UDisks2.Block"),
            find("org.freedesktop.UDisks2.Filesystem"),
        ) else {
            continue;
        };
        let mounts: Vec<PathBuf> = match filesystem.get("MountPoints").map(|v| &**v) {
            Some(Value::Array(list)) => list.iter().filter_map(byte_path).collect(),
            _ => Vec::new(),
        };
        let is_root = mounts.iter().any(|mount| mount.as_os_str() == "/");
        // Boot partitions and such aren't something people open.
        let boring = mounts.iter().any(|mount| {
            ["/boot", "/efi", "/nix", "/snap", "/var/lib"]
                .iter()
                .any(|start| mount.starts_with(start))
        });
        if (flag(&block, "HintIgnore") || boring) && !is_root {
            continue;
        }
        let parent = text(&block, "Drive");
        let info = hardware.get(&parent);
        let has = |key| info.is_some_and(|info| flag(info, key));
        let removable = has("Removable") || has("MediaRemovable") || has("Ejectable");
        if flag(&block, "HintSystem") && mounts.is_empty() && !removable {
            continue;
        }
        let mounted_at = if is_root {
            Some(PathBuf::from("/"))
        } else {
            mounts.into_iter().next()
        };
        let whole = match block.get("Size").map(|v| &**v) {
            Some(Value::U64(size)) => *size,
            _ => 0,
        };
        // An empty floppy drive or card reader.
        if whole == 0 && mounted_at.is_none() {
            continue;
        }
        let (size, free) = mounted_at.as_deref().map_or((whole, 0), free_space);
        drives.push(Drive {
            object: path.to_string(),
            device: path.rsplit('/').next().unwrap_or_default().to_owned(),
            label: text(&block, "IdLabel"),
            filesystem: text(&block, "IdType"),
            size: if size == 0 { whole } else { size },
            free,
            mounted_at,
            removable,
            optical: has("Optical"),
            parent,
            letter: 'C',
        });
    }
    Ok(drives)
}

/// Every drive people would care about. The system drive always comes first.
pub fn list() -> Vec<Drive> {
    let mut drives = ask_udisks().unwrap_or_else(|error| {
        tracing::info!("no drives from UDisks2: {error}");
        Vec::new()
    });
    let is_root = |drive: &Drive| drive.mounted_at.as_deref() == Some("/".as_ref());
    if !drives.iter().any(is_root) {
        drives.push(system_drive());
    }
    drives.sort_by_key(|drive| (!is_root(drive), drive.removable, drive.device.clone()));
    for (drive, letter) in drives.iter_mut().zip('C'..='Z') {
        drive.letter = letter;
    }
    drives
}

fn call(object: &str, interface: &str, method: &str) -> Result<String> {
    if !object.starts_with("/org/freedesktop/UDisks2/") {
        return Err("that drive can't do this".into());
    }
    let connection = connect().map_err(|e| e.to_string())?;
    let proxy = Proxy::new(&connection, SERVICE, object, interface).map_err(|e| e.to_string())?;
    let options: HashMap<&str, Value<'_>> = HashMap::new();
    let reply = proxy
        .call_method(method, &(options,))
        .map_err(|e| match e {
            zbus::Error::MethodError(_, Some(message), _) => message,
            other => other.to_string(),
        })?;
    Ok(reply.body().deserialize::<String>().unwrap_or_default())
}

/// Mounts a drive and says where.
pub fn mount(drive: &Drive) -> Result<PathBuf> {
    if let Some(path) = &drive.mounted_at {
        return Ok(path.clone());
    }
    call(&drive.object, "org.freedesktop.UDisks2.Filesystem", "Mount").map(PathBuf::from)
}

pub fn unmount(drive: &Drive) -> Result<()> {
    if drive.mounted_at.is_none() {
        return Ok(());
    }
    call(
        &drive.object,
        "org.freedesktop.UDisks2.Filesystem",
        "Unmount",
    )
    .map(|_| ())
}

pub fn eject(drive: &Drive) -> Result<()> {
    unmount(drive)?;
    let interface = "org.freedesktop.UDisks2.Drive";
    if drive.optical {
        call(&drive.parent, interface, "Eject").map(|_| ())
    } else {
        // Not every stick can be switched off, and unmounting it is enough to be safe.
        let _ = call(&drive.parent, interface, "PowerOff");
        Ok(())
    }
}

/// Calls the function every time a drive shows up, goes away or gets mounted.
pub fn watch(changed: impl Fn()) -> zbus::Result<()> {
    let connection = zbus::blocking::Connection::system()?;
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(SERVICE)?
        .path_namespace("/org/freedesktop/UDisks2")?
        .build();
    let messages = zbus::blocking::MessageIterator::for_match_rule(rule, &connection, Some(64))?;
    for message in messages {
        message?;
        changed();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_always_a_system_drive() {
        let drives = list();
        assert_eq!(drives[0].letter, 'C');
        assert_eq!(drives[0].mounted_at.as_deref(), Some("/".as_ref()));
        assert!(drives[0].size > 0);
    }

    #[test]
    fn only_talks_to_real_drives() {
        assert!(call("/etc/passwd", "a.b", "C").is_err());
    }
}
