//! Draws every icon, cursor and wallpaper, and makes every sound. Run it with
//! `cargo run -p artgen`, and it writes everything into `data/`. The results are in Git
//! too, so nobody has to run this just to build Tuxplace.
//!
//! It's all original. Nothing here is traced or copied from another system.
#![forbid(unsafe_code)]

mod cursors;
mod icons;
mod pen;
mod sounds;
mod themes;
mod wallpapers;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

type Done = Result<(), Box<dyn std::error::Error>>;

fn run(data: &Path) -> Done {
    icons::write(&data.join("icons"))?;
    cursors::write(&data.join("icons/Tuxplace/cursors"))?;
    wallpapers::write(&data.join("wallpapers"))?;
    sounds::write(&data.join("sounds"))?;
    themes::write(&data.join("themes"))?;
    Ok(())
}

fn main() -> ExitCode {
    let data: PathBuf = std::env::args_os().nth(1).map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data"),
        Into::into,
    );
    match run(&data) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("artgen: {error}");
            ExitCode::FAILURE
        }
    }
}
