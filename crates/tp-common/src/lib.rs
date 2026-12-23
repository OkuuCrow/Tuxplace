//! Types and helpers shared by every Tuxplace crate.
#![forbid(unsafe_code)]

use std::process::ExitCode;

/// Tells the user that a program is only a placeholder so far.
///
/// It returns a failure code on purpose, so a script can't mistake a placeholder for
/// a program that works. This function goes away once every binary is real.
pub fn not_built_yet(program: &str, milestone: &str) -> ExitCode {
    eprintln!(
        "{program} {}: not built yet, planned for milestone {milestone}",
        env!("CARGO_PKG_VERSION")
    );
    ExitCode::FAILURE
}
