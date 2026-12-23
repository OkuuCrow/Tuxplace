//! Types and helpers shared by every Tuxplace crate.
#![forbid(unsafe_code)]

pub mod bus;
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
