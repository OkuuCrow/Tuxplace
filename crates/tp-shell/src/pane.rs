//! The inside of a folder: icons, a tree or a table. The desktop is one of these too.

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use tp_common::bus::{ObjectInfo, WindowInfo};
use tp_common::config::Minimize;
use tp_common::i18n::tr;
use tp_common::Config;
use tp_notebook::calm;
use tp_ui::background::{Background, Painter};
use tp_ui::bus::{self, or_complain};
use tp_ui::carry::{self, Cargo, Item};
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, gdk, gio, glib, graphene};
use tp_ui::{date_text, icon, look, menu, size_text};

use crate::{actions, pages, shell, tile};

pub const DESKTOP: &str = "tp:desktop";
pub const VIEWER: &str = "tp:minimized";

const MARGIN: i32 = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Icon,
    Tree,
    Details,
}

impl Kind {
    pub fn parse(text: &str) -> Self {
        match text {
            "tree" => Self::Tree,
            "details" => Self::Details,
            _ => Self::Icon,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Icon => "icon",
            Self::Tree => "tree",
            Self::Details => "details",
        }
    }
}

struct Tile {
    id: String,
    widget: gtk::Box,
    place: (i32, i32),
}

type StatusCallback = Box<dyn Fn(&str)>;

pub struct Pane {
    pub id: String,
    pub widget: gtk::Overlay,
    kind: Cell<Kind>,
    notes: RefCell<BTreeMap<String, String>>,
    objects: RefCell<Vec<ObjectInfo>>,
    /// Objects from the open folders in a tree.
    nested: RefCell<Vec<ObjectInfo>>,
    chosen: RefCell<BTreeSet<String>>,
    tiles: RefCell<Vec<Tile>>,
    fixed: gtk::Fixed,
    scroller: gtk::ScrolledWindow,
    painter: Painter,
    marquee: gtk::Box,
    /// Where inside of the icon the drag started.
    grip: Cell<(i32, i32)>,
    status: RefCell<Option<StatusCallback>>,
    reload: RefCell<Option<Box<dyn Fn()>>>,
    /// Stops focus from changing the selection while I'm changing it myself.
    choosing: Cell<bool>,
    /// The view and the icon size on screen. `None` means it has to be drawn again.
    drawn: Cell<Option<(Kind, i32)>>,
    /// Tree branches that should open again after a redraw.
    branches: RefCell<BTreeSet<String>>,
}

fn window_object(window: &WindowInfo) -> ObjectInfo {
    ObjectInfo {
        id: format!("win:{}", window.id),
        class: "TPWindow".into(),
        title: window.title.clone(),
        icon: tile::window_icon(&window.app_id),
        x: -1,
        y: -1,
        ..ObjectInfo::default()
    }
}

/// Finds the window number in an ID like `win:12`.
pub fn window_number(id: &str) -> Option<u32> {
    id.strip_prefix("win:")?.parse().ok()
}

fn overlap(a: (i32, i32), b: (i32, i32), cell: (i32, i32)) -> bool {
    (a.0 - b.0).abs() < cell.0 && (a.1 - b.1).abs() < cell.1
}

/// Works out where every icon goes. Icons with a saved spot keep it, and the others fill
/// the free spots in order. The desktop fills up in columns, folders in rows.
fn arrange(
    saved: &[Option<(i32, i32)>],
    cell: (i32, i32),
    room: (i32, i32),
    columns_first: bool,
) -> Vec<(i32, i32)> {
    let mut taken: Vec<(i32, i32)> = saved.iter().flatten().copied().collect();
    let fit = |space: i32, size: i32| ((space - MARGIN) / size).max(1);
    let per_line = if columns_first {
        fit(room.1, cell.1)
    } else {
        fit(room.0, cell.0)
    };
    let mut next = 0;
    saved
        .iter()
        .map(|spot| {
            if let Some(spot) = spot {
                return *spot;
            }
            loop {
                let (line, place) = (next / per_line, next % per_line);
                next += 1;
                let (column, row) = if columns_first {
                    (line, place)
                } else {
                    (place, line)
                };
                let spot = (MARGIN + column * cell.0, MARGIN + row * cell.1);
                if !taken.iter().any(|other| overlap(*other, spot, cell)) {
                    taken.push(spot);
                    return spot;
                }
            }
        })
        .collect()
}

fn snap(value: i32, size: i32) -> i32 {
    let steps = f64::from(value - MARGIN) / f64::from(size);
    MARGIN + (steps.round() as i32).max(0) * size
}

fn compare(a: &ObjectInfo, b: &ObjectInfo, by: &str) -> Ordering {
    let name = |object: &ObjectInfo| object.title.to_lowercase();
    match by {
        "class" => a.class.cmp(&b.class),
        "size" => a.size.cmp(&b.size),
        // The newest ones are more interesting.
        "modified" => b.modified.cmp(&a.modified),
        _ => Ordering::Equal,
    }
    .then_with(|| name(a).cmp(&name(b)))
}

