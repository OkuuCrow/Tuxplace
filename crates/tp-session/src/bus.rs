//! `org.tuxplace.Session`, and listening to logind, which is the service that knows when
//! the computer goes to sleep.

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;

use tp_common::bus::SESSION;
use tp_common::{Config, Era};
use zbus::blocking::{Connection, Proxy};
use zbus::fdo;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::OwnedFd;

use crate::Event;

const PATH: &str = "/org/tuxplace/Session";
const LOGIND: &str = "org.freedesktop.login1";

struct Interface {
    era: Arc<Mutex<Era>>,
    events: Sender<Event>,
}

impl Interface {
    fn send(&self, event: Event) -> fdo::Result<()> {
        self.events
            .send(event)
            .map_err(|_| fdo::Error::Failed("the session is already ending".into()))
    }
}

#[zbus::interface(name = "org.tuxplace.Session")]
impl Interface {
    fn era(&self) -> u8 {
        self.era.lock().unwrap_or_else(|e| e.into_inner()).0
    }

    fn set_era(&self, era: u8) -> fdo::Result<()> {
        let era: Era = era.to_string().parse().map_err(fdo::Error::InvalidArgs)?;
        // It should still be there after the next login.
        Config::update(|config| config.era = Some(era)).map_err(fdo::Error::Failed)?;
        self.send(Event::SetEra(era))
    }

    fn lock(&self) -> fdo::Result<()> {
        self.send(Event::Lock)
    }

    fn logout(&self) -> fdo::Result<()> {
        self.send(Event::Logout)
    }

    fn power(&self, action: String) -> fdo::Result<()> {
        let method = match action.as_str() {
            "poweroff" => "PowerOff",
            "reboot" => "Reboot",
            "suspend" => "Suspend",
            "hibernate" => "Hibernate",
            other => return Err(fdo::Error::InvalidArgs(format!("I can't do {other}"))),
        };
        let events = self.events.clone();
        // logind might ask for a password first, so this can't make everyone wait.
        thread::spawn(move || {
            if let Err(error) = logind().and_then(|manager| manager.call_method(method, &(true,))) {
                tracing::error!("{method}: {error}");
            } else if matches!(method, "PowerOff" | "Reboot") {
                let _ = events.send(Event::Logout);
            }
        });
        Ok(())
    }

    #[zbus(signal)]
    async fn era_changed(emitter: &SignalEmitter<'_>, era: u8) -> zbus::Result<()>;
}

fn logind() -> zbus::Result<Proxy<'static>> {
    Proxy::new_owned(
        Connection::system()?,
        LOGIND,
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
}

/// Makes going to sleep wait until the screen is locked.
fn delay(manager: &Proxy<'_>) -> Option<OwnedFd> {
    manager
        .call(
            "Inhibit",
            &("sleep", "Tuxplace", "Locking the screen", "delay"),
        )
        .inspect_err(|error| tracing::debug!("can't delay sleeping: {error}"))
        .ok()
}

fn watch_sleep(events: &Sender<Event>) -> zbus::Result<()> {
    let manager = logind()?;
    let mut hold = delay(&manager);
    for signal in manager.receive_signal("PrepareForSleep")? {
        let sleeping: bool = signal.body().deserialize()?;
        if !sleeping {
            hold = delay(&manager);
            continue;
        }
        if Config::load().lock.on_suspend {
            if events.send(Event::Lock).is_err() {
                break;
            }
            // The lock screen needs a moment before it covers everything.
            thread::sleep(std::time::Duration::from_millis(700));
        }
        // Letting go of this tells logind that we're ready.
        drop(hold.take());
    }
    Ok(())
}

/// `loginctl lock-session` works this way.
fn watch_lock(events: &Sender<Event>) -> zbus::Result<()> {
    let session = Proxy::new_owned(
        Connection::system()?,
        LOGIND,
        "/org/freedesktop/login1/session/auto",
        "org.freedesktop.login1.Session",
    )?;
    for _ in session.receive_signal("Lock")? {
        if events.send(Event::Lock).is_err() {
            break;
        }
    }
    Ok(())
}

pub struct Server {
    connection: Connection,
    era: Arc<Mutex<Era>>,
}

impl Server {
    pub fn start(era: Era, events: Sender<Event>) -> Result<Self, String> {
        let shared = Arc::new(Mutex::new(era));
        let interface = Interface {
            era: shared.clone(),
            events: events.clone(),
        };
        let connection = zbus::blocking::connection::Builder::session()
            .and_then(|builder| builder.serve_at(PATH, interface))
            .and_then(|builder| builder.name(SESSION))
            .and_then(zbus::blocking::connection::Builder::build)
            .map_err(|e| format!("another Tuxplace session might be running: {e}"))?;
        for watch in [watch_sleep, watch_lock] {
            let events = events.clone();
            thread::spawn(move || {
                if let Err(error) = watch(&events) {
                    tracing::info!("logind isn't here: {error}");
                }
            });
        }
        Ok(Self {
            connection,
            era: shared,
        })
    }

    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    pub fn era_changed(&self, era: Era) {
        *self.era.lock().unwrap_or_else(|e| e.into_inner()) = era;
        let sent = SignalEmitter::new(self.connection.inner(), PATH)
            .and_then(|emitter| zbus::block_on(Interface::era_changed(&emitter, era.0)));
        if let Err(error) = sent {
            tracing::warn!("couldn't announce the new era: {error}");
        }
    }
}
