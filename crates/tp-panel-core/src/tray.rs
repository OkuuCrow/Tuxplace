//! The status tray. Apps put their small icons here with a protocol called
//! StatusNotifierItem, or SNI. Someone has to keep the list of icons (the watcher), and if
//! nobody else does, we do.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use tp_ui::bus::{self, message, Answer};
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, gdk, glib};
use tp_ui::{icon, menu};
use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::message::Header;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedValue, Structure, Value};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";

type Names = Arc<Mutex<Vec<String>>>;

#[derive(Clone, Default)]
struct Watcher {
    /// Like `:1.42/StatusNotifierItem`: who it belongs to and where it is.
    items: Names,
}

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    async fn register_status_notifier_item(
        &self,
        service: String,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        let sender = header.sender().map(ToString::to_string).unwrap_or_default();
        // Some apps send a bus name, others only send the path.
        let item = if service.starts_with('/') {
            format!("{sender}{service}")
        } else {
            format!("{service}/StatusNotifierItem")
        };
        {
            let mut items = self.items.lock().unwrap_or_else(|e| e.into_inner());
            if items.contains(&item) {
                return Ok(());
            }
            items.push(item.clone());
        }
        Self::status_notifier_item_registered(&emitter, item).await?;
        Ok(())
    }

    fn register_status_notifier_host(&self, _service: String) {}

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.items.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }

    #[zbus(signal)]
    async fn status_notifier_item_registered(
        emitter: &SignalEmitter<'_>,
        service: String,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_item_unregistered(
        emitter: &SignalEmitter<'_>,
        service: String,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_host_registered(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Item {
    service: String,
    path: String,
    title: String,
    icon: String,
    icon_dir: String,
    /// Width, height and pixels, for apps that send a picture instead of a name.
    picture: Option<(i32, i32, Vec<u8>)>,
    menu: String,
    hidden: bool,
}

fn split(name: &str) -> Option<(&str, &str)> {
    let slash = name.find('/')?;
    Some((&name[..slash], &name[slash..]))
}

/// Picks the picture that's closest to 16 pixels, but not smaller if possible.
fn best_picture(value: &Value<'_>) -> Option<(i32, i32, Vec<u8>)> {
    let Value::Array(list) = value else {
        return None;
    };
    let mut pictures: Vec<(i32, i32, Vec<u8>)> = list
        .iter()
        .filter_map(|value| {
            let parts = Structure::try_from(value.try_clone().ok()?).ok()?;
            let [width, height, bytes] = parts.fields() else {
                return None;
            };
            let (width, height) = (i32::try_from(width).ok()?, i32::try_from(height).ok()?);
            let bytes = Vec::<u8>::try_from(bytes.try_clone().ok()?).ok()?;
            let right = width > 0 && height > 0 && bytes.len() == (width * height * 4) as usize;
            right.then_some((width, height, bytes))
        })
        .collect();
    pictures.sort_by_key(|(width, _, _)| (*width < 16, *width));
    pictures.into_iter().next()
}

fn read_item(connection: &Connection, name: &str) -> zbus::Result<Item> {
    let (service, path) = split(name).ok_or_else(|| zbus::Error::Failure("a bad name".into()))?;
    let reply = connection.call_method(
        Some(service),
        path,
        Some("org.freedesktop.DBus.Properties"),
        "GetAll",
        &(ITEM,),
    )?;
    let body = reply.body();
    let values: HashMap<String, OwnedValue> = body.deserialize()?;
    let text = |key: &str| match values.get(key).map(|value| &**value) {
        Some(Value::Str(text)) => text.to_string(),
        Some(Value::ObjectPath(path)) => path.to_string(),
        _ => String::new(),
    };
    let status = text("Status");
    let attention = status == "NeedsAttention" && !text("AttentionIconName").is_empty();
    let title = [text("Title"), text("Id")];
    Ok(Item {
        service: service.to_owned(),
        path: path.to_owned(),
        title: title
            .into_iter()
            .find(|text| !text.is_empty())
            .unwrap_or_default(),
        icon: text(if attention {
            "AttentionIconName"
        } else {
            "IconName"
        }),
        icon_dir: text("IconThemePath"),
        picture: values
            .get("IconPixmap")
            .and_then(|value| best_picture(value)),
        menu: text("Menu"),
        hidden: status == "Passive",
    })
}

/// Asks the watcher for every icon, no matter if that's us or someone else.
fn read_all(connection: &Connection) -> zbus::Result<Vec<Item>> {
    let watcher = Proxy::new(connection, WATCHER, WATCHER_PATH, WATCHER)?;
    let reply = watcher.connection().call_method(
        Some(WATCHER),
        WATCHER_PATH,
        Some("org.freedesktop.DBus.Properties"),
        "Get",
        &(WATCHER, "RegisteredStatusNotifierItems"),
    )?;
    let value: OwnedValue = reply.body().deserialize()?;
    let names = Vec::<String>::try_from(value).unwrap_or_default();
    Ok(names
        .iter()
        .filter_map(|name| read_item(connection, name).ok())
        .filter(|item| !item.hidden)
        .collect())
}

fn watch(send: &dyn Fn(Vec<Item>)) -> Answer<()> {
    // This needs its own connection, because it listens to a lot.
    let connection = Connection::session().map_err(message)?;
    let watcher = Watcher::default();
    let items = watcher.items.clone();
    connection
        .object_server()
        .at(WATCHER_PATH, watcher)
        .map_err(message)?;
    // If this fails, someone else is the watcher already, and that's fine too.
    let ours = connection.request_name(WATCHER).is_ok();
    let host = format!("org.kde.StatusNotifierHost-{}", std::process::id());
    connection.request_name(host.as_str()).map_err(message)?;
    let _ = connection.call_method(
        Some(WATCHER),
        WATCHER_PATH,
        Some(WATCHER),
        "RegisterStatusNotifierHost",
        &(&host,),
    );
    if ours {
        // Apps that started before us wait for this.
        let told = SignalEmitter::new(connection.inner(), WATCHER_PATH)
            .and_then(|emitter| zbus::block_on(Watcher::status_notifier_host_registered(&emitter)));
        told.map_err(message)?;
    }

    let bus = zbus::blocking::fdo::DBusProxy::new(&connection).map_err(message)?;
    for rule in [
        format!("type='signal',interface='{ITEM}'"),
        format!("type='signal',interface='{WATCHER}'"),
        "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged'".to_owned(),
    ] {
        let rule = zbus::MatchRule::try_from(rule.as_str()).map_err(message)?;
        bus.add_match_rule(rule).map_err(|e| e.to_string())?;
    }
    let messages = MessageIterator::from(&connection);
    send(read_all(&connection).map_err(message)?);
    for signal in messages {
        let signal = signal.map_err(message)?;
        let header = signal.header();
        let member = header
            .member()
            .map(|name| name.as_str())
            .unwrap_or_default();
        let interface = header
            .interface()
            .map(|name| name.as_str())
            .unwrap_or_default();
        if member == "NameOwnerChanged" {
            let body = signal.body();
            let Ok((name, _, new)) = body.deserialize::<(String, String, String)>() else {
                continue;
            };
            let mut items = items.lock().unwrap_or_else(|e| e.into_inner());
            let before = items.len();
            // An app that quit takes its icon along.
            items.retain(|item| {
                !new.is_empty() || split(item).is_none_or(|(service, _)| service != name)
            });
            if items.len() == before && name != WATCHER {
                continue;
            }
        } else if interface != ITEM && interface != WATCHER {
            continue;
        }
        send(read_all(&connection).map_err(message)?);
    }
    Ok(())
}

fn texture(width: i32, height: i32, bytes: &[u8]) -> gdk::MemoryTexture {
    // The pixels come as alpha, red, green, blue.
    gdk::MemoryTexture::new(
        width,
        height,
        gdk::MemoryFormat::A8r8g8b8,
        &glib::Bytes::from(bytes),
        width as usize * 4,
    )
}

fn picture(item: &Item) -> gtk::Image {
    let image = gtk::Image::new();
    image.set_pixel_size(16);
    let theme = gtk::IconTheme::for_display(&image.display());
    if !item.icon_dir.is_empty() {
        let known = theme
            .search_path()
            .iter()
            .any(|path| path.as_os_str() == item.icon_dir.as_str());
        if !known {
            theme.add_search_path(&item.icon_dir);
        }
    }
    match &item.picture {
        Some((width, height, bytes)) if item.icon.is_empty() || !theme.has_icon(&item.icon) => {
            image.set_paintable(Some(&texture(*width, *height, bytes)));
        }
        _ => icon::set(&image, &item.icon, 16),
    }
    image.set_tooltip_text(Some(&item.title));
    image.update_property(&[gtk::accessible::Property::Label(&item.title)]);
    image
}

fn call(item: &Item, method: &'static str, x: i32, y: i32, failed: impl FnOnce() + 'static) {
    let item = item.clone();
    bus::ask(
        move || {
            bus::session()?
                .call_method(
                    Some(item.service.as_str()),
                    item.path.as_str(),
                    Some(ITEM),
                    method,
                    &(x, y),
                )
                .map(|_| ())
                .map_err(message)
        },
        move |answer| {
            if answer.is_err() {
                failed();
            }
        },
    );
}

/// One entry of an app's menu: its number, its properties and what's inside of it.
fn read_menu(value: &Value<'_>, parent: &str, entries: &mut Vec<(String, String)>) {
    let Ok(entry) = value
        .try_clone()
        .map_err(|_| ())
        .and_then(|value| Structure::try_from(value).map_err(|_| ()))
    else {
        return;
    };
    let [Value::I32(id), Value::Dict(properties), Value::Array(children)] = entry.fields() else {
        return;
    };
    let text = |key: &str| {
        let value: Option<Value<'_>> = properties.get(&key).ok().flatten();
        match value {
            Some(Value::Str(text)) => text.to_string(),
            _ => String::new(),
        }
    };
    let off = |key: &str| {
        let value: Option<Value<'_>> = properties.get(&key).ok().flatten();
        matches!(value, Some(Value::Bool(false)))
    };
    if off("visible") {
        return;
    }
    if text("type") == "separator" {
        // Lines inside of submenus don't fit our menus.
        if parent.is_empty() {
            entries.push(("-".into(), "-".into()));
        }
        return;
    }
    // A single underline marks the key for an entry. Two mean a real underline.
    let label = text("label")
        .replace("__", "\u{1}")
        .replace('_', "")
        .replace('\u{1}', "_");
    let label = label.replace('|', "/");
    if children.is_empty() {
        if *id != 0 && !off("enabled") {
            let shown = if parent.is_empty() {
                label
            } else {
                format!("{parent}|{label}")
            };
            entries.push((id.to_string(), shown));
        }
        return;
    }
    // Deeper levels get flattened into the first submenu.
    let parent = if *id == 0 || !parent.is_empty() {
        parent
    } else {
        &label
    };
    for child in children.iter() {
        let child = match child {
            Value::Value(inner) => inner,
            other => other,
        };
        read_menu(child, parent, entries);
    }
}

fn open_menu(over: &gtk::Widget, item: &Item, x: f64, y: f64) {
    let (ask, clicked, weak) = (item.clone(), item.clone(), over.downgrade());
    bus::ask(
        move || {
            let names: [&str; 0] = [];
            let reply = bus::session()?
                .call_method(
                    Some(ask.service.as_str()),
                    ask.menu.as_str(),
                    Some(MENU),
                    "GetLayout",
                    &(0_i32, -1_i32, &names[..]),
                )
                .map_err(message)?;
            let body = reply.body();
            let all: Structure<'_> = body.deserialize().map_err(message)?;
            let mut entries = Vec::new();
            if let Some(root) = all.fields().get(1) {
                read_menu(root, "", &mut entries);
            }
            Ok(entries)
        },
        move |answer: Answer<Vec<(String, String)>>| {
            let (Some(over), Ok(entries)) = (weak.upgrade(), answer) else {
                return;
            };
            menu::pop_up(&over, x, y, &entries, move |id| {
                let (item, id) = (clicked.clone(), id.parse::<i32>().unwrap_or(0));
                bus::ask(
                    move || {
                        let path = item.menu.as_str();
                        let event = (id, "clicked", Value::from(0_i32), 0_u32);
                        bus::session()?
                            .call_method(
                                Some(item.service.as_str()),
                                path,
                                Some(MENU),
                                "Event",
                                &event,
                            )
                            .map(|_| ())
                            .map_err(message)
                    },
                    |_| {},
                );
            });
        },
    );
}

fn show(holder: &gtk::Box, items: &[Item]) {
    while let Some(old) = holder.first_child() {
        holder.remove(&old);
    }
    for item in items {
        let image = picture(item);
        let click = gtk::GestureClick::builder().button(0).build();
        let item = Rc::new(item.clone());
        click.connect_released(move |gesture, _, x, y| {
            let Some(widget) = gesture.widget() else {
                return;
            };
            // Without this, the bar's own menu opens too.
            gesture.set_state(gtk::EventSequenceState::Claimed);
            let has_menu = !item.menu.is_empty() && item.menu != "/";
            match gesture.current_button() {
                gdk::BUTTON_PRIMARY => {
                    // Some apps only have a menu.
                    let (weak, again) = (widget.downgrade(), item.clone());
                    call(&item, "Activate", 0, 0, move || {
                        if let (Some(widget), true) = (weak.upgrade(), has_menu) {
                            open_menu(&widget, &again, x, y);
                        }
                    });
                }
                gdk::BUTTON_MIDDLE => call(&item, "SecondaryActivate", 0, 0, || {}),
                _ if has_menu => open_menu(&widget, &item, x, y),
                _ => call(&item, "ContextMenu", 0, 0, || {}),
            }
        });
        image.add_controller(click);
        holder.append(&image);
    }
}

pub fn build() -> gtk::Widget {
    let holder = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    let weak = holder.downgrade();
    bus::listen(watch, move |items: Vec<Item>| {
        if let Some(holder) = weak.upgrade() {
            show(&holder, &items);
        }
    });
    holder.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_names() {
        assert_eq!(split(":1.4/org/a/Item"), Some((":1.4", "/org/a/Item")));
        assert_eq!(split("nothing"), None);
    }

    #[test]
    fn picks_a_good_picture() {
        let picture = |size: i32| (size, size, vec![0_u8; (size * size * 4) as usize]);
        let value = Value::from(vec![picture(8), picture(64), picture(22)]);
        assert_eq!(best_picture(&value).unwrap().0, 22);
        // A picture with too few pixels would crash things, so it gets ignored.
        let broken = Value::from(vec![(16, 16, vec![0_u8; 3])]);
        assert!(best_picture(&broken).is_none());
    }
}
