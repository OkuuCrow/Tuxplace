//! Types and helpers shared by every Tuxplace crate.
#![forbid(unsafe_code)]

pub mod audio;
pub mod bus;
pub mod clock;
pub mod color;
pub mod config;
pub mod css;
pub mod desktop_entry;
pub mod era;
pub mod i18n;
pub mod paths;
pub mod skin;
pub mod spawn;

pub use color::Color;
pub use config::Config;
pub use era::{Era, EraFile};
pub use skin::Skin;

/// Starts logging to stderr. `TUXPLACE_LOG=debug` shows more.
pub fn start_logging() {
    let level = std::env::var("TUXPLACE_LOG")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(tracing::Level::WARN);
    let _ = tracing_subscriber::fmt()
        .with_max_level(level)
        .with_writer(std::io::stderr)
        .try_init();
    end_with_session();
}

/// The variable that tells a part of the desktop which process it belongs to.
pub const PARENT: &str = "TUXPLACE_PARENT";

/// Makes this program end together with `tp-session`, even if that one gets killed.
/// Programs that something else started stay on their own.
pub fn end_with_session() {
    let wanted: Option<i32> = std::env::var(PARENT)
        .ok()
        .and_then(|text| text.parse().ok());
    let parent = rustix::process::getppid().map(|pid| pid.as_raw_nonzero().get());
    if wanted.is_some() && wanted == parent {
        let signal = rustix::process::Signal::TERM;
        if let Err(error) = rustix::process::set_parent_process_death_signal(Some(signal)) {
            tracing::debug!("the kernel won't tell me when tp-session ends: {error}");
        }
    }
}

/// Tells the user that a program is only a placeholder so far. This function goes away once
/// every program is real.
pub fn not_built_yet(program: &str, milestone: &str) -> std::process::ExitCode {
    eprintln!(
        "{program} {}: not built yet, planned for milestone {milestone}",
        env!("CARGO_PKG_VERSION")
    );
    std::process::ExitCode::FAILURE
}
