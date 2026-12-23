//! What happens when someone stops us from outside, like with `kill` or Ctrl+C. The parts
//! have to stop too, and the other desktop's theme has to come back.

use std::env;
use std::sync::mpsc::Sender;
use std::thread;

use rustix::process::{kill_process, set_parent_process_death_signal, Pid, Signal};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;
use zbus::blocking::{fdo::DBusProxy, Connection};

use crate::Event;

/// This is set when we started our own D-Bus with `dbus-run-session`.
pub const OWN_BUS: &str = "TUXPLACE_BUS_STARTED";

pub fn listen(events: Sender<Event>) -> Result<(), String> {
    let mut signals =
        Signals::new([SIGTERM, SIGINT, SIGHUP]).map_err(|e| format!("signals: {e}"))?;
    // `dbus-run-session` has the process ID that everyone sees, and it doesn't pass
    // signals on. So I ask for one when it dies.
    if env::var_os(OWN_BUS).is_some() {
        if let Err(error) = set_parent_process_death_signal(Some(Signal::TERM)) {
            tracing::warn!("I won't notice if D-Bus gets stopped: {error}");
        }
    }
    thread::spawn(move || {
        for _ in signals.forever() {
            let _ = events.send(Event::Stop);
        }
    });
    Ok(())
}

/// Nobody else stops our own D-Bus if `dbus-run-session` is gone.
pub fn end_own_bus(connection: &Connection) {
    if env::var_os(OWN_BUS).is_none() {
        return;
    }
    let bus = DBusProxy::new(connection)
        .and_then(|bus| {
            let name = "org.freedesktop.DBus".try_into()?;
            Ok(bus.get_connection_unix_process_id(name)?)
        })
        .ok()
        .and_then(|pid| Pid::from_raw(pid as i32));
    if let Some(bus) = bus {
        let _ = kill_process(bus, Signal::TERM);
    }
}
