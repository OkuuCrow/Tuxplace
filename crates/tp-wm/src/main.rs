//! The Tuxplace compositor and window manager. It puts every window on the screen, draws
//! the frames around them and hands out the mouse and keyboard.
// Unsafe code is only allowed in the backends, where we talk to the graphics driver.
#![deny(unsafe_code)]

mod backend;
mod cursor;
mod dbus;
mod focus;
mod frame;
mod handlers;
mod input;
mod menu;
mod protocols;
mod render;
mod state;
mod windows;
mod xwayland;

use std::process::ExitCode;

use clap::{Parser, ValueEnum};

#[derive(Clone, Copy, Debug, PartialEq, ValueEnum)]
pub enum BackendKind {
    /// Real hardware if there's no other desktop running, a window if there is
    Auto,
    /// A window inside another desktop
    Winit,
    /// Straight on the graphics card
    Kms,
    /// No screen at all, for tests
    Headless,
}

#[derive(Parser)]
#[command(name = "tp-wm", version, about = "The Tuxplace compositor")]
pub struct Args {
    #[arg(long, value_enum, default_value = "auto")]
    pub backend: BackendKind,
    /// Screen size for the headless backend, like 1024x768. Repeat it for more screens.
    #[arg(long, value_parser = parse_size)]
    pub size: Vec<(i32, i32)>,
    /// Scale for the headless backend
    #[arg(long, default_value_t = 1.0)]
    pub scale: f64,
    /// Don't start XWayland
    #[arg(long)]
    pub no_xwayland: bool,
    /// Run this once the desktop is up, and quit when it ends
    #[arg(last = true)]
    pub command: Vec<String>,
}

pub fn parse_size(text: &str) -> Result<(i32, i32), String> {
    text.split_once('x')
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .filter(|&(w, h)| (64..=16384).contains(&w) && (64..=16384).contains(&h))
        .ok_or_else(|| format!("\"{text}\" is not a size like 1024x768"))
}

fn main() -> ExitCode {
    tp_common::start_logging();
    match backend::run(&Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("tp-wm: {error}");
            ExitCode::FAILURE
        }
    }
}
