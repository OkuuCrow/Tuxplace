//! Sound, Power, Screen and printer queues.

use std::collections::HashMap;
use std::process::Command;

use tp_common::bus::{ObjectInfo, ScreenInfo, WindowManagerProxyBlocking};
use tp_common::i18n::tr;
use tp_common::{audio, brightness, Config};
use tp_notebook::{calm, note, row};
use tp_ui::bus::{self, message, or_complain, Answer};
use tp_ui::gtk;
use tp_ui::gtk::prelude::*;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

use super::remote::Remote;
use super::{act, add_line, button, choice, fact, heading, list, live, page, switch, Pages};

fn slider(value: u32, change: impl Fn(u32) + 'static) -> gtk::Scale {
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 100.0, 1.0);
    scale.set_value(f64::from(value));
    scale.set_draw_value(true);
    scale.set_value_pos(gtk::PositionType::Right);
    scale.set_digits(0);
    scale.set_width_request(200);
    let source = scale.downgrade();
    // Dragging sends lots of values, and only the last one matters.
    let later = calm(60, move || {
        if let Some(scale) = source.upgrade() {
            change(scale.value() as u32);
        }
    });
    scale.connect_value_changed(move |_| later());
    scale
}

pub fn sound() -> Pages {
    vec![page("Volume", "Speakers and microphones", || {
        let job = || {
            let part = |microphone| (audio::level(microphone), audio::devices(microphone));
            Ok([part(false), part(true)])
        };
        let (content, _) = live(job, |content, parts, reload| {
            if parts.iter().all(|(level, _)| level.is_none()) {
                content.append(&note(&tr(
                    "I can't find a sound card, or PipeWire isn't running.",
                )));
            }
            for (index, (level, devices)) in parts.into_iter().enumerate() {
                let microphone = index == 1;
                let Some(level) = level else { continue };
                content.append(&heading(if microphone { "Microphone" } else { "Speakers" }));
                let scale = slider(level.percent, move |percent| {
                    or_complain(audio::set_level(microphone, percent));
                    if !microphone {
                        audio::play("information");
                    }
                });
                content.append(&row(&tr("Volume"), &scale));
                let again = reload.clone();
                let mute = switch(level.muted, move |_| {
                    act(&again, move || audio::toggle_mute(microphone));
                });
                content.append(&row(&tr("Mute"), &mute));
                let current = devices.iter().find(|device| device.current);
                let current = current
                    .map(|device| device.id.to_string())
                    .unwrap_or_default();
                let options = devices
                    .into_iter()
                    .map(|device| (device.id.to_string(), device.name))
                    .collect();
                let again = reload.clone();
                let list = choice(options, &current, move |id| {
                    let id = id.parse().unwrap_or(0);
                    act(&again, move || audio::choose(id));
                });
                content.append(&row(&tr("Device"), &list));
            }
        });
        content.upcast()
    })]
}

const UPOWER: &str = "org.freedesktop.UPower";

struct Battery {
    name: String,
    percent: f64,
    state: &'static str,
    health: Option<f64>,
}

fn batteries() -> Vec<Battery> {
    let paths: Vec<OwnedObjectPath> = Remote::new(UPOWER, "/org/freedesktop/UPower", UPOWER)
        .call("EnumerateDevices", &())
        .unwrap_or_default();
    paths
        .iter()
        .filter_map(|path| {
            let device = Remote::new(UPOWER, path.as_str(), "org.freedesktop.UPower.Device");
            // 1 is the wall plug. Everything else has a battery of some kind.
            if device.get::<u32>("Type").ok()? == 1 {
                return None;
            }
            let model: String = device.get("Model").unwrap_or_default();
            let full: f64 = device.get("EnergyFull").unwrap_or(0.0);
            let new: f64 = device.get("EnergyFullDesign").unwrap_or(0.0);
            Some(Battery {
                name: if model.is_empty() {
                    tr("Battery")
                } else {
                    model
                },
                percent: device.get("Percentage").ok()?,
                state: match device.get::<u32>("State").unwrap_or(0) {
                    1 => "charging",
                    2 => "in use",
                    3 => "empty",
                    4 => "full",
                    _ => "",
                },
                health: (full > 0.0 && new > 0.0).then(|| full / new * 100.0),
            })
        })
        .collect()
}

