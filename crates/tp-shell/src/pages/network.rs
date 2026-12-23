//! The network, through NetworkManager.

use std::collections::HashMap;
use std::thread;
use std::time::Duration;

use tp_common::i18n::tr;
use tp_notebook::{note, row};
use tp_ui::bus::Answer;
use tp_ui::dialog;
use tp_ui::gtk;
use tp_ui::gtk::prelude::*;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use super::remote::Remote;
use super::{
    act, ask_secret, button, fact, heading, line, list, live, page, switch, Pages, Reload,
};

const NM: &str = "org.freedesktop.NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const POINT: &str = "org.freedesktop.NetworkManager.AccessPoint";
const SAVED: &str = "org.freedesktop.NetworkManager.Settings.Connection";

type Settings = HashMap<String, HashMap<String, OwnedValue>>;

fn manager() -> Remote {
    Remote::new(NM, "/org/freedesktop/NetworkManager", NM)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lock {
    Open,
    /// The old and broken kind.
    Wep,
    Password,
    /// Only WPA3. It has a different name in the settings.
    Password3,
    /// Work and school networks with user names and certificates.
    Company,
}

/// The numbers are bit flags from NetworkManager's documentation.
fn lock_kind(flags: u32, wpa: u32, rsn: u32) -> Lock {
    let all = wpa | rsn;
    if all & 0x200 != 0 {
        Lock::Company
    } else if all & 0x100 != 0 {
        Lock::Password
    } else if all & 0x400 != 0 {
        Lock::Password3
    } else if flags & 0x1 != 0 && all == 0 {
        Lock::Wep
    } else {
        Lock::Open
    }
}

#[derive(Clone, Debug)]
struct Point {
    path: String,
    device: String,
    name: String,
    strength: u8,
    lock: Lock,
    active: bool,
}

#[derive(Clone, Debug)]
struct Device {
    path: String,
    name: String,
    wireless: bool,
    /// The connection that's running on it, or "/" for none.
    active: String,
    addresses: Vec<String>,
}

struct Network {
    wifi_on: bool,
    devices: Vec<Device>,
    points: Vec<Point>,
}

fn addresses(device: &Remote) -> Vec<String> {
    let mut found = Vec::new();
    for (property, interface) in [
        ("Ip4Config", "org.freedesktop.NetworkManager.IP4Config"),
        ("Ip6Config", "org.freedesktop.NetworkManager.IP6Config"),
    ] {
        let Ok(path) = device.get::<OwnedObjectPath>(property) else {
            continue;
        };
        if path.as_str() == "/" {
            continue;
        }
        let list: Vec<HashMap<String, OwnedValue>> = Remote::new(NM, path.as_str(), interface)
            .get("AddressData")
            .unwrap_or_default();
        found.extend(
            list.into_iter()
                .filter_map(|mut entry| String::try_from(entry.remove("address")?).ok()),
        );
    }
    found
}

fn points(device: &str) -> Vec<Point> {
    let radio = Remote::new(NM, device, WIRELESS);
    let active: Option<OwnedObjectPath> = radio.get("ActiveAccessPoint").ok();
    let paths: Vec<OwnedObjectPath> = radio.call("GetAllAccessPoints", &()).unwrap_or_default();
    paths
        .iter()
        .filter_map(|path| {
            let point = Remote::new(NM, path.as_str(), POINT);
            let name: Vec<u8> = point.get("Ssid").ok()?;
            // Hidden networks have an empty name.
            if name.is_empty() {
                return None;
            }
            let flag = |name: &str| point.get::<u32>(name).unwrap_or(0);
            Some(Point {
                path: path.to_string(),
                device: device.to_owned(),
                name: String::from_utf8_lossy(&name).into_owned(),
                strength: point.get("Strength").unwrap_or(0),
                lock: lock_kind(flag("Flags"), flag("WpaFlags"), flag("RsnFlags")),
                active: active.as_ref() == Some(path),
            })
        })
        .collect()
}

/// Big networks have many antennas with the same name. I only show the best one.
fn best(mut points: Vec<Point>) -> Vec<Point> {
    points.sort_by(|a, b| {
        (b.active, b.strength)
            .cmp(&(a.active, a.strength))
            .then_with(|| a.name.cmp(&b.name))
    });
    let mut kept: Vec<Point> = Vec::new();
    for point in points {
        if !kept.iter().any(|other| other.name == point.name) {
            kept.push(point);
        }
    }
    kept
}

fn network() -> Answer<Network> {
    let manager = manager();
    let paths: Vec<OwnedObjectPath> = manager.call("GetDevices", &()).map_err(|error| {
        tracing::info!("can't list the devices: {error}");
        tr("NetworkManager isn't running.")
    })?;
    let mut devices = Vec::new();
    let mut all = Vec::new();
    for path in paths {
        let device = Remote::new(NM, path.as_str(), DEVICE);
        // 1 is a cable and 2 is Wi-Fi. The rest are things like bridges for containers.
        let kind = device.get::<u32>("DeviceType").unwrap_or(0);
        if kind != 1 && kind != 2 {
            continue;
        }
        if kind == 2 {
            all.extend(points(path.as_str()));
        }
        devices.push(Device {
            name: device.get("Interface").unwrap_or_default(),
            wireless: kind == 2,
            active: device
                .get::<OwnedObjectPath>("ActiveConnection")
                .map_or_else(|_| "/".into(), |path| path.to_string()),
            addresses: addresses(&device),
            path: path.to_string(),
        });
    }
    Ok(Network {
        wifi_on: manager.get("WirelessEnabled").unwrap_or(false),
        devices,
        points: best(all),
    })
}

struct Saved {
    path: String,
    name: String,
    kind: String,
    ssid: String,
}

fn saved() -> Answer<Vec<Saved>> {
    let settings = Remote::new(
        NM,
        "/org/freedesktop/NetworkManager/Settings",
        "org.freedesktop.NetworkManager.Settings",
    );
    let paths: Vec<OwnedObjectPath> = settings.call("ListConnections", &())?;
    let mut all: Vec<Saved> = paths
        .iter()
        .filter_map(|path| {
            let mut settings: Settings = Remote::new(NM, path.as_str(), SAVED)
                .call("GetSettings", &())
                .ok()?;
            let mut text =
                |part: &str, key: &str| String::try_from(settings.get_mut(part)?.remove(key)?).ok();
            let (name, kind) = (text("connection", "id")?, text("connection", "type")?);
            let ssid = settings
                .get_mut("802-11-wireless")
                .and_then(|part| Vec::<u8>::try_from(part.remove("ssid")?).ok())
                .unwrap_or_default();
            Some(Saved {
                path: path.to_string(),
                name,
                kind,
                ssid: String::from_utf8_lossy(&ssid).into_owned(),
            })
        })
        .collect();
    all.sort_by_key(|saved| saved.name.to_lowercase());
    Ok(all)
}

fn object(path: &str) -> Answer<ObjectPath<'static>> {
    ObjectPath::try_from(path.to_owned()).map_err(|e| e.to_string())
}

