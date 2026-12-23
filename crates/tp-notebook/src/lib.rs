//! The settings notebook: pages with a spiral binding on the left, big tabs on the right,
//! small tabs at the bottom, and arrows that turn the page.
//!
//! Most pages are just data. A TOML file lists the fields, and `Form` turns it into a page.
//! Pages that need real code implement `NotebookPage`.
#![forbid(unsafe_code)]

mod form;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use tp_common::i18n::tr;
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, glib};
use tp_ui::look;

pub use form::{load, Form, Store};

pub trait NotebookPage {
    /// The big tab on the right that this page belongs to.
    fn tab(&self) -> String;
    /// The small tab at the bottom, for when one big tab has several pages.
    fn minor(&self) -> String {
        String::new()
    }
    fn title(&self) -> String {
        self.tab()
    }
    /// Makes the page's content. This runs the first time someone turns to the page, and
    /// again after Undo or Default.
    fn build(&self) -> gtk::Widget;
    /// Puts everything back to how it was when the notebook opened. The answer says
    /// whether that means anything for this page.
    fn undo(&self) -> bool {
        false
    }
    fn reset(&self) -> bool {
        false
    }
    /// Whether the Undo and Default buttons should show up.
    fn has_values(&self) -> bool {
        false
    }
    /// Which help page explains this one.
    fn help(&self) -> String {
        String::new()
    }
}

struct Inner {
    pages: Vec<Box<dyn NotebookPage>>,
    /// The page's widget, once it was built.
    built: RefCell<Vec<Option<gtk::Widget>>>,
    current: Cell<usize>,
    holder: gtk::ScrolledWindow,
    title: gtk::Label,
    counter: gtk::Label,
    back: gtk::Button,
    forward: gtk::Button,
    majors: RefCell<Vec<(String, gtk::ToggleButton)>>,
    minors: gtk::Box,
    values: gtk::Box,
    /// Stops the tabs from answering when I'm the one who pressed them.
    turning: Cell<bool>,
}

#[derive(Clone)]
pub struct Notebook {
    pub widget: gtk::Box,
    inner: Rc<Inner>,
}

/// Rings, holes and the edge of the pages underneath.
fn binding() -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder().content_width(26).build();
    area.set_draw_func(|_, context, width, height| {
        let look = look::current();
        let colors = &look.skin.colors;
        let set = |color: tp_common::Color| {
            let part = |value: u8| f64::from(value) / 255.0;
            context.set_source_rgb(part(color.r), part(color.g), part(color.b));
        };
        let (width, height) = (f64::from(width), f64::from(height));
        let paper = colors.face.mix(colors.field, 0.45);
        set(paper);
        context.rectangle(width - 12.0, 0.0, 12.0, height);
        // Drawing onto a widget can't fail in a way that anyone could fix.
        let _ = context.fill();
        set(colors.light);
        context.rectangle(width - 12.0, 0.0, 1.0, height);
        let _ = context.fill();
        let mut y = 12.0;
        while y + 8.0 < height {
            set(colors.dark);
            context.rectangle(width - 8.0, y, 5.0, 5.0);
            let _ = context.fill();
            for (offset, color) in [
                (0.0, colors.dark),
                (1.0, colors.light),
                (2.0, colors.shadow),
            ] {
                set(color);
                context.rectangle(4.0, y + offset, width - 10.0, 1.0);
                let _ = context.fill();
            }
            set(colors.shadow);
            context.rectangle(3.0, y + 1.0, 1.0, 5.0);
            let _ = context.fill();
            y += 14.0;
        }
    });
    look::follow(&area, |area, _| area.queue_draw());
    area
}