fn sort(objects: &mut [ObjectInfo], notes: &BTreeMap<String, String>) {
    let note = |key: &str| notes.get(key).map(String::as_str).unwrap_or_default();
    let by = note("sort");
    let (reverse, folders_last) = (
        note("sort-reverse") == "true",
        note("folders-last") == "true",
    );
    objects.sort_by(|a, b| {
        let order = compare(a, b, by);
        let order = if reverse { order.reverse() } else { order };
        if folders_last {
            order
        } else {
            b.is_folder.cmp(&a.is_folder).then(order)
        }
    });
}

impl Pane {
    pub fn new(id: &str) -> Rc<Self> {
        let fixed = gtk::Fixed::new();
        fixed.set_hexpand(true);
        fixed.set_vexpand(true);
        let scroller = gtk::ScrolledWindow::new();
        let painter = Painter::default();
        let marquee = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        marquee.add_css_class("marquee");
        marquee.set_can_target(false);
        marquee.set_visible(false);
        let widget = gtk::Overlay::new();
        widget.set_child(Some(&painter.widget));
        widget.add_overlay(&scroller);
        widget.set_hexpand(true);
        widget.set_vexpand(true);
        let pane = Rc::new(Self {
            id: id.to_owned(),
            widget,
            kind: Cell::default(),
            notes: RefCell::default(),
            objects: RefCell::default(),
            nested: RefCell::default(),
            chosen: RefCell::default(),
            tiles: RefCell::default(),
            fixed,
            scroller,
            painter,
            marquee,
            grip: Cell::default(),
            status: RefCell::default(),
            reload: RefCell::default(),
            choosing: Cell::default(),
            drawn: Cell::default(),
            branches: RefCell::default(),
        });
        if id == DESKTOP {
            pane.widget.add_css_class("desktop");
            pane.scroller
                .set_policy(gtk::PolicyType::Never, gtk::PolicyType::Never);
        }
        pane.connect();
        shell::add_pane(&pane);
        pane
    }

    fn connect(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let reload = calm(40, {
            let weak = weak.clone();
            move || {
                if let Some(pane) = weak.upgrade() {
                    pane.reload();
                }
            }
        });
        self.reload.replace(Some(Box::new(reload)));

        // The free icons move over when the window gets wider.
        let resized = calm(20, {
            let weak = weak.clone();
            move || {
                if let Some(pane) = weak.upgrade() {
                    pane.place_tiles();
                }
            }
        });
        self.painter.widget.connect_resize(move |_, _, _| resized());

        let follow = weak.clone();
        look::follow(&self.widget, move |_, _| {
            if let Some(pane) = follow.upgrade() {
                pane.paint();
                pane.reload_soon();
            }
        });

        self.background_clicks();
        self.keys();
        let caught = weak;
        carry::catch(
            &self.scroller,
            &[carry::OBJECTS, carry::COLOR, carry::FONT, carry::SCHEME],
            move |cargo, x, y| {
                if let Some(pane) = caught.upgrade() {
                    pane.dropped_here(cargo, x, y);
                }
            },
        );
    }

    fn background_clicks(self: &Rc<Self>) {
        let empty = |pane: &Self, x: f64, y: f64| {
            let hit = pane.fixed.pick(x, y, gtk::PickFlags::DEFAULT);
            hit.is_none_or(|widget| widget == *pane.fixed.upcast_ref::<gtk::Widget>())
        };
        let click = gtk::GestureClick::builder().button(0).build();
        // Both ends count, or letting go of an icon next to where it was opens the menu.
        let began = Rc::new(Cell::new(false));
        let (weak, begin) = (Rc::downgrade(self), began.clone());
        click.connect_pressed(move |_, _, x, y| {
            begin.set(weak.upgrade().is_some_and(|pane| empty(&pane, x, y)));
        });
        let weak = Rc::downgrade(self);
        click.connect_released(move |gesture, _, x, y| {
            let Some(pane) = weak.upgrade().filter(|pane| empty(pane, x, y)) else {
                return;
            };
            if !began.take() {
                return;
            }
            match gesture.current_button() {
                gdk::BUTTON_SECONDARY => {
                    pane.show_menu(None, pane.fixed.upcast_ref(), x, y);
                }
                gdk::BUTTON_MIDDLE
                    if pane.id == DESKTOP && look::current().config.windows.middle_click_list =>
                {
                    bus::windows(|wm| wm.show_window_list(), or_complain);
                }
                _ => {}
            }
        });
        self.fixed.add_controller(click);

        let drag = gtk::GestureDrag::builder()
            .button(gdk::BUTTON_PRIMARY)
            .build();
        let start = Rc::new(Cell::new(None::<(f64, f64)>));
        let (weak, begin) = (Rc::downgrade(self), start.clone());
        drag.connect_drag_begin(move |_, x, y| {
            let hit = weak.upgrade().filter(|pane| empty(pane, x, y));
            begin.set(hit.as_ref().map(|_| (x, y)));
            if let Some(pane) = hit {
                pane.clear_choice();
                pane.widget.grab_focus();
            }
        });
        let (weak, from) = (Rc::downgrade(self), start.clone());
        drag.connect_drag_update(move |_, dx, dy| {
            let (Some(pane), Some((x, y))) = (weak.upgrade(), from.get()) else {
                return;
            };
            let area = (x.min(x + dx), y.min(y + dy), dx.abs(), dy.abs());
            pane.stretch_marquee(area);
        });
        let weak = Rc::downgrade(self);
        drag.connect_drag_end(move |_, _, _| {
            start.set(None);
            if let Some(pane) = weak.upgrade() {
                pane.marquee.set_visible(false);
            }
        });
        self.fixed.add_controller(drag);
    }

