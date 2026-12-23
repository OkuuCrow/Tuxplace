//! The Object Model daemon, which keeps track of every object. It puts the model on D-Bus
//! and watches folders for changes that other programs make.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use blocking::unblock;
use notify::event::{ModifyKind, RenameMode};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tp_common::bus::{ObjectInfo, OBJECT_MODEL};
use tp_common::paths;
use tp_om::{drives, system, Model};
use zbus::fdo;
use zbus::object_server::SignalEmitter;

const PATH: &str = "/org/tuxplace/ObjectModel";

/// Programs often change lots of files at once. Waiting a moment turns that into one signal.
const QUIET: Duration = Duration::from_millis(120);

struct Interface {
    model: Arc<Model>,
    watcher: Arc<Mutex<Watch>>,
}

struct Watch {
    watcher: RecommendedWatcher,
    folders: BTreeSet<PathBuf>,
}

impl Watch {
    fn add(&mut self, folder: PathBuf) {
        // A folder that got deleted and made again needs a new watch, so I don't skip the
        // ones I already know. Adding one twice is harmless.
        match self.watcher.watch(&folder, RecursiveMode::NonRecursive) {
            Ok(()) => {
                self.folders.insert(folder);
            }
            Err(error) => tracing::warn!("can't watch {}: {error}", folder.display()),
        }
    }
}

impl Interface {
    /// Runs something slow away from the bus, then tells everyone what changed.
    async fn run<T: Send + 'static>(
        &self,
        emitter: &SignalEmitter<'_>,
        job: impl FnOnce(&Model) -> tp_om::Result<T> + Send + 'static,
    ) -> fdo::Result<T> {
        let model = self.model.clone();
        let (result, touched) = unblock(move || (job(&model), model.take_touched())).await;
        for folder in touched {
            Self::changed(emitter, folder).await?;
        }
        result.map_err(fdo::Error::Failed)
    }
}

#[zbus::interface(name = "org.tuxplace.ObjectModel")]
impl Interface {
    async fn list(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        folder: String,
    ) -> fdo::Result<Vec<ObjectInfo>> {
        let watcher = self.watcher.clone();
        self.run(&emitter, move |model| {
            if let Some(path) = model.real_folder(&folder) {
                watcher.lock().unwrap_or_else(|e| e.into_inner()).add(path);
            }
            model.list(&folder)
        })
        .await
    }

    async fn get(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        id: String,
    ) -> fdo::Result<ObjectInfo> {
        self.run(&emitter, move |model| model.get(&id)).await
    }

    async fn menu(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        id: String,
    ) -> fdo::Result<Vec<(String, String)>> {
        self.run(&emitter, move |model| model.menu(&id)).await
    }

    async fn pages(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        id: String,
    ) -> fdo::Result<Vec<String>> {
        self.run(&emitter, move |model| model.pages(&id)).await
    }

    async fn settings(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        id: String,
    ) -> fdo::Result<String> {
        self.run(&emitter, move |model| model.settings(&id)).await
    }

    async fn set_setting(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        id: String,
        key: String,
        value: String,
    ) -> fdo::Result<()> {
        self.run(&emitter, move |model| model.set_setting(&id, &key, &value))
            .await
    }

    async fn set_position(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        id: String,
        x: i32,
        y: i32,
    ) -> fdo::Result<()> {
        self.run(&emitter, move |model| model.set_position(&id, x, y))
            .await
    }

    async fn create(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        template: String,
        folder: String,
        x: i32,
        y: i32,
    ) -> fdo::Result<String> {
        self.run(&emitter, move |model| {
            model.create(&template, &folder, x, y)
        })
        .await
    }

    async fn make_template(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        id: String,
    ) -> fdo::Result<String> {
        self.run(&emitter, move |model| model.make_template(&id))
            .await
    }

    async fn rename(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        id: String,
        title: String,
    ) -> fdo::Result<String> {
        self.run(&emitter, move |model| model.rename(&id, &title))
            .await
    }

    #[allow(clippy::too_many_arguments)] // The D-Bus method just has this many.
    async fn drop_on(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        sources: Vec<String>,
        target: String,
        action: String,
        x: i32,
        y: i32,
    ) -> fdo::Result<Vec<String>> {
        self.run(&emitter, move |model| {
            model.drop_on(&sources, &target, &action, x, y)
        })
        .await
    }

