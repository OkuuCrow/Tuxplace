//! The current look: era, colors and fonts. It updates itself while programs run, which is
//! how switching eras works without restarting anything.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::{gdk, glib};
use notify::{RecursiveMode, Watcher};
use tp_common::css::{self, Gtk};
use tp_common::{paths, Config, Era, EraFile, Skin};

#[derive(Clone, Debug)]
pub struct Look {
    pub era: Era,
    pub file: EraFile,
    pub skin: Skin,
    pub config: Config,
}

impl Look {
    fn load() -> Result<Self, String> {
        let (era, config) = (Era::current(), Config::load());
        Ok(Self {
            era,
            file: era.load()?,
            skin: Skin::for_user(era, &config)?,
            config,
        })
    }

    pub fn font_size(&self) -> f32 {
        self.config.look.font_size.unwrap_or(self.file.font.size)
    }

    /// The font, written the way Pango wants it.
    pub fn font_name(&self) -> String {
        let family = match self.config.look.font.as_str() {
            "" => &self.file.font.family,
            chosen => chosen,
        };
        format!("{family} {}", self.font_size())
    }

    pub fn icon_size(&self) -> i32 {
        if self.config.access.large_icons {
            48
        } else {
            32
        }
    }
}

type Callback = Rc<dyn Fn(&Look)>;

struct Shared {
    look: Rc<Look>,
    provider: gtk4::CssProvider,
    callbacks: Vec<(u32, Callback)>,
    next: u32,
    _watcher: Option<notify::RecommendedWatcher>,
}

thread_local! {
    static SHARED: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

/// The look right now.
pub fn current() -> Rc<Look> {
    SHARED.with_borrow(|shared| {
        let shared = shared
            .as_ref()
            .expect("tp_ui::start runs before anything else");
        shared.look.clone()
    })
}

/// Calls the function now and every time the look changes. It stops when the widget dies,
/// so nothing leaks.
pub fn follow<W: glib::object::IsA<gtk4::Widget>>(
    widget: &W,
    change: impl Fn(&W, &Look) + 'static,
) {
    let weak = widget.downgrade();
    change(widget, &current());
    let id = SHARED.with_borrow_mut(|shared| {
        let shared = shared.as_mut()?;
        shared.next += 1;
        let callback: Callback = Rc::new(move |look| {
            if let Some(widget) = weak.upgrade() {
                change(&widget, look);
            }
        });
        shared.callbacks.push((shared.next, callback));
        Some(shared.next)
    });
    use glib::object::ObjectExt;
    widget.add_weak_ref_notify_local(move || {
        SHARED.with_borrow_mut(|shared| {
            if let Some(shared) = shared {
                shared.callbacks.retain(|(other, _)| Some(*other) != id);
            }
        });
    });
}

fn apply(look: &Look, provider: &gtk4::CssProvider) {
    let mut text = css::build(&look.skin.colors, Gtk::Four);
    text.push_str(&css::own_parts(&look.skin.colors));
    let label = &look.file.label;
    let plate = |color: &str| match color {
        "" => "transparent".to_owned(),
        color => color.to_owned(),
    };
    let desktop_text = look.config.desktop_text(label.desktop_text);
    text.push_str(&format!(
        ".object > label {{ color: {}; background-color: {}; }}
.object.selected > label {{ color: {}; background-color: {}; }}
.desktop .object > label {{ color: {}; }}
.desktop .object.shadow > label {{ color: {}; }}
.desktop .object.selected > label {{ color: {}; }}
",
        label.text,
        plate(&label.plate),
        label.selected_text,
        label.selected_plate,
        desktop_text,
        // Shadows get a slightly different color, so you can tell them apart.
        desktop_text.mix(look.skin.colors.active_title, 0.45),
        label.selected_text,
    ));
    provider.load_from_string(&text);
    if let Some(settings) = gtk4::Settings::default() {
        settings.set_gtk_theme_name(Some("Empty"));
        settings.set_gtk_icon_theme_name(Some(&look.file.icon_theme));
        settings.set_gtk_font_name(Some(&look.font_name()));
        settings.set_gtk_enable_animations(false);
        settings.set_gtk_xft_antialias(i32::from(look.file.font.antialias));
        settings.set_gtk_double_click_time(look.config.mouse.double_click_ms as i32);
        settings.set_gtk_primary_button_warps_slider(true);
    }
}

fn reload() {
    let look = match Look::load() {
        Ok(look) => Rc::new(look),
        Err(error) => {
            tracing::error!("keeping the old look: {error}");
            return;
        }
    };
    let callbacks = SHARED.with_borrow_mut(|shared| {
        let shared = shared.as_mut()?;
        apply(&look, &shared.provider);
        shared.look = look.clone();
        Some(shared.callbacks.clone())
    });
    // The callbacks run outside of the borrow, since they often ask for the look again.
    for (_, callback) in callbacks.into_iter().flatten() {
        callback(&look);
    }
}

fn watch() -> notify::Result<notify::RecommendedWatcher> {
    let (send, receive) = async_channel::bounded::<()>(1);
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let ours = event.is_ok_and(|event| {
            !matches!(event.kind, notify::EventKind::Access(_))
                && event.paths.iter().any(|path| {
                    path.file_name()
                        .is_some_and(|name| name == "era" || name == "config.toml")
                })
        });
        if ours {
            // If one is already waiting, that's enough.
            let _ = send.try_send(());
        }
    })?;
    for dir in [paths::runtime_dir(), paths::config_dir()] {
        if let Err(error) = std::fs::create_dir_all(&dir) {
            tracing::warn!("{}: {error}", dir.display());
        }
        watcher.watch(&dir, RecursiveMode::NonRecursive)?;
    }
    glib::spawn_future_local(async move {
        while receive.recv().await.is_ok() {
            // Give whoever is writing a moment to finish.
            glib::timeout_future(std::time::Duration::from_millis(30)).await;
            reload();
        }
    });
    Ok(watcher)
}

pub(crate) fn install() {
    let look = match Look::load() {
        Ok(look) => look,
        Err(error) => {
            eprintln!("Tuxplace isn't installed right: {error}");
            std::process::exit(1);
        }
    };
    let provider = gtk4::CssProvider::new();
    provider.connect_parsing_error(|_, section, error| {
        tracing::warn!("CSS problem at {}: {error}", section.to_str());
    });
    apply(&look, &provider);
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            // Above the user's own GTK settings, or those would mix with our look.
            gtk4::STYLE_PROVIDER_PRIORITY_USER + 1,
        );
        let icons = gtk4::IconTheme::for_display(&display);
        icons.add_search_path(paths::shared_dir().join("icons"));
    }
    let watcher = watch()
        .inspect_err(|error| tracing::warn!("the look won't update by itself: {error}"))
        .ok();
    SHARED.set(Some(Shared {
        look: Rc::new(look),
        provider,
        callbacks: Vec::new(),
        next: 0,
        _watcher: watcher,
    }));
}
