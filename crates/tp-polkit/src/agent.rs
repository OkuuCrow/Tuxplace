//! Tells polkit about us and takes its requests.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_channel::{Receiver, Sender};
use zbus::blocking::{connection::Builder, Connection};
use zbus::zvariant::{OwnedValue, Value};

const PATH: &str = "/org/tuxplace/PolicyKit1/AuthenticationAgent";
const POLKIT: &str = "org.freedesktop.PolicyKit1";

pub struct Request {
    pub message: String,
    pub icon: String,
    pub action: String,
    pub cookie: String,
    /// The people whose password would be good enough.
    pub users: Vec<String>,
    /// Gets a message when polkit doesn't need an answer anymore.
    pub cancelled: Receiver<()>,
    pub done: Sender<Result<(), Error>>,
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.freedesktop.PolicyKit1.Error")]
pub enum Error {
    #[zbus(error)]
    ZBus(zbus::Error),
    Failed(String),
    Cancelled(String),
}

struct Agent {
    requests: Sender<Request>,
    waiting: Arc<Mutex<HashMap<String, Sender<()>>>>,
}

/// Turns a user number into a name.
fn user_name(id: u32) -> Option<String> {
    let output = std::process::Command::new("id")
        .args(["-un", "--", &id.to_string()])
        .output()
        .ok()?;
    let name = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!name.is_empty()).then_some(name)
}

fn names(identities: &[(String, HashMap<String, OwnedValue>)]) -> Vec<String> {
    let mut names: Vec<String> = identities
        .iter()
        .filter(|(kind, _)| kind == "unix-user")
        .filter_map(|(_, details)| u32::try_from(details.get("uid")?).ok())
        .filter_map(user_name)
        .collect();
    // If my own password works, that's the one people know best.
    let me = std::env::var("USER").unwrap_or_default();
    names.sort_by_key(|name| *name != me);
    names
}

#[zbus::interface(name = "org.freedesktop.PolicyKit1.AuthenticationAgent")]
impl Agent {
    #[allow(clippy::too_many_arguments)]
    async fn begin_authentication(
        &self,
        action_id: String,
        message: String,
        icon_name: String,
        _details: HashMap<String, String>,
        cookie: String,
        identities: Vec<(String, HashMap<String, OwnedValue>)>,
    ) -> Result<(), Error> {
        let users = names(&identities);
        if users.is_empty() {
            return Err(Error::Failed("nobody here can allow this".into()));
        }
        let (cancel, cancelled) = async_channel::bounded(1);
        let (done, answer) = async_channel::bounded(1);
        self.waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(cookie.clone(), cancel);
        let request = Request {
            message,
            icon: icon_name,
            action: action_id,
            cookie: cookie.clone(),
            users,
            cancelled,
            done,
        };
        let gone = |_| Error::Failed("the dialog is gone".into());
        let sent = self.requests.send(request).await.map_err(|_| gone(()));
        let result = match sent {
            Ok(()) => answer.recv().await.map_err(|_| gone(())).and_then(|r| r),
            Err(error) => Err(error),
        };
        self.waiting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&cookie);
        result
    }

    fn cancel_authentication(&self, cookie: String) {
        let waiting = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cancel) = waiting.get(&cookie) {
            let _ = cancel.try_send(());
        }
    }
}

/// The number of our login session. polkit only sends us requests from that one.
fn session(connection: &Connection) -> Result<String, String> {
    if let Ok(id) = std::env::var("XDG_SESSION_ID") {
        return Ok(id);
    }
    let reply = connection
        .call_method(
            Some("org.freedesktop.login1"),
            "/org/freedesktop/login1/session/auto",
            Some("org.freedesktop.DBus.Properties"),
            "Get",
            &("org.freedesktop.login1.Session", "Id"),
        )
        .map_err(|e| e.to_string())?;
    let value: OwnedValue = reply.body().deserialize().map_err(|e| e.to_string())?;
    String::try_from(value).map_err(|e| e.to_string())
}

pub fn start(requests: Sender<Request>) -> Result<Connection, String> {
    let agent = Agent {
        requests,
        waiting: Arc::default(),
    };
    let connection = Builder::system()
        .and_then(|builder| builder.serve_at(PATH, agent))
        .and_then(Builder::build)
        .map_err(|e| e.to_string())?;
    let id = session(&connection)?;
    let subject = (
        "unix-session",
        HashMap::from([("session-id", Value::from(id))]),
    );
    let language = std::env::var("LANG").unwrap_or_else(|_| "C".into());
    connection
        .call_method(
            Some(POLKIT),
            "/org/freedesktop/PolicyKit1/Authority",
            Some("org.freedesktop.PolicyKit1.Authority"),
            "RegisterAuthenticationAgent",
            &(subject, language, PATH),
        )
        .map_err(|e| e.to_string())?;
    Ok(connection)
}
