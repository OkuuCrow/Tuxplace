//! One object the way you see it: a picture with its name below. This also has the mouse
//! handling that every kind of view shares.

use std::rc::{Rc, Weak};

use tp_common::bus::ObjectInfo;
use tp_common::desktop_entry;
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, gdk, glib, pango};
use tp_ui::{carry, icon, look};

use crate::pane::Pane;

/// How much room one icon gets.
pub fn cell(icon_size: i32) -> (i32, i32) {
    if icon_size <= 16 {
        (150, 26)
    } else {
        (icon_size + 56, icon_size + 44)
    }
}

pub fn build(pane: &Rc<Pane>, object: &ObjectInfo, icon_size: i32) -> gtk::Box {
    let small = icon_size <= 16;
    let tile = gtk::Box::new(
        if small {
            gtk::Orientation::Horizontal
        } else {
            gtk::Orientation::Vertical
        },
        2,
    );
    tile.add_css_class("object");
    if object.is_shadow {
        tile.add_css_class("shadow");
    }
    let image = icon::image(&object.icon, icon_size);
    image.set_halign(gtk::Align::Center);
    image.set_can_target(true);
    let label = gtk::Label::builder()
        .label(&object.title)
        .justify(gtk::Justification::Center)
        .wrap(!small)
        .wrap_mode(pango::WrapMode::WordChar)
        // Only a word that is too long for the whole cell may break in the middle.
        .natural_wrap_mode(gtk::NaturalWrapMode::Word)
        .lines(if small { 1 } else { 2 })
        .ellipsize(pango::EllipsizeMode::End)
        .halign(gtk::Align::Center)
        .build();
    let (width, _) = cell(icon_size);
    label.set_max_width_chars(if small { 18 } else { 15 });
    style_label(&label, object);
    tile.append(&image);
    tile.append(&label);
    if !small {
        tile.set_width_request(width);
    }
    tile.set_focusable(true);
    tile.set_accessible_role(gtk::AccessibleRole::Button);
    tile.update_property(&[gtk::accessible::Property::Label(&object.title)]);
    if object.title.chars().count() > 22 {
        tile.set_tooltip_text(Some(&object.title));
    }
    handle(pane, &tile, object);
    let focus = gtk::EventControllerFocus::new();
    let (weak, id) = (Rc::downgrade(pane), object.id.clone());
    focus.connect_enter(move |_| {
        if let Some(pane) = weak.upgrade() {
            pane.focused(&id);
        }
    });
    tile.add_controller(focus);
    tile
}

/// Uses the color and font that someone dropped on this object.
pub fn style_label(label: &gtk::Label, object: &ObjectInfo) {
    let attributes = pango::AttrList::new();
    if let Ok(color) = gdk::RGBA::parse(&object.text_color) {
        let part = |value: f32| (value * 65535.0) as u16;
        attributes.insert(pango::AttrColor::new_foreground(
            part(color.red()),
            part(color.green()),
            part(color.blue()),
        ));
    }
    if !object.font.is_empty() {
        let font = pango::FontDescription::from_string(&object.font);
        attributes.insert(pango::AttrFontDesc::new(&font));
    }
    label.set_attributes(Some(&attributes));
}

fn keys(gesture: &impl IsA<gtk::EventController>) -> gdk::ModifierType {
    gesture.current_event_state()
}

/// Clicks, menus, dragging and dropping for one object.
pub fn handle(pane: &Rc<Pane>, widget: &impl IsA<gtk::Widget>, object: &ObjectInfo) {
    let widget = widget.as_ref();
    let weak = Rc::downgrade(pane);
    click(&weak, widget, object);
    context_menu(&weak, widget, object);
    drag(&weak, widget, object);
    let (weak, id) = (weak, object.id.clone());
    carry::catch(
        widget,
        &[carry::OBJECTS, carry::COLOR, carry::FONT, carry::SCHEME],
        move |cargo, _, _| {
            if let Some(pane) = weak.upgrade() {
                pane.dropped_on(&id, cargo);
            }
        },
    );
}

/// The same for rows in a list. The list does its own selecting there.
pub fn handle_in_list(pane: &Rc<Pane>, widget: &gtk::Box, object: &ObjectInfo) {
    let weak = Rc::downgrade(pane);
    context_menu(&weak, widget.upcast_ref(), object);
    drag(&weak, widget.upcast_ref(), object);
    let id = object.id.clone();
    carry::catch(
        widget,
        &[carry::OBJECTS, carry::COLOR, carry::FONT, carry::SCHEME],
        move |cargo, _, _| {
            if let Some(pane) = weak.upgrade() {
                pane.dropped_on(&id, cargo);
            }
        },
    );
}

