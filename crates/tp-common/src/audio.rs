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

/// A speaker or a microphone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: u32,
    pub name: String,
    pub current: bool,
}

/// Reads one part of `wpctl status`, like the lines below "Sinks:".
fn parse_devices(text: &str, part: &str) -> Vec<Device> {
    let clean = |line: &str| -> String {
        let is_frame = |c: char| ('\u{2500}'..='\u{257F}').contains(&c) || c.is_whitespace();
        line.trim_start_matches(is_frame).trim_end().to_owned()
    };
    text.lines()
        .skip_while(|line| !line.starts_with("Audio"))
        .map(clean)
        .skip_while(|line| line != part)
        .skip(1)
        .take_while(|line| !line.is_empty())
        .filter_map(|line| {
            let current = line.starts_with('*');
            let (id, rest) = line.trim_start_matches(['*', ' ']).split_once(". ")?;
            let name = rest.split(" [vol:").next().unwrap_or(rest).trim();
            Some(Device {
                id: id.trim().parse().ok()?,
                name: name.to_owned(),
                current,
            })
        })
        .collect()
}

pub fn devices(microphone: bool) -> Vec<Device> {
    let text = Command::new("wpctl")
        .arg("status")
        .stderr(Stdio::null())
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default();
    parse_devices(&text, if microphone { "Sources:" } else { "Sinks:" })
}

/// Makes a device the one that apps use.
pub fn choose(id: u32) -> Result<(), String> {
    wpctl(&["set-default", &id.to_string()])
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

    #[test]
    fn finds_the_devices() {
        let text = "\
PipeWire 'pipewire-0' [1.4.2]
Audio
 ├─ Devices:
 │      40. Built-in Audio                      [alsa]
 │
 ├─ Sinks:
 │  *   46. Speakers                            [vol: 0.40]
 │      47. HDMI. Monitor                       [vol: 1.00 MUTED]
 │
 ├─ Sources:
 │  *   48. Microphone                          [vol: 0.74]
 │
Video
 ├─ Sinks:
";
        let sinks = super::parse_devices(text, "Sinks:");
        assert_eq!(sinks.len(), 2);
        assert_eq!((sinks[0].id, sinks[0].current), (46, true));
        assert_eq!(sinks[1].name, "HDMI. Monitor");
        assert!(!sinks[1].current);
        assert_eq!(super::parse_devices(text, "Sources:")[0].name, "Microphone");
        assert!(super::parse_devices("", "Sinks:").is_empty());
    }
}
