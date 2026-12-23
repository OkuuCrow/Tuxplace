//! `wlr-output-management`: lets tools like wlr-randr change screens.

use std::collections::BTreeMap;
use std::sync::Mutex;

use smithay::output::{Mode, Output};
use smithay::reexports::wayland_protocols_wlr::output_management::v1::server::{
    zwlr_output_configuration_head_v1::{self as config_head, ZwlrOutputConfigurationHeadV1},
    zwlr_output_configuration_v1::{self as configuration, ZwlrOutputConfigurationV1},
    zwlr_output_head_v1::{self as head, ZwlrOutputHeadV1},
    zwlr_output_manager_v1::{self as manager, ZwlrOutputManagerV1},
    zwlr_output_mode_v1::{self as mode, ZwlrOutputModeV1},
};
use smithay::reexports::wayland_server::protocol::wl_output::Transform as WlTransform;
use smithay::reexports::wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource, WEnum,
};
use tp_common::config::OutputSetup;
use tp_common::Config;

use crate::backend::transform_name;
use crate::state::State;

struct Watcher {
    manager: ZwlrOutputManagerV1,
    heads: Vec<(String, ZwlrOutputHeadV1)>,
}

pub struct OutputManagement {
    serial: u32,
    watchers: Vec<Watcher>,
}

impl OutputManagement {
    pub fn new(dh: &DisplayHandle) -> Self {
        dh.create_global::<State, ZwlrOutputManagerV1, ()>(4, ());
        Self {
            serial: 1,
            watchers: Vec::new(),
        }
    }
}

/// The changes someone is putting together. Nothing happens until they apply it.
#[derive(Default)]
pub struct Draft {
    serial: u32,
    heads: Mutex<BTreeMap<String, OutputSetup>>,
    used: Mutex<bool>,
}

fn mode_text(mode: Mode) -> String {
    format!(
        "{}x{}@{}",
        mode.size.w,
        mode.size.h,
        f64::from(mode.refresh) / 1000.0
    )
}

fn send_head(
    dh: &DisplayHandle,
    manager: &ZwlrOutputManagerV1,
    output: &Output,
) -> Option<ZwlrOutputHeadV1> {
    let client = manager.client()?;
    let version = manager.version();
    let head = client
        .create_resource::<ZwlrOutputHeadV1, String, State>(dh, version, output.name())
        .ok()?;
    manager.head(&head);
    let about = output.physical_properties();
    head.name(output.name());
    head.description(output.description());
    head.physical_size(about.size.w, about.size.h);
    if version >= 2 {
        head.make(about.make);
        head.model(about.model);
    }
    let current = output.current_mode();
    let mut modes = output.modes();
    if let Some(mode) = current.filter(|mode| !modes.contains(mode)) {
        modes.push(mode);
    }
    head.enabled(1);
    for info in modes {
        let Ok(mode) = client.create_resource::<ZwlrOutputModeV1, Mode, State>(dh, version, info)
        else {
            continue;
        };
        head.mode(&mode);
        mode.size(info.size.w, info.size.h);
        mode.refresh(info.refresh);
        if Some(info) == output.preferred_mode() {
            mode.preferred();
        }
        if Some(info) == current {
            head.current_mode(&mode);
        }
    }
    let place = output.current_location();
    head.position(place.x, place.y);
    head.transform(output.current_transform().into());
    head.scale(output.current_scale().fractional_scale());
    Some(head)
}

impl State {
    /// Tells every tool about the screens again. Screens rarely change, so starting over
    /// is simpler than sending only what's different.
    pub fn publish_outputs(&mut self) {
        self.output_management.serial += 1;
        let serial = self.output_management.serial;
        self.output_management
            .watchers
            .retain(|watcher| watcher.manager.is_alive());
        for watcher in &mut self.output_management.watchers {
            for (_, head) in watcher.heads.drain(..) {
                head.finished();
            }
            for screen in &self.screens {
                let head = send_head(&self.dh, &watcher.manager, &screen.output);
                watcher
                    .heads
                    .extend(head.map(|head| (screen.output.name(), head)));
            }
            watcher.manager.done(serial);
        }
    }
}

