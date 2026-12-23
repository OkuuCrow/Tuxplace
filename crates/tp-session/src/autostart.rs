//! Runs everything in the Startup folder, plus what the system wants to start.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use tp_common::bus::ShellProxyBlocking;
use tp_common::desktop_entry::DesktopEntry;
use tp_common::{paths, spawn};

/// The user's folder comes last, because a file there replaces the system's one.
fn folders() -> Vec<PathBuf> {
    let system = env::var("XDG_CONFIG_DIRS").unwrap_or_default();
    let system = if system.is_empty() {
        "/etc/xdg"
    } else {
        &system
    };
    let mut folders: Vec<PathBuf> = system
        .split(':')
        .rev()
        .map(|dir| PathBuf::from(dir).join("autostart"))
        .collect();
    folders.push(paths::xdg_config_home().join("autostart"));
    folders
}

pub fn run() {
    let mut files = BTreeMap::new();
    for entry in folders()
        .into_iter()
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flatten()
        .flatten()
    {
        if !entry.file_name().to_string_lossy().starts_with('.') {
            files.insert(entry.file_name(), entry.path());
        }
    }
    let mut others = Vec::new();
    for path in files.into_values() {
        if path.extension().is_none_or(|ext| ext != "desktop") {
            others.push(path);
            continue;
        }
        let Some(entry) = DesktopEntry::read(&path) else {
            continue;
        };
        if entry.should_autostart() {
            if let Err(error) = spawn::entry(&entry, &[]) {
                tracing::warn!("{}: {error}", path.display());
            }
        }
    }
    if others.is_empty() {
        return;
    }
    // Folders and documents work too. The shell knows how to open those.
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(1));
        let opened = zbus::blocking::Connection::session().and_then(|connection| {
            let shell = ShellProxyBlocking::new(&connection)?;
            others
                .iter()
                .try_for_each(|path| shell.open(&path.to_string_lossy()))
        });
        if let Err(error) = opened {
            tracing::warn!("couldn't open everything in Startup: {error}");
        }
    });
}
