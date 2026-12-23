//! `wlr-foreign-toplevel-management`: lets other panels and docks see and control windows.

use std::collections::HashMap;

use smithay::output::Output;
use smithay::reexports::wayland_protocols_wlr::foreign_toplevel::v1::server::zwlr_foreign_toplevel_handle_v1::{
    self as handle, ZwlrForeignToplevelHandleV1,
};
use smithay::reexports::wayland_protocols_wlr::foreign_toplevel::v1::server::zwlr_foreign_toplevel_manager_v1::{
    self as manager, ZwlrForeignToplevelManagerV1,
};
use smithay::reexports::wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
};
use tp_common::bus::WindowInfo;

use crate::state::State;

pub struct ForeignToplevels {
    pub changed: bool,
    managers: Vec<ZwlrForeignToplevelManagerV1>,
    /// What everyone was told last time, and who was told.
    known: HashMap<u32, (WindowInfo, Vec<ZwlrForeignToplevelHandleV1>)>,
}

impl ForeignToplevels {
    pub fn new(dh: &DisplayHandle) -> Self {
        dh.create_global::<State, ZwlrForeignToplevelManagerV1, ()>(3, ());
        Self {
            changed: false,
            managers: Vec::new(),
            known: HashMap::new(),
        }
    }
}

fn states(info: &WindowInfo) -> Vec<u8> {
    [
        (info.maximized, handle::State::Maximized),
        (info.minimized, handle::State::Minimized),
        (info.active, handle::State::Activated),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .flat_map(|(_, state)| (state as u32).to_ne_bytes())
    .collect()
}

fn describe(handle: &ZwlrForeignToplevelHandleV1, info: &WindowInfo, old: Option<&WindowInfo>) {
    if old.is_none_or(|old| old.title != info.title) {
        handle.title(info.title.clone());
    }
    if old.is_none_or(|old| old.app_id != info.app_id) {
        handle.app_id(info.app_id.clone());
    }
    if old.is_none_or(|old| states(old) != states(info)) {
        handle.state(states(info));
    }
    handle.done();
}

fn introduce(
    dh: &DisplayHandle,
    manager: &ZwlrForeignToplevelManagerV1,
    info: &WindowInfo,
) -> Option<ZwlrForeignToplevelHandleV1> {
    let client = manager.client()?;
    let handle = client
        .create_resource::<ZwlrForeignToplevelHandleV1, u32, State>(dh, manager.version(), info.id)
        .ok()?;
    manager.toplevel(&handle);
    describe(&handle, info, None);
    Some(handle)
}

impl State {
    pub fn update_foreign_toplevels(&mut self, infos: &[WindowInfo]) {
        let foreign = &mut self.foreign;
        foreign.managers.retain(Resource::is_alive);
        foreign.known.retain(|id, (_, handles)| {
            let still_here = infos.iter().any(|info| info.id == *id);
            if !still_here {
                for handle in handles.iter() {
                    handle.closed();
                }
            }
            still_here
        });
        for info in infos {
            if let Some((old, handles)) = foreign.known.get_mut(&info.id) {
                handles.retain(Resource::is_alive);
                if old != info {
                    for handle in handles.iter() {
                        describe(handle, info, Some(old));
                    }
                    *old = info.clone();
                }
            } else {
                let handles = foreign
                    .managers
                    .iter()
                    .filter_map(|manager| introduce(&self.dh, manager, info))
                    .collect();
                foreign.known.insert(info.id, (info.clone(), handles));
            }
        }
    }
}

impl GlobalDispatch<ZwlrForeignToplevelManagerV1, ()> for State {
    fn bind(
        state: &mut Self,
        dh: &DisplayHandle,
        _: &Client,
        resource: New<ZwlrForeignToplevelManagerV1>,
        (): &(),
        data: &mut DataInit<'_, Self>,
    ) {
        let manager = data.init(resource, ());
        for (info, handles) in state.foreign.known.values_mut() {
            handles.extend(introduce(dh, &manager, info));
        }
        state.foreign.managers.push(manager);
    }
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        resource: &ZwlrForeignToplevelManagerV1,
        request: manager::Request,
        (): &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let manager::Request::Stop = request {
            resource.finished();
            state.foreign.managers.retain(|other| other != resource);
        }
    }
}

impl Dispatch<ZwlrForeignToplevelHandleV1, u32> for State {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &ZwlrForeignToplevelHandleV1,
        request: handle::Request,
        &id: &u32,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use handle::Request;
        match request {
            Request::SetMaximized => state.set_maximized(id, true),
            Request::UnsetMaximized => state.set_maximized(id, false),
            Request::SetMinimized => state.set_minimized(id, true),
            Request::UnsetMinimized | Request::Activate { .. } => state.activate(id),
            Request::Close => state.close_window(id),
            Request::SetFullscreen { output } => {
                let output = output.as_ref().and_then(Output::from_resource);
                state.set_fullscreen(id, output);
            }
            Request::UnsetFullscreen => state.unset_fullscreen(id),
            _ => {}
        }
    }
}
