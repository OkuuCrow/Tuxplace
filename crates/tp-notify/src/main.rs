//! Notifications, and the bar that shows up when you change the volume or the brightness.
#![forbid(unsafe_code)]

mod osd;
mod popups;
mod server;

use std::process::ExitCode;

use tp_ui::gtk::glib;

fn main() -> ExitCode {
    if std::env::args().len() > 1 {
        println!(
            "tp-notify {}\nShows notifications. tp-session starts it.",
            env!("CARGO_PKG_VERSION")
        );
        return ExitCode::SUCCESS;
    }
    if let Err(error) = tp_ui::start("tp-notify") {
        eprintln!("tp-notify: {error}");
        return ExitCode::FAILURE;
    }
    let (send, requests) = async_channel::unbounded();
    let server = match server::start(send) {
        Ok(server) => server,
        Err(error) => {
            eprintln!("tp-notify: {error}");
            return ExitCode::FAILURE;
        }
    };
    let popups = popups::Popups::new(server);
    let osd = osd::Osd::new();
    glib::spawn_future_local(async move {
        while let Ok(request) = requests.recv().await {
            match request {
                server::Request::Show(notification) => popups.show(*notification),
                server::Request::Close(id) => popups.close(id, server::Reason::Closed),
                server::Request::Level { icon, percent } => osd.show(&icon, percent),
            }
        }
    });
    glib::MainLoop::new(None, false).run();
    ExitCode::SUCCESS
}