/// Waits until we're online. The answer says whether that worked.
fn wait_for(active: &str) -> bool {
    let connection = Remote::new(
        NM,
        active,
        "org.freedesktop.NetworkManager.Connection.Active",
    );
    for _ in 0..60 {
        match connection.get::<u32>("State") {
            Ok(2) => return true,
            // 3 and 4 mean it's shutting down. An error means it's gone already.
            Ok(3 | 4) | Err(_) => return false,
            Ok(_) => thread::sleep(Duration::from_millis(500)),
        }
    }
    false
}

fn join(point: &Point, password: Option<&str>) -> Answer<()> {
    let (device, access) = (object(&point.device)?, object(&point.path)?);
    let known = saved()?.into_iter().find(|saved| saved.ssid == point.name);
    let failed = tr("I couldn't join %1. Maybe the password is wrong.").replace("%1", &point.name);
    if let (Some(known), None) = (&known, password) {
        let active: OwnedObjectPath = manager().call(
            "ActivateConnection",
            &(object(&known.path)?, device, access),
        )?;
        return wait_for(active.as_str()).then_some(()).ok_or(failed);
    }
    let mut settings: HashMap<&str, HashMap<&str, Value<'_>>> = HashMap::new();
    if let Some(password) = password {
        let security = match point.lock {
            Lock::Wep => [("key-mgmt", "none"), ("wep-key0", password)],
            Lock::Password3 => [("key-mgmt", "sae"), ("psk", password)],
            _ => [("key-mgmt", "wpa-psk"), ("psk", password)],
        };
        let security = security.map(|(key, value)| (key, Value::from(value)));
        settings.insert("802-11-wireless-security", HashMap::from(security));
    }
    // With a new password, the old saved one is useless.
    if let Some(known) = known {
        Remote::new(NM, &known.path, SAVED).call::<_, ()>("Delete", &())?;
    }
    let (new, active): (OwnedObjectPath, OwnedObjectPath) =
        manager().call("AddAndActivateConnection", &(settings, device, access))?;
    if wait_for(active.as_str()) {
        return Ok(());
    }
    // A wrong password shouldn't stay around and fail again tomorrow.
    if let Err(error) = Remote::new(NM, new.as_str(), SAVED).call::<_, ()>("Delete", &()) {
        tracing::debug!("couldn't forget the network: {error}");
    }
    Err(failed)
}

