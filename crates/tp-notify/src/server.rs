//! The D-Bus side: `org.freedesktop.Notifications`, which every app knows, and our own
//! `org.tuxplace.Osd`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::thread;

use async_channel::Sender;
use tp_common::bus::OSD;
use zbus::blocking::connection::Builder;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedValue, Structure, Value};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Urgency {
    Low,
    #[default]
    Normal,
    Critical,
}

/// Pixels that an app sent along.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: i32,
    pub height: i32,
    pub stride: i32,
    pub alpha: bool,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notification {
    pub id: u32,
    pub app: String,
    pub icon: String,
    pub picture: Option<Picture>,
    pub title: String,
    pub text: String,
    /// The name that goes back to the app, and what the button says.
    pub actions: Vec<(String, String)>,
    pub urgency: Urgency,
    pub silent: bool,
    /// In milliseconds. Negative means that I decide, and 0 means it stays.
    pub timeout: i32,
}

pub enum Request {
    Show(Box<Notification>),
    Close(u32),
    Level { icon: String, percent: u32 },
}

/// Why a notification went away. The numbers come from the specification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Expired = 1,
    Dismissed = 2,
    Closed = 3,
}

enum Event {
    Closed(u32, Reason),
    Picked(u32, String),
}

/// Tells apps what happened with their notifications.
#[derive(Clone)]
pub struct Server(mpsc::Sender<Event>);

impl Server {
    pub fn closed(&self, id: u32, reason: Reason) {
        // This only fails when the program is ending.
        let _ = self.0.send(Event::Closed(id, reason));
    }

    pub fn picked(&self, id: u32, action: &str) {
        let _ = self.0.send(Event::Picked(id, action.to_owned()));
    }
}

struct Notifications {
    requests: Sender<Request>,
    next: AtomicU32,
}

fn text(hints: &HashMap<String, OwnedValue>, key: &str) -> String {
    match hints.get(key).map(|value| &**value) {
        Some(Value::Str(text)) => text.to_string(),
        _ => String::new(),
    }
}

fn picture(value: &Value<'_>) -> Option<Picture> {
    let parts = Structure::try_from(value.try_clone().ok()?).ok()?;
    let [width, height, stride, alpha, bits, channels, bytes] = parts.fields() else {
        return None;
    };
    let number = |value: &Value<'_>| i32::try_from(value).ok();
    let picture = Picture {
        width: number(width)?,
        height: number(height)?,
        stride: number(stride)?,
        alpha: bool::try_from(alpha).ok()?,
        bytes: Vec::<u8>::try_from(bytes.try_clone().ok()?).ok()?,
    };
    // An app could send numbers that don't fit together, and then I'd read too far.
    let pixel = if picture.alpha { 4 } else { 3 };
    let sane = number(bits)? == 8
        && number(channels)? == pixel
        && (1..=4096).contains(&picture.width)
        && (1..=4096).contains(&picture.height)
        && picture.stride >= picture.width * pixel;
    let needed = i64::from(picture.stride) * i64::from(picture.height - 1)
        + i64::from(picture.width * pixel);
    (sane && picture.bytes.len() as i64 >= needed).then_some(picture)
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Notifications {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> u32 {
        let id = match replaces_id {
            // 0 isn't allowed as an id, so I skip it when the counter wraps around.
            0 => loop {
                let id = self.next.fetch_add(1, Ordering::Relaxed);
                if id != 0 {
                    break id;
                }
            },
            id => id,
        };
        let urgency = match hints.get("urgency").map(|value| &**value) {
            Some(Value::U8(0)) => Urgency::Low,
            Some(Value::U8(2)) => Urgency::Critical,
            _ => Urgency::Normal,
        };
        let silent = matches!(
            hints.get("suppress-sound").map(|value| &**value),
            Some(Value::Bool(true))
        );
        let sent = ["image-data", "image_data", "icon_data"]
            .iter()
            .find_map(|key| hints.get(*key));
        let icon = [
            text(&hints, "image-path"),
            app_icon,
            text(&hints, "desktop-entry"),
        ]
        .into_iter()
        .find(|icon| !icon.is_empty())
        .unwrap_or_default();
        let notification = Notification {
            id,
            app: app_name,
            icon: icon.strip_prefix("file://").unwrap_or(&icon).to_owned(),
            picture: sent.and_then(|value| picture(value)),
            title: summary,
            text: body,
            actions: actions
                .chunks_exact(2)
                .map(|pair| (pair[0].clone(), pair[1].clone()))
                .collect(),
            urgency,
            silent,
            timeout: expire_timeout,
        };
        let _ = self
            .requests
            .send_blocking(Request::Show(Box::new(notification)));
        id
    }

    fn close_notification(&self, id: u32) {
        let _ = self.requests.send_blocking(Request::Close(id));
    }

    fn get_capabilities(&self) -> Vec<&'static str> {
        vec![
            "actions",
            "body",
            "body-hyperlinks",
            "body-markup",
            "icon-static",
            "persistence",
            "sound",
        ]
    }

    fn get_server_information(&self) -> (&'static str, &'static str, &'static str, &'static str) {
        ("tp-notify", "Tuxplace", env!("CARGO_PKG_VERSION"), "1.2")
    }

    #[zbus(signal)]
    async fn notification_closed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(
        emitter: &SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;
}

struct Levels(Sender<Request>);

#[zbus::interface(name = "org.tuxplace.Osd")]
impl Levels {
    fn show_level(&self, icon: String, percent: u32) {
        let _ = self.0.send_blocking(Request::Level { icon, percent });
    }
}

pub fn start(requests: Sender<Request>) -> Result<Server, String> {
    let notifications = Notifications {
        requests: requests.clone(),
        next: AtomicU32::new(1),
    };
    let connection = Builder::session()
        .and_then(|builder| builder.serve_at(PATH, notifications))
        .and_then(|builder| builder.serve_at("/org/tuxplace/Osd", Levels(requests)))
        .and_then(|builder| builder.name(OSD))
        .and_then(Builder::build)
        .map_err(|e| e.to_string())?;
    // Another desktop's notification program might be running. The volume bar still works.
    if let Err(error) = connection.request_name(NAME) {
        tracing::warn!("something else shows notifications already: {error}");
    }
    let (send, events) = mpsc::channel();
    thread::spawn(move || {
        let Ok(emitter) = SignalEmitter::new(connection.inner(), PATH) else {
            return;
        };
        for event in events {
            let sent = zbus::block_on(async {
                match &event {
                    Event::Closed(id, reason) => {
                        Notifications::notification_closed(&emitter, *id, *reason as u32).await
                    }
                    Event::Picked(id, action) => {
                        Notifications::action_invoked(&emitter, *id, action).await
                    }
                }
            });
            if let Err(error) = sent {
                tracing::warn!("couldn't tell the app: {error}");
            }
        }
    });
    Ok(Server(send))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(width: i32, height: i32, stride: i32, length: usize) -> Option<Picture> {
        let value = Value::from((width, height, stride, true, 8, 4, vec![0_u8; length]));
        picture(&value)
    }

    #[test]
    fn only_takes_pictures_that_add_up() {
        assert!(sent(2, 2, 8, 16).is_some());
        assert!(sent(2, 2, 8, 15).is_none());
        assert!(sent(2, 2, 4, 16).is_none());
        assert!(sent(-1, 2, 8, 16).is_none());
        assert!(sent(100_000, 100_000, 400_000, 16).is_none());
    }
}
