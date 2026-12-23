//! Opens an object's settings notebook and connects its pages to where the values live.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use tp_common::bus::ObjectInfo;
use tp_common::i18n::tr;
use tp_common::Config;
use tp_notebook::{note, Notebook, NotebookPage, Store};
use tp_ui::bus::{self, or_complain};
use tp_ui::gtk::prelude::*;
use tp_ui::{dialog, gtk};

use crate::{actions, pages, shell};

/// Keys with a dot belong to the user's settings. The rest belongs to the object.
struct Values {
    id: String,
    notes: RefCell<BTreeMap<String, String>>,
    config: RefCell<Config>,
    /// What a program's own file says. The name on the left is the one we save.
    entry: [(&'static str, &'static str); 5],
}

impl Values {
    fn is_config(key: &str) -> bool {
        key.contains('.') && !key.starts_with("fact.") && !key.starts_with("entry.")
    }

    fn config_text(config: &Config, key: &str) -> String {
        match config.get(key) {
            Some(toml::Value::String(text)) => text,
            Some(value) => value.to_string(),
            None => String::new(),
        }
    }
}

impl Store for Values {
    fn get(&self, key: &str) -> Option<String> {
        if Self::is_config(key) {
            return Some(Self::config_text(&self.config.borrow(), key));
        }
        let entry = self.entry.iter().find(|(name, _)| *name == key);
        let key = entry.map_or(key, |(_, fact)| *fact);
        let notes = self.notes.borrow();
        // Showing the normal icon is nicer than showing nothing.
        let usual = (key == "icon").then(|| notes.get("fact.icon")).flatten();
        notes.get(key).or(usual).cloned()
    }

    fn set(&self, key: &str, value: &str) {
        if Self::is_config(key) {
            let result = Config::try_load().and_then(|mut config| {
                config.set_text(key, value)?;
                config.save()?;
                self.config.replace(config);
                Ok(())
            });
            or_complain(result);
            return;
        }
        let entry = self.entry.iter().find(|(name, _)| *name == key);
        let shown = entry.map_or(key, |(_, fact)| *fact);
        self.notes
            .borrow_mut()
            .insert(shown.to_owned(), value.to_owned());
        let (id, key, value) = (self.id.clone(), key.to_owned(), value.to_owned());
        bus::objects(move |om| om.set_setting(&id, &key, &value), or_complain);
    }

    fn default(&self, key: &str) -> String {
        if Self::is_config(key) {
            return Self::config_text(&Config::default(), key);
        }
        // A program's command has no normal value, so it stays the way it is.
        if key.starts_with("entry.") {
            return self.get(key).unwrap_or_default();
        }
        String::new()
    }

    fn press(&self, action: &str) {
        actions::run(None, std::slice::from_ref(&self.id), action);
    }
}

pub fn open(id: &str) {
    let (id, shown) = (id.to_owned(), id.to_owned());
    bus::objects(
        move |om| Ok((om.get(&id)?, om.pages(&id)?, om.settings(&id)?)),
        move |answer| match answer {
            Ok((object, pages, notes)) => {
                let notes = toml::from_str(&notes).unwrap_or_default();
                show(&object, &pages, notes);
            }
            Err(error) => dialog::complain(&format!("{shown}: {error}")),
        },
    );
}

struct Missing(String);

impl NotebookPage for Missing {
    fn tab(&self) -> String {
        tr("Problem")
    }

    fn build(&self) -> gtk::Widget {
        note(&self.0).upcast()
    }
}

fn show(object: &ObjectInfo, names: &[String], notes: BTreeMap<String, String>) {
    let key = format!("settings:{}", object.id);
    if shell::show_existing(&key) {
        return;
    }
    let store: Rc<dyn Store> = Rc::new(Values {
        id: object.id.clone(),
        notes: RefCell::new(notes),
        config: RefCell::new(Config::load()),
        entry: [
            ("entry.Name", "fact.title"),
            ("entry.Exec", "fact.exec"),
            ("entry.Path", "fact.working-dir"),
            ("entry.URL", "fact.url"),
            ("entry.Terminal", "fact.terminal"),
        ],
    });
    let mut all: Vec<Box<dyn NotebookPage>> = Vec::new();
    for name in names {
        let own = pages::load(name, object);
        let only_ours = !own.is_empty();
        all.extend(own);
        match tp_notebook::load(name, &store) {
            Ok(more) => all.extend(more),
            // Some pages are only code, so there's no file for them.
            Err(_) if only_ours => {}
            Err(error) => all.push(Box::new(Missing(error))),
        }
    }
    if all.is_empty() {
        all.push(Box::new(Missing(tr("This object has no settings."))));
    }
    let title = tr("%1 - Settings").replace("%1", &object.title);
    let window = tp_ui::window(&title, "org.tuxplace.settings", &object.icon, 520, 400);
    let notebook = Notebook::new(all, |page| actions::open(&format!("tp:help/{page}"), None));
    let widget = notebook.widget.clone();
    for edge in ["top", "bottom", "start", "end"] {
        widget.set_property(&format!("margin-{edge}"), 6);
    }
    window.set_child(Some(&widget));
    let keys = gtk::EventControllerKey::new();
    let weak = window.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape {
            if let Some(window) = weak.upgrade() {
                window.close();
            }
            return gtk::glib::Propagation::Stop;
        }
        gtk::glib::Propagation::Proceed
    });
    window.add_controller(keys);
    shell::remember(&key, &window);
    window.present();
}
