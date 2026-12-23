//! The task manager: every running program, how busy it is, and a way to stop it.

use std::cell::{Ref, RefCell};
use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::rc::Rc;

use rustix::process::{kill_process, Pid, Signal};
use tp_common::bus::ObjectInfo;
use tp_common::i18n::tr;
use tp_ui::bus;
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, gio, glib};
use tp_ui::{dialog, size_text};

#[derive(Clone, Debug, Default, PartialEq)]
struct Task {
    pid: i32,
    name: String,
    user: u32,
    /// Processor time since it started, in the kernel's own unit.
    ticks: u64,
    memory: u64,
    /// In percent of one processor core.
    busy: f64,
}

/// Reads the name and the used time out of `/proc/<pid>/stat`. The name is in brackets, and
/// it can have spaces and brackets inside of it.
fn parse_stat(text: &str) -> Option<(String, u64, u64)> {
    let (start, end) = (text.find('(')?, text.rfind(')')?);
    let name = text.get(start + 1..end)?.to_owned();
    let rest: Vec<&str> = text[end + 1..].split_whitespace().collect();
    let number = |index: usize| rest.get(index)?.parse::<u64>().ok();
    // The numbers count from the state, which is the third thing in the file.
    Some((name, number(11)? + number(12)?, number(21)?))
}

fn read_all() -> Vec<Task> {
    let page = rustix::param::page_size() as u64;
    fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let pid: i32 = entry.file_name().to_str()?.parse().ok()?;
            let path = entry.path();
            let (short, ticks, pages) = parse_stat(&fs::read_to_string(path.join("stat")).ok()?)?;
            // The name in there stops after 15 letters, so I prefer the real command.
            let command = fs::read(path.join("cmdline")).unwrap_or_default();
            let program = command.split(|byte| *byte == 0).next().unwrap_or_default();
            let program = String::from_utf8_lossy(program);
            let long = program.rsplit('/').next().unwrap_or_default();
            let name = if long.starts_with(&short) {
                long
            } else {
                &short
            };
            Some(Task {
                pid,
                name: name.to_owned(),
                user: entry.metadata().ok()?.uid(),
                ticks,
                memory: pages * page,
                busy: 0.0,
            })
        })
        .collect()
}

/// Fills in how busy each one was since last time.
fn compare(new: &mut [Task], old: &HashMap<i32, u64>, seconds: f64) {
    let unit = rustix::param::clock_ticks_per_second() as f64;
    for task in new {
        if let Some(before) = old.get(&task.pid) {
            let used = task.ticks.saturating_sub(*before) as f64;
            task.busy = used / unit / seconds.max(0.1) * 100.0;
        }
    }
}

type Text = fn(&Task) -> String;
type Compare = fn(&Task, &Task) -> std::cmp::Ordering;

fn task(item: &glib::Object) -> Option<Ref<'_, Task>> {
    Some(item.downcast_ref::<glib::BoxedAnyObject>()?.borrow())
}

fn column(title: &str, right: bool, text: Text, compare: Compare) -> gtk::ColumnViewColumn {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(move |_, item| {
        let label = gtk::Label::builder()
            .xalign(if right { 1.0 } else { 0.0 })
            .build();
        if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
            item.set_child(Some(&label));
        }
    });
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let (Some(label), Some(object)) = (item.child().and_downcast::<gtk::Label>(), item.item())
        else {
            return;
        };
        if let Some(task) = task(&object) {
            label.set_label(&text(&task));
        };
    });
    let column = gtk::ColumnViewColumn::new(Some(&tr(title)), Some(factory));
    column.set_resizable(true);
    column.set_sorter(Some(&gtk::CustomSorter::new(move |a, b| {
        match (task(a), task(b)) {
            (Some(a), Some(b)) => compare(&a, &b).into(),
            _ => gtk::Ordering::Equal,
        }
    })));
    column
}

struct Manager {
    store: gio::ListStore,
    selection: gtk::SingleSelection,
    last: RefCell<(i64, HashMap<i32, u64>)>,
    everyone: gtk::CheckButton,
    summary: gtk::Label,
    me: u32,
}

impl Manager {
    fn selected(&self) -> Option<Task> {
        let item = self.selection.selected_item()?;
        let task = task(&item)?.clone();
        Some(task)
    }

    fn show(&self, mut tasks: Vec<Task>) {
        let now = glib::monotonic_time();
        let ticks = {
            let last = self.last.borrow();
            compare(&mut tasks, &last.1, (now - last.0) as f64 / 1_000_000.0);
            tasks.iter().map(|task| (task.pid, task.ticks)).collect()
        };
        let selected = self.selected().map(|task| task.pid);
        if !self.everyone.is_active() {
            tasks.retain(|task| task.user == self.me);
        }
        let memory: u64 = tasks.iter().map(|task| task.memory).sum();
        let words = tr("%1 tasks, %2 of memory")
            .replace("%1", &tasks.len().to_string())
            .replace("%2", &size_text(memory));
        self.summary.set_label(&words);
        let items: Vec<glib::BoxedAnyObject> =
            tasks.into_iter().map(glib::BoxedAnyObject::new).collect();
        self.store.splice(0, self.store.n_items(), &items);
        // The list is new, so I have to find the selected one again.
        let index = (0..self.selection.n_items()).find(|&index| {
            let item = self.selection.item(index);
            item.is_some_and(|item| task(&item).map(|task| task.pid) == selected)
        });
        self.selection
            .set_selected(index.unwrap_or(gtk::INVALID_LIST_POSITION));
        self.last.replace((now, ticks));
    }
}

