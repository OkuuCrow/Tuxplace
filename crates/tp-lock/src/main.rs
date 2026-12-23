//! Lockup, the lock screen. It uses the ext-session-lock protocol, where the compositor
//! itself hides everything. Even if this program crashes, the screen stays locked.
#![forbid(unsafe_code)]

mod draw;
mod password;
mod screen;

use std::process::ExitCode;

/// Means "I never locked anything", so nobody tries to start me again.
const NOT_LOCKED: u8 = 2;

fn main() -> ExitCode {
    if std::env::args().len() > 1 {
        println!(
            "tp-lock {}\nLocks the screen until you type your password.\n\n\
             tp-session starts it. Use `tp-ctl lock` to lock the screen yourself.",
            env!("CARGO_PKG_VERSION")
        );
        return ExitCode::SUCCESS;
    }
    tp_common::start_logging();
    // Locking first and finding out later that no password works would be really bad.
    let user = match password::ready() {
        Ok(user) => user,
        Err(error) => {
            eprintln!("tp-lock: {error}");
            return ExitCode::from(NOT_LOCKED);
        }
    };
    match screen::run(user) {
        Ok(screen::End::Unlocked) => ExitCode::SUCCESS,
        Ok(screen::End::Refused) => {
            eprintln!("tp-lock: the screen is locked already");
            ExitCode::from(NOT_LOCKED)
        }
        Err(error) => {
            eprintln!("tp-lock: {error}");
            ExitCode::FAILURE
        }
    }
}