impl Notebook {
    /// `help` gets called with the name of a help page.
    pub fn new(pages: Vec<Box<dyn NotebookPage>>, help: impl Fn(&str) + 'static) -> Self {
        let holder = gtk::ScrolledWindow::builder()
            .hexpand(true)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        let title = gtk::Label::builder().xalign(0.0).hexpand(true).build();
        title.add_css_class("page-title");
        let counter = gtk::Label::new(None);
        let turn = |icon: &str, tip: &str| {
            let button = gtk::Button::with_label(icon);
            button.add_css_class("flat");
            button.set_tooltip_text(Some(tip));
            button.update_property(&[gtk::accessible::Property::Label(tip)]);
            button
        };
        let (back, forward) = (turn("◄", &tr("Page back")), turn("►", &tr("Next page")));

        let top = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        top.append(&title);
        top.append(&counter);
        top.append(&back);
        top.append(&forward);
        let values = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let page = gtk::Box::new(gtk::Orientation::Vertical, 10);
        page.add_css_class("page");
        page.add_css_class("plain");
        page.append(&top);
        page.append(&holder);
        page.append(&values);

        let majors = gtk::Box::new(gtk::Orientation::Vertical, 2);
        majors.set_margin_top(10);
        let minors = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        minors.set_margin_start(36);

        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.set_vexpand(true);
        row.append(&binding());
        row.append(&page);
        row.append(&majors);
        let widget = gtk::Box::new(gtk::Orientation::Vertical, 0);
        widget.append(&row);
        widget.append(&minors);

        let count = pages.len();
        let notebook = Self {
            widget,
            inner: Rc::new(Inner {
                pages,
                built: RefCell::new(vec![None; count]),
                current: Cell::new(0),
                holder,
                title,
                counter,
                back,
                forward,
                majors: RefCell::default(),
                minors,
                values,
                turning: Cell::new(false),
            }),
        };
        notebook.add_majors(&majors);
        notebook.add_buttons(help);
        notebook.turn_to(0);
        notebook
    }

    fn add_majors(&self, holder: &gtk::Box) {
        let mut first: Option<gtk::ToggleButton> = None;
        for (index, page) in self.inner.pages.iter().enumerate() {
            let name = page.tab();
            if self
                .inner
                .majors
                .borrow()
                .iter()
                .any(|(other, _)| *other == name)
            {
                continue;
            }
            let tab = gtk::ToggleButton::with_label(&name);
            tab.add_css_class("major-tab");
            if let Some(label) = tab.child().and_downcast::<gtk::Label>() {
                label.set_xalign(0.0);
            }
            tab.set_group(first.as_ref());
            first.get_or_insert_with(|| tab.clone());
            self.on_tab(&tab, index);
            holder.append(&tab);
            self.inner.majors.borrow_mut().push((name, tab));
        }
    }

    fn on_tab(&self, tab: &gtk::ToggleButton, index: usize) {
        let weak = Rc::downgrade(&self.inner);
        let widget = self.widget.downgrade();
        tab.connect_toggled(move |tab| {
            let (Some(inner), Some(widget)) = (weak.upgrade(), widget.upgrade()) else {
                return;
            };
            if tab.is_active() && !inner.turning.get() {
                Self { widget, inner }.turn_to(index);
            }
        });
    }

    fn add_buttons(&self, help: impl Fn(&str) + 'static) {
        let connect = |button: &gtk::Button, act: Box<dyn Fn(&Notebook)>| {
            let weak = Rc::downgrade(&self.inner);
            let widget = self.widget.downgrade();
            button.connect_clicked(move |_| {
                if let (Some(inner), Some(widget)) = (weak.upgrade(), widget.upgrade()) {
                    act(&Self { widget, inner });
                }
            });
        };
        connect(
            &self.inner.back,
            Box::new(|book| book.turn_to(book.inner.current.get().saturating_sub(1))),
        );
        connect(
            &self.inner.forward,
            Box::new(|book| book.turn_to(book.inner.current.get() + 1)),
        );
        let button = |label: &str| {
            let button = gtk::Button::with_mnemonic(label);
            self.inner.values.append(&button);
            button
        };
        connect(
            &button(&tr("_Undo")),
            Box::new(|book| {
                if book.page().undo() {
                    book.rebuild();
                }
            }),
        );
        connect(
            &button(&tr("_Default")),
            Box::new(|book| {
                if book.page().reset() {
                    book.rebuild();
                }
            }),
        );
        connect(
            &button(&tr("_Help")),
            Box::new(move |book| help(&book.page().help())),
        );
    }

