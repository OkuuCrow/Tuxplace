//! Bluetooth, through BlueZ.

use std::collections::HashMap;
use std::sync::OnceLock;

use async_channel::Sender;
use tp_common::i18n::tr;
use tp_notebook::{note, row};
use tp_ui::bus::{self, message, Answer};
use tp_ui::dialog;
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, glib};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};

use super::remote::Remote;
use super::{act, add_line, button, list, live, page, switch, Pages};

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const AGENT_PATH: &str = "/org/tuxplace/BluetoothAgent";

#[derive(Clone, Debug)]
struct Device {
    path: String,
    adapter: String,
    name: String,
    icon: String,
    paired: bool,
    connected: bool,
}

struct State {
    adapter: String,
    powered: bool,
    searching: bool,
    devices: Vec<Device>,
}

type Objects = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>>;

fn state() -> Answer<State> {
    let objects: Objects = Remote::new(BLUEZ, "/", "org.freedesktop.DBus.ObjectManager")
        .call("GetManagedObjects", &())
        .map_err(|error| {
            tracing::info!("can't list the devices: {error}");
            tr("The Bluetooth service isn't running.")
        })?;
    let yes = |values: &HashMap<String, OwnedValue>, key: &str| {
        values
            .get(key)
            .is_some_and(|value| bool::try_from(value) == Ok(true))
    };
    let adapter = objects
        .iter()
        .find_map(|(path, parts)| Some((path.to_string(), parts.get(ADAPTER)?)));
    let Some((adapter, about)) = adapter else {
        return Err(tr("This computer has no Bluetooth."));
    };
    let mut devices: Vec<Device> = objects
        .iter()
        .filter_map(|(path, parts)| {
            let values = parts.get(DEVICE)?;
            let text = |key: &str| {
                let value = values.get(key)?.try_clone().ok()?;
                String::try_from(value).ok()
            };
            Some(Device {
                path: path.to_string(),
                adapter: adapter.clone(),
                // Devices without a name are usually somebody else's headphones or beacons.
                name: text("Name")?,
                icon: text("Icon").unwrap_or_else(|| "bluetooth".into()),
                paired: yes(values, "Paired"),
                connected: yes(values, "Connected"),
            })
        })
        .collect();
    devices.sort_by(|a, b| {
        (b.connected, b.paired)
            .cmp(&(a.connected, a.paired))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(State {
        powered: yes(about, "Powered"),
        searching: yes(about, "Discovering"),
        adapter,
        devices,
    })
}

/// What a device wants to know while it's pairing.
enum Question {
    /// Do both screens show this number?
    Same(String, Sender<bool>),
    /// Type this on the other device.
    Type(String),
}

struct Agent(Sender<Question>);

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum Refused {
    #[zbus(error)]
    ZBus(zbus::Error),
    Rejected(String),
}

/// BlueZ calls this while it pairs something.
#[zbus::interface(name = "org.bluez.Agent1")]
impl Agent {
    fn release(&self) {}

    fn cancel(&self) {}

    fn display_pin_code(&self, _device: ObjectPath<'_>, code: String) {
        let _ = self.0.send_blocking(Question::Type(code));
    }

    fn display_passkey(&self, _device: ObjectPath<'_>, number: u32, entered: u16) {
        // It calls this again for every key that gets pressed.
        if entered == 0 {
            let _ = self.0.send_blocking(Question::Type(format!("{number:06}")));
        }
    }

    async fn request_confirmation(
        &self,
        _device: ObjectPath<'_>,
        number: u32,
    ) -> Result<(), Refused> {
        let (answer, wait) = async_channel::bounded(1);
        let question = Question::Same(format!("{number:06}"), answer);
        let _ = self.0.send(question).await;
        match wait.recv().await {
            Ok(true) => Ok(()),
            _ => Err(Refused::Rejected("the numbers are different".into())),
        }
    }

    fn request_authorization(&self, _device: ObjectPath<'_>) -> Result<(), Refused> {
        // Someone just pressed Pair on this very device.
        Ok(())
    }

    fn authorize_service(&self, _device: ObjectPath<'_>, _service: String) {}
}

fn ask_person(question: Question) {
    match question {
        Question::Type(code) => {
            let words = tr("Type this on the other device: %1").replace("%1", &code);
            dialog::say(&tr("Bluetooth"), "tp-bluetooth", &words);
        }
        Question::Same(number, answer) => {
            let words = tr("Does the other device show %1 too?").replace("%1", &number);
            let words = gtk::Label::builder().label(words).wrap(true).build();
            dialog::build(
                &tr("Bluetooth"),
                "tp-bluetooth",
                &words,
                &[&tr("Yes"), &tr("No")],
                move |window, button| {
                    let _ = answer.try_send(button == 0);
                    window.close();
                },
            )
            .present();
        }
    }
}

/// Starts answering BlueZ's questions. Once is enough for the whole program.
fn start_agent() {
    static STARTED: OnceLock<()> = OnceLock::new();
    if STARTED.set(()).is_err() {
        return;
    }
    let (send, questions) = async_channel::unbounded();
    glib::spawn_future_local(async move {
        while let Ok(question) = questions.recv().await {
            ask_person(question);
        }
    });
    bus::ask(
        move || {
            let connection = bus::system()?;
            connection
                .object_server()
                .at(AGENT_PATH, Agent(send))
                .map_err(message)?;
            let manager = Remote::new(BLUEZ, "/org/bluez", "org.bluez.AgentManager1");
            let path = ObjectPath::try_from(AGENT_PATH).map_err(|e| e.to_string())?;
            manager.call::<_, ()>("RegisterAgent", &(&path, "DisplayYesNo"))?;
            manager.call::<_, ()>("RequestDefaultAgent", &(&path,))
        },
        |answer| {
            if let Err(error) = answer {
                tracing::info!("can't answer Bluetooth questions: {error}");
            }
        },
    );
}

fn connect(device: &Device) -> Answer<()> {
    let remote = Remote::new(BLUEZ, &device.path, DEVICE);
    if device.connected {
        return remote.call("Disconnect", &());
    }
    if !device.paired {
        remote.call::<_, ()>("Pair", &())?;
        // Trusted devices may connect by themselves the next time.
        remote.set("Trusted", true)?;
    }
    remote.call("Connect", &())
}

pub fn pages() -> Pages {
    vec![page("Bluetooth", "Things nearby", || {
        start_agent();
        let (content, reload) = live(state, |content, state, reload| {
            let (again, path) = (reload.clone(), state.adapter.clone());
            let on = switch(state.powered, move |on| {
                let path = path.clone();
                act(&again, move || {
                    Remote::new(BLUEZ, &path, ADAPTER).set("Powered", on)
                });
            });
            content.append(&row(&tr("Bluetooth"), &on));
            let (scroller, list) = list();
            for device in &state.devices {
                let more = match (device.connected, device.paired) {
                    (true, _) => tr("connected"),
                    (_, true) => tr("paired"),
                    _ => String::new(),
                };
                add_line(&list, &device.icon, &device.name, &more);
            }
            content.append(&scroller);
            if state.searching {
                content.append(&note(&tr("Searching...")));
            }
            let selected = {
                let (list, devices) = (list.clone(), state.devices);
                move || devices.get(list.selected_row()?.index() as usize).cloned()
            };
            let bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let (again, path) = (reload.clone(), state.adapter);
            let searching = state.searching;
            bar.append(&button(
                if searching {
                    "Stop searching"
                } else {
                    "Search"
                },
                move || {
                    let path = path.clone();
                    let method = if searching {
                        "StopDiscovery"
                    } else {
                        "StartDiscovery"
                    };
                    act(&again, move || {
                        Remote::new(BLUEZ, &path, ADAPTER).call(method, &())
                    });
                },
            ));
            let (again, chosen) = (reload.clone(), selected.clone());
            bar.append(&button("Connect/Disconnect", move || {
                if let Some(device) = chosen() {
                    act(&again, move || connect(&device));
                }
            }));
            let again = reload.clone();
            bar.append(&button("Forget", move || {
                let Some(device) = selected() else { return };
                act(&again, move || {
                    let path = ObjectPath::try_from(device.path).map_err(|e| e.to_string())?;
                    Remote::new(BLUEZ, &device.adapter, ADAPTER).call("RemoveDevice", &(path,))
                });
            }));
            content.append(&bar);
        });
        // New things show up while it's searching, so I look again every few seconds, but
        // only while someone's looking at the page. A selected line would get lost, so then
        // I leave it alone.
        let weak = content.downgrade();
        glib::timeout_add_seconds_local(4, move || {
            let Some(content) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let busy =
                find_list(content.upcast_ref()).is_some_and(|list| list.selected_row().is_some());
            if content.is_mapped() && !busy {
                reload();
            }
            glib::ControlFlow::Continue
        });
        content.upcast()
    })]
}

fn find_list(widget: &gtk::Widget) -> Option<gtk::ListBox> {
    let mut child = widget.first_child();
    while let Some(current) = child {
        if let Some(list) = current.downcast_ref::<gtk::ListBox>() {
            return Some(list.clone());
        }
        if let Some(list) = find_list(&current) {
            return Some(list);
        }
        child = current.next_sibling();
    }
    None
}
