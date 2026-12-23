//! What happens when someone picks something from a menu, presses a key or opens an object.

use std::path::Path;
use std::rc::Rc;

use tp_common::bus::ObjectInfo;
use tp_common::desktop_entry::DesktopEntry;
use tp_common::i18n::tr;
use tp_common::spawn;
use tp_ui::bus::{self, or_complain};
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, gio};
use tp_ui::{dialog, icon};

use crate::pane::{window_number, Kind, Pane, VIEWER};
use crate::{folder, settings, tools};

/// Opens an object the way its class wants to be opened.
pub fn open(id: &str, view: Option<Kind>) {
    if let Some(number) = window_number(id) {
        bus::windows(move |wm| wm.activate(number), or_complain);
        return;
    }
    let (id, shown) = (id.to_owned(), id.to_owned());
    bus::objects(
        move |om| Ok((om.get(&id)?, om.settings(&id)?)),
        move |answer| match answer {
            Ok((object, notes)) => open_object(&object, &notes, view),
            Err(error) => dialog::complain(&format!("{shown}: {error}")),
        },
    );
}

fn open_object(object: &ObjectInfo, notes: &str, view: Option<Kind>) {
    match object.class.as_str() {
        "TPShadow" if object.target.is_empty() => dialog::complain(&tr("The original is gone.")),
        "TPShadow" => open(&object.target, view),
        "TPDisk" => {
            let id = object.id.clone();
            bus::objects(
                move |om| om.act(&id, "mount"),
                move |answer| match answer {
                    Ok(path) => folder::open(&path, view),
                    Err(error) => dialog::complain(&error),
                },
            );
        }
        "TPProgram" => or_complain(run_program(object, notes)),
        "TPProgramFile" => {
            let path = Path::new(&object.path);
            let result = spawn::words(std::slice::from_ref(&object.path), path.parent());
            or_complain(result.map_err(|e| format!("{}: {e}", object.title)));
        }
        "TPLink" => {
            let entry = DesktopEntry::read(Path::new(&object.path));
            let url = entry.map(|entry| entry.url).unwrap_or_default();
            or_complain(tp_ui::open_with_default(&url));
        }
        "TPSetting" | "TPPalette" | "TPPrinter" => settings::open(&object.id),
        "TPTool" | "TPHelp" | "TPClock" | "TPPulse" | "TPStickyNote" => open_tool(object),
        "TPViewer" => folder::open(VIEWER, Some(Kind::Icon)),
        _ if object.is_folder => folder::open(&object.id, view),
        _ => {
            let uri = gio::File::for_path(&object.path).uri();
            if tp_ui::open_with_default(&uri).is_err() {
                open_with(object);
            }
        }
    }
}

fn run_program(object: &ObjectInfo, notes: &str) -> Result<(), String> {
    let problem = |error: std::io::Error| format!("{}: {error}", object.title);
    let mut entry = DesktopEntry::read(Path::new(&object.path))
        .ok_or_else(|| format!("{}: {}", object.title, tr("the program file is broken")))?;
    let notes: toml::Table = toml::from_str(notes).unwrap_or_default();
    if let Some(variables) = notes.get("environment").and_then(toml::Value::as_str) {
        if !variables.trim().is_empty() {
            entry.exec = format!("env {variables} {}", entry.exec);
        }
    }
    spawn::entry(&entry, &[]).map_err(problem)
}

fn open_tool(object: &ObjectInfo) {
    let words = |list: &[&str]| -> Vec<String> { list.iter().map(|&word| word.into()).collect() };
    let result = match object.id.as_str() {
        "tp:terminal" => spawn::words(&spawn::terminal(&[]), Some(&tp_common::paths::home())),
        "tp:root-terminal" => spawn::words(&spawn::terminal(&words(&["pkexec", "/bin/sh"])), None),
        _ => {
            tools::open(object);
            return;
        }
    };
    or_complain(result.map_err(|e| format!("{}: {e}", object.title)));
}

