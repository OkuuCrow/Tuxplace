//! Starts the whole desktop, restarts parts that crash, and handles logging out. If the
//! panel or the shell dies, the apps you have open don't even notice.
#![forbid(unsafe_code)]

mod autostart;
mod bus;
mod environment;
mod parts;
mod stop;

use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};
use std::sync::mpsc;
use std::time::Duration;

use clap::Parser;
use tp_common::{audio, paths, Era};

#[derive(Parser)]
#[command(name = "tp-session", version, about = "Starts the Tuxplace desktop")]
struct Args {
    /// Which look to start with, 3 or 4
    #[arg(long)]
    era: Option<Era>,
    /// Don't start the programs in the Startup folder
    #[arg(long)]
    no_autostart: bool,
    /// Options for the compositor, like `-- --backend winit`
    #[arg(last = true)]
    wm: Vec<String>,
}

pub enum Event {
    /// A part ended. The first number says which start it was, since old news doesn't count.
    /// The second one is its exit code, if it didn't crash.
    Ended(&'static str, u64, Option<i32>),
    Restart(&'static str),
    SetEra(Era),
    Lock,
    Logout,
    /// Someone wants us gone right now, so there's no time for a sound.
    Stop,
}

/// `guest` means that we're in a window on someone else's desktop. Then I leave that
/// desktop's settings alone, and don't start its apps a second time.
fn run(args: &Args, guest: bool) -> Result<(), String> {
    let era = args.era.unwrap_or_else(Era::at_login);
    let look = era.load()?;
    environment::write_era(era)?;
    environment::prepare();

    let (send, events) = mpsc::channel();
    stop::listen(send.clone())?;
    let mut parts = parts::Parts::new(send.clone());
    let ready = paths::runtime_dir().join("wm-ready");
    let _ = std::fs::remove_file(&ready);
    parts.start("tp-wm", &args.wm)?;
    environment::wait_for(&ready, || {
        matches!(
            events.try_recv(),
            Ok(Event::Ended("tp-wm", ..) | Event::Stop)
        )
    })
    .inspect_err(|_| parts.stop_all())?;

    let server = bus::Server::start(era, send)?;
    environment::share(server.connection());
    let _graphical = environment::Graphical::start(server.connection());
    if !guest {
        environment::theme(&look);
    }
    for part in ["tp-om", "tp-shell", "tp-notify", "tp-polkit"] {
        parts.start_or_log(part);
    }
    let mut panel = parts::panel(&look.panel);
    parts.start_or_log(panel);
    audio::play("startup");
    if !args.no_autostart && !guest {
        autostart::run();
    }

    for event in events {
        match event {
            Event::Ended("tp-wm", ..) => {
                parts.stop_all();
                return Err("the compositor stopped".into());
            }
            Event::Ended(name, start, code) => parts.ended(name, start, code),
            Event::Restart(name) => parts.start_or_log(name),
            Event::SetEra(era) => match era.load() {
                Ok(look) => {
                    environment::write_era(era)?;
                    server.era_changed(era);
                    let new = parts::panel(&look.panel);
                    if new != panel {
                        // The new one starts first, so there's never a moment without one.
                        parts.start_or_log(new);
                        parts.stop(panel);
                        panel = new;
                    }
                    if !guest {
                        environment::theme(&look);
                    }
                }
                Err(error) => tracing::error!("{error}"),
            },
            Event::Lock => parts.start_or_log("tp-lock"),
            Event::Stop => {
                parts.stop_all();
                stop::end_own_bus(server.connection());
                break;
            }
            Event::Logout => {
                audio::play("shutdown");
                std::thread::sleep(Duration::from_millis(600));
                parts.stop_all();
                break;
            }
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = Args::parse();
    let guest = ["WAYLAND_DISPLAY", "DISPLAY"]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()));
    // Everything talks over D-Bus. Login managers usually start one, but a plain terminal
    // on a small system might not have it. As a guest we need our own, or the other desktop
    // would send its apps to us.
    if (guest || std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none())
        && std::env::var_os(stop::OWN_BUS).is_none()
    {
        let error = Command::new("dbus-run-session")
            .arg("--")
            .args(std::env::args_os())
            .env(stop::OWN_BUS, "1")
            .exec();
        eprintln!("tp-session: I couldn't start D-Bus: {error}");
        return ExitCode::FAILURE;
    }
    tp_common::start_logging();
    let result = run(&args, guest);
    if !guest {
        environment::restore();
    }
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("tp-session: {error}");
            ExitCode::FAILURE
        }
    }
}
