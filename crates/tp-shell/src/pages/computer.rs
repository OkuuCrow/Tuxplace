//! Computer, Date & Time and About.

use std::fs;
use std::process::Command;

use tp_common::i18n::tr;
use tp_common::Era;
use tp_notebook::{column, note, row};
use tp_ui::bus::Answer;
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, glib};
use tp_ui::{icon, size_text};

use super::remote::Remote;
use super::{act, button, choice, fact, live, page, switch, Pages};

fn host() -> Remote {
    const NAME: &str = "org.freedesktop.hostname1";
    Remote::new(NAME, "/org/freedesktop/hostname1", NAME)
}

fn clock() -> Remote {
    const NAME: &str = "org.freedesktop.timedate1";
    Remote::new(NAME, "/org/freedesktop/timedate1", NAME)
}

fn language() -> Remote {
    const NAME: &str = "org.freedesktop.locale1";
    Remote::new(NAME, "/org/freedesktop/locale1", NAME)
}

fn from_file(path: &str, key: &str) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let line = text.lines().find(|line| line.starts_with(key))?;
    let value = line[key.len()..].trim_start_matches([' ', '\t', ':', '=']);
    Some(value.trim().trim_matches('"').to_owned())
}

struct Machine {
    name: String,
    facts: Vec<(&'static str, String)>,
}

fn machine() -> Machine {
    let read = |path: &str| {
        fs::read_to_string(path)
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    let kernel = "/proc/sys/kernel/hostname";
    let name = host()
        .get::<String>("StaticHostname")
        .ok()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| read(kernel));
    let system = from_file("/etc/os-release", "PRETTY_NAME").unwrap_or_else(|| "Linux".into());
    let model = [
        read("/sys/class/dmi/id/sys_vendor"),
        read("/sys/class/dmi/id/product_name"),
    ];
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let processor = from_file("/proc/cpuinfo", "model name").unwrap_or_default();
    let memory = from_file("/proc/meminfo", "MemTotal")
        .and_then(|text| text.split(' ').next()?.parse::<u64>().ok())
        .map(|kilobytes| size_text(kilobytes * 1024));
    let seconds: f64 = read("/proc/uptime")
        .split(' ')
        .next()
        .and_then(|text| text.parse().ok())
        .unwrap_or(0.0);
    let minutes = (seconds / 60.0) as u64;
    let running = tr("%1 h %2 min")
        .replace("%1", &(minutes / 60).to_string())
        .replace("%2", &(minutes % 60).to_string());
    let facts = vec![
        ("System", system),
        ("Linux version", read("/proc/sys/kernel/osrelease")),
        ("Model", model.join(" ").trim().to_owned()),
        (
            "Processor",
            format!("{processor} ({cores} x)").trim().to_owned(),
        ),
        ("Memory", memory.unwrap_or_default()),
        ("Running for", running),
    ];
    Machine {
        name,
        facts: facts
            .into_iter()
            .filter(|(_, text)| !text.is_empty())
            .collect(),
    }
}

/// Languages that are installed, like `en_US.utf8`.
fn languages() -> Answer<(Vec<String>, Vec<String>)> {
    let settings: Vec<String> = language().get("Locale")?;
    let output = Command::new("locale")
        .arg("-a")
        .output()
        .map_err(|e| format!("locale: {e}"))?;
    let installed = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|name| name.to_lowercase().contains("utf") || *name == "C")
        .map(|name| name.replace(".utf8", ".UTF-8"))
        .collect();
    Ok((settings, installed))
}

pub fn computer() -> Pages {
    vec![
        page("Computer", "This computer", || {
            let (content, _) = live(
                || Ok(machine()),
                |content, machine, reload| {
                    let field = gtk::Entry::builder()
                        .text(&machine.name)
                        .width_chars(20)
                        .build();
                    let line = row(&tr("Name"), &field);
                    let reload = reload.clone();
                    line.append(&button("Rename", move || {
                        let name = field.text().trim().to_owned();
                        act(&reload, move || {
                            host().call("SetStaticHostname", &(name, true))
                        });
                    }));
                    content.append(&line);
                    for (name, value) in &machine.facts {
                        content.append(&fact(name, value));
                    }
                },
            );
            content.upcast()
        }),
        page("Language", "Language and formats", || {
            let (content, _) = live(languages, |content, (settings, installed), reload| {
                let value = |key: &str| {
                    let mut values = settings.iter().filter_map(|line| line.split_once('='));
                    values
                        .find(|(name, _)| *name == key)
                        .map(|(_, value)| value.to_owned())
                };
                let current = value("LANG").unwrap_or_default();
                let options: Vec<(String, String)> = installed
                    .iter()
                    .map(|name| (name.clone(), name.clone()))
                    .collect();
                for (label, key) in [("Language", "LANG"), ("Dates and numbers", "LC_TIME")] {
                    let (settings, reload) = (settings.clone(), reload.clone());
                    let shown = value(key).unwrap_or_else(|| current.clone());
                    let list = choice(options.clone(), &shown, move |name| {
                        let mut new: Vec<String> = settings
                            .iter()
                            .filter(|line| !line.starts_with(&format!("{key}=")))
                            .cloned()
                            .collect();
                        new.push(format!("{key}={name}"));
                        act(&reload, move || language().call("SetLocale", &(new, true)));
                    });
                    content.append(&row(&tr(label), &list));
                }
                content.append(&note(&tr(
                    "This counts after you log in again. More languages come \
                                          from your distro's own tools.",
                )));
            });
            content.upcast()
        }),
    ]
}

