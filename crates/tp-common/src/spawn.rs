//! Starts other programs.

use std::io;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

use crate::desktop_entry::DesktopEntry;
use crate::paths;

/// Starts a program and forgets about it. It gets its own process group, so it stays open
/// when whoever started it goes away.
pub fn detached(command: &mut Command) -> io::Result<()> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .process_group(0)
        .spawn()?;
    // Someone has to collect the exit code, or a zombie process stays behind.
    thread::spawn(move || child.wait());
    Ok(())
}

pub fn words(words: &[String], dir: Option<&Path>) -> io::Result<()> {
    let (program, args) = words
        .split_first()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the command is empty"))?;
    let mut command = Command::new(program);
    command.args(args);
    if let Some(dir) = dir.filter(|dir| dir.is_dir()) {
        command.current_dir(dir);
    }
    detached(&mut command)
}

/// Runs an installed program, maybe with some files.
pub fn entry(entry: &DesktopEntry, files: &[String]) -> io::Result<()> {
    let dir = (!entry.working_dir.is_empty()).then(|| Path::new(&entry.working_dir));
    for command in entry.commands(files) {
        if entry.terminal {
            words(&terminal(&command), dir)?;
        } else {
            words(&command, dir)?;
        }
    }
    Ok(())
}

/// One of our own programs. If they sit in the same folder as this one, I use that copy.
pub fn own_program(name: &str) -> Command {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join(name)))
        .filter(|path| path.is_file());
    match beside {
        Some(path) => Command::new(path),
        None => Command::new(name),
    }
}

/// The command that opens a terminal, with something running in it if `inside` isn't empty.
pub fn terminal(inside: &[String]) -> Vec<String> {
    // Most terminals take `-e`. The ones that don't are listed with what they want instead.
    const KNOWN: [(&str, &str); 13] = [
        ("foot", ""),
        ("kitty", ""),
        ("alacritty", "-e"),
        ("wezterm", "-e"),
        ("ptyxis", "--"),
        ("kgx", "-e"),
        ("gnome-terminal", "--"),
        ("konsole", "-e"),
        ("xfce4-terminal", "-x"),
        ("lxterminal", "-e"),
        ("urxvt", "-e"),
        ("xterm", "-e"),
        ("x-terminal-emulator", "-e"),
    ];
    let chosen = std::env::var("TERMINAL")
        .ok()
        .filter(|name| paths::find_program(name).is_some());
    let name = chosen.unwrap_or_else(|| {
        KNOWN
            .iter()
            .find(|(name, _)| paths::find_program(name).is_some())
            .map_or("xterm", |(name, _)| name)
            .to_owned()
    });
    let flag = KNOWN
        .iter()
        .find(|(known, _)| name.ends_with(known))
        .map_or("-e", |(_, flag)| flag);
    let mut words = vec![name];
    if !inside.is_empty() {
        if !flag.is_empty() {
            words.push(flag.to_owned());
        }
        words.extend(inside.iter().cloned());
    }
    words
}
