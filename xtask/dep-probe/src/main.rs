//! Links every library Tuxplace plans to use.
//!
//! It never ships. If a distro is missing a library, or has one that's too old, this
//! fails to build there, and we find out now instead of in a later milestone.
#![forbid(unsafe_code)]

// Rust only links a crate that something mentions, so each one gets a mention here.
use {
    async_channel as _, blocking as _, calloop as _, clap as _, gdk4_wayland as _, hound as _,
    image as _, notify as _, pam_client as _, resvg as _, rustix as _, serde as _,
    signal_hook as _, smithay as _, smithay_client_toolkit as _, tiny_skia as _, toml as _,
    tracing as _, tracing_subscriber as _, wasmi as _, xattr as _, xcursor as _, zbus as _,
};

fn main() {
    // These two call into the C libraries, so the linker has to really find them.
    println!(
        "GTK {}.{}, layer-shell protocol {}",
        gtk4::major_version(),
        gtk4::minor_version(),
        gtk4_layer_shell::protocol_version()
    );
}
