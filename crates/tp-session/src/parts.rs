//! The programs that make up the desktop, and what to do when one of them stops.

use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::{kill_process, Pid, Signal};
use tp_common::spawn;

use crate::Event;

/// A part that crashes this often in a minute has a real problem, and starting it again
/// and again would only heat up the room.
const MOST_CRASHES: usize = 5;

struct Running {
    pid: Pid,
    start: u64,
}

pub struct Parts {
    events: Sender<Event>,
    running: HashMap<&'static str, Running>,
    crashes: HashMap<&'static str, Vec<Instant>>,
    starts: u64,
}

/// Panels come from the era file, but only the ones we know may run.
pub fn panel(name: &str) -> &'static str {
    match name {
        "tp-pad" => "tp-pad",
        _ => "tp-center",
    }
}

impl Parts {
    pub fn new(events: Sender<Event>) -> Self {
        Self {
            events,
            running: HashMap::new(),
            crashes: HashMap::new(),
            starts: 0,
        }
    }

    pub fn start(&mut self, name: &'static str, args: &[String]) -> Result<(), String> {
        if self.running.contains_key(name) {
            return Ok(());
        }
        let mut child = spawn::own_program(name)
            .args(args)
            .env(tp_common::PARENT, std::process::id().to_string())
            .spawn()
            .map_err(|e| format!("{name}: {e}"))?;
        self.starts += 1;
        let start = self.starts;
        self.running.insert(
            name,
            Running {
                pid: Pid::from_child(&child),
                start,
            },
        );
        let events = self.events.clone();
        thread::spawn(move || {
            let result = child.wait();
            tracing::info!("{name} ended: {result:?}");
            // This only fails when we're already on the way out.
            let code = result.ok().and_then(|status| status.code());
            let _ = events.send(Event::Ended(name, start, code));
        });
        Ok(())
    }

    pub fn start_or_log(&mut self, name: &'static str) {
        if let Err(error) = self.start(name, &[]) {
            tracing::error!("{error}");
        }
    }

    /// A part ended by itself, so it probably crashed.
    pub fn ended(&mut self, name: &'static str, start: u64, code: Option<i32>) {
        if self
            .running
            .get(name)
            .is_none_or(|part| part.start != start)
        {
            return;
        }
        self.running.remove(name);
        // Unlocking ends the lock screen, and 2 means it never locked in the first place.
        // Anything else is a crash. The screen is still locked then, so it has to come back.
        if name == "tp-lock" && matches!(code, Some(0 | 2)) {
            return;
        }
        let crashes = self.crashes.entry(name).or_default();
        crashes.retain(|time| time.elapsed() < Duration::from_secs(60));
        crashes.push(Instant::now());
        // Giving up on the lock screen would lock people out, so it gets endless tries.
        if crashes.len() > MOST_CRASHES && name != "tp-lock" {
            tracing::error!("{name} keeps crashing, so I'm leaving it off");
            return;
        }
        let wait = Duration::from_millis(150 * crashes.len().min(20) as u64);
        let events = self.events.clone();
        thread::spawn(move || {
            thread::sleep(wait);
            let _ = events.send(Event::Restart(name));
        });
    }

    pub fn stop(&mut self, name: &str) {
        if let Some(part) = self.running.remove(name) {
            if let Err(error) = kill_process(part.pid, Signal::TERM) {
                tracing::debug!("{name} was already gone: {error}");
            }
        }
    }

    pub fn stop_all(&mut self) {
        let names: Vec<&str> = self.running.keys().copied().collect();
        for name in names.into_iter().filter(|name| *name != "tp-wm") {
            self.stop(name);
        }
        // The compositor goes last, or everything else would complain about losing it.
        thread::sleep(Duration::from_millis(100));
        self.stop("tp-wm");
    }
}