/// Lets people pick a program for a file.
fn open_with(object: &ObjectInfo) {
    let programs: Vec<DesktopEntry> = tp_common::desktop_entry::installed()
        .into_iter()
        .filter(DesktopEntry::is_shown)
        .collect();
    let list = gtk::ListBox::new();
    for program in &programs {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        row.append(&icon::image(&program.icon, 16));
        row.append(&gtk::Label::new(Some(&program.name)));
        tp_ui::add_row(&list, &row, &program.name);
    }
    let scroller = gtk::ScrolledWindow::builder()
        .child(&list)
        .min_content_height(220)
        .min_content_width(280)
        .build();
    scroller.add_css_class("sunken");
    let always = gtk::CheckButton::with_label(&tr("Always use this one"));
    let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let question = tr("Which program should open %1?").replace("%1", &object.title);
    content.append(&gtk::Label::builder().label(question).xalign(0.0).build());
    content.append(&scroller);
    content.append(&always);
    let path = object.path.clone();
    dialog::build(
        &tr("Open with"),
        &object.icon,
        &content,
        &[&tr("Open"), &tr("Cancel")],
        move |window, button| {
            let row = list.selected_row().map(|row| row.index() as usize);
            let program = row.and_then(|row| programs.get(row));
            if button == 0 {
                let Some(program) = program else { return };
                if always.is_active() {
                    remember_program(&path, &program.id);
                }
                let result = spawn::entry(program, std::slice::from_ref(&path));
                or_complain(result.map_err(|e| format!("{}: {e}", program.name)));
            }
            window.close();
        },
    )
    .present();
}

fn remember_program(path: &str, program: &str) {
    let (kind, _) = gio::content_type_guess(Some(path), None::<&[u8]>);
    let wanted = gio::AppInfo::all()
        .into_iter()
        .find(|app| app.id().is_some_and(|id| id == program));
    if let Some(app) = wanted {
        or_complain(
            app.set_as_default_for_type(&kind)
                .map_err(|e| e.to_string()),
        );
    }
}

/// Dialogs that other programs can ask for.
pub fn show(what: &str) {
    match what {
        "shutdown" => shut_down(),
        "find" => find(None),
        "wizard" => tools::wizard::open(),
        "run" => dialog::prompt(&tr("Run"), &tr("What should I run?"), "", |text| {
            let words = tp_common::desktop_entry::split_words(text);
            or_complain(spawn::words(&words, None).map_err(|e| format!("{text}: {e}")));
        }),
        other => tracing::warn!("nothing here is called {other}"),
    }
}

fn shut_down() {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let question = tr("What should happen? Save your work first.");
    content.append(&gtk::Label::builder().label(question).xalign(0.0).build());
    let choices = [
        ("poweroff", tr("Turn the computer off")),
        ("reboot", tr("Restart it")),
        ("suspend", tr("Put it to sleep")),
        ("logout", tr("Log out")),
    ];
    let mut buttons: Vec<(&str, gtk::CheckButton)> = Vec::new();
    for (action, label) in choices {
        let button = gtk::CheckButton::with_label(&label);
        button.set_group(buttons.first().map(|(_, first)| first));
        button.set_active(buttons.is_empty());
        content.append(&button);
        buttons.push((action, button));
    }
    dialog::build(
        &tr("Shut down"),
        "system-shutdown",
        &content,
        &[&tr("OK"), &tr("Cancel")],
        move |window, button| {
            window.close();
            let chosen = buttons.iter().find(|(_, button)| button.is_active());
            if let (0, Some((action, _))) = (button, chosen) {
                let action = *action;
                bus::session_control(
                    move |session| match action {
                        "logout" => session.logout(),
                        action => session.power(action),
                    },
                    or_complain,
                );
            }
        },
    )
    .present();
}

fn find(start: Option<&str>) {
    let start = start.map_or_else(
        || tp_common::paths::home().to_string_lossy().into_owned(),
        str::to_owned,
    );
    dialog::prompt(
        &tr("Find"),
        &tr("Find objects whose name contains this. Patterns like *.txt work too."),
        "",
        move |text| show_found(&start, text),
    );
}

