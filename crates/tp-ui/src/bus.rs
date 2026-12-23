//! Talking to our other programs without freezing the window while we wait.

use std::sync::OnceLock;

use gtk4::{gio, glib};
use tp_common::bus::{
    ObjectModelProxyBlocking, SessionProxyBlocking, ShellProxyBlocking, WindowManagerProxyBlocking,
};
use tp_common::i18n::tr;
use zbus::blocking::Connection;

pub type Answer<T> = Result<T, String>;

/// The one connection this program uses for everything.
pub fn session() -> Answer<&'static Connection> {
    static CONNECTION: OnceLock<Answer<Connection>> = OnceLock::new();
    CONNECTION
        .get_or_init(|| Connection::session().map_err(|e| e.to_string()))
        .as_ref()
        .map_err(Clone::clone)
}

/// The system bus, where things like the battery and the network live.
pub fn system() -> Answer<&'static Connection> {
    static CONNECTION: OnceLock<Answer<Connection>> = OnceLock::new();
    CONNECTION
        .get_or_init(|| {
            Connection::system().map_err(|error| {
                tracing::info!("can't reach the system bus: {error}");
                tr("The system services aren't running on this computer.")
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// What [`message`] says when the service isn't there. If it's one of ours, it might just
/// be starting, so asking again in a moment can help.
pub fn not_running() -> String {
    tr("That service isn't running.")
}

/// The message that a person should see.
pub fn message(error: zbus::Error) -> String {
    match error {
        // These mean that nobody is home at that address, or that they just left.
        zbus::Error::MethodError(name, _, _)
            if [".ServiceUnknown", ".NameHasNoOwner", ".NoReply"]
                .iter()
                .any(|end| name.ends_with(end)) =>
        {
            not_running()
        }
        zbus::Error::MethodError(name, text, _) => text.unwrap_or_else(|| name.to_string()),
        zbus::Error::FDO(error) => match *error {
            zbus::fdo::Error::Failed(text) => text,
            other => other.to_string(),
        },
        other => other.to_string(),
    }
}

/// Runs something slow on another thread and hands the answer back to this one.
pub fn ask<T: Send + 'static>(
    job: impl FnOnce() -> Answer<T> + Send + 'static,
    then: impl FnOnce(Answer<T>) + 'static,
) {
    glib::spawn_future_local(async move {
        let answer = gio::spawn_blocking(job)
            .await
            .unwrap_or_else(|_| Err("something crashed while I was working on that".into()));
        then(answer);
    });
}

macro_rules! service {
    ($name:ident, $proxy:ident) => {
        /// Asks this service something. The answer comes back on the main thread.
        pub fn $name<T: Send + 'static>(
            job: impl FnOnce(&$proxy<'static>) -> zbus::Result<T> + Send + 'static,
            then: impl FnOnce(Answer<T>) + 'static,
        ) {
            ask(
                move || {
                    let proxy = $proxy::new(session()?).map_err(message)?;
                    job(&proxy).map_err(message)
                },
                then,
            );
        }
    };
}

service!(objects, ObjectModelProxyBlocking);
service!(windows, WindowManagerProxyBlocking);
service!(session_control, SessionProxyBlocking);
service!(shell, ShellProxyBlocking);

/// For things where the only interesting answer is an error.
pub fn or_complain<T>(answer: Answer<T>) {
    if let Err(error) = answer {
        crate::dialog::complain(&error);
    }
}

/// Listens on another thread and calls the function here for everything it sends. If the
/// source stops, like when a service crashes, it starts over after a moment.
pub fn listen<T: Send + 'static>(
    source: impl Fn(&dyn Fn(T)) -> Answer<()> + Send + 'static,
    heard: impl Fn(T) + 'static,
) {
    let (send, receive) = async_channel::unbounded();
    std::thread::spawn(move || loop {
        let result = source(&|item| {
            // This only fails when the program is closing.
            let _ = send.send_blocking(item);
        });
        if let Err(error) = result {
            tracing::debug!("a listener stopped: {error}");
        }
        if send.is_closed() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    });
    glib::spawn_future_local(async move {
        while let Ok(item) = receive.recv().await {
            heard(item);
        }
    });
}

/// Calls the function with every folder that changed.
pub fn on_objects_changed(heard: impl Fn(String) + 'static) {
    listen(
        |send| {
            let proxy = ObjectModelProxyBlocking::new(session()?).map_err(message)?;
            for signal in proxy.receive_changed().map_err(message)? {
                if let Ok(args) = signal.args() {
                    send(args.folder.clone());
                }
            }
            Ok(())
        },
        heard,
    );
}

/// Calls the function with the window list, now and after every change.
pub fn on_windows_changed(heard: impl Fn(Vec<tp_common::bus::WindowInfo>) + 'static) {
    listen(
        |send| {
            let proxy = WindowManagerProxyBlocking::new(session()?).map_err(message)?;
            let changes = proxy.receive_windows_changed().map_err(message)?;
            send(proxy.windows().map_err(message)?);
            for _ in changes {
                send(proxy.windows().map_err(message)?);
            }
            Ok(())
        },
        heard,
    );
}