    async fn shred(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        ids: Vec<String>,
    ) -> fdo::Result<u32> {
        self.run(&emitter, move |model| model.shred(&ids)).await
    }

    async fn restore(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        token: u32,
    ) -> fdo::Result<Vec<String>> {
        self.run(&emitter, move |model| model.restore(token)).await
    }

    async fn undo(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<Vec<String>> {
        self.run(&emitter, Model::undo).await
    }

    async fn delete_forever(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        ids: Vec<String>,
    ) -> fdo::Result<()> {
        self.run(&emitter, move |model| model.delete_forever(&ids))
            .await
    }

    async fn empty_shredder(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        self.run(&emitter, Model::empty_shredder).await
    }

    async fn act(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        id: String,
        action: String,
    ) -> fdo::Result<String> {
        self.run(&emitter, move |model| model.act(&id, &action))
            .await
    }

    async fn find(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
        folder: String,
        text: String,
    ) -> fdo::Result<Vec<ObjectInfo>> {
        self.run(&emitter, move |model| model.find(&folder, &text))
            .await
    }

    #[zbus(signal)]
    async fn changed(emitter: &SignalEmitter<'_>, folder: String) -> zbus::Result<()>;
}

/// Works out which folders an event is about.
fn changed_folders(model: &Model, event: &notify::Event, folders: &mut BTreeSet<String>) {
    match event.kind {
        // Reading a file isn't a change, and neither is saving where an icon sits.
        EventKind::Access(_) | EventKind::Modify(ModifyKind::Metadata(_)) => return,
        EventKind::Modify(ModifyKind::Name(RenameMode::Both)) => {
            if let [from, to] = event.paths.as_slice() {
                model.noticed_move(from, to);
            }
        }
        _ => {}
    }
    for parent in event.paths.iter().filter_map(|path| path.parent()) {
        folders.insert(system::canonical(&parent.to_string_lossy()));
    }
    folders.extend(model.take_touched());
}

fn start() -> Result<(), Box<dyn std::error::Error>> {
    let model = Arc::new(Model::new());
    let (send, events) = mpsc::channel();
    let watcher = notify::recommended_watcher(move |event| {
        // This only fails when we're shutting down.
        let _ = send.send(event);
    })?;
    let mut watch = Watch {
        watcher,
        folders: BTreeSet::new(),
    };
    watch.add(paths::desktop_dir());
    let connection = zbus::blocking::connection::Builder::session()?
        .serve_at(
            PATH,
            Interface {
                model: model.clone(),
                watcher: Arc::new(Mutex::new(watch)),
            },
        )?
        .name(OBJECT_MODEL)?
        .build()?;
    let messages = zbus::blocking::MessageIterator::from(&connection);
    thread::spawn(move || {
        // This only ends when the bus is gone, and without it nobody can reach us.
        messages.for_each(drop);
        std::process::exit(0);
    });
    let emitter = SignalEmitter::new(connection.inner(), PATH)?.into_owned();
    let drive_emitter = emitter.clone();
    thread::spawn(move || {
        let watched = drives::watch(|| {
            let folder = system::DRIVES.to_owned();
            let _ = zbus::block_on(Interface::changed(&drive_emitter, folder));
        });
        if let Err(error) = watched {
            tracing::info!("not watching for drives: {error}");
        }
    });

    let mut folders = BTreeSet::new();
    loop {
        // With nothing to send there's no reason to wake up.
        let event = if folders.is_empty() {
            events.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            events.recv_timeout(QUIET)
        };
        match event {
            Ok(Ok(event)) => changed_folders(&model, &event, &mut folders),
            Ok(Err(error)) => tracing::warn!("the file watcher had a problem: {error}"),
            Err(RecvTimeoutError::Timeout) => {
                for folder in std::mem::take(&mut folders) {
                    zbus::block_on(Interface::changed(&emitter, folder))?;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

fn main() -> ExitCode {
    tp_common::start_logging();
    let first = std::env::args().nth(1);
    match first.as_deref() {
        None => {}
        Some("--version") => {
            println!("tp-om {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Some(_) => {
            println!("tp-om keeps track of every object on the desktop.\ntp-session starts it, so you don't have to.\n\nOptions: --version, --help");
            return if first.as_deref() == Some("--help") {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
    }
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("tp-om: {error}");
            ExitCode::FAILURE
        }
    }
}