struct Time {
    zone: String,
    zones: Vec<String>,
    automatic: bool,
    can_be_automatic: bool,
}

fn time() -> Answer<Time> {
    let clock = clock();
    Ok(Time {
        zone: clock.get("Timezone")?,
        zones: clock.call("ListTimezones", &()).unwrap_or_default(),
        automatic: clock.get("NTP").unwrap_or(false),
        can_be_automatic: clock.get("CanNTP").unwrap_or(false),
    })
}

pub fn date() -> Pages {
    vec![page("Date", "Date & Time", || {
        let (content, _) = live(time, |content, time, reload| {
            let now = glib::DateTime::now_local().and_then(|now| now.format("%Y-%m-%d %H:%M"));
            let now = now.map(String::from).unwrap_or_default();
            let zones = time
                .zones
                .iter()
                .map(|zone| (zone.clone(), zone.replace('_', " ")));
            let again = reload.clone();
            let list = choice(zones.collect(), &time.zone, move |zone| {
                let zone = zone.to_owned();
                act(&again, move || clock().call("SetTimezone", &(zone, true)));
            });
            content.append(&row(&tr("Time zone"), &list));
            let again = reload.clone();
            let automatic = switch(time.automatic, move |on| {
                act(&again, move || clock().call("SetNTP", &(on, true)));
            });
            automatic.set_sensitive(time.can_be_automatic);
            content.append(&row(&tr("Set it from the internet"), &automatic));
            let field = gtk::Entry::builder().text(&now).width_chars(18).build();
            let line = row(&tr("Date and time"), &field);
            let again = reload.clone();
            let typed = field.clone();
            line.append(&button("Set", move || {
                let text = typed.text().trim().replace(' ', "T");
                let zone = glib::TimeZone::local();
                let Ok(date) = glib::DateTime::from_iso8601(&format!("{text}:00"), Some(&zone))
                else {
                    tp_ui::dialog::complain(&tr("Please write it like 2025-12-31 23:59."));
                    return;
                };
                let micros = date.to_unix() * 1_000_000;
                act(&again, move || {
                    clock().call("SetTime", &(micros, false, true))
                });
            }));
            line.set_sensitive(!time.automatic);
            content.append(&line);
            content.append(&note(&tr(
                "You can switch between 12 and 24 hours in the Panels object.",
            )));
        });
        content.upcast()
    })]
}

pub fn about() -> Pages {
    vec![
        page("About", "About Tuxplace", || {
            let content = column();
            let top = gtk::Box::new(gtk::Orientation::Horizontal, 14);
            top.append(&icon::image("tp-about", 48));
            let words = gtk::Box::new(gtk::Orientation::Vertical, 2);
            let name = gtk::Label::builder().label("Tuxplace").xalign(0.0).build();
            name.add_css_class("big");
            words.append(&name);
            words.append(&note(&tr("A desktop where everything is an object.")));
            top.append(&words);
            content.append(&top);
            content.append(&fact("Version", env!("CARGO_PKG_VERSION")));
            let era = Era::current();
            let name = era
                .load()
                .map_or_else(|_| era.to_string(), |file| file.name);
            content.append(&fact("Look", &name));
            content.append(&fact(
                "Toolkit",
                &format!("GTK {}.{}", gtk::major_version(), gtk::minor_version()),
            ));
            content.append(&fact("Written in", "Rust"));
            content.append(&note(&tr(
                "The icons, pointers, wallpapers and sounds are all original. A program draws \
                 every single one of them.",
            )));
            content.upcast()
        }),
        page("License", "What you may do with it", || {
            let content = column();
            content.append(&fact("Code", "GPL-3.0-or-later"));
            content.append(&fact("Artwork", "CC-BY-SA-4.0"));
            content.append(&fact("Sounds", "CC0-1.0"));
            content.append(&note(&tr(
                "You can use it, share it and change it. If you pass on a changed version, \
                 people have to get the same rights from you. There's no warranty.",
            )));
            content.append(&button("Read more", || {
                crate::actions::open("tp:help/license", None);
            }));
            content.upcast()
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_this_computer() {
        let machine = machine();
        assert!(!machine.name.is_empty());
        assert!(machine.facts.iter().any(|(name, _)| *name == "Memory"));
    }
}
