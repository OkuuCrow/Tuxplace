//! Volume and system sounds. PipeWire's own tools do the real work, so we don't need its
//! library.

use std::process::{Command, Stdio};

use crate::{paths, spawn, Config};

const SPEAKER: &str = "@DEFAULT_AUDIO_SINK@";
const MICROPHONE: &str = "@DEFAULT_AUDIO_SOURCE@";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Level {
    pub percent: u32,
    pub muted: bool,
}

impl Level {
    pub fn icon(self) -> &'static str {
        match self.percent {
            _ if self.muted => "audio-volume-muted",
            0 => "audio-volume-muted",
            1..=33 => "audio-volume-low",
            34..=66 => "audio-volume-medium",
            _ => "audio-volume-high",
        }
    }
}

fn target(microphone: bool) -> &'static str {
    if microphone {
        MICROPHONE
    } else {
        SPEAKER
    }
}

/// Reads a line like `Volume: 0.45 [MUTED]`.
fn parse(text: &str) -> Option<Level> {
    let mut words = text.split_whitespace().skip(1);
    let part: f64 = words.next()?.parse().ok()?;
    Some(Level {
        percent: (part * 100.0).round() as u32,
        muted: words.next() == Some("[MUTED]"),
    })
}

/// `None` means there's no sound card, or PipeWire isn't running.
pub fn level(microphone: bool) -> Option<Level> {
    let output = Command::new("wpctl")
        .args(["get-volume", target(microphone)])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    parse(&String::from_utf8_lossy(&output.stdout))
}

fn wpctl(args: &[&str]) -> Result<(), String> {
    let status = Command::new("wpctl")
        .args(args)
        .stdout(Stdio::null())
        .status()
        .map_err(|e| format!("wpctl: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("I couldn't change the volume".into())
    }
}

pub fn set_level(microphone: bool, percent: u32) -> Result<(), String> {
    let value = format!("{}%", percent.min(100));
    wpctl(&["set-volume", target(microphone), &value])
}

/// Makes it louder or quieter, but never louder than 100%.
pub fn change_level(amount: i32) -> Result<(), String> {
    let sign = if amount < 0 { '-' } else { '+' };
    let value = format!("{}%{sign}", amount.abs());
    wpctl(&["set-volume", "-l", "1.0", SPEAKER, &value])
}

pub fn toggle_mute(microphone: bool) -> Result<(), String> {
    wpctl(&["set-mute", target(microphone), "toggle"])
}

/// Plays one of our sounds, unless they're turned off. It doesn't wait for the end.
pub fn play(name: &str) {
    if !Config::load().sound.events {
        return;
    }
    let file = paths::shared_dir()
        .join("sounds")
        .join(format!("{name}.wav"));
    let player = ["pw-play", "paplay", "aplay"]
        .into_iter()
        .find(|player| paths::find_program(player).is_some());
    let Some(player) = player else { return };
    let mut command = Command::new(player);
    command.arg(file).stderr(Stdio::null());
    if let Err(error) = spawn::detached(&mut command) {
        tracing::debug!("{player}: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_wpctl_says() {
        let level = |percent, muted| Some(Level { percent, muted });
        assert_eq!(parse("Volume: 0.45\n"), level(45, false));
        assert_eq!(parse("Volume: 1.00 [MUTED]\n"), level(100, true));
        assert_eq!(parse("nope"), None);
        assert_eq!(
            Level {
                percent: 50,
                muted: true
            }
            .icon(),
            "audio-volume-muted"
        );
    }
}
