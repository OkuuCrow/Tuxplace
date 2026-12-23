//! Notebook pages that need real code, because they talk to other parts of the system.

mod bluetooth;
mod computer;
mod devices;
mod look;
mod network;
mod people;
mod remote;

use std::cell::RefCell;
use std::rc::{Rc, Weak};

pub use look::{era_choice, use_scheme};
use tp_common::bus::ObjectInfo;
use tp_common::i18n::tr;
use tp_notebook::{column, note, NotebookPage};
use tp_ui::bus::{self, Answer};
use tp_ui::dialog;
use tp_ui::gtk;
use tp_ui::gtk::prelude::*;

struct Page {
    tab: String,
    minor: String,
    title: String,
    help: String,
    build: Box<dyn Fn() -> gtk::Widget>,
}

impl NotebookPage for Page {
    fn tab(&self) -> String {
        self.tab.clone()
    }

    fn minor(&self) -> String {
        self.minor.clone()
    }

    fn title(&self) -> String {
        self.title.clone()
    }

    fn build(&self) -> gtk::Widget {
        (self.build)()
    }

    fn help(&self) -> String {
        self.help.clone()
    }
}

type Pages = Vec<Box<dyn NotebookPage>>;

fn page(
    tab: &str,
    title: &str,
    build: impl Fn() -> gtk::Widget + 'static,
) -> Box<dyn NotebookPage> {
    Box::new(Page {
        tab: tr(tab),
        minor: String::new(),
        title: tr(title),
        help: "guide".into(),
        build: Box::new(build),
    })
}

/// The pages in here that belong to a name. They come before the ones from TOML files.
pub fn load(name: &str, object: &ObjectInfo) -> Pages {
    match name {
        "era" => look::era(),
        "scheme" => look::schemes(),
        "colors" => look::colors(),
        "fonts" => look::fonts(),
        "computer" => computer::computer(),
        "date" => computer::date(),
        "about" => computer::about(),
        "apps" => people::apps(),
        "users" => people::users(),
        "network" => network::pages(),
        "bluetooth" => bluetooth::pages(),
        "sound" => devices::sound(),
        "power" => devices::power(),
        "screen" => devices::screens(),
        "queue" => devices::queue(object),
        _ => Vec::new(),
    }
}

/// Runs this again to load the page's content again.
type Reload = Rc<dyn Fn()>;
type WeakReload = Weak<dyn Fn()>;

/// A page whose content has to be fetched first. `job` runs on another thread, and `draw`
/// fills the box with whatever it found.
fn live<T: Send + 'static>(
    job: impl Fn() -> Answer<T> + Clone + Send + 'static,
    draw: impl Fn(&gtk::Box, T, &Reload) + 'static,
) -> (gtk::Box, Reload) {
    let holder = column();
    holder.append(&note(&tr("One moment...")));
    let (weak, draw) = (holder.downgrade(), Rc::new(draw));
    let slot: Rc<RefCell<Option<WeakReload>>> = Rc::default();
    let own = slot.clone();
    let reload: Reload = Rc::new(move || {
        let (weak, draw, own) = (weak.clone(), draw.clone(), own.clone());
        bus::ask(job.clone(), move |answer| {
            let Some(holder) = weak.upgrade() else { return };
            while let Some(old) = holder.first_child() {
                holder.remove(&old);
            }
            let again = own.borrow().as_ref().and_then(Weak::upgrade);
            match (answer, again) {
                (Ok(found), Some(again)) => draw(&holder, found, &again),
                (Err(error), _) => holder.append(&note(&error)),
                (Ok(_), None) => {}
            }
        });
    });
    slot.replace(Some(Rc::downgrade(&reload)));
    reload();
    // The page keeps its own reload alive. Without this nobody would.
    let keep = reload.clone();
    holder.connect_unrealize(move |_| {
        let _ = &keep;
    });
    (holder, reload)
}