impl GlobalDispatch<ZwlrOutputManagerV1, ()> for State {
    fn bind(
        state: &mut Self,
        dh: &DisplayHandle,
        _: &Client,
        resource: New<ZwlrOutputManagerV1>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        let manager = data.init(resource, ());
        let heads = state
            .screens
            .iter()
            .filter_map(|screen| {
                let head = send_head(dh, &manager, &screen.output)?;
                Some((screen.output.name(), head))
            })
            .collect();
        manager.done(state.output_management.serial);
        state
            .output_management
            .watchers
            .push(Watcher { manager, heads });
    }
}

impl Dispatch<ZwlrOutputManagerV1, ()> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        resource: &ZwlrOutputManagerV1,
        request: manager::Request,
        (): &(),
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        match request {
            manager::Request::CreateConfiguration { id, serial } => {
                let draft = Draft {
                    serial,
                    ..Draft::default()
                };
                data.init(id, draft);
            }
            manager::Request::Stop => {
                resource.finished();
                state
                    .output_management
                    .watchers
                    .retain(|watcher| watcher.manager != *resource);
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwlrOutputHeadV1, String> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwlrOutputHeadV1,
        _: head::Request,
        _: &String,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<ZwlrOutputModeV1, Mode> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ZwlrOutputModeV1,
        _: mode::Request,
        _: &Mode,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
}

impl Dispatch<ZwlrOutputConfigurationV1, Draft> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        resource: &ZwlrOutputConfigurationV1,
        request: configuration::Request,
        draft: &Draft,
        _: &DisplayHandle,
        data: &mut DataInit<'_, Self>,
    ) {
        let known = |head: &ZwlrOutputHeadV1| head.data::<String>().cloned().unwrap_or_default();
        match request {
            configuration::Request::EnableHead { id, head } => {
                let name = known(&head);
                let setup = state
                    .config
                    .screen
                    .outputs
                    .get(&name)
                    .cloned()
                    .unwrap_or_default();
                let setup = OutputSetup {
                    off: false,
                    ..setup
                };
                draft.heads.lock().unwrap().insert(name.clone(), setup);
                data.init(id, (resource.clone(), name));
            }
            configuration::Request::DisableHead { head } => {
                let setup = OutputSetup {
                    off: true,
                    ..OutputSetup::default()
                };
                draft.heads.lock().unwrap().insert(known(&head), setup);
            }
            configuration::Request::Apply | configuration::Request::Test => {
                if std::mem::replace(&mut *draft.used.lock().unwrap(), true) {
                    resource.post_error(configuration::Error::AlreadyUsed, "already used");
                    return;
                }
                if draft.serial != state.output_management.serial {
                    resource.cancelled();
                    return;
                }
                let heads = draft.heads.lock().unwrap().clone();
                // Turning off every screen would leave no way to turn one back on.
                if heads.values().all(|setup| setup.off) {
                    resource.failed();
                    return;
                }
                if matches!(request, configuration::Request::Apply) {
                    state.config.screen.outputs.extend(heads.clone());
                    state.apply_screen_config();
                    let saved = Config::update(|config| config.screen.outputs.extend(heads));
                    if let Err(error) = saved {
                        tracing::warn!("couldn't save the screen settings: {error}");
                    }
                }
                resource.succeeded();
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwlrOutputConfigurationHeadV1, (ZwlrOutputConfigurationV1, String)> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        resource: &ZwlrOutputConfigurationHeadV1,
        request: config_head::Request,
        (parent, name): &(ZwlrOutputConfigurationV1, String),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let Some(draft) = parent.data::<Draft>() else {
            return;
        };
        let mut heads = draft.heads.lock().unwrap();
        let setup = heads.entry(name.clone()).or_default();
        match request {
            config_head::Request::SetMode { mode } => {
                if let Some(mode) = mode.data::<Mode>() {
                    setup.mode = mode_text(*mode);
                }
            }
            config_head::Request::SetCustomMode {
                width,
                height,
                refresh,
            } => {
                setup.mode = mode_text(Mode {
                    size: (width, height).into(),
                    refresh,
                });
            }
            config_head::Request::SetPosition { x, y } => setup.position = Some((x, y)),
            config_head::Request::SetTransform { transform } => {
                let transform = match transform {
                    WEnum::Value(transform) => transform,
                    WEnum::Unknown(_) => WlTransform::Normal,
                };
                setup.transform = transform_name(transform.into()).to_owned();
            }
            config_head::Request::SetScale { scale } => {
                if scale <= 0.0 {
                    resource.post_error(config_head::Error::InvalidScale, "scale must be above 0");
                    return;
                }
                setup.scale = Some(scale);
            }
            _ => {}
        }
    }
}