/// Newer versions use the first name. The second one is from before it moved.
fn profiles() -> Option<(Remote, String, Vec<String>)> {
    let places = [
        (
            "org.freedesktop.UPower.PowerProfiles",
            "/org/freedesktop/UPower/PowerProfiles",
        ),
        ("net.hadess.PowerProfiles", "/net/hadess/PowerProfiles"),
    ];
    places.into_iter().find_map(|(name, path)| {
        let remote = Remote::new(name, path, name);
        let current: String = remote.get("ActiveProfile").ok()?;
        let all: Vec<HashMap<String, OwnedValue>> = remote.get("Profiles").ok()?;
        let names = all
            .into_iter()
            .filter_map(|mut profile| String::try_from(profile.remove("Profile")?).ok())
            .collect();
        Some((remote, current, names))
    })
}

pub fn power() -> Pages {
    vec![page("Status", "Battery and brightness", || {
        let job = || Ok((batteries(), profiles(), brightness::level()));
        let (content, _) = live(job, |content, (batteries, profiles, light), reload| {
            if batteries.is_empty() {
                content.append(&note(&tr(
                    "There's no battery, so this computer uses the plug.",
                )));
            }
            for battery in batteries {
                let mut text = format!("{:.0}%", battery.percent);
                if !battery.state.is_empty() {
                    text = format!("{text}, {}", tr(battery.state));
                }
                if let Some(health) = battery.health {
                    let old = tr("holds %1% of what it did when it was new");
                    text = format!("{text}, {}", old.replace("%1", &format!("{health:.0}")));
                }
                content.append(&fact(&battery.name, &text));
            }
            if let Some(light) = light {
                let scale = slider(light, |percent| {
                    or_complain(brightness::set_level(i64::from(percent)));
                });
                content.append(&row(&tr("Brightness"), &scale));
            }
            if let Some((remote, current, names)) = profiles {
                let label = |name: &str| match name {
                    "power-saver" => tr("Save power"),
                    "balanced" => tr("Balanced"),
                    "performance" => tr("As fast as possible"),
                    other => other.to_owned(),
                };
                let options = names
                    .iter()
                    .map(|name| (name.clone(), label(name)))
                    .collect();
                let again = reload.clone();
                let list = choice(options, &current, move |name| {
                    let (remote, name) = (remote.clone(), name.to_owned());
                    act(&again, move || remote.set("ActiveProfile", name));
                });
                content.append(&row(&tr("Power mode"), &list));
            }
        });
        content.upcast()
    })]
}

fn screens_now() -> Answer<Vec<ScreenInfo>> {
    WindowManagerProxyBlocking::new(bus::session()?)
        .and_then(|wm| wm.screens())
        .map_err(message)
}

/// Saves one screen's settings. The compositor watches the file and does the rest.
fn set_up(name: &str, change: impl FnOnce(&mut tp_common::config::OutputSetup)) {
    or_complain(Config::update(|config| {
        change(config.screen.outputs.entry(name.to_owned()).or_default());
    }));
}

