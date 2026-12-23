//! Where everything is on disk.

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

fn from_env(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

pub fn home() -> PathBuf {
    from_env("HOME").unwrap_or_else(|| PathBuf::from("/"))
}

/// `~/.config/tuxplace`
pub fn config_dir() -> PathBuf {
    xdg_config_home().join("tuxplace")
}

pub fn xdg_config_home() -> PathBuf {
    from_env("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config"))
}

pub fn xdg_data_home() -> PathBuf {
    from_env("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share"))
}

/// `~/.local/share/tuxplace`
pub fn user_data_dir() -> PathBuf {
    xdg_data_home().join("tuxplace")
}

/// Objects that aren't files, like the shredder, have their descriptions in here.
pub fn objects_dir() -> PathBuf {
    user_data_dir().join("objects")
}

/// A folder that goes away when you log out.
pub fn runtime_dir() -> PathBuf {
    from_env("XDG_RUNTIME_DIR")
        .unwrap_or_else(env::temp_dir)
        .join("tuxplace")
}

pub fn xdg_data_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![xdg_data_home()];
    match env::var("XDG_DATA_DIRS") {
        Ok(list) if !list.is_empty() => dirs.extend(list.split(':').map(PathBuf::from)),
        _ => dirs.extend(["/usr/local/share", "/usr/share"].map(PathBuf::from)),
    }
    dirs
}

/// The folder with eras, skins, wallpapers and sounds.
pub fn shared_dir() -> PathBuf {
    if let Some(dir) = from_env("TUXPLACE_DATA_DIR") {
        return dir;
    }
    if let Ok(exe) = env::current_exe() {
        for parent in exe.ancestors().skip(1) {
            // The first one is for installed programs. The second is for `cargo run`.
            for candidate in [parent.join("share/tuxplace"), parent.join("data")] {
                if candidate.join("eras").is_dir() {
                    return candidate;
                }
            }
        }
    }
    // Test programs can sit anywhere, so debug builds also know where the source is.
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    if cfg!(debug_assertions) && source.join("eras").is_dir() {
        return source;
    }
    PathBuf::from("/usr/share/tuxplace")
}

/// The folder with our icon themes. Installed ones share a folder with everyone else's.
pub fn icons_dir() -> PathBuf {
    let shared = shared_dir();
    let own = shared.join("icons");
    match shared.parent() {
        Some(share) if !own.is_dir() => share.join("icons"),
        _ => own,
    }
}

/// The desktop folder. People can move it with xdg-user-dirs, so I check that file first.
pub fn desktop_dir() -> PathBuf {
    user_dir("DESKTOP", "Desktop")
}

pub fn user_dir(key: &str, fallback: &str) -> PathBuf {
    let wanted = format!("XDG_{key}_DIR=");
    fs::read_to_string(xdg_config_home().join("user-dirs.dirs"))
        .ok()
        .and_then(|text| {
            let value = text
                .lines()
                .find_map(|line| line.trim().strip_prefix(&wanted))?
                .trim_matches('"')
                .to_owned();
            Some(match value.strip_prefix("$HOME") {
                Some(rest) => home().join(rest.trim_start_matches('/')),
                None => PathBuf::from(value),
            })
        })
        .filter(|path| path.is_absolute() && *path != home())
        .unwrap_or_else(|| home().join(fallback))
}

/// Writes into the file that's there already. Replacing it would lose its attributes, and
/// that's where objects keep their settings.
pub fn write_in_place(path: &Path, bytes: &[u8]) -> io::Result<()> {
    fs::write(path, bytes)
}

/// Saves a file in one step, so a crash can't leave half of it behind.
pub fn write_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let temporary = path.with_file_name(name);
    fs::write(&temporary, contents)?;
    fs::rename(&temporary, path).inspect_err(|_| {
        let _ = fs::remove_file(&temporary);
    })
}

/// Looks for a program in `PATH`.
pub fn find_program(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
}
