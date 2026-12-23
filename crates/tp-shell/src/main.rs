//! The desktop, folder windows and settings notebooks. Everything runs in one process, so
//! dragging between folders is quick and they all share memory.
#![forbid(unsafe_code)]

mod actions;
mod desktop;
mod folder;
mod pages;
mod pane;
mod settings;
mod shell;
mod tile;
mod tools;

use std::process::ExitCode;

use tp_common::bus::SHELL;
use tp_ui::bus;
use tp_ui::gtk::glib;

const PATH: &str = "/org/tuxplace/Shell";

enum Request {
    Open(String),
    Settings(String),
    Show(String),
}

struct Interface {
    requests: async_channel::Sender<Request>,
}

impl Interface {
    fn send(&self, request: Request) -> zbus::fdo::Result<()> {
        self.requests
            .try_send(request)
            .map_err(|_| zbus::fdo::Error::Failed("the shell is shutting down".into()))
    }
}

#[zbus::interface(name = "org.tuxplace.Shell")]
impl Interface {
    fn open(&self, id: String) -> zbus::fdo::Result<()> {
        self.send(Request::Open(id))
    }

    fn open_settings(&self, id: String) -> zbus::fdo::Result<()> {
        self.send(Request::Settings(id))
    }

    /// Shows one of our dialogs, like "find", "run" or "shutdown".
    fn show(&self, what: String) -> zbus::fdo::Result<()> {
        self.send(Request::Show(what))
    }
}

fn serve() -> Result<(), String> {
    let (send, receive) = async_channel::unbounded();
    let connection = bus::session()?;
    connection
        .object_server()
        .at(PATH, Interface { requests: send })
        .map_err(|e| e.to_string())?;
    connection
        .request_name(SHELL)
        .map_err(|_| "another shell is already running".to_owned())?;
    glib::spawn_future_local(async move {
        while let Ok(request) = receive.recv().await {
            match request {
                Request::Open(id) => actions::open(&id, None),
                Request::Settings(id) => settings::open(&id),
                Request::Show(what) => actions::show(&what),
            }
        }
    });
    Ok(())
}

fn main() -> ExitCode {
    if let Some(argument) = std::env::args().nth(1) {
        let known = argument == "--version" || argument == "--help";
        println!("tp-shell {}", env!("CARGO_PKG_VERSION"));
        println!("It draws the desktop and the folders. tp-session starts it.");
        return if known {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    if let Err(error) = tp_ui::start("tp-shell").and_then(|()| serve()) {
        eprintln!("tp-shell: {error}");
        return ExitCode::FAILURE;
    }
    shell::start();
    desktop::start();
    tools::wizard::greet();
    glib::MainLoop::new(None, false).run();
    ExitCode::SUCCESS
}