fn ask_and_join(point: Point, reload: &Reload) {
    let reload = reload.clone();
    let question = tr("What's the password for %1?").replace("%1", &point.name);
    ask_secret(&tr("Join a network"), &question, move |password| {
        let (point, password) = (point.clone(), password.to_owned());
        act(&reload, move || join(&point, Some(&password)));
    });
}

fn pick(point: Point, reload: &Reload) {
    if point.lock == Lock::Company {
        dialog::complain(&tr(
            "This network needs a user name or a certificate. Set it up once with \
             nm-connection-editor or nmtui, and after that it works from here.",
        ));
        return;
    }
    let known = saved().is_ok_and(|all| all.iter().any(|saved| saved.ssid == point.name));
    if point.lock == Lock::Open || known {
        act(reload, move || join(&point, None));
    } else {
        ask_and_join(point, reload);
    }
}

fn strength_icon(strength: u8) -> &'static str {
    match strength {
        0..=25 => "network-wireless-signal-none",
        26..=55 => "network-wireless-signal-weak",
        _ => "network-wireless-connected",
    }
}

fn leave(path: &str) -> Answer<()> {
    manager().call("DeactivateConnection", &(object(path)?,))
}

pub fn pages() -> Pages {
    vec![
        page("Wi-Fi", "Networks around you", || {
            let (content, _) = live(network, |content, network, reload| {
                if !network.devices.iter().any(|device| device.wireless) {
                    content.append(&note(&tr("This computer has no Wi-Fi.")));
                    return;
                }
                let again = reload.clone();
                let on = switch(network.wifi_on, move |on| {
                    act(&again, move || manager().set("WirelessEnabled", on));
                });
                content.append(&row(&tr("Wi-Fi"), &on));
                let (scroller, list) = list();
                for point in &network.points {
                    let more = match (point.active, point.lock) {
                        (true, _) => tr("connected"),
                        (_, Lock::Open) => tr("open"),
                        _ => String::new(),
                    };
                    list.append(&line(strength_icon(point.strength), &point.name, &more));
                }
                content.append(&scroller);
                let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                let points = network.points.clone();
                let selected = {
                    let list = list.clone();
                    move || points.get(list.selected_row()?.index() as usize).cloned()
                };
                let (again, chosen) = (reload.clone(), selected.clone());
                bar.append(&button("Join", move || {
                    if let Some(point) = chosen() {
                        pick(point, &again);
                    }
                }));
                let (again, chosen) = (reload.clone(), selected.clone());
                bar.append(&button("New password...", move || {
                    if let Some(point) = chosen().filter(|point| point.lock != Lock::Open) {
                        ask_and_join(point, &again);
                    }
                }));
                let running: Vec<String> = network
                    .devices
                    .iter()
                    .filter(|device| device.wireless && device.active != "/")
                    .map(|device| device.active.clone())
                    .collect();
                let again = reload.clone();
                bar.append(&button("Leave", move || {
                    for path in running.clone() {
                        act(&again, move || leave(&path));
                    }
                }));
                let radios: Vec<String> = network
                    .devices
                    .iter()
                    .filter(|device| device.wireless)
                    .map(|device| device.path.clone())
                    .collect();
                let again = reload.clone();
                bar.append(&button("Search again", move || {
                    let radios = radios.clone();
                    act(&again, move || {
                        for path in radios {
                            let options: HashMap<&str, Value<'_>> = HashMap::new();
                            // It refuses when the last search was only a moment ago.
                            let _: Answer<()> =
                                Remote::new(NM, &path, WIRELESS).call("RequestScan", &(options,));
                        }
                        thread::sleep(Duration::from_secs(3));
                        Ok(())
                    });
                }));
                content.append(&bar);
                let again = reload.clone();
                list.connect_row_activated(move |_, _| {
                    if let Some(point) = selected() {
                        pick(point, &again);
                    }
                });
            });
            content.upcast()
        }),
        page("Devices", "Cables and radios", || {
            let (content, _) = live(network, |content, network, reload| {
                for device in network.devices {
                    let label = heading("");
                    let kind = if device.wireless {
                        tr("Wi-Fi")
                    } else {
                        tr("Cable")
                    };
                    label.set_label(&format!("{kind} ({})", device.name));
                    content.append(&label);
                    let connected = device.active != "/";
                    let state = if connected {
                        tr("connected")
                    } else {
                        tr("not connected")
                    };
                    content.append(&fact("Status", &state));
                    for address in &device.addresses {
                        content.append(&fact("Address", address));
                    }
                    if !device.wireless {
                        let again = reload.clone();
                        let (path, active) = (device.path, device.active);
                        let words = if connected { "Disconnect" } else { "Connect" };
                        content.append(&button(words, move || {
                            let (path, active) = (path.clone(), active.clone());
                            act(&again, move || {
                                if connected {
                                    return leave(&active);
                                }
                                let nothing = object("/")?;
                                let body = (nothing.clone(), object(&path)?, nothing);
                                manager()
                                    .call::<_, OwnedObjectPath>("ActivateConnection", &body)
                                    .map(|_| ())
                            });
                        }));
                    }
                }
            });
            content.upcast()
        }),
        page("Saved", "Networks I remember", || {
            let (content, _) = live(saved, |content, all, reload| {
                let (scroller, list) = list();
                for entry in &all {
                    let icon = match entry.kind.as_str() {
                        "802-11-wireless" => "network-wireless-connected",
                        "vpn" | "wireguard" => "network-vpn",
                        _ => "network-wired-connected",
                    };
                    list.append(&line(icon, &entry.name, ""));
                }
                content.append(&scroller);
                let paths: Vec<String> = all.into_iter().map(|entry| entry.path).collect();
                let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                let selected = {
                    let list = list.clone();
                    move || paths.get(list.selected_row()?.index() as usize).cloned()
                };
                let (again, chosen) = (reload.clone(), selected.clone());
                bar.append(&button("Connect", move || {
                    let Some(path) = chosen() else { return };
                    act(&again, move || {
                        let nothing = object("/")?;
                        let body = (object(&path)?, nothing.clone(), nothing);
                        manager()
                            .call::<_, OwnedObjectPath>("ActivateConnection", &body)
                            .map(|_| ())
                    });
                }));
                let again = reload.clone();
                bar.append(&button("Forget", move || {
                    let Some(path) = selected() else { return };
                    act(&again, move || {
                        Remote::new(NM, &path, SAVED).call("Delete", &())
                    });
                }));
                content.append(&bar);
            });
            content.upcast()
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_kinds_of_locks() {
        assert_eq!(lock_kind(0, 0, 0), Lock::Open);
        assert_eq!(lock_kind(1, 0, 0), Lock::Wep);
        assert_eq!(lock_kind(1, 0, 0x188), Lock::Password);
        // Many routers offer WPA2 and WPA3 together, and then the normal way works.
        assert_eq!(lock_kind(1, 0, 0x588), Lock::Password);
        assert_eq!(lock_kind(1, 0, 0x488), Lock::Password3);
        assert_eq!(lock_kind(1, 0, 0x288), Lock::Company);
    }

    #[test]
    fn keeps_the_best_antenna() {
        let point = |name: &str, strength, active| Point {
            path: format!("/{name}/{strength}"),
            device: "/1".into(),
            name: name.into(),
            strength,
            lock: Lock::Open,
            active,
        };
        let points = best(vec![
            point("school", 40, false),
            point("home", 20, true),
            point("school", 80, false),
            point("home", 90, false),
        ]);
        let shown: Vec<(&str, u8)> = points
            .iter()
            .map(|p| (p.name.as_str(), p.strength))
            .collect();
        assert_eq!(shown, [("home", 20), ("school", 80)]);
    }
}
