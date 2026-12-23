//! Straight on the graphics card, without any other desktop. libseat gives us the
//! devices, udev says when a screen gets plugged in, and libinput reads the input.

use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::Path;
use std::time::{Duration, Instant};

use smithay::backend::allocator::dmabuf::Dmabuf;
use smithay::backend::allocator::gbm::{GbmAllocator, GbmBufferFlags, GbmDevice};
use smithay::backend::allocator::Fourcc;
use smithay::backend::drm::compositor::FrameFlags;
use smithay::backend::drm::exporter::gbm::GbmFramebufferExporter;
use smithay::backend::drm::output::{DrmOutput, DrmOutputManager, DrmOutputRenderElements};
use smithay::backend::drm::{DrmDevice, DrmDeviceFd, DrmEvent, DrmNode, NodeType};
use smithay::backend::egl::{EGLContext, EGLDisplay};
use smithay::backend::input::InputEvent;
use smithay::backend::libinput::{LibinputInputBackend, LibinputSessionInterface};
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::backend::renderer::{ImportDma, ImportMemWl};
use smithay::backend::session::libseat::LibSeatSession;
use smithay::backend::session::{Event as SessionEvent, Session};
use smithay::backend::udev::{all_gpus, primary_gpu, UdevBackend, UdevEvent};
use smithay::input::keyboard::LedState;
use smithay::output::{Mode, Output, OutputModeSource, PhysicalProperties, Scale};
use smithay::reexports::calloop::RegistrationToken;
use smithay::reexports::drm::control::{
    connector, crtc, Device as _, Mode as DrmMode, ModeTypeFlags,
};
use smithay::reexports::drm::Device as _;
use smithay::reexports::input::{self, Libinput};
use smithay::reexports::rustix::fs::OFlags;
use smithay::utils::DeviceFd;
use smithay::wayland::dmabuf::{DmabufFeedbackBuilder, DmabufState};
use tp_common::config::{Mouse, OutputSetup};

use super::{default_scale, pick_mode, Backend, Drawn};
use crate::render::{Piece, BACKGROUND};
use crate::state::State;

type Allocator = GbmAllocator<DrmDeviceFd>;
type Exporter = GbmFramebufferExporter<DrmDeviceFd>;
type Manager = DrmOutputManager<Allocator, Exporter, (), DrmDeviceFd>;
type Pieces = DrmOutputRenderElements<GlesRenderer, Piece<GlesRenderer>>;

/// One plug on the graphics card with a screen in it.
struct Plug {
    connector: connector::Handle,
    crtc: crtc::Handle,
    output: Output,
    surface: DrmOutput<Allocator, Exporter, (), DrmDeviceFd>,
}

struct Card {
    manager: Manager,
    plugs: Vec<Plug>,
    token: RegistrationToken,
}

pub struct Kms {
    session: LibSeatSession,
    renderer: GlesRenderer,
    allocator: Allocator,
    /// The one that does all the drawing.
    main: DrmNode,
    cards: HashMap<DrmNode, Card>,
    input_devices: Vec<input::Device>,
    active: bool,
}

pub fn seat_name() -> String {
    std::env::var("XDG_SEAT").unwrap_or_else(|_| "seat0".into())
}

impl Kms {
    pub fn import_dmabuf(&mut self, dmabuf: &Dmabuf) -> bool {
        self.renderer.import_dmabuf(dmabuf, None).is_ok()
    }

    pub fn set_leds(&mut self, leds: LedState) {
        for device in &mut self.input_devices {
            device.led_update(leds.into());
        }
    }

    pub fn apply_mouse(&mut self, mouse: &Mouse) {
        for device in &mut self.input_devices {
            set_up_device(device, mouse);
        }
    }

    pub fn switch_console(&mut self, number: i32) {
        if let Err(error) = self.session.change_vt(number) {
            tracing::warn!("couldn't switch to console {number}: {error}");
        }
    }

    pub fn set_power(&mut self, on: bool) {
        if on {
            return; // Drawing the next picture turns the screen back on.
        }
        for card in self.cards.values() {
            for plug in &card.plugs {
                let result = plug
                    .surface
                    .with_compositor(|compositor| compositor.clear());
                if let Err(error) = result {
                    tracing::warn!("couldn't turn off a screen: {error}");
                }
            }
        }
    }

