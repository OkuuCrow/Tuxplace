//! Users and Default Apps.

use tp_common::i18n::tr;
use tp_common::spawn;
use tp_notebook::{column, note, row};
use tp_ui::bus::{or_complain, Answer};
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, gio};
use tp_ui::{dialog, icon};
use zbus::zvariant::OwnedObjectPath;

use super::remote::Remote;
use super::{act, add_line, button, choice, list, live, page, Pages, Reload};

const ACCOUNTS: &str = "org.freedesktop.Accounts";

fn accounts() -> Remote {
    Remote::new(ACCOUNTS, "/org/freedesktop/Accounts", ACCOUNTS)
}

fn account(path: &str) -> Remote {
    Remote::new(ACCOUNTS, path, "org.freedesktop.Accounts.User")
}

#[derive(Clone)]
struct User {
    path: String,
    id: i64,
    name: String,
    real_name: String,
    admin: bool,
}

fn all_users() -> Answer<Vec<User>> {
    let paths: Vec<OwnedObjectPath> = accounts().call("ListCachedUsers", &())?;
    let mut users: Vec<User> = paths
        .iter()
        .filter_map(|path| {
            let user = account(path.as_str());
            Some(User {
                path: path.to_string(),
                id: user.get::<u64>("Uid").ok()? as i64,
                name: user.get("UserName").ok()?,
                real_name: user.get("RealName").unwrap_or_default(),
                admin: user.get::<i32>("AccountType").unwrap_or(0) == 1,
            })
        })
        .collect();
    users.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(users)
}

fn new_user(reload: &Reload) {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let entry = || {
        gtk::Entry::builder()
            .width_chars(22)
            .activates_default(true)
            .build()
    };
    let (real, name) = (entry(), entry());
    let admin = gtk::CheckButton::with_label(&tr("May change the system"));
    content.append(&row(&tr("Full name"), &real));
    content.append(&row(&tr("Login name"), &name));
    content.append(&admin);
    content.append(&note(&tr("They pick their password at the first login.")));
    let reload = reload.clone();
    dialog::build(
        &tr("New user"),
        "tp-users",
        &content,
        &[&tr("Create"), &tr("Cancel")],
        move |window, button| {
            let (name, real) = (name.text().trim().to_owned(), real.text().trim().to_owned());
            let kind = i32::from(admin.is_active());
            if button == 0 && name.is_empty() {
                return;
            }
            window.close();
            if button == 0 {
                act(&reload, move || {
                    let path: OwnedObjectPath =
                        accounts().call("CreateUser", &(name, real, kind))?;
                    // 1 means "ask for a new password at the next login".
                    account(path.as_str()).call("SetPasswordMode", &(1_i32,))
                });
            }
        },
    )
    .present();
}

pub fn users() -> Pages {
    vec![page("Users", "Who can use this computer", || {
        let (content, _) = live(all_users, |content, users, reload| {
            let (scroller, list) = list();
            let me = std::env::var("USER").unwrap_or_default();
            for user in &users {
                let shown = match user.real_name.as_str() {
                    "" => user.name.clone(),
                    real => format!("{real} ({})", user.name),
                };
                let kind = if user.admin {
                    tr("Admin")
                } else {
                    String::new()
                };
                add_line(&list, "tp-users", &shown, &kind);
            }
            content.append(&scroller);
            let selected = {
                let list = list.clone();
                move || -> Option<User> {
                    users.get(list.selected_row()?.index() as usize).cloned()
                }
            };
            let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let again = reload.clone();
            bar.append(&button("New...", move || new_user(&again)));
            let (again, pick) = (reload.clone(), selected.clone());
            bar.append(&button("Rename...", move || {
                let Some(user) = pick() else { return };
                let again = again.clone();
                let question = tr("What's the full name?");
                dialog::prompt(&user.name, &question, &user.real_name, move |real| {
                    let (path, real) = (user.path.clone(), real.to_owned());
                    act(&again, move || account(&path).call("SetRealName", &(real,)));
                });
            }));
            let (again, pick) = (reload.clone(), selected.clone());
            bar.append(&button("Admin on/off", move || {
                let Some(user) = pick() else { return };
                act(&again, move || {
                    account(&user.path).call("SetAccountType", &(i32::from(!user.admin),))
                });
            }));
            let (again, pick, own) = (reload.clone(), selected, me);
            bar.append(&button("Remove...", move || {
                let Some(user) = pick() else { return };
                if user.name == own {
                    dialog::complain(&tr("You can't remove yourself."));
                    return;
                }
                let again = again.clone();
                let question = tr("Remove %1? Their files stay in the home folder.");
                dialog::confirm(
                    &tr("Remove a user"),
                    &question.replace("%1", &user.name),
                    &tr("Remove"),
                    move || {
                        let id = user.id;
                        act(&again, move || accounts().call("DeleteUser", &(id, false)));
                    },
                );
            }));
            content.append(&bar);
            content.append(&button("Change my password...", || {
                let words = spawn::terminal(&["passwd".to_owned()]);
                or_complain(spawn::words(&words, None).map_err(|e| e.to_string()));
            }));
        });
        content.upcast()
    })]
}

/// What people call it, and the file types that belong to it.
const KINDS: [(&str, &[&str]); 9] = [
    (
        "Web browser",
        &[
            "x-scheme-handler/https",
            "x-scheme-handler/http",
            "text/html",
        ],
    ),
    ("Email", &["x-scheme-handler/mailto"]),
    ("Text", &["text/plain"]),
    (
        "Pictures",
        &[
            "image/png",
            "image/jpeg",
            "image/gif",
            "image/webp",
            "image/bmp",
        ],
    ),
    (
        "Music",
        &["audio/mpeg", "audio/ogg", "audio/flac", "audio/x-wav"],
    ),
    (
        "Videos",
        &["video/mp4", "video/x-matroska", "video/webm", "video/ogg"],
    ),
    ("PDF", &["application/pdf"]),
    (
        "Documents",
        &[
            "application/vnd.oasis.opendocument.text",
            "application/msword",
        ],
    ),
    (
        "Archives",
        &["application/zip", "application/x-tar", "application/gzip"],
    ),
];

pub fn apps() -> Pages {
    vec![page("Apps", "Which app opens what", || {
        let content = column();
        for (label, types) in KINDS {
            let mut apps = gio::AppInfo::recommended_for_type(types[0]);
            apps.extend(gio::AppInfo::fallback_for_type(types[0]));
            let mut options: Vec<(String, String)> = Vec::new();
            for app in &apps {
                let id = app.id().unwrap_or_default().to_string();
                if !options.iter().any(|(other, _)| *other == id) {
                    options.push((id, app.display_name().into()));
                }
            }
            if options.is_empty() {
                let nothing = gtk::Label::new(Some(&tr("Nothing installed can do this")));
                content.append(&row(&tr(label), &nothing));
                continue;
            }
            let current = gio::AppInfo::default_for_type(types[0], false)
                .and_then(|app| app.id())
                .unwrap_or_default();
            let list = choice(options, &current, move |id| {
                let chosen = apps
                    .iter()
                    .find(|app| app.id().is_some_and(|other| other == id));
                for kind in types {
                    if let Some(app) = chosen {
                        let result = app.set_as_default_for_type(kind);
                        or_complain(result.map_err(|e| e.message().to_owned()));
                    }
                }
            });
            content.append(&row(&tr(label), &list));
        }
        let end = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        end.append(&icon::image("dialog-information", 16));
        end.append(&note(&tr(
            "For everything else, right-click a file and pick \"Open with\".",
        )));
        content.append(&end);
        content.upcast()
    })]
}