    fn stretch_marquee(&self, (x, y, width, height): (f64, f64, f64, f64)) {
        if self.marquee.parent().is_none() {
            self.fixed.put(&self.marquee, x, y);
        }
        self.fixed.move_(&self.marquee, x, y);
        self.marquee.set_size_request(width as i32, height as i32);
        self.marquee.set_visible(true);
        let area = graphene::Rect::new(x as f32, y as f32, width as f32, height as f32);
        let inside: BTreeSet<String> = self
            .tiles
            .borrow()
            .iter()
            .filter(|tile| {
                tile.widget
                    .compute_bounds(&self.fixed)
                    .is_some_and(|bounds| bounds.intersection(&area).is_some())
            })
            .map(|tile| tile.id.clone())
            .collect();
        self.set_choice(inside);
    }

    fn keys(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, state| {
            let Some(pane) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let has = |modifier| state.contains(modifier);
            let (control, shift, alt) = (
                has(gdk::ModifierType::CONTROL_MASK),
                has(gdk::ModifierType::SHIFT_MASK),
                has(gdk::ModifierType::ALT_MASK),
            );
            let action = match key {
                gdk::Key::Return | gdk::Key::KP_Enter if alt => "settings",
                gdk::Key::Return | gdk::Key::KP_Enter => "open",
                gdk::Key::Delete if shift => "delete",
                gdk::Key::Delete => "shred",
                gdk::Key::F2 => "rename",
                gdk::Key::F5 if !alt => "refresh",
                gdk::Key::BackSpace => "up",
                gdk::Key::backslash if control => "select-all",
                gdk::Key::bar if control => "select-none",
                gdk::Key::a if control => "select-all",
                gdk::Key::z if control => "undo",
                gdk::Key::f if control => "find",
                gdk::Key::Menu => "menu",
                _ => return glib::Propagation::Proceed,
            };
            pane.run_on_chosen(action);
            glib::Propagation::Stop
        });
        self.widget.add_controller(keys);
        self.widget.set_focusable(true);
    }

    /// Calls the function whenever the status line should say something else.
    pub fn on_status(&self, callback: impl Fn(&str) + 'static) {
        self.status.replace(Some(Box::new(callback)));
    }

    pub fn note(&self, key: &str) -> String {
        self.notes.borrow().get(key).cloned().unwrap_or_default()
    }

    pub fn set_kind(self: &Rc<Self>, kind: Kind) {
        self.kind.set(kind);
        self.save("view", kind.name());
        self.show_objects();
    }

    /// Saves something about this folder.
    pub fn save(&self, key: &str, value: &str) {
        self.notes.borrow_mut().insert(key.into(), value.into());
        let (id, key, value) = (self.id.clone(), key.to_owned(), value.to_owned());
        bus::objects(move |om| om.set_setting(&id, &key, &value), or_complain);
    }

    pub fn shows(&self, folder: &str) -> bool {
        // A tree can have any folder open.
        self.id == folder || self.kind.get() == Kind::Tree
    }

    /// Whether minimized windows belong in here.
    pub fn shows_windows(&self) -> bool {
        let mode = look::current().config.windows.minimize;
        (self.id == DESKTOP && mode == Minimize::Desktop) || self.id == VIEWER
    }

    /// Something in this folder changed.
    pub fn changed(&self, folder: &str) {
        // In a tree it could be a branch, and those don't show up in our own list.
        if folder != self.id {
            self.drawn.set(None);
        }
        self.reload_soon();
    }

    fn remember_branches(&self) {
        let list = self.scroller.child().and_downcast::<gtk::ColumnView>();
        let Some(model) = list.and_then(|list| list.model()) else {
            return;
        };
        let open = (0..model.n_items())
            .filter_map(|row| {
                let row = model.item(row)?.downcast::<gtk::TreeListRow>().ok()?;
                let object = row.item()?.downcast::<glib::BoxedAnyObject>().ok()?;
                let id = object.borrow::<ObjectInfo>().id.clone();
                row.is_expanded().then_some(id)
            })
            .collect();
        self.branches.replace(open);
    }

    pub fn reload_soon(&self) {
        if let Some(reload) = &*self.reload.borrow() {
            reload();
        }
    }

    fn reload(self: &Rc<Self>) {
        if self.id == VIEWER {
            self.loaded(Vec::new(), BTreeMap::new());
            return;
        }
        let (id, weak) = (self.id.clone(), Rc::downgrade(self));
        bus::objects(
            move |om| Ok((om.list(&id)?, om.settings(&id)?)),
            move |answer| {
                let Some(pane) = weak.upgrade() else { return };
                match answer {
                    Ok((objects, notes)) => {
                        pane.loaded(objects, toml::from_str(&notes).unwrap_or_default());
                    }
                    Err(error) => {
                        tracing::warn!("couldn't list {}: {error}", pane.id);
                        pane.say(&error);
                        // The object model might still be starting, or starting again.
                        if error == bus::not_running() {
                            let weak = Rc::downgrade(&pane);
                            glib::timeout_add_local_once(Duration::from_millis(300), move || {
                                if let Some(pane) = weak.upgrade() {
                                    pane.reload();
                                }
                            });
                        }
                    }
                }
            },
        );
    }

    fn loaded(self: &Rc<Self>, mut objects: Vec<ObjectInfo>, notes: BTreeMap<String, String>) {
        // The desktop's own objects come in a good order already.
        if self.id != DESKTOP || notes.contains_key("sort") {
            sort(&mut objects, &notes);
        }
        if self.shows_windows() {
            objects.extend(shell::minimized().iter().map(window_object));
        }
        let kind = notes.get("view").map(|view| Kind::parse(view));
        self.notes.replace(notes);
        if self.id != DESKTOP {
            self.kind.set(kind.unwrap_or(self.kind.get()));
        }
        self.paint();
        self.chosen
            .borrow_mut()
            .retain(|id| objects.iter().any(|object| object.id == *id));
        if *self.objects.borrow() == objects
            && self.drawn.get() == Some((self.kind.get(), self.icon_size()))
        {
            self.place_tiles();
            return;
        }
        self.objects.replace(objects);
        self.show_objects();
    }

    fn paint(&self) {
        let look = look::current();
        if self.id == DESKTOP {
            self.painter.set(Background::for_desktop(&look));
            return;
        }
        let picture = self.note("background-picture");
        let mode = self.note("background-mode");
        self.painter.set(Background {
            color: self
                .note("background")
                .parse()
                .unwrap_or(look.skin.colors.field),
            tile: None,
            picture: (!picture.is_empty()).then(|| picture.into()),
            mode: if mode.is_empty() { "tile".into() } else { mode },
        });
    }

    fn icon_size(&self) -> i32 {
        self.note("icon-size")
            .parse()
            .unwrap_or_else(|_| look::current().icon_size())
    }

    fn show_objects(self: &Rc<Self>) {
        self.remember_branches();
        self.drawn.set(Some((self.kind.get(), self.icon_size())));
        self.tiles.borrow_mut().clear();
        while let Some(child) = self.fixed.first_child() {
            self.fixed.remove(&child);
        }
        if self.kind.get() == Kind::Icon {
            let size = self.icon_size();
            for object in self.objects.borrow().iter() {
                let widget = tile::build(self, object, size);
                self.fixed.put(&widget, 0.0, 0.0);
                self.tiles.borrow_mut().push(Tile {
                    id: object.id.clone(),
                    widget,
                    place: (-1, -1),
                });
            }
            self.scroller.set_child(Some(&self.fixed));
            self.place_tiles();
        } else {
            let list = self.build_list();
            self.scroller.set_child(Some(&list));
        }
        self.mark_open();
        self.mark_chosen();
    }

    fn snaps(&self) -> bool {
        match self.note("grid").as_str() {
            "free" => false,
            "" => self.id != DESKTOP || look::current().config.desktop.snap_to_grid,
            _ => true,
        }
    }

    fn place_tiles(&self) {
        let cell = tile::cell(self.icon_size());
        let flow = self.note("grid") == "flow";
        let objects = self.objects.borrow();
        let saved: Vec<Option<(i32, i32)>> = objects
            .iter()
            .map(|object| (object.x >= 0 && !flow).then_some((object.x, object.y)))
            .collect();
        let mut room = (self.painter.widget.width(), self.painter.widget.height());
        if room.0 == 0 {
            return;
        }
        if self.id != DESKTOP {
            // Leaves space for the scrollbar, or it would cover the last column.
            room.0 -= 18;
        }
        let places = arrange(&saved, cell, room, self.id == DESKTOP);
        for (tile, mut place) in self.tiles.borrow_mut().iter_mut().zip(places) {
            // An icon from a bigger screen has to stay reachable on a small one.
            if self.id == DESKTOP {
                place.0 = place.0.min((room.0 - cell.0).max(0));
                place.1 = place.1.min((room.1 - cell.1).max(0));
            }
            if tile.place != place {
                tile.place = place;
                self.fixed
                    .move_(&tile.widget, f64::from(place.0), f64::from(place.1));
            }
        }
    }

    // The tree and the table

    fn build_list(self: &Rc<Self>) -> gtk::ColumnView {
        let store = gio::ListStore::new::<glib::BoxedAnyObject>();
        for object in self.objects.borrow().iter() {
            store.append(&glib::BoxedAnyObject::new(object.clone()));
        }
        let tree = self.kind.get() == Kind::Tree;
        self.nested.borrow_mut().clear();
        let weak = Rc::downgrade(self);
        let model = gtk::TreeListModel::new(store, false, false, move |item| {
            let object = item
                .downcast_ref::<glib::BoxedAnyObject>()?
                .borrow::<ObjectInfo>();
            (tree && object.is_folder).then(|| {
                let children = gio::ListStore::new::<glib::BoxedAnyObject>();
                let list = children.clone();
                let (id, weak) = (object.id.clone(), weak.clone());
                bus::objects(
                    move |om| om.list(&id),
                    move |answer| {
                        // A folder we may not read just stays empty.
                        let mut objects = answer.unwrap_or_default();
                        sort(&mut objects, &BTreeMap::new());
                        if let Some(pane) = weak.upgrade() {
                            pane.nested.borrow_mut().extend(objects.iter().cloned());
                        }
                        for object in objects {
                            list.append(&glib::BoxedAnyObject::new(object));
                        }
                    },
                );
                children.upcast()
            })
        });
        let selection = gtk::MultiSelection::new(Some(model));
        let view = gtk::ColumnView::new(Some(selection.clone()));
        view.set_enable_rubberband(true);
        let weak = Rc::downgrade(self);
        selection.connect_selection_changed(move |selection, _, _| {
            let Some(pane) = weak.upgrade() else { return };
            let chosen: BTreeSet<String> = (0..selection.n_items())
                .filter(|&row| selection.is_selected(row))
                .filter_map(|row| object_at(selection.upcast_ref(), row))
                .map(|object| object.id)
                .collect();
            pane.chosen.replace(chosen);
            pane.update_status();
        });
        let weak = Rc::downgrade(self);
        view.connect_activate(move |view, row| {
            let object = view
                .model()
                .and_then(|model| object_at(model.upcast_ref(), row));
            if let (Some(pane), Some(object)) = (weak.upgrade(), object) {
                pane.run(&object.id, "open");
            }
        });
        view.append_column(&self.name_column(tree));
        if !tree {
            let size = |object: &ObjectInfo| match object.is_folder {
                true => String::new(),
                false => size_text(object.size),
            };
            view.append_column(&self.text_column(&tr("Size"), size));
            view.append_column(&self.text_column(&tr("Last change"), |object| {
                if object.modified > 0 {
                    date_text(object.modified)
                } else {
                    String::new()
                }
            }));
            view.append_column(&self.text_column(&tr("Kind"), |object| {
                object.class.trim_start_matches("TP").to_owned()
            }));
        }
        let menu = gtk::GestureClick::builder()
            .button(gdk::BUTTON_SECONDARY)
            .build();
        let weak = Rc::downgrade(self);
        menu.connect_released(move |gesture, _, x, y| {
            if let (Some(pane), Some(widget)) = (weak.upgrade(), gesture.widget()) {
                pane.show_menu(None, &widget, x, y);
            }
        });
        view.add_controller(menu);
        view
    }

    fn name_column(self: &Rc<Self>, tree: bool) -> gtk::ColumnViewColumn {
        let factory = gtk::SignalListItemFactory::new();
        let weak = Rc::downgrade(self);
        factory.connect_bind(move |_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let row = item.item().and_downcast::<gtk::TreeListRow>();
            let (Some(pane), Some(row)) = (weak.upgrade(), row) else {
                return;
            };
            let Some(object) = row.item().and_downcast::<glib::BoxedAnyObject>() else {
                return;
            };
            let object = object.borrow::<ObjectInfo>().clone();
            let both = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            both.append(&icon::image(&object.icon, 16));
            let label = gtk::Label::new(Some(&object.title));
            tile::style_label(&label, &object);
            both.append(&label);
            tile::handle_in_list(&pane, &both, &object);
            if tree {
                let expander = gtk::TreeExpander::new();
                expander.set_list_row(Some(&row));
                expander.set_child(Some(&both));
                if pane.branches.borrow_mut().remove(&object.id) {
                    // Changing the list while it's being filled confuses GTK.
                    let row = row.clone();
                    glib::idle_add_local_once(move || row.set_expanded(true));
                }
                item.set_child(Some(&expander));
            } else {
                item.set_child(Some(&both));
            }
        });
        // Dropping the row also drops everything attached to it.
        factory.connect_unbind(|_, item| {
            if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
                item.set_child(gtk::Widget::NONE);
            }
        });
        let column = gtk::ColumnViewColumn::new(Some(&tr("Name")), Some(factory));
        column.set_expand(true);
        column.set_resizable(true);
        column
    }

    fn text_column(
        self: &Rc<Self>,
        title: &str,
        text: impl Fn(&ObjectInfo) -> String + 'static,
    ) -> gtk::ColumnViewColumn {
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, item| {
            if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
                item.set_child(Some(&gtk::Label::builder().xalign(0.0).build()));
            }
        });
        factory.connect_bind(move |_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let object = item
                .item()
                .and_downcast::<gtk::TreeListRow>()
                .and_then(|row| row.item())
                .and_downcast::<glib::BoxedAnyObject>();
            let label = item.child().and_downcast::<gtk::Label>();
            if let (Some(object), Some(label)) = (object, label) {
                label.set_label(&text(&object.borrow::<ObjectInfo>()));
            }
        });
        let column = gtk::ColumnViewColumn::new(Some(title), Some(factory));
        column.set_resizable(true);
        column
    }

    // Selecting

    pub fn object(&self, id: &str) -> Option<ObjectInfo> {
        let (objects, nested) = (self.objects.borrow(), self.nested.borrow());
        let mut all = objects.iter().chain(nested.iter());
        all.find(|object| object.id == id).cloned()
    }

    pub fn is_chosen(&self, id: &str) -> bool {
        self.chosen.borrow().contains(id)
    }

    pub fn chosen(&self) -> Vec<String> {
        self.chosen.borrow().iter().cloned().collect()
    }

    fn set_choice(&self, chosen: BTreeSet<String>) {
        if *self.chosen.borrow() != chosen {
            self.chosen.replace(chosen);
            self.mark_chosen();
        }
    }

    pub fn choose(&self, id: &str) {
        self.set_choice(BTreeSet::from([id.to_owned()]));
        let tiles = self.tiles.borrow();
        let widget = tiles
            .iter()
            .find(|tile| tile.id == id)
            .map(|tile| tile.widget.clone());
        drop(tiles);
        if let Some(widget) = widget {
            self.choosing.set(true);
            widget.grab_focus();
            self.choosing.set(false);
        }
    }

    pub fn toggle(&self, id: &str) {
        let mut chosen = self.chosen.borrow().clone();
        if !chosen.remove(id) {
            chosen.insert(id.to_owned());
        }
        self.set_choice(chosen);
    }

    fn clear_choice(&self) {
        self.set_choice(BTreeSet::new());
    }

    /// The keyboard moved to an icon.
    pub fn focused(&self, id: &str) {
        if !self.choosing.get() && self.chosen.borrow().len() < 2 {
            self.set_choice(BTreeSet::from([id.to_owned()]));
        }
    }

    pub fn select_all(&self, all: bool) {
        let list = self.scroller.child().and_downcast::<gtk::ColumnView>();
        if let Some(model) = list.and_then(|list| list.model()) {
            if all {
                model.select_all();
            } else {
                model.unselect_all();
            }
            return;
        }
        let ids = self
            .objects
            .borrow()
            .iter()
            .map(|object| object.id.clone())
            .collect();
        self.set_choice(if all { ids } else { BTreeSet::new() });
    }

    fn mark_chosen(&self) {
        for tile in self.tiles.borrow().iter() {
            let on = self.chosen.borrow().contains(&tile.id);
            if on {
                tile.widget.add_css_class("selected");
            } else {
                tile.widget.remove_css_class("selected");
            }
            tile.widget
                .update_state(&[gtk::accessible::State::Selected(Some(on))]);
        }
        self.update_status();
    }

    pub fn mark_open(&self) {
        for tile in self.tiles.borrow().iter() {
            if shell::is_open(&tile.id) {
                tile.widget.add_css_class("in-use");
            } else {
                tile.widget.remove_css_class("in-use");
            }
        }
    }

    fn say(&self, text: &str) {
        if let Some(status) = &*self.status.borrow() {
            status(text);
        }
    }

    fn update_status(&self) {
        let (objects, chosen) = (self.objects.borrow(), self.chosen.borrow());
        let size: u64 = objects
            .iter()
            .filter(|object| chosen.is_empty() || chosen.contains(&object.id))
            .map(|object| object.size)
            .sum();
        let text = if chosen.is_empty() {
            tr("%1 objects").replace("%1", &objects.len().to_string())
        } else {
            tr("%1 of %2 selected")
                .replace("%1", &chosen.len().to_string())
                .replace("%2", &objects.len().to_string())
        };
        self.say(&if size > 0 {
            format!("{text}, {}", size_text(size))
        } else {
            text
        });
    }

    // Doing things

    pub fn run(self: &Rc<Self>, id: &str, action: &str) {
        actions::run(Some(self), &[id.to_owned()], action);
    }

    pub fn run_on_chosen(self: &Rc<Self>, action: &str) {
        actions::run(Some(self), &self.chosen(), action);
    }

    /// Shows the menu for an object, or for the folder itself when nothing was hit.
    pub fn show_menu(self: &Rc<Self>, id: Option<&str>, over: &gtk::Widget, x: f64, y: f64) {
        if let Some(id) = id {
            if !self.is_chosen(id) {
                self.choose(id);
            }
        }
        let ids: Vec<String> = match id {
            // The menu is for everything that's selected.
            Some(_) => self.chosen(),
            None => vec![self.id.clone()],
        };
        let Some(first) = ids.first().cloned() else {
            return;
        };
        let (weak, over) = (Rc::downgrade(self), over.downgrade());
        let show = move |entries: Vec<(String, String)>| {
            let (Some(pane), Some(over)) = (weak.upgrade(), over.upgrade()) else {
                return;
            };
            let (ids, target) = (ids.clone(), Rc::downgrade(&pane));
            menu::pop_up(&over, x, y, &entries, move |action| {
                actions::run(target.upgrade().as_ref(), &ids, action);
            });
        };
        if window_number(&first).is_some() {
            show(menu::entries(&[("open", "Restore"), ("close", "Close")]));
            return;
        }
        let background = id.is_none();
        bus::objects(
            move |om| {
                let mut entries = Vec::new();
                if background {
                    // Only real folders can hold new things.
                    let real = !om.get(&first)?.path.is_empty();
                    if real {
                        for template in om.list("tp:templates")? {
                            let label = template.title.trim_end_matches(".txt");
                            let label = label.trim_end_matches(".note").replace('|', "/");
                            entries.push((
                                format!("new:{}", template.id),
                                format!("{}|{label}", tr("New")),
                            ));
                        }
                    }
                }
                entries.extend(om.menu(&first)?);
                let notes: BTreeMap<String, String> =
                    toml::from_str(&om.settings(&first)?).unwrap_or_default();
                if let (Some(label), Some(_)) = (notes.get("menu-label"), notes.get("menu-command"))
                {
                    entries.push(("-".into(), "-".into()));
                    entries.push(("user-command".into(), label.replace('|', "/")));
                }
                if background {
                    entries.extend(menu::entries(&[
                        ("-", "-"),
                        ("sort:name", "Sort|By name"),
                        ("sort:class", "Sort|By kind"),
                        ("sort:size", "Sort|By size"),
                        ("sort:modified", "Sort|By last change"),
                        ("select-all", "Select all"),
                        ("refresh", "Refresh"),
                        ("undo", "Undo"),
                    ]));
                }
                Ok(entries)
            },
            move |answer| match answer {
                Ok(entries) => show(entries),
                Err(error) => tp_ui::dialog::complain(&error),
            },
        );
    }

    pub fn rename(self: &Rc<Self>, id: &str) {
        let Some(object) = self.object(id) else {
            return;
        };
        let tiles = self.tiles.borrow();
        let over: gtk::Widget = tiles.iter().find(|tile| tile.id == id).map_or_else(
            || self.widget.clone().upcast(),
            |tile| tile.widget.clone().upcast(),
        );
        drop(tiles);
        tile::rename_field(&over, &object.title.clone(), move |name| {
            if name == object.title {
                return;
            }
            let (id, name) = (object.id.clone(), name.to_owned());
            bus::objects(move |om| om.rename(&id, &name), or_complain);
        });
    }

    // Dragging

    pub fn set_grip(&self, x: f64, y: f64) {
        self.grip.set((x as i32, y as i32));
    }

    /// Everything that comes along when you drag one object.
    pub fn carry_from(&self, id: &str) -> (Vec<Item>, Vec<ObjectInfo>) {
        let tiles = self.tiles.borrow();
        let place = |id: &str| {
            tiles
                .iter()
                .find(|tile| tile.id == id)
                .map(|tile| tile.place)
        };
        let (start, grip) = (place(id).unwrap_or_default(), self.grip.get());
        let chosen = self.chosen.borrow();
        let mut objects: Vec<ObjectInfo> = self
            .objects
            .borrow()
            .iter()
            .chain(self.nested.borrow().iter())
            .filter(|object| chosen.contains(&object.id) && window_number(&object.id).is_none())
            .cloned()
            .collect();
        // The one under the pointer goes first, so it lands right there.
        objects.sort_by_key(|object| object.id != id);
        let items = objects
            .iter()
            .map(|object| {
                let place = place(&object.id).unwrap_or(start);
                Item {
                    id: object.id.clone(),
                    offset: (place.0 - start.0 - grip.0, place.1 - start.1 - grip.1),
                }
            })
            .collect();
        (items, objects)
    }

    pub fn dropped_on(self: &Rc<Self>, id: &str, cargo: Cargo) {
        let (key, value) = match cargo {
            Cargo::Objects { action, items } => {
                // Letting go on top of itself just moves the icon a tiny bit.
                if items.iter().any(|item| item.id == id) {
                    return;
                }
                let sources: Vec<String> = items.into_iter().map(|item| item.id).collect();
                let id = id.to_owned();
                bus::objects(
                    move |om| {
                        let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
                        om.drop_on(&sources, &id, &action, -1, -1)
                    },
                    or_complain,
                );
                return;
            }
            Cargo::Color(color) => ("text-color", color),
            Cargo::Font(font) => ("font", font),
            Cargo::Scheme(scheme) => return pages::use_scheme(&scheme),
        };
        let id = id.to_owned();
        bus::objects(move |om| om.set_setting(&id, key, &value), or_complain);
    }

    fn dropped_here(self: &Rc<Self>, cargo: Cargo, x: f64, y: f64) {
        match cargo {
            Cargo::Objects { action, items } => self.catch_objects(action, items, x, y),
            Cargo::Color(color) if self.id == DESKTOP => {
                let color = color.parse().ok();
                or_complain(Config::update(|config| config.desktop.color = color));
            }
            Cargo::Color(color) => self.save("background", &color),
            Cargo::Font(font) => self.save("font", &font),
            Cargo::Scheme(scheme) => pages::use_scheme(&scheme),
        }
    }

    fn catch_objects(self: &Rc<Self>, action: String, items: Vec<Item>, x: f64, y: f64) {
        let scrolled = (
            self.scroller.hadjustment().value() as i32,
            self.scroller.vadjustment().value() as i32,
        );
        let cell = tile::cell(self.icon_size());
        let (snaps, icons) = (self.snaps(), self.kind.get() == Kind::Icon);
        let places: Vec<(i32, i32)> = items
            .iter()
            .map(|item| {
                if !icons {
                    return (-1, -1);
                }
                let place = (
                    (x as i32 + scrolled.0 + item.offset.0).max(0),
                    (y as i32 + scrolled.1 + item.offset.1).max(0),
                );
                match snaps {
                    true => (snap(place.0, cell.0), snap(place.1, cell.1)),
                    false => place,
                }
            })
            .collect();
        let target = self.id.clone();
        let weak = Rc::downgrade(self);
        bus::objects(
            move |om| {
                // One by one, since each gets its own spot. An error stops the rest.
                for (item, (x, y)) in items.iter().zip(places) {
                    om.drop_on(&[&item.id], &target, &action, x, y)?;
                }
                Ok(())
            },
            move |answer| {
                or_complain(answer);
                if let Some(pane) = weak.upgrade() {
                    pane.reload_soon();
                }
            },
        );
    }
}

