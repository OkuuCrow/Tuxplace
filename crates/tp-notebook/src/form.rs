//! Notebook pages that are only data.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::rc::Rc;

use serde::Deserialize;
use tp_common::i18n::tr;
use tp_common::paths;
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, gdk, pango};
use tp_ui::{date_text, icon, size_text};

use crate::{calm, column, note, row, NotebookPage};

/// Where a form reads and saves its values. Everything is text here, because that's what
/// both attributes and settings can hold.
pub trait Store {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str);
    fn default(&self, _key: &str) -> String {
        String::new()
    }
    /// Someone pressed a button on the page.
    fn press(&self, _action: &str) {}
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Text,
    Number,
    Slider,
    Switch,
    Choice,
    Radio,
    Color,
    Font,
    Icon,
    File,
    /// A value that can't be changed.
    Fact,
    Size,
    Date,
    /// Just words.
    Note,
    Heading,
    Button,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Field {
    kind: Kind,
    #[serde(default)]
    key: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    help: String,
    #[serde(default)]
    min: f64,
    #[serde(default = "hundred")]
    max: f64,
    #[serde(default = "one")]
    step: f64,
    /// Pairs of a value and its label.
    #[serde(default)]
    options: Vec<(String, String)>,
}

fn hundred() -> f64 {
    100.0
}

fn one() -> f64 {
    1.0
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    tab: String,
    #[serde(default)]
    minor: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    help: String,
    #[serde(default)]
    field: Vec<Field>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    page: Vec<Page>,
}

pub struct Form {
    page: Page,
    store: Rc<dyn Store>,
    /// The values from when the notebook opened, for Undo.
    before: BTreeMap<String, String>,
}

/// Loads `data/notebook/<name>.toml`.
pub fn load(name: &str, store: &Rc<dyn Store>) -> Result<Vec<Box<dyn NotebookPage>>, String> {
    let path = paths::shared_dir()
        .join("notebook")
        .join(format!("{name}.toml"));
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let file: File = toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(file
        .page
        .into_iter()
        .map(|page| Box::new(Form::new(page, store.clone())) as Box<dyn NotebookPage>)
        .collect())
}

impl Form {
    fn new(page: Page, store: Rc<dyn Store>) -> Self {
        let before = page
            .field
            .iter()
            .filter(|field| field.can_change())
            .map(|field| (field.key.clone(), store.get(&field.key).unwrap_or_default()))
            .collect();
        Self {
            page,
            store,
            before,
        }
    }
}

impl NotebookPage for Form {
    fn tab(&self) -> String {
        tr(&self.page.tab)
    }

    fn minor(&self) -> String {
        tr(if self.page.minor.is_empty() {
            &self.page.tab
        } else {
            &self.page.minor
        })
    }

    fn title(&self) -> String {
        match self.page.title.as_str() {
            "" => self.minor(),
            title => tr(title),
        }
    }

    fn build(&self) -> gtk::Widget {
        let column = column();
        for field in &self.page.field {
            column.append(&field.build(&self.store));
        }
        column.upcast()
    }

    fn undo(&self) -> bool {
        for (key, value) in &self.before {
            if self.store.get(key).unwrap_or_default() != *value {
                self.store.set(key, value);
            }
        }
        true
    }

    fn reset(&self) -> bool {
        for key in self.before.keys() {
            self.store.set(key, &self.store.default(key));
        }
        true
    }

    fn has_values(&self) -> bool {
        !self.before.is_empty()
    }

    fn help(&self) -> String {
        self.page.help.clone()
    }
}

fn number_text(value: f64) -> String {
    // 3 should stay "3", but 0.25 needs its decimals.
    let rounded = (value * 100.0).round() / 100.0;
    rounded.to_string()
}

impl Field {
    fn can_change(&self) -> bool {
        !matches!(
            self.kind,
            Kind::Fact | Kind::Size | Kind::Date | Kind::Note | Kind::Heading | Kind::Button
        )
    }