    pub fn draw(&mut self, state: &mut State, index: usize) -> Result<Drawn, Box<dyn Error>> {
        if !self.active {
            return Ok(Drawn::WaitForTimer);
        }
        let output = state.screens[index].output.clone();
        let source = OutputModeSource::Static {
            size: state.screens[index].real_size,
            scale: output.current_scale().fractional_scale().into(),
            transform: output.current_transform(),
        };
        let pieces = state.pieces(&mut self.renderer, index);
        state.service_captures::<_, GlesTexture>(&mut self.renderer, index);
        let Some(plug) = self
            .cards
            .values_mut()
            .flat_map(|card| &mut card.plugs)
            .find(|plug| plug.output == output)
        else {
            return Ok(Drawn::WaitForTimer);
        };
        plug.surface
            .with_compositor(|compositor| compositor.set_output_mode_source(source));
        let frame = plug
            .surface
            .render_frame(&mut self.renderer, &pieces, BACKGROUND, FrameFlags::DEFAULT)
            .map_err(|e| e.to_string())?;
        if frame.is_empty {
            return Ok(Drawn::WaitForTimer);
        }
        plug.surface.queue_frame(()).map_err(|e| e.to_string())?;
        Ok(Drawn::WaitForScreen)
    }
}

fn set_up_device(device: &mut input::Device, mouse: &Mouse) {
    let _ = device.config_accel_set_speed(mouse.speed.clamp(-1.0, 1.0));
    if device.config_left_handed_is_available() {
        let _ = device.config_left_handed_set(mouse.left_handed);
    }
    if device.config_scroll_has_natural_scroll() {
        let _ = device.config_scroll_set_natural_scroll_enabled(mouse.natural_scroll);
    }
    if device.config_tap_finger_count() > 0 {
        let _ = device.config_tap_set_enabled(mouse.tap_to_click);
    }
}

pub fn start(state: &mut State) -> Result<(), Box<dyn Error>> {
    let (mut session, notifier) = LibSeatSession::new()
        .map_err(|e| format!("couldn't get a seat (is seatd or logind running?): {e}"))?;
    let seat = session.seat();
    let path = match std::env::var_os("TUXPLACE_DRM_DEVICE") {
        Some(path) => path.into(),
        None => primary_gpu(&seat)?
            .or_else(|| all_gpus(&seat).ok()?.into_iter().next())
            .ok_or("there is no graphics card")?,
    };
    let main = DrmNode::from_path(&path)?;
    let main = main
        .node_with_type(NodeType::Primary)
        .and_then(Result::ok)
        .unwrap_or(main);

    let udev = UdevBackend::new(&seat)?;
    let device = open_card(wait_for_card(&mut session, &path)?)?;
    let gbm = GbmDevice::new(device.1.clone())?;
    // Safety: the gbm device stays alive for as long as the display, because the display
    // keeps its own copy. Nobody else makes this context current.
    #[allow(unsafe_code)]
    let (display, renderer) = unsafe {
        let display = EGLDisplay::new(gbm.clone())?;
        let context = EGLContext::new(&display)?;
        (display, GlesRenderer::new(context)?)
    };
    let render_node = smithay::backend::egl::EGLDevice::device_for_display(&display)
        .and_then(|device| device.try_get_render_node())
        .ok()
        .flatten()
        .unwrap_or(main);
    let allocator = GbmAllocator::new(
        gbm.clone(),
        GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
    );

    state.shm_state.update_formats(renderer.shm_formats());
    let mut dmabuf = DmabufState::new();
    let feedback =
        DmabufFeedbackBuilder::new(render_node.dev_id(), renderer.dmabuf_formats()).build()?;
    let global = dmabuf.create_global_with_default_feedback::<State>(&state.dh, &feedback);
    state.dmabuf = Some((dmabuf, global));

    let mut libinput =
        Libinput::new_with_udev::<LibinputSessionInterface<LibSeatSession>>(session.clone().into());
    libinput
        .udev_assign_seat(&seat)
        .map_err(|()| "libinput didn't accept the seat")?;
    state.backend = Backend::Kms(Box::new(Kms {
        session,
        renderer,
        allocator,
        main,
        cards: HashMap::new(),
        input_devices: Vec::new(),
        active: true,
    }));

    add_card(state, main, device, gbm)?;
    for (id, path) in udev.device_list() {
        let node = DrmNode::from_dev_id(id)?;
        if node != main {
            if let Err(error) = open_and_add_card(state, node, path) {
                tracing::warn!("skipping {}: {error}", path.display());
            }
        }
    }

    let source = LibinputInputBackend::new(libinput.clone());
    state.handle.insert_source(source, |mut event, (), state| {
        match &mut event {
            InputEvent::DeviceAdded { device } => {
                set_up_device(device, &state.config.mouse);
                if device.has_capability(input::DeviceCapability::Touch)
                    && state.seat.get_touch().is_none()
                {
                    state.seat.add_touch();
                }
                if let Backend::Kms(kms) = &mut state.backend {
                    kms.input_devices.push(device.clone());
                }
            }
            InputEvent::DeviceRemoved { device } => {
                if let Backend::Kms(kms) = &mut state.backend {
                    kms.input_devices.retain(|other| other != device);
                }
            }
            _ => {}
        }
        state.handle_input(event);
    })?;
    state
        .handle
        .insert_source(notifier, move |event, (), state| match event {
            SessionEvent::PauseSession => {
                libinput.suspend();
                if let Backend::Kms(kms) = &mut state.backend {
                    kms.active = false;
                    for card in kms.cards.values_mut() {
                        card.manager.pause();
                    }
                }
            }
            SessionEvent::ActivateSession => {
                if libinput.resume().is_err() {
                    tracing::error!("the mouse and keyboard didn't come back");
                }
                if let Backend::Kms(kms) = &mut state.backend {
                    kms.active = true;
                    for card in kms.cards.values_mut() {
                        if let Err(error) = card.manager.activate(false) {
                            tracing::error!("a graphics card didn't come back: {error}");
                        }
                    }
                }
                for screen in &mut state.screens {
                    screen.waiting = false;
                    screen.dirty = true;
                }
            }
        })?;
    state
        .handle
        .insert_source(udev, |event, (), state| match event {
            UdevEvent::Added { device_id, path } => {
                if let Ok(node) = DrmNode::from_dev_id(device_id) {
                    if let Err(error) = open_and_add_card(state, node, &path) {
                        tracing::warn!("skipping {}: {error}", path.display());
                    }
                }
            }
            UdevEvent::Changed { device_id } => {
                if let Ok(node) = DrmNode::from_dev_id(device_id) {
                    scan_plugs(state, node);
                }
            }
            UdevEvent::Removed { device_id } => {
                if let Ok(node) = DrmNode::from_dev_id(device_id) {
                    remove_card(state, node);
                }
            }
        })?;
    Ok(())
}

