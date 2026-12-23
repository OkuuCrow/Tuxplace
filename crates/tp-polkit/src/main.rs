//! The password dialog for admin tasks. polkit is the service that decides who may do
//! what, and it asks a program like this one when it needs a password.
#![forbid(unsafe_code)]

mod agent;
mod dialog;
mod helper;

use std::process::ExitCode;

use tp_ui::gtk::glib;

fn main() -> ExitCode {
    if std::env::args().len() > 1 {
        println!(
            "tp-polkit {}\nAsks for your password when an admin task needs it. tp-session starts it.",
            env!("CARGO_PKG_VERSION")
        );
        return ExitCode::SUCCESS;
    }
    if let Err(error) = tp_ui::start("tp-polkit") {
        eprintln!("tp-polkit: {error}");
        return ExitCode::FAILURE;
    }
    let (send, requests) = async_channel::unbounded();
    // This has to live as long as the program, or polkit forgets about us.
    let _connection = match agent::start(send) {
        Ok(connection) => connection,
        Err(error) => {
            // A computer without polkit is fine. It just never asks.
            tracing::warn!("polkit isn't here, so nobody will ask for passwords: {error}");
            glib::MainLoop::new(None, false).run();
            return ExitCode::SUCCESS;
        }
    };
    glib::spawn_future_local(async move {
        // One after the other, because two password dialogs at once would be confusing.
        while let Ok(request) = requests.recv().await {
            dialog::ask(request).await;
        }
    });
    glib::MainLoop::new(None, false).run();
    ExitCode::SUCCESS
}