    fn build(&self, store: &Rc<dyn Store>) -> gtk::Widget {
        let label = tr(&self.label);
        let value = store.get(&self.key).unwrap_or_default();
        let widget: gtk::Widget = match self.kind {
            Kind::Note => return note(&label).upcast(),
            Kind::Heading => {
                let heading = note(&label);
                heading.add_css_class("page-title");
                heading.set_margin_top(4);
                return heading.upcast();
            }
            Kind::Fact | Kind::Size | Kind::Date => {
                let number = value.parse::<i64>();
                let text = match (self.kind, number) {
                    (Kind::Size, Ok(number)) => size_text(number.unsigned_abs()),
                    (Kind::Date, Ok(number)) => date_text(number),
                    _ => value,
                };
                let fact = gtk::Label::builder()
                    .label(if text.is_empty() { "-" } else { &text })
                    .xalign(0.0)
                    .wrap(true)
                    .wrap_mode(pango::WrapMode::WordChar)
                    .max_width_chars(34)
                    .selectable(true)
                    .can_focus(false)
                    .build();
                return row(&label, &fact).upcast();
            }
            Kind::Switch => {
                let check = gtk::CheckButton::with_label(&label);
                check.set_active(value == "true");
                let (store, key) = (store.clone(), self.key.clone());
                check.connect_toggled(move |check| {
                    store.set(&key, if check.is_active() { "true" } else { "false" });
                });
                self.explain(&check);
                return check.upcast();
            }
            Kind::Button => {
                let button = gtk::Button::with_label(&label);
                button.set_halign(gtk::Align::Start);
                let (store, action) = (store.clone(), self.key.clone());
                button.connect_clicked(move |_| store.press(&action));
                self.explain(&button);
                return button.upcast();
            }
            Kind::Radio => return self.radio(&label, &value, store).upcast(),
            Kind::Text | Kind::Font | Kind::File => self.text(&value, store).upcast(),
            Kind::Icon => self.icon(&value, store).upcast(),
            Kind::Number => {
                let spin = gtk::SpinButton::with_range(self.min, self.max, self.step);
                spin.set_value(value.parse().unwrap_or(self.min));
                let (store, key) = (store.clone(), self.key.clone());
                spin.connect_value_changed(move |spin| store.set(&key, &number_text(spin.value())));
                spin.upcast()
            }
            Kind::Slider => {
                let scale = gtk::Scale::with_range(
                    gtk::Orientation::Horizontal,
                    self.min,
                    self.max,
                    self.step,
                );
                scale.set_width_request(190);
                scale.set_value(value.parse().unwrap_or(self.min));
                let (store, key, handle) = (store.clone(), self.key.clone(), scale.clone());
                // Dragging sends a flood of values, so I only save when it settles.
                let save = calm(150, move || store.set(&key, &number_text(handle.value())));
                scale.connect_value_changed(move |_| save());
                scale.upcast()
            }
            Kind::Choice => {
                let labels: Vec<String> = self.options.iter().map(|(_, label)| tr(label)).collect();
                let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
                let choice = gtk::DropDown::from_strings(&labels);
                let chosen = self.options.iter().position(|(option, _)| *option == value);
                choice.set_selected(chosen.unwrap_or(0) as u32);
                let (store, key) = (store.clone(), self.key.clone());
                let options = self.options.clone();
                choice.connect_selected_notify(move |choice| {
                    if let Some((value, _)) = options.get(choice.selected() as usize) {
                        store.set(&key, value);
                    }
                });
                choice.upcast()
            }
            Kind::Color => {
                let dialog = gtk::ColorDialog::builder().with_alpha(false).build();
                let button = gtk::ColorDialogButton::new(Some(dialog));
                if let Ok(color) = gdk::RGBA::parse(&value) {
                    button.set_rgba(&color);
                }
                let (store, key) = (store.clone(), self.key.clone());
                button.connect_rgba_notify(move |button| {
                    let color = button.rgba();
                    let part = |value: f32| (value * 255.0).round() as u8;
                    let color = tp_common::Color::new(
                        part(color.red()),
                        part(color.green()),
                        part(color.blue()),
                    );
                    store.set(&key, &color.to_string());
                });
                button.upcast()
            }
        };
        self.explain(&widget);
        row(&label, &widget).upcast()
    }