    fn page(&self) -> &dyn NotebookPage {
        self.inner.pages[self.inner.current.get()].as_ref()
    }

    /// Makes the current page again, with the values it has now.
    pub fn rebuild(&self) {
        let index = self.inner.current.get();
        if let Some(slot) = self.inner.built.borrow_mut().get_mut(index) {
            *slot = None;
        }
        self.turn_to(index);
    }

    /// Goes to the first page of a tab.
    pub fn turn_to_tab(&self, name: &str) {
        let index = self.inner.pages.iter().position(|page| page.tab() == name);
        self.turn_to(index.unwrap_or(0));
    }

    pub fn turn_to(&self, index: usize) {
        let inner = &self.inner;
        let count = inner.pages.len();
        if index >= count {
            return;
        }
        inner.turning.set(true);
        inner.current.set(index);
        let page = &inner.pages[index];
        let built = inner.built.borrow()[index].clone();
        let content = built.unwrap_or_else(|| {
            let content = page.build();
            inner.built.borrow_mut()[index] = Some(content.clone());
            content
        });
        inner.holder.set_child(Some(&content));
        inner.title.set_label(&page.title());
        inner.back.set_sensitive(index > 0);
        inner.forward.set_sensitive(index + 1 < count);
        let tab = page.tab();
        for (name, button) in inner.majors.borrow().iter() {
            button.set_active(*name == tab);
        }

        while let Some(old) = inner.minors.first_child() {
            inner.minors.remove(&old);
        }
        let together: Vec<usize> = (0..count)
            .filter(|&other| inner.pages[other].tab() == tab)
            .collect();
        let number = together
            .iter()
            .position(|&other| other == index)
            .unwrap_or(0)
            + 1;
        inner.counter.set_label(
            &tr("Page %1 of %2")
                .replace("%1", &number.to_string())
                .replace("%2", &together.len().to_string()),
        );
        inner.counter.set_visible(together.len() > 1);
        if together.len() > 1 {
            for other in together {
                let small = gtk::ToggleButton::with_label(&inner.pages[other].minor());
                small.add_css_class("minor-tab");
                small.set_active(other == index);
                self.on_tab(&small, other);
                inner.minors.append(&small);
            }
        }
        let mut child = inner.values.first_child();
        let mut position = 0;
        while let Some(button) = child {
            // Undo and Default need values, Help needs a help page.
            button.set_visible(match position {
                2 => !page.help().is_empty(),
                _ => page.has_values(),
            });
            child = button.next_sibling();
            position += 1;
        }
        inner.turning.set(false);
    }
}

/// Lines a label up with whatever it describes.
pub fn row(label: &str, content: &impl IsA<gtk::Widget>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let label = gtk::Label::builder()
        .label(label)
        .xalign(0.0)
        .width_chars(18)
        .max_width_chars(24)
        .wrap(true)
        .mnemonic_widget(content)
        .build();
    row.append(&label);
    row.append(content);
    row
}

/// A line of text that explains something.
pub fn note(text: &str) -> gtk::Label {
    let label = gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(true)
        .max_width_chars(46)
        .build();
    label.set_halign(gtk::Align::Start);
    label
}

/// A box that stacks a page's parts.
pub fn column() -> gtk::Box {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 9);
    column.set_margin_end(8);
    column
}

/// Runs something soon, but only once even if it's asked for many times.
pub fn calm(wait_ms: u64, job: impl Fn() + 'static) -> impl Fn() + Clone {
    let waiting: Rc<Cell<Option<glib::SourceId>>> = Rc::default();
    let job = Rc::new(job);
    move || {
        if let Some(old) = waiting.take() {
            old.remove();
        }
        let (slot, job) = (waiting.clone(), job.clone());
        waiting.set(Some(glib::timeout_add_local_once(
            std::time::Duration::from_millis(wait_ms),
            move || {
                slot.set(None);
                job();
            },
        )));
    }
}
