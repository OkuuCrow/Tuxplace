//! GTK helpers shared by every Tuxplace program that has windows.
#![forbid(unsafe_code)]

pub mod background;
pub mod bus;
pub mod carry;
pub mod dialog;
pub mod icon;
pub mod look;
pub mod menu;
pub mod preview;
pub mod pulse;

pub use gdk4_wayland;
pub use gtk4 as gtk;
pub use look::Look;

use gtk4::gio;
use gtk4::prelude::*;

/// Gets GTK ready. Every program with windows calls this first.
pub fn start(name: &str) -> Result<(), String> {
    tp_common::start_logging();
    // Our windows are flat boxes. Drawing them with the graphics card would cost about
    // 40 MB more memory per program and look exactly the same.
    if std::env::var_os("GSK_RENDERER").is_none() {
        std::env::set_var("GSK_RENDERER", "cairo");
    }
    gtk4::glib::set_prgname(Some(name));
    gtk4::init().map_err(|e| e.message.to_string())?;
    if let Some(settings) = gtk4::Settings::default() {
        // Scrollbars that hide would be way too modern, and you'd miss that there's more.
        settings.set_gtk_overlay_scrolling(false);
    }
    look::install();
    Ok(())
}

/// Runs until someone calls `quit`. Unlike a `gtk::Application`, this doesn't stop when the
/// last window closes, and panels and the desktop need that.
pub fn run(main_loop: &gtk4::glib::MainLoop) {
    main_loop.run();
}

/// Makes a normal window. `app_id` is the name the compositor knows it by.
pub fn window(title: &str, app_id: &str, icon: &str, width: i32, height: i32) -> gtk4::Window {
    let window = gtk4::Window::builder()
        .title(title)
        .icon_name(icon)
        .default_width(width)
        .default_height(height)
        .build();
    let app_id = app_id.to_owned();
    // GTK sets its own name while it makes the window, so ours has to come right after that.
    window.connect_map(move |window| set_app_id(window, &app_id));
    window
}

fn set_app_id(window: &gtk4::Window, app_id: &str) {
    let toplevel = window
        .surface()
        .and_then(|surface| surface.downcast::<gdk4_wayland::WaylandToplevel>().ok());
    if let Some(toplevel) = toplevel {
        toplevel.set_application_id(app_id);
    }
}

/// Opens a file or a web address with whatever program the user picked for it.
pub fn open_with_default(uri: &str) -> Result<(), String> {
    gio::AppInfo::launch_default_for_uri(uri, gio::AppLaunchContext::NONE)
        .map_err(|e| e.message().to_owned())
}

/// Makes sizes readable, like "1.4 MB".
pub fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    match unit {
        0 => format!("{bytes} {}", UNITS[0]),
        _ if value < 10.0 => format!("{value:.1} {}", UNITS[unit]),
        _ => format!("{value:.0} {}", UNITS[unit]),
    }
}

/// Turns seconds since 1970 into a local date and time.
pub fn date_text(seconds: i64) -> String {
    gtk4::glib::DateTime::from_unix_local(seconds)
        .and_then(|date| date.format("%x %H:%M"))
        .map(Into::into)
        .unwrap_or_default()
}

/// Adds a row to a list. A screen reader says the name, because rows have none by themselves.
pub fn add_row(list: &gtk4::ListBox, child: &impl gtk4::prelude::IsA<gtk4::Widget>, name: &str) {
    let row = gtk4::ListBoxRow::builder().child(child).build();
    row.update_property(&[gtk4::accessible::Property::Label(name)]);
    list.append(&row);
}

#[cfg(test)]
mod tests {
    #[test]
    fn sizes_are_readable() {
        assert_eq!(super::size_text(12), "12 bytes");
        assert_eq!(super::size_text(1536), "1.5 KB");
        assert_eq!(super::size_text(399 * 1024 * 1024), "399 MB");
    }
}