const OPEN_FLAGS: OFlags = OFlags::RDWR
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOCTTY)
    .union(OFlags::NONBLOCK);

type Opened = (
    DrmDevice,
    DrmDeviceFd,
    smithay::backend::drm::DrmDeviceNotifier,
);

fn open_card(fd: OwnedFd) -> Result<Opened, Box<dyn Error>> {
    let fd = DrmDeviceFd::new(DeviceFd::from(fd));
    let (device, notifier) = DrmDevice::new(fd.clone(), true)?;
    Ok((device, fd, notifier))
}

/// Only used to ask the graphics card one question.
struct OpenedCard<'a>(&'a OwnedFd);

impl AsFd for OpenedCard<'_> {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl smithay::reexports::drm::Device for OpenedCard<'_> {}

impl OpenedCard<'_> {
    /// Only one program at a time may change the picture, and only that one may approve
    /// others. So if the card lets us approve ourselves, it's ours.
    #[allow(deprecated)] // Tokens are old, but nothing else can answer this.
    fn is_ours(&self) -> bool {
        self.generate_auth_token()
            .and_then(|token| self.authenticate_auth_token(token))
            .is_ok()
    }
}

/// Login screens start us and then quit, so for a moment the card can still be theirs.
fn wait_for_card(session: &mut LibSeatSession, path: &Path) -> Result<OwnedFd, Box<dyn Error>> {
    let start = Instant::now();
    loop {
        let fd = session.open(path, OPEN_FLAGS)?;
        if OpenedCard(&fd).is_ours() {
            return Ok(fd);
        }
        if start.elapsed() > Duration::from_secs(5) {
            return Err("another program is still using the graphics card".into());
        }
        session.close(fd)?;
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn open_and_add_card(state: &mut State, node: DrmNode, path: &Path) -> Result<(), Box<dyn Error>> {
    let Backend::Kms(kms) = &mut state.backend else {
        return Ok(());
    };
    if kms.cards.contains_key(&node) {
        return Ok(());
    }
    let device = open_card(kms.session.open(path, OPEN_FLAGS)?)?;
    let gbm = GbmDevice::new(device.1.clone())?;
    add_card(state, node, device, gbm)
}

fn add_card(
    state: &mut State,
    node: DrmNode,
    (device, _, notifier): Opened,
    gbm: GbmDevice<DrmDeviceFd>,
) -> Result<(), Box<dyn Error>> {
    let token = state
        .handle
        .insert_source(notifier, move |event, _, state| match event {
            DrmEvent::VBlank(crtc) => picture_shown(state, node, crtc),
            DrmEvent::Error(error) => tracing::error!("graphics card error: {error}"),
        })?;
    let Backend::Kms(kms) = &mut state.backend else {
        return Ok(());
    };
    // Every card shows pictures that the main one drew.
    let exporter = GbmFramebufferExporter::new(gbm.clone(), kms.main.into());
    let formats = kms
        .renderer
        .egl_context()
        .dmabuf_render_formats()
        .iter()
        .filter(|format| {
            node == kms.main || format.modifier == smithay::backend::allocator::Modifier::Linear
        })
        .copied()
        .collect::<Vec<_>>();
    let manager = DrmOutputManager::new(
        device,
        kms.allocator.clone(),
        exporter,
        Some(gbm),
        [Fourcc::Abgr8888, Fourcc::Argb8888, Fourcc::Xrgb8888],
        formats,
    );
    kms.cards.insert(
        node,
        Card {
            manager,
            plugs: Vec::new(),
            token,
        },
    );
    scan_plugs(state, node);
    Ok(())
}

fn picture_shown(state: &mut State, node: DrmNode, crtc: crtc::Handle) {
    let Backend::Kms(kms) = &mut state.backend else {
        return;
    };
    let Some(plug) = kms
        .cards
        .get_mut(&node)
        .and_then(|card| card.plugs.iter_mut().find(|plug| plug.crtc == crtc))
    else {
        return;
    };
    if let Err(error) = plug.surface.frame_submitted() {
        tracing::warn!("a picture didn't make it to the screen: {error}");
    }
    let output = plug.output.clone();
    state.screen_ready(&output);
}

/// Finds a part of the graphics card that can drive a connector and isn't busy.
fn free_crtc(
    device: &DrmDevice,
    info: &connector::Info,
    taken: &[crtc::Handle],
) -> Option<crtc::Handle> {
    let resources = device.resource_handles().ok()?;
    let encoders = info
        .current_encoder()
        .into_iter()
        .chain(info.encoders().iter().copied());
    let mut choices = encoders.filter_map(|handle| device.get_encoder(handle).ok());
    choices.find_map(|encoder| {
        let current = encoder.crtc().filter(|crtc| !taken.contains(crtc));
        current.or_else(|| {
            resources
                .filter_crtcs(encoder.possible_crtcs())
                .into_iter()
                .find(|crtc| !taken.contains(crtc))
        })
    })
}

/// Starts screens over whose resolution changed or that got turned on or off.
pub fn settings_changed(state: &mut State, old: &BTreeMap<String, OutputSetup>) {
    let new = state.config.screen.outputs.clone();
    let key = |all: &BTreeMap<String, OutputSetup>, name: &str| {
        all.get(name)
            .map(|setup| (setup.off, setup.mode.clone()))
            .unwrap_or_default()
    };
    let changed = |name: &str| key(old, name) != key(&new, name);
    if !old.keys().chain(new.keys()).any(|name| changed(name)) {
        return;
    }
    let Backend::Kms(kms) = &mut state.backend else {
        return;
    };
    let nodes: Vec<DrmNode> = kms.cards.keys().copied().collect();
    let mut gone = Vec::new();
    for card in kms.cards.values_mut() {
        card.plugs.retain(|plug| {
            let stays = !changed(&plug.output.name());
            if !stays {
                gone.push(plug.output.clone());
            }
            stays
        });
    }
    for output in gone {
        state.remove_screen(&output);
    }
    for node in nodes {
        scan_plugs(state, node);
    }
}

/// Compares what's plugged in with what we know about.
fn scan_plugs(state: &mut State, node: DrmNode) {
    let outputs = state.config.screen.outputs.clone();
    let Backend::Kms(kms) = &mut state.backend else {
        return;
    };
    let Some(card) = kms.cards.get_mut(&node) else {
        return;
    };
    let device = card.manager.device();
    let Ok(resources) = device.resource_handles() else {
        return;
    };
    let infos: Vec<connector::Info> = resources
        .connectors()
        .iter()
        .filter_map(|&handle| device.get_connector(handle, true).ok())
        .filter(|info| info.state() == connector::State::Connected && !info.modes().is_empty())
        .collect();
    let mut gone = Vec::new();
    card.plugs.retain(|plug| {
        let here = infos.iter().any(|info| info.handle() == plug.connector);
        if !here {
            gone.push(plug.output.clone());
        }
        here
    });
    for output in gone {
        state.remove_screen(&output);
    }
    // Turning off every screen would leave people with no way to turn one on again.
    let name_of =
        |info: &connector::Info| format!("{}-{}", info.interface().as_str(), info.interface_id());
    let can_be_off = !state.screens.is_empty()
        || infos
            .iter()
            .any(|info| !outputs.get(&name_of(info)).is_some_and(|setup| setup.off));
    for info in infos {
        let name = name_of(&info);
        if outputs.get(&name).is_some_and(|setup| setup.off) && can_be_off {
            continue;
        }
        let wanted = outputs.get(&name).map_or("", |setup| setup.mode.as_str());
        if let Err(error) = add_plug(state, node, &info, name.clone(), wanted) {
            tracing::error!("couldn't use the screen on {name}: {error}");
        }
    }
    state.apply_screen_config();
}

fn add_plug(
    state: &mut State,
    node: DrmNode,
    info: &connector::Info,
    name: String,
    wanted: &str,
) -> Result<(), Box<dyn Error>> {
    let Backend::Kms(kms) = &mut state.backend else {
        return Ok(());
    };
    let Some(card) = kms.cards.get_mut(&node) else {
        return Ok(());
    };
    if card
        .plugs
        .iter()
        .any(|plug| plug.connector == info.handle())
    {
        return Ok(());
    }
    let taken: Vec<_> = card.plugs.iter().map(|plug| plug.crtc).collect();
    let crtc =
        free_crtc(card.manager.device(), info, &taken).ok_or("the card is out of outputs")?;
    let modes: Vec<Mode> = info.modes().iter().map(|&mode| Mode::from(mode)).collect();
    let preferred = info
        .modes()
        .iter()
        .find(|mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED))
        .unwrap_or(&info.modes()[0]);
    let drm_mode: DrmMode = pick_mode(wanted, &modes)
        .and_then(|mode| {
            info.modes()
                .iter()
                .find(|&&other| Mode::from(other) == mode)
        })
        .copied()
        .unwrap_or(*preferred);
    let mode = Mode::from(drm_mode);
    let source = OutputModeSource::Static {
        size: mode.size,
        scale: 1.0.into(),
        transform: smithay::utils::Transform::Normal,
    };
    let surface = card
        .manager
        .initialize_output::<_, Piece<GlesRenderer>>(
            crtc,
            drm_mode,
            &[info.handle()],
            source,
            None,
            &mut kms.renderer,
            &Pieces::default(),
        )
        .map_err(|e| e.to_string())?;
    let (w, h) = info.size().unwrap_or((0, 0));
    let millimeters = (w as i32, h as i32);
    let about = PhysicalProperties {
        size: millimeters.into(),
        subpixel: info.subpixel().into(),
        make: "Unknown".into(),
        model: name.clone(),
    };
    let output = state.add_screen(name, about, mode, &modes);
    let scale = Scale::Fractional(default_scale(mode, millimeters));
    output.change_current_state(None, None, Some(scale), None);
    if let Backend::Kms(kms) = &mut state.backend {
        if let Some(card) = kms.cards.get_mut(&node) {
            card.plugs.push(Plug {
                connector: info.handle(),
                crtc,
                output,
                surface,
            });
        }
    }
    Ok(())
}

fn remove_card(state: &mut State, node: DrmNode) {
    let Backend::Kms(kms) = &mut state.backend else {
        return;
    };
    let Some(card) = kms.cards.remove(&node) else {
        return;
    };
    state.handle.remove(card.token);
    for plug in &card.plugs {
        state.remove_screen(&plug.output);
    }
    drop(card);
    state.apply_screen_config();
}
