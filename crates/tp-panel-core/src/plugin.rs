//! Widgets that other people made, as WebAssembly plugins.

use std::cell::RefCell;
use std::rc::Rc;

use serde::Deserialize;
use tp_common::{clock, paths};
use tp_plugin::Plugin;
use tp_ui::gtk::prelude::*;
use tp_ui::gtk::{self, glib};
use tp_ui::icon;

use crate::system::on_click;
use crate::{sunken, PanelWidget};

#[derive(Debug, Deserialize)]
struct Description {
    name: String,
    /// Seconds between updates.
    #[serde(default = "minute")]
    interval: u32,
}

fn minute() -> u32 {
    60
}

/// What a plugin wants to show right now.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Face {
    text: String,
    tip: String,
    icon: String,
}

struct FromPlugin {
    name: String,
    interval: u32,
    plugin: Rc<RefCell<Plugin>>,
}

impl PanelWidget for FromPlugin {
    fn name(&self) -> &str {
        &self.name
    }

    fn build(&self) -> Option<gtk::Widget> {
        let (image, label) = (gtk::Image::new(), gtk::Label::new(None));
        let both = gtk::Box::new(gtk::Orientation::Horizontal, 3);
        both.append(&image);
        both.append(&label);
        let (plugin, name) = (self.plugin.clone(), self.name.clone());
        let update = move |function: &'static str| {
            // The plugin can't look anything up by itself, so it gets the time from us.
            let answer = plugin
                .borrow_mut()
                .text_with(function, &clock::now().to_string())
                .and_then(|text| toml::from_str::<Face>(&text).map_err(|e| e.to_string()));
            match answer {
                Ok(face) => {
                    label.set_label(&face.text);
                    label.set_visible(!face.text.is_empty());
                    image.set_visible(!face.icon.is_empty());
                    if !face.icon.is_empty() {
                        icon::set(&image, &face.icon, 16);
                    }
                    label.set_tooltip_text(
                        Some(&face.tip)
                            .filter(|tip| !tip.is_empty())
                            .map(|tip| tip.as_str()),
                    );
                    true
                }
                Err(error) => {
                    tracing::warn!("the plugin {name} stopped working: {error}");
                    false
                }
            }
        };
        let holder = sunken(&both);
        if !update("tp_update") {
            return None;
        }
        let (again, weak) = (update.clone(), holder.downgrade());
        glib::timeout_add_seconds_local(self.interval.max(1), move || {
            if weak.upgrade().is_some() && again("tp_update") {
                glib::ControlFlow::Continue
            } else {
                glib::ControlFlow::Break
            }
        });
        if self.plugin.borrow().has("tp_click") {
            on_click(&holder, move |_| {
                update("tp_click");
            });
        }
        Some(holder.upcast())
    }
}

pub fn load() -> Vec<Box<dyn PanelWidget>> {
    let mut widgets: Vec<Box<dyn PanelWidget>> = Vec::new();
    for dir in [paths::shared_dir(), paths::user_data_dir()] {
        let (plugins, mut problems) = tp_plugin::load_all(&dir.join("plugins"));
        for mut plugin in plugins.into_iter().filter(|plugin| plugin.has("tp_widget")) {
            let path = plugin.path.clone();
            let description = plugin
                .text("tp_widget")
                .and_then(|text| toml::from_str::<Description>(&text).map_err(|e| e.to_string()));
            match description {
                Ok(description) => widgets.push(Box::new(FromPlugin {
                    name: description.name,
                    interval: description.interval,
                    plugin: Rc::new(RefCell::new(plugin)),
                })),
                Err(error) => problems.push(format!("{}: {error}", path.display())),
            }
        }
        for problem in problems {
            tracing::warn!("skipping a plugin: {problem}");
        }
    }
    widgets
}