fn show_found(start: &str, text: &str) {
    let (start, text) = (start.to_owned(), text.to_owned());
    let title = tr("Found: %1").replace("%1", &text);
    bus::objects(
        move |om| om.find(&start, &text),
        move |answer| {
            let found = match answer {
                Ok(found) => found,
                Err(error) => return dialog::complain(&error),
            };
            if found.is_empty() {
                return dialog::say(&title, "edit-find", &tr("I couldn't find anything."));
            }
            let window = tp_ui::window(&title, "org.tuxplace.find", "edit-find", 460, 320);
            let list = gtk::ListBox::new();
            list.set_activate_on_single_click(false);
            for object in &found {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                row.append(&icon::image(&object.icon, 16));
                row.append(&gtk::Label::new(Some(&object.title)));
                let folder = Path::new(&object.path).parent().unwrap_or(Path::new(""));
                let place = gtk::Label::new(Some(&folder.to_string_lossy()));
                place.add_css_class("dim");
                place.set_ellipsize(gtk::pango::EllipsizeMode::Start);
                row.append(&place);
                tp_ui::add_row(&list, &row, &format!("{}, {}", object.title, place.text()));
            }
            list.connect_row_activated(move |_, row| {
                if let Some(object) = found.get(row.index() as usize) {
                    open(&object.id, None);
                }
            });
            let scroller = gtk::ScrolledWindow::builder().child(&list).build();
            scroller.add_css_class("sunken");
            window.set_child(Some(&scroller));
            window.present();
        },
    );
}

/// Runs a call on the object model for each object, and stops at the first problem.
fn each<T: Send + 'static>(
    ids: &[String],
    job: impl Fn(&tp_common::bus::ObjectModelProxyBlocking<'static>, &str) -> zbus::Result<T>
        + Send
        + 'static,
) {
    let ids = ids.to_vec();
    bus::objects(
        move |om| {
            for id in &ids {
                job(om, id)?;
            }
            Ok(())
        },
        or_complain,
    );
}

fn user_command(ids: &[String]) {
    let Some(id) = ids.first().cloned() else {
        return;
    };
    bus::objects(
        move |om| Ok((om.get(&id)?, om.settings(&id)?)),
        |answer| {
            or_complain(answer.and_then(|(object, notes)| {
                let notes: toml::Table = toml::from_str(&notes).unwrap_or_default();
                let command = notes
                    .get("menu-command")
                    .and_then(toml::Value::as_str)
                    .unwrap_or_default();
                let mut words = tp_common::desktop_entry::split_words(command);
                words.push(object.path);
                spawn::words(&words, None).map_err(|e| format!("{command}: {e}"))
            }));
        },
    );
}