pub fn screens() -> Pages {
    vec![page("Screens", "What's plugged in", || {
        let (content, _) = live(screens_now, |content, screens, reload| {
            let many = screens.len() > 1;
            for screen in screens {
                let title = format!("{} ({})", screen.name, screen.description);
                let label = heading("");
                label.set_label(&title);
                content.append(&label);
                let pairs = |list: &[(&str, &str)]| -> Vec<(String, String)> {
                    list.iter().map(|(a, b)| ((*a).into(), tr(b))).collect()
                };
                // The compositor needs a moment, and then the page should show the truth.
                let again = {
                    let reload = reload.clone();
                    calm(700, move || reload())
                };
                if screen.modes.len() > 1 {
                    let options = screen
                        .modes
                        .iter()
                        .map(|m| (m.clone(), m.replace('@', " @ ")));
                    let (name, again) = (screen.name.clone(), again.clone());
                    let list = choice(options.collect(), &screen.mode, move |mode| {
                        set_up(&name, |setup| setup.mode = mode.to_owned());
                        again();
                    });
                    content.append(&row(&tr("Resolution"), &list));
                } else {
                    content.append(&fact("Resolution", &screen.mode));
                }
                let sizes = ["1", "1.25", "1.5", "1.75", "2", "2.5", "3"];
                let options = sizes.iter().map(|size| {
                    let percent = size.parse::<f64>().unwrap_or(1.0) * 100.0;
                    ((*size).to_owned(), format!("{percent:.0}%"))
                });
                let (name, later) = (screen.name.clone(), again.clone());
                let list = choice(options.collect(), &screen.scale.to_string(), move |scale| {
                    set_up(&name, |setup| setup.scale = scale.parse().ok());
                    later();
                });
                content.append(&row(&tr("Size of everything"), &list));
                let turns = pairs(&[
                    ("normal", "Normal"),
                    ("90", "Turned left"),
                    ("180", "Upside down"),
                    ("270", "Turned right"),
                ]);
                let (name, later) = (screen.name.clone(), again.clone());
                let list = choice(turns, &screen.transform, move |turn| {
                    set_up(&name, |setup| setup.transform = turn.to_owned());
                    later();
                });
                content.append(&row(&tr("Rotation"), &list));
                if many {
                    let place = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                    for (index, value) in [screen.x, screen.y].into_iter().enumerate() {
                        let spin = gtk::SpinButton::with_range(-20000.0, 20000.0, 10.0);
                        spin.set_value(f64::from(value));
                        let (name, later) = (screen.name.clone(), again.clone());
                        let start = (screen.x, screen.y);
                        spin.connect_value_changed(move |spin| {
                            let value = spin.value() as i32;
                            set_up(&name, |setup| {
                                let mut spot = setup.position.unwrap_or(start);
                                if index == 0 {
                                    spot.0 = value;
                                } else {
                                    spot.1 = value;
                                }
                                setup.position = Some(spot);
                            });
                            later();
                        });
                        place.append(&spin);
                    }
                    content.append(&row(&tr("Position"), &place));
                }
            }
        });
        content.upcast()
    })]
}

fn jobs(printer: &str) -> Vec<(String, String)> {
    let output = Command::new("lpstat")
        .args(["-o", printer])
        .env("LC_ALL", "C")
        .output();
    let text = output.map(|output| String::from_utf8_lossy(&output.stdout).into_owned());
    text.unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let (id, _user, size) = (words.next()?, words.next()?, words.next()?);
            Some((id.to_owned(), tp_ui::size_text(size.parse().unwrap_or(0))))
        })
        .collect()
}

fn run(program: &str, args: &[&str]) -> Answer<()> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

pub fn queue(object: &ObjectInfo) -> Pages {
    let printer = object.title.clone();
    vec![page("Queue", "Waiting to be printed", move || {
        let name = printer.clone();
        let printer = printer.clone();
        let (content, _) = live(
            move || Ok(jobs(&name)),
            move |content, jobs, reload| {
                let (scroller, list) = list();
                for (id, size) in &jobs {
                    add_line(&list, "text-x-generic", id, size);
                }
                content.append(&scroller);
                if jobs.is_empty() {
                    content.append(&note(&tr("Nothing's waiting. Drop a file on the printer.")));
                }
                let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                let again = reload.clone();
                bar.append(&button("Cancel it", move || {
                    let index = list.selected_row().map(|row| row.index() as usize);
                    let Some((id, _)) = index.and_then(|index| jobs.get(index)).cloned() else {
                        return;
                    };
                    act(&again, move || run("cancel", &[&id]));
                }));
                let again = reload.clone();
                bar.append(&button("Refresh", move || again()));
                let (again, name) = (reload.clone(), printer.clone());
                bar.append(&button("Make it the default", move || {
                    let name = name.clone();
                    act(&again, move || run("lpoptions", &["-d", &name]));
                }));
                content.append(&bar);
            },
        );
        content.upcast()
    })]
}
