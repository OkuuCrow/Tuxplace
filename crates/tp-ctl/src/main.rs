//! Controls the desktop from a terminal or a script. The compositor uses it too, for keys
//! like volume and brightness.
#![forbid(unsafe_code)]

mod doctor;
mod hardware;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use tp_common::bus::{
    ObjectModelProxyBlocking, SessionProxyBlocking, ShellProxyBlocking, WindowManagerProxyBlocking,
};
use tp_common::{audio, clock, paths, Config};
use zbus::blocking::Connection;

#[derive(Parser)]
#[command(name = "tp-ctl", version, about = "Controls the Tuxplace desktop")]
struct Args {
    #[command(subcommand)]
    action: Action,
}

#[derive(Clone, Copy, ValueEnum)]
enum Step {
    Up,
    Down,
    Mute,
}

#[derive(Clone, Copy, ValueEnum)]
enum Power {
    Poweroff,
    Reboot,
    Suspend,
    Hibernate,
}

#[derive(Subcommand)]
enum Action {
    /// Show a setting, or all of them
    Get { key: Option<String> },
    /// Change a setting, like `set windows.desktops 6`
    Set { key: String, value: String },
    /// Open an object, like `open tp:drives` or `open ~/Music`
    Open { id: String },
    /// Open an object's settings notebook
    Settings { id: String },
    /// Show a dialog: find, run, shutdown or wizard
    Show { what: String },
    /// List what's in a folder object
    List { folder: String },
    /// Put things into the shredder
    Shred { files: Vec<PathBuf> },
    /// Undo the last change to an object
    Undo,
    /// List the open windows
    Windows,
    /// Lock the screen
    Lock,
    /// Log out
    Logout,
    /// Turn the computer off, restart it or put it to sleep
    Power { action: Power },
    /// Change the volume
    Volume { step: Step },
    /// Change the screen's brightness
    Brightness { step: Step },
    /// Save a picture of the screen
    Screenshot { file: Option<PathBuf> },
    /// Check that everything Tuxplace needs is there
    Doctor,
}

fn session() -> Result<Connection, String> {
    Connection::session().map_err(|e| format!("D-Bus isn't running: {e}"))
}

fn plain(error: zbus::Error) -> String {
    match error {
        zbus::Error::MethodError(_, Some(text), _) => text,
        other => other.to_string(),
    }
}

/// Turns `Music` into a full path, but leaves IDs like `tp:drives` alone.
fn object(id: &str) -> String {
    if id.starts_with("tp:") || id.starts_with("app:") || id.starts_with('/') {
        return id.to_owned();
    }
    std::path::absolute(id).map_or_else(
        |_| id.to_owned(),
        |path| path.to_string_lossy().into_owned(),
    )
}

fn screenshot(file: Option<PathBuf>) -> Result<(), String> {
    let file = file.map_or_else(
        || {
            let time = clock::iso(clock::now()).replace('T', " ").replace(':', "-");
            paths::user_dir("PICTURES", "Pictures").join(format!("Screenshot {time}.png"))
        },
        |file| std::path::absolute(&file).unwrap_or(file),
    );
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    let connection = session()?;
    let wm = WindowManagerProxyBlocking::new(&connection).map_err(plain)?;
    wm.screenshot(&file.to_string_lossy()).map_err(plain)?;
    println!("{}", file.display());
    hardware::notify(
        &connection,
        "camera-photo",
        "Screenshot saved",
        &file.to_string_lossy(),
    );
    Ok(())
}

fn run(action: Action) -> Result<(), String> {
    match action {
        Action::Get { key } => {
            let config = Config::try_load()?;
            match key {
                None => print!(
                    "{}",
                    toml::to_string_pretty(&config).map_err(|e| e.to_string())?
                ),
                Some(key) => match config.get(&key) {
                    Some(toml::Value::String(text)) => println!("{text}"),
                    Some(value) => println!("{value}"),
                    None => return Err(format!("{key} isn't set, or there's no such setting")),
                },
            }
            Ok(())
        }
        Action::Set { key, value } => {
            let mut config = Config::try_load()?;
            config.set_text(&key, &value)?;
            config.save()
        }
        Action::Volume { step } => {
            match step {
                Step::Up => audio::change_level(5)?,
                Step::Down => audio::change_level(-5)?,
                Step::Mute => audio::toggle_mute(false)?,
            }
            let level = audio::level(false).unwrap_or_default();
            let shown = if level.muted { 0 } else { level.percent };
            hardware::show_level(&session()?, level.icon(), shown);
            Ok(())
        }
        Action::Brightness { step } => {
            let percent = tp_common::brightness::change_level(match step {
                Step::Up => 10,
                Step::Down | Step::Mute => -10,
            })?;
            hardware::show_level(&session()?, "display-brightness", percent);
            Ok(())
        }
        Action::Screenshot { file } => screenshot(file),
        Action::Doctor => doctor::run(),
        other => over_bus(other),
    }
}

fn over_bus(action: Action) -> Result<(), String> {
    let connection = session()?;
    let done = match action {
        Action::Open { id } => {
            ShellProxyBlocking::new(&connection).and_then(|shell| shell.open(&object(&id)))
        }
        Action::Settings { id } => {
            ShellProxyBlocking::new(&connection).and_then(|shell| shell.open_settings(&object(&id)))
        }
        Action::Show { what } => {
            ShellProxyBlocking::new(&connection).and_then(|shell| shell.show(&what))
        }
        Action::List { folder } => ObjectModelProxyBlocking::new(&connection).and_then(|om| {
            for object in om.list(&object(&folder))? {
                println!("{:<14} {:<28} {}", object.class, object.title, object.id);
            }
            Ok(())
        }),
        Action::Shred { files } => ObjectModelProxyBlocking::new(&connection).and_then(|om| {
            let ids: Vec<String> = files
                .iter()
                .map(|file| object(&file.to_string_lossy()))
                .collect();
            let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
            om.shred(&ids).map(|_| ())
        }),
        Action::Undo => ObjectModelProxyBlocking::new(&connection)
            .and_then(|om| om.undo())
            .map(|back| back.iter().for_each(|id| println!("{id}"))),
        Action::Windows => WindowManagerProxyBlocking::new(&connection).and_then(|wm| {
            for window in wm.windows()? {
                let mark = if window.active { '*' } else { ' ' };
                println!(
                    "{mark} {:>3}  {:<30} {}",
                    window.id, window.app_id, window.title
                );
            }
            Ok(())
        }),
        Action::Lock => SessionProxyBlocking::new(&connection).and_then(|session| session.lock()),
        Action::Logout => {
            SessionProxyBlocking::new(&connection).and_then(|session| session.logout())
        }
        Action::Power { action } => {
            let action = match action {
                Power::Poweroff => "poweroff",
                Power::Reboot => "reboot",
                Power::Suspend => "suspend",
                Power::Hibernate => "hibernate",
            };
            SessionProxyBlocking::new(&connection).and_then(|session| session.power(action))
        }
        _ => unreachable!("run() handles the rest"),
    };
    done.map_err(plain)
}

fn main() -> ExitCode {
    match run(Args::parse().action) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("tp-ctl: {error}");
            ExitCode::FAILURE
        }
    }
}