fn stop(task: &Task, signal: Signal) {
    let Some(pid) = Pid::from_raw(task.pid) else {
        return;
    };
    // The number could belong to a new program by now, so I check the name again.
    let same = read_all()
        .iter()
        .any(|other| other.pid == task.pid && other.name == task.name);
    if !same {
        return;
    }
    if let Err(error) = kill_process(pid, signal) {
        dialog::complain(&format!("{}: {error}", task.name));
    }
}

pub fn window(object: &ObjectInfo) -> gtk::Window {
    let window = tp_ui::window(&object.title, "org.tuxplace.tasks", &object.icon, 480, 420);
    let store = gio::ListStore::new::<glib::BoxedAnyObject>();
    let sorted = gtk::SortListModel::new(Some(store.clone()), None::<gtk::Sorter>);
    let selection = gtk::SingleSelection::builder()
        .model(&sorted)
        .autoselect(false)
        .can_unselect(true)
        .build();
    let view = gtk::ColumnView::new(Some(selection.clone()));
    let name = column(
        "Name",
        false,
        |task| task.name.clone(),
        |a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()),
    );
    name.set_expand(true);
    let busy = column(
        "Processor",
        true,
        |task| format!("{:.0}%", task.busy),
        |a, b| a.busy.total_cmp(&b.busy),
    );
    view.append_column(&name);
    view.append_column(&busy);
    view.append_column(&column(
        "Memory",
        true,
        |task| size_text(task.memory),
        |a, b| a.memory.cmp(&b.memory),
    ));
    view.append_column(&column(
        "Number",
        true,
        |task| task.pid.to_string(),
        |a, b| a.pid.cmp(&b.pid),
    ));
    sorted.set_sorter(view.sorter().as_ref());
    view.sort_by_column(Some(&busy), gtk::SortType::Descending);
    let scroller = gtk::ScrolledWindow::builder()
        .child(&view)
        .vexpand(true)
        .build();
    scroller.add_css_class("sunken");

    let manager = Rc::new(Manager {
        store,
        selection,
        last: RefCell::default(),
        everyone: gtk::CheckButton::with_label(&tr("Show everyone's")),
        summary: gtk::Label::builder().xalign(0.0).hexpand(true).build(),
        me: rustix::process::getuid().as_raw(),
    });
    let refresh = {
        let weak = Rc::downgrade(&manager);
        move || {
            let weak = weak.clone();
            bus::ask(
                || Ok(read_all()),
                move |tasks| {
                    if let (Some(manager), Ok(tasks)) = (weak.upgrade(), tasks) {
                        manager.show(tasks);
                    }
                },
            );
        }
    };
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let button = |label: &str, press: Box<dyn Fn(Task)>| {
        let button = gtk::Button::with_mnemonic(&tr(label));
        let weak = Rc::downgrade(&manager);
        button.connect_clicked(move |_| {
            if let Some(task) = weak.upgrade().and_then(|manager| manager.selected()) {
                press(task);
            }
        });
        button
    };
    bar.append(&button(
        "_End it",
        Box::new(|task| stop(&task, Signal::TERM)),
    ));
    bar.append(&button(
        "_Force it to end",
        Box::new(|task| {
            let question = tr("%1 can't save anything if you force it to end.");
            dialog::confirm(
                &tr("Force it to end"),
                &question.replace("%1", &task.name),
                &tr("End it anyway"),
                move || stop(&task, Signal::KILL),
            );
        }),
    ));
    bar.append(&manager.everyone);
    let again = refresh.clone();
    manager.everyone.connect_toggled(move |_| again());

    let all = gtk::Box::new(gtk::Orientation::Vertical, 6);
    for edge in ["top", "bottom", "start", "end"] {
        all.set_property(&format!("margin-{edge}"), 6);
    }
    all.append(&tp_ui::pulse::chart(200, 70, 60));
    all.append(&scroller);
    all.append(&manager.summary);
    all.append(&bar);
    window.set_child(Some(&all));

    refresh();
    let weak = window.downgrade();
    glib::timeout_add_seconds_local(2, move || {
        // The window keeps the list alive, and closing it ends all of this.
        let _ = &manager;
        match weak.upgrade() {
            Some(window) if window.is_visible() => {
                refresh();
                glib::ControlFlow::Continue
            }
            _ => glib::ControlFlow::Break,
        }
    });
    window
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_strange_names() {
        let line =
            "42 (my (odd) app) S 1 42 42 0 -1 4194560 100 0 0 0 7 3 0 0 20 0 1 0 500 1000 25 1";
        assert_eq!(parse_stat(line), Some(("my (odd) app".into(), 10, 25)));
        assert_eq!(parse_stat("nonsense"), None);
    }

    #[test]
    fn finds_this_test() {
        let pid = std::process::id() as i32;
        let mut tasks = read_all();
        let me = tasks.iter().find(|task| task.pid == pid).unwrap();
        assert!(me.memory > 0);
        let old = HashMap::from([(pid, 0)]);
        compare(&mut tasks, &old, 1.0);
        assert!(tasks.iter().all(|task| task.busy >= 0.0));
    }
}