/// Does something in the background, complains if it didn't work, and loads the page again.
fn act(reload: &Reload, job: impl FnOnce() -> Answer<()> + Send + 'static) {
    let reload = reload.clone();
    bus::ask(job, move |answer| {
        if let Err(error) = answer {
            dialog::complain(&error);
        }
        reload();
    });
}

fn button(label: &str, press: impl Fn() + 'static) -> gtk::Button {
    let button = gtk::Button::with_mnemonic(&tr(label));
    button.set_halign(gtk::Align::Start);
    button.connect_clicked(move |_| press());
    button
}

fn heading(text: &str) -> gtk::Label {
    let label = gtk::Label::builder().label(tr(text)).xalign(0.0).build();
    label.add_css_class("heading");
    label
}

fn fact(name: &str, value: &str) -> gtk::Box {
    let label = gtk::Label::builder()
        .label(value)
        .xalign(0.0)
        .wrap(true)
        .selectable(true)
        .can_focus(false)
        .max_width_chars(32)
        .build();
    tp_notebook::row(&tr(name), &label)
}

/// A list with a sunken edge that takes the rest of the page.
fn list() -> (gtk::ScrolledWindow, gtk::ListBox) {
    let list = gtk::ListBox::new();
    let scroller = gtk::ScrolledWindow::builder()
        .child(&list)
        .vexpand(true)
        .min_content_height(170)
        .build();
    scroller.add_css_class("sunken");
    (scroller, list)
}

/// One line in such a list: a picture, words, and buttons at the end.
fn line(icon: &str, text: &str, more: &str) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.append(&tp_ui::icon::image(icon, 16));
    let label = gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .hexpand(true)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    row.append(&label);
    if !more.is_empty() {
        row.append(&gtk::Label::new(Some(more)));
    }
    row
}

/// Puts such a line at the end of a list.
fn add_line(list: &gtk::ListBox, icon: &str, text: &str, more: &str) {
    let name = format!("{text} {more}");
    tp_ui::add_row(list, &line(icon, text, more), name.trim_end());
}

/// A drop-down menu with values behind the labels. `picked` only runs when someone changes it.
fn choice(
    options: Vec<(String, String)>,
    current: &str,
    picked: impl Fn(&str) + 'static,
) -> gtk::DropDown {
    let labels: Vec<&str> = options.iter().map(|(_, label)| label.as_str()).collect();
    let drop_down = gtk::DropDown::from_strings(&labels);
    drop_down.set_enable_search(options.len() > 15);
    if drop_down.enables_search() {
        drop_down.set_expression(Some(gtk::PropertyExpression::new(
            gtk::StringObject::static_type(),
            gtk::Expression::NONE,
            "string",
        )));
        drop_down.set_search_match_mode(gtk::StringFilterMatchMode::Substring);
    }
    let index = options.iter().position(|(value, _)| value == current);
    drop_down.set_selected(index.map_or(gtk::INVALID_LIST_POSITION, |index| index as u32));
    drop_down.connect_selected_notify(move |drop_down| {
        if let Some((value, _)) = options.get(drop_down.selected() as usize) {
            picked(value);
        }
    });
    drop_down
}

/// A switch. `flipped` only runs when someone changes it.
fn switch(on: bool, flipped: impl Fn(bool) + 'static) -> gtk::CheckButton {
    let switch = gtk::CheckButton::builder().active(on).build();
    switch.connect_toggled(move |switch| flipped(switch.is_active()));
    switch
}

/// Asks for a password without showing it.
fn ask_secret(title: &str, message: &str, then: impl Fn(&str) + 'static) {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
    content.append(&note(message));
    let field = gtk::PasswordEntry::builder()
        .show_peek_icon(true)
        .activates_default(true)
        .width_chars(32)
        .build();
    content.append(&field);
    let typed = field.clone();
    dialog::build(
        title,
        "dialog-password",
        &content,
        &[&tr("OK"), &tr("Cancel")],
        move |window, button| {
            let text = typed.text();
            window.close();
            if button == 0 && !text.is_empty() {
                then(&text);
            }
        },
    )
    .present();
    field.grab_focus();
}