    fn explain(&self, widget: &impl IsA<gtk::Widget>) {
        if !self.help.is_empty() {
            widget.set_tooltip_text(Some(&tr(&self.help)));
        }
    }

    fn text(&self, value: &str, store: &Rc<dyn Store>) -> gtk::Entry {
        let entry = gtk::Entry::builder()
            .text(value)
            .width_chars(26)
            .hexpand(true)
            .build();
        let last = Rc::new(RefCell::new(value.to_owned()));
        let (store, key) = (store.clone(), self.key.clone());
        let save = move |entry: &gtk::Entry| {
            let text = entry.text().to_string();
            if *last.borrow() != text {
                last.replace(text.clone());
                store.set(&key, &text);
            }
        };
        let on_enter = save.clone();
        entry.connect_activate(on_enter);
        // Leaving the field saves too, so nobody loses what they typed.
        let focus = gtk::EventControllerFocus::new();
        let weak = entry.downgrade();
        focus.connect_leave(move |_| {
            if let Some(entry) = weak.upgrade() {
                save(&entry);
            }
        });
        entry.add_controller(focus);
        entry
    }

    fn icon(&self, value: &str, store: &Rc<dyn Store>) -> gtk::Box {
        let both = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let picture = icon::image(value, 32);
        let entry = self.text(value, store);
        let shown = picture.clone();
        entry.connect_changed(move |entry| {
            if !entry.text().is_empty() {
                icon::set(&shown, &entry.text(), 32);
            }
        });
        both.append(&picture);
        both.append(&entry);
        both
    }

    fn radio(&self, label: &str, value: &str, store: &Rc<dyn Store>) -> gtk::Box {
        let group = gtk::Box::new(gtk::Orientation::Vertical, 3);
        if !label.is_empty() {
            let heading = note(label);
            heading.add_css_class("page-title");
            group.append(&heading);
        }
        let mut first: Option<gtk::CheckButton> = None;
        let known = self.options.iter().any(|(option, _)| option == value);
        for (index, (option, text)) in self.options.iter().enumerate() {
            let button = gtk::CheckButton::with_label(&tr(text));
            button.set_group(first.as_ref());
            first.get_or_insert_with(|| button.clone());
            button.set_active(option == value || (!known && index == 0));
            let (store, key, option) = (store.clone(), self.key.clone(), option.clone());
            button.connect_toggled(move |button| {
                if button.is_active() {
                    store.set(&key, &option);
                }
            });
            group.append(&button);
        }
        self.explain(&group);
        group
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_file_is_fine() {
        let config = tp_common::Config::default();
        let dir = paths::shared_dir().join("notebook");
        let mut count = 0;
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let name = entry.path();
            let text = fs::read_to_string(&name).unwrap();
            let file: File =
                toml::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", name.display()));
            for field in file.page.iter().flat_map(|page| &page.field) {
                let choice = matches!(field.kind, Kind::Choice | Kind::Radio);
                assert_eq!(
                    choice,
                    !field.options.is_empty(),
                    "{}: {field:?}",
                    name.display()
                );
                assert!(field.min < field.max);
                let words = matches!(field.kind, Kind::Note | Kind::Heading);
                assert_eq!(words, field.key.is_empty(), "{}: {field:?}", name.display());
                // Anything with a dot is a setting, and it has to exist.
                let known = ["fact.", "entry."]
                    .iter()
                    .any(|start| field.key.starts_with(start));
                if field.key.contains('.') && !known && field.kind != Kind::Button {
                    let mut copy = config.clone();
                    let value = match field.options.first() {
                        Some((value, _)) => value.clone(),
                        None => config.get(&field.key).map_or_else(
                            || "1".into(),
                            |value| value.as_str().map_or(value.to_string(), str::to_owned),
                        ),
                    };
                    copy.set_text(&field.key, &value)
                        .unwrap_or_else(|e| panic!("{}: {e}", name.display()));
                }
            }
            count += 1;
        }
        assert!(count > 10);
    }

    #[test]
    fn numbers_stay_short() {
        assert_eq!(number_text(3.0), "3");
        assert_eq!(number_text(0.1 + 0.2), "0.3");
    }
}
