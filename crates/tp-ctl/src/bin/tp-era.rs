//! Switches between the two looks.
#![forbid(unsafe_code)]

use std::process::ExitCode;

use clap::{Parser, Subcommand};
use tp_common::bus::SessionProxyBlocking;
use tp_common::{Config, Era};

#[derive(Parser)]
#[command(
    name = "tp-era",
    version,
    about = "Shows or changes the look of the desktop"
)]
struct Args {
    #[command(subcommand)]
    action: Option<Action>,
}

#[derive(Subcommand)]
enum Action {
    /// Show which era is on
    Get,
    /// Show every era there is
    List,
    /// Switch to another era right away
    Set { era: Era },
}

fn set(era: Era) -> Result<(), String> {
    let told = zbus::blocking::Connection::session()
        .and_then(|connection| SessionProxyBlocking::new(&connection)?.set_era(era.0));
    if told.is_ok() {
        return Ok(());
    }
    // Without a running desktop it still counts for the next login.
    Config::update(|config| config.era = Some(era))?;
    println!("Tuxplace isn't running, so Era {era} starts with your next login.");
    Ok(())
}

fn main() -> ExitCode {
    let result = match Args::parse().action.unwrap_or(Action::Get) {
        Action::Get => {
            println!("{}", Era::current());
            Ok(())
        }
        Action::List => {
            for era in Era::all() {
                let mark = if era.number == Era::current() {
                    '*'
                } else {
                    ' '
                };
                println!("{mark} {}  {}", era.number, era.summary);
            }
            Ok(())
        }
        Action::Set { era } => set(era),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("tp-era: {error}");
            ExitCode::FAILURE
        }
    }
}