fn object_at(model: &gio::ListModel, row: u32) -> Option<ObjectInfo> {
    let row = model.item(row)?.downcast::<gtk::TreeListRow>().ok()?;
    let object = row.item()?.downcast::<glib::BoxedAnyObject>().ok()?;
    let object = object.borrow::<ObjectInfo>().clone();
    Some(object)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_icons_go_around_placed_ones() {
        let cell = (80, 70);
        let places = arrange(&[None, Some((90, 10)), None, None], cell, (260, 500), false);
        assert_eq!(places[1], (90, 10));
        assert_eq!(places[0], (10, 10));
        assert_eq!(places[2], (170, 10));
        assert_eq!(places[3], (10, 80));
        // The desktop goes down first.
        let places = arrange(&[None, None, None], cell, (500, 160), true);
        assert_eq!(places, [(10, 10), (10, 80), (90, 10)]);
        // No room at all still ends.
        assert_eq!(arrange(&[None, None], cell, (0, 0), false).len(), 2);
    }

    #[test]
    fn snapping_goes_to_the_nearest_spot() {
        assert_eq!(snap(14, 80), 10);
        assert_eq!(snap(60, 80), 90);
        assert_eq!(snap(-500, 80), 10);
    }

    #[test]
    fn sorting_works() {
        let object = |title: &str, size, is_folder| ObjectInfo {
            title: title.into(),
            size,
            is_folder,
            ..ObjectInfo::default()
        };
        let mut objects = vec![
            object("b", 1, false),
            object("A", 9, false),
            object("z", 0, true),
        ];
        let titles = |objects: &[ObjectInfo]| -> String {
            objects.iter().map(|object| object.title.as_str()).collect()
        };
        sort(&mut objects, &BTreeMap::new());
        assert_eq!(titles(&objects), "zAb");
        let notes = [
            ("sort", "size"),
            ("sort-reverse", "true"),
            ("folders-last", "true"),
        ];
        let notes = notes.map(|(key, value)| (key.to_owned(), value.to_owned()));
        sort(&mut objects, &BTreeMap::from(notes));
        assert_eq!(titles(&objects), "Abz");
    }
}