fn click(pane: &Weak<Pane>, widget: &gtk::Widget, object: &ObjectInfo) {
    let gesture = gtk::GestureClick::builder()
        .button(gdk::BUTTON_PRIMARY)
        .build();
    let (weak, id) = (pane.clone(), object.id.clone());
    gesture.connect_pressed(move |gesture, count, _, _| {
        let Some(pane) = weak.upgrade() else { return };
        // The background must not see this click, or it would clear the selection.
        gesture.set_state(gtk::EventSequenceState::Claimed);
        let keys = keys(gesture);
        if keys.contains(gdk::ModifierType::ALT_MASK) {
            pane.rename(&id);
        } else if count == 2 {
            pane.run(&id, "open");
        } else if keys.contains(gdk::ModifierType::CONTROL_MASK) {
            pane.toggle(&id);
        } else if !pane.is_chosen(&id) || count == 1 {
            pane.choose(&id);
        }
    });
    widget.add_controller(gesture);
}

fn context_menu(pane: &Weak<Pane>, widget: &gtk::Widget, object: &ObjectInfo) {
    let gesture = gtk::GestureClick::builder()
        .button(gdk::BUTTON_SECONDARY)
        .build();
    let (weak, id) = (pane.clone(), object.id.clone());
    // The menu waits until the button comes up, because the same button also drags.
    gesture.connect_released(move |gesture, _, x, y| {
        let (Some(pane), Some(widget)) = (weak.upgrade(), gesture.widget()) else {
            return;
        };
        gesture.set_state(gtk::EventSequenceState::Claimed);
        pane.show_menu(Some(&id), &widget, x, y);
    });
    widget.add_controller(gesture);
}

fn drag(pane: &Weak<Pane>, widget: &gtk::Widget, object: &ObjectInfo) {
    let source = gtk::DragSource::new();
    let button = match look::current().config.mouse.drag_button {
        1 => gdk::BUTTON_PRIMARY,
        _ => gdk::BUTTON_SECONDARY,
    };
    source.set_button(button);
    source.set_actions(gdk::DragAction::COPY | gdk::DragAction::MOVE | gdk::DragAction::LINK);
    let (weak, id) = (pane.clone(), object.id.clone());
    source.connect_prepare(move |source, x, y| {
        let pane = weak.upgrade()?;
        if !pane.is_chosen(&id) {
            pane.choose(&id);
        }
        pane.set_grip(x, y);
        let (items, objects) = pane.carry_from(&id);
        // Windows on the desktop only look like objects.
        if items.is_empty() {
            return None;
        }
        Some(carry::provider(
            carry::action_for(keys(source)),
            &items,
            &objects,
        ))
    });
    let (weak, id) = (pane.clone(), object.id.clone());
    source.connect_drag_begin(move |source, _| {
        let Some(pane) = weak.upgrade() else { return };
        let Some(object) = pane.object(&id) else {
            return;
        };
        let image = icon::image(&object.icon, 32);
        let picture = image.paintable().or_else(|| {
            let theme = gtk::IconTheme::for_display(&image.display());
            let name = image.icon_name()?;
            let found = theme.lookup_icon(
                &name,
                &[],
                32,
                image.scale_factor(),
                gtk::TextDirection::None,
                gtk::IconLookupFlags::empty(),
            );
            Some(found.upcast::<gdk::Paintable>())
        });
        source.set_icon(picture.as_ref(), 16, 16);
    });
    widget.add_controller(source);
}

/// The icon for a window, from the program it belongs to.
pub fn window_icon(app_id: &str) -> String {
    let own = [
        ("org.tuxplace.Dialog", "dialog-information"),
        ("org.tuxplace.folder", "folder"),
        ("org.tuxplace", "tp-system"),
    ];
    if let Some((_, icon)) = own.iter().find(|(start, _)| app_id.starts_with(start)) {
        return (*icon).into();
    }
    desktop_entry::find(&format!("{app_id}.desktop"))
        .or_else(|| {
            desktop_entry::installed()
                .into_iter()
                .find(|entry| entry.wm_class.eq_ignore_ascii_case(app_id))
        })
        .map(|entry| entry.icon)
        .filter(|icon| !icon.is_empty())
        .unwrap_or_else(|| "application-x-executable".into())
}

/// A field on top of an object where you can type its new name.
pub fn rename_field(over: &impl IsA<gtk::Widget>, name: &str, done: impl Fn(&str) + 'static) {
    let entry = gtk::Entry::builder().text(name).width_chars(20).build();
    let popover = gtk::Popover::builder()
        .child(&entry)
        .has_arrow(false)
        .build();
    popover.set_parent(over);
    let weak = popover.downgrade();
    entry.connect_activate(move |entry| {
        if let Some(popover) = weak.upgrade() {
            popover.popdown();
        }
        done(&entry.text());
    });
    popover.connect_closed(|popover| {
        let popover = popover.clone();
        glib::idle_add_local_once(move || popover.unparent());
    });
    popover.popup();
    entry.grab_focus();
    // Only the part before the extension gets selected, like people expect.
    let end = name.rfind('.').filter(|&dot| dot > 0).unwrap_or(name.len());
    entry.select_region(0, name[..end].chars().count() as i32);
}
