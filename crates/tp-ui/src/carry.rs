//! What gets carried around while you drag something.

use gtk4::prelude::*;
use gtk4::{gdk, gio, glib};
use tp_common::bus::ObjectInfo;

pub const OBJECTS: &str = "application/x-tuxplace-objects";
pub const COLOR: &str = "application/x-tuxplace-color";
pub const FONT: &str = "application/x-tuxplace-font";
pub const SCHEME: &str = "application/x-tuxplace-scheme";
const FILES: &str = "text/uri-list";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub id: String,
    /// How far this one is from the one under the pointer.
    pub offset: (i32, i32),
}

/// Something that just landed on us.
#[derive(Clone, Debug, PartialEq)]
pub enum Cargo {
    Objects {
        /// "move", "copy", "shadow", or empty if no key was held.
        action: String,
        items: Vec<Item>,
    },
    Color(String),
    Font(String),
    Scheme(String),
}

/// Ctrl copies, Shift moves, and both together make a shadow.
pub fn action_for(keys: gdk::ModifierType) -> &'static str {
    let has = |key| keys.contains(key);
    match (
        has(gdk::ModifierType::CONTROL_MASK),
        has(gdk::ModifierType::SHIFT_MASK),
    ) {
        (true, true) => "shadow",
        (true, false) => "copy",
        (false, true) => "move",
        (false, false) => "",
    }
}

fn pack(action: &str, items: &[Item]) -> String {
    let mut text = format!("{action}\n");
    for item in items {
        // IDs can hold spaces, so they come last.
        text.push_str(&format!(
            "{} {} {}\n",
            item.offset.0, item.offset.1, item.id
        ));
    }
    text
}

fn unpack(text: &str) -> Option<Cargo> {
    let (action, rest) = text.split_once('\n')?;
    let items: Vec<Item> = rest
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, ' ');
            let offset = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
            Some(Item {
                id: parts.next()?.to_owned(),
                offset,
            })
        })
        .collect();
    (!items.is_empty()).then(|| Cargo::Objects {
        action: action.to_owned(),
        items,
    })
}

fn bytes(text: String) -> glib::Bytes {
    glib::Bytes::from_owned(text.into_bytes())
}

/// Packs objects up for a drag. Other programs get a normal list of files.
pub fn provider(action: &str, items: &[Item], objects: &[ObjectInfo]) -> gdk::ContentProvider {
    let ours = gdk::ContentProvider::for_bytes(OBJECTS, &bytes(pack(action, items)));
    let uris: Vec<String> = objects
        .iter()
        .filter(|object| object.path.starts_with('/'))
        .map(|object| format!("{}\r\n", gio::File::for_path(&object.path).uri()))
        .collect();
    if uris.is_empty() {
        return ours;
    }
    let files = gdk::ContentProvider::for_bytes(FILES, &bytes(uris.concat()));
    gdk::ContentProvider::new_union(&[ours, files])
}

pub fn text_provider(kind: &str, text: &str) -> gdk::ContentProvider {
    gdk::ContentProvider::for_bytes(kind, &glib::Bytes::from(text.as_bytes()))
}

fn read_files(text: &str) -> Option<Cargo> {
    let items: Vec<Item> = text
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| gio::File::for_uri(line.trim()).path())
        .map(|path| Item {
            id: path.to_string_lossy().into_owned(),
            offset: (0, 0),
        })
        .collect();
    (!items.is_empty()).then(|| Cargo::Objects {
        action: String::new(),
        items,
    })
}

async fn read(drop: &gdk::Drop) -> Option<Cargo> {
    let (stream, kind) = drop
        .read_future(
            &[OBJECTS, COLOR, FONT, SCHEME, FILES],
            glib::Priority::DEFAULT,
        )
        .await
        .ok()?;
    let mut bytes = Vec::new();
    loop {
        let part = stream
            .read_bytes_future(64 * 1024, glib::Priority::DEFAULT)
            .await
            .ok()?;
        if part.is_empty() {
            break;
        }
        bytes.extend_from_slice(&part);
        // Nobody drags this much. It has to be a mistake.
        if bytes.len() > 16 * 1024 * 1024 {
            return None;
        }
    }
    let text = String::from_utf8(bytes).ok()?;
    match kind.as_str() {
        OBJECTS => unpack(&text),
        COLOR => Some(Cargo::Color(text)),
        FONT => Some(Cargo::Font(text)),
        SCHEME => Some(Cargo::Scheme(text)),
        _ => read_files(&text),
    }
}

/// Lets a widget catch things. `kinds` are the types it takes.
pub fn catch(
    widget: &impl IsA<gtk4::Widget>,
    kinds: &[&str],
    caught: impl Fn(Cargo, f64, f64) + 'static,
) {
    let mut formats = kinds.to_vec();
    if kinds.contains(&OBJECTS) {
        formats.push(FILES);
    }
    let every = gdk::DragAction::COPY | gdk::DragAction::MOVE | gdk::DragAction::LINK;
    let target = gtk4::DropTargetAsync::new(Some(gdk::ContentFormats::new(&formats)), every);
    let weak = widget.as_ref().downgrade();
    let mark = move |on: bool| {
        if let Some(widget) = weak.upgrade() {
            if on {
                widget.add_css_class("drop-here");
            } else {
                widget.remove_css_class("drop-here");
            }
        }
    };
    let enter = mark.clone();
    target.connect_drag_enter(move |_, drop, _, _| {
        enter(true);
        preferred(drop)
    });
    target.connect_drag_motion(|_, drop, _, _| preferred(drop));
    let leave = mark.clone();
    target.connect_drag_leave(move |_, _| leave(false));
    let caught = std::rc::Rc::new(caught);
    target.connect_drop(move |_, drop, x, y| {
        mark(false);
        let (drop, caught) = (drop.clone(), caught.clone());
        glib::spawn_future_local(async move {
            let cargo = read(&drop).await;
            // The object model does the moving. Saying "copy" keeps the program that
            // started the drag from deleting its file afterwards.
            drop.finish(gdk::DragAction::COPY);
            if let Some(cargo) = cargo {
                caught(cargo, x, y);
            }
        });
        true
    });
    widget.add_controller(target);
}

fn preferred(drop: &gdk::Drop) -> gdk::DragAction {
    let offered = drop.actions();
    [
        gdk::DragAction::COPY,
        gdk::DragAction::MOVE,
        gdk::DragAction::LINK,
    ]
    .into_iter()
    .find(|action| offered.contains(*action))
    .unwrap_or(gdk::DragAction::COPY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packing_keeps_everything() {
        let items = [
            Item {
                id: "/home/me/a b.txt".into(),
                offset: (0, 0),
            },
            Item {
                id: "tp:shredder".into(),
                offset: (-90, 72),
            },
        ];
        assert_eq!(
            unpack(&pack("shadow", &items)),
            Some(Cargo::Objects {
                action: "shadow".into(),
                items: items.to_vec()
            })
        );
        assert_eq!(unpack("nothing useful"), None);
    }

    #[test]
    fn reads_file_lists() {
        let Some(Cargo::Objects { items, .. }) = read_files("# hi\r\nfile:///a%20b\r\n") else {
            panic!("that should've been files");
        };
        assert_eq!(items[0].id, "/a b");
    }
}