pub fn run(pane: Option<&Rc<Pane>>, ids: &[String], action: &str) {
    let first = ids.first();
    let here = pane.map(|pane| pane.id.clone());
    let (verb, detail) = action.split_once(':').unwrap_or((action, ""));
    match (verb, pane) {
        ("open", _) => {
            let view = (!detail.is_empty()).then(|| Kind::parse(detail));
            for id in ids {
                open(id, view);
            }
        }
        ("settings", _) => {
            // With nothing selected this means the folder.
            if let Some(id) = first.or(here.as_ref()) {
                settings::open(id);
            }
        }
        ("folder-settings", Some(pane)) => settings::open(&pane.id),
        ("view", Some(pane)) => pane.set_kind(Kind::parse(detail)),
        ("sort", Some(pane)) => {
            pane.save("sort", detail);
            pane.reload_soon();
        }
        ("refresh", Some(pane)) => pane.reload_soon(),
        ("up", Some(pane)) => folder::open_parent(&pane.id),
        ("select-all", Some(pane)) => pane.select_all(true),
        ("select-none", Some(pane)) => pane.select_all(false),
        ("menu", Some(pane)) => {
            pane.show_menu(
                first.map(String::as_str),
                pane.widget.upcast_ref(),
                20.0,
                20.0,
            );
        }
        ("close-window", Some(pane)) => {
            if let Some(window) = pane.widget.root().and_downcast::<gtk::Window>() {
                window.close();
            }
        }
        ("close", _) => {
            for number in ids.iter().filter_map(|id| window_number(id)) {
                bus::windows(move |wm| wm.close(number), or_complain);
            }
        }
        ("rename", Some(pane)) => {
            if let Some(id) = first {
                pane.rename(id);
            }
        }
        ("find", _) => find(first.or(here.as_ref()).map(String::as_str)),
        ("new", Some(pane)) => {
            let (template, folder) = (detail.to_owned(), pane.id.clone());
            bus::objects(move |om| om.create(&template, &folder, -1, -1), or_complain);
        }
        ("new-folder", Some(pane)) => new_folder(&pane.id),
        ("copy", _) => with_folder(ids, here, "copy"),
        ("shadow", _) => with_folder(ids, here, "shadow"),
        ("template", _) => each(ids, |om, id| om.make_template(id)),
        ("shred", _) if ids.is_empty() => {}
        ("shred", _) => {
            let ids = ids.to_vec();
            bus::objects(
                move |om| om.shred(&ids.iter().map(String::as_str).collect::<Vec<_>>()),
                or_complain,
            );
        }
        ("delete", _) if ids.is_empty() => {}
        ("delete", _) => delete(ids),
        ("undo", _) => bus::objects(|om| om.undo(), or_complain),
        ("arrange", _) => {
            for id in here.iter().chain(first).take(1) {
                each(std::slice::from_ref(id), |om, id| om.act(id, "arrange"));
            }
        }
        ("empty-shredder", _) => dialog::confirm(
            &tr("Empty the shredder"),
            &tr("Everything in the shredder will be gone for good."),
            &tr("Empty it"),
            || bus::objects(|om| om.empty_shredder(), or_complain),
        ),
        ("lockup" | "lock", _) => bus::session_control(|session| session.lock(), or_complain),
        ("shutdown", _) => shut_down(),
        ("help", _) => open(&format!("tp:help/{detail}"), None),
        ("user-command", _) => user_command(ids),
        ("open-with", _) => {
            if let Some(id) = first.cloned() {
                bus::objects(
                    move |om| om.get(&id),
                    |answer| match answer {
                        Ok(object) => open_with(&object),
                        Err(error) => dialog::complain(&error),
                    },
                );
            }
        }
        _ => {
            for id in ids {
                act(id, action);
            }
        }
    }
}

/// Everything that's special to one class goes to the object model.
fn act(id: &str, action: &str) {
    let (id, name) = (id.to_owned(), action.to_owned());
    let opens = action == "original";
    bus::objects(
        move |om| om.act(&id, &name),
        move |answer| match answer {
            Ok(text) if text.is_empty() || text.starts_with('/') && !opens => {}
            Ok(folder) if opens => open(&folder, None),
            Ok(text) => dialog::say("Tuxplace", "dialog-information", &text),
            Err(error) => dialog::complain(&error),
        },
    );
}

fn new_folder(folder: &str) {
    let folder = folder.to_owned();
    bus::objects(
        move |om| {
            let templates = om.list("tp:templates")?;
            let template = templates.iter().find(|object| object.class == "TPFolder");
            match template {
                Some(template) => om.create(&template.id, &folder, -1, -1),
                None => Err(zbus::Error::Failure(tr(
                    "There's no template for a folder.",
                ))),
            }
        },
        or_complain,
    );
}

/// Copies and shadows land in the same folder, or on the desktop if that one isn't real.
fn with_folder(ids: &[String], here: Option<String>, action: &'static str) {
    let ids = ids.to_vec();
    bus::objects(
        move |om| {
            let here = here.unwrap_or_else(|| "tp:desktop".into());
            let real = om.get(&here).is_ok_and(|folder| !folder.path.is_empty());
            let target = if real { here.as_str() } else { "tp:desktop" };
            let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
            om.drop_on(&ids, target, action, -1, -1)
        },
        or_complain,
    );
}

fn delete(ids: &[String]) {
    let ids = ids.to_vec();
    let question = tr("%1 objects will be gone for good. This can't be undone.")
        .replace("%1", &ids.len().to_string());
    dialog::confirm(&tr("Delete"), &question, &tr("Delete"), move || {
        let ids = ids.clone();
        bus::objects(
            move |om| om.delete_forever(&ids.iter().map(String::as_str).collect::<Vec<_>>()),
            or_complain,
        );
    });
}
