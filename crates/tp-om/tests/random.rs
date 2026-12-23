//! Does lots of random things to objects and checks that nothing ever gets lost.
//!
//! It only touches files that it made itself, in its own temporary folder. Every run uses
//! the same "random" numbers, so a failure is easy to repeat. Set `TUXPLACE_SEED` to try
//! others.

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use tp_om::Model;

/// A tiny random number generator (xorshift). It doesn't need to be a good one.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }

    fn pick<'a, T>(&mut self, list: &'a [T]) -> &'a T {
        &list[self.roll(list.len())]
    }
}

/// Everything below a folder. Links don't get followed.
fn walk(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.file_name().is_some_and(|name| name == ".tuxplace") {
            continue;
        }
        found.push(path.clone());
        if entry.file_type().unwrap().is_dir() {
            walk(&path, found);
        }
    }
}

struct World {
    top: PathBuf,
    /// The part that the test plays in.
    yard: PathBuf,
    model: Model,
    dice: Dice,
    made: usize,
}

impl World {
    fn new() -> Self {
        let top = env::temp_dir().join(format!("tuxplace-random-{}", std::process::id()));
        let yard = top.join("yard");
        // This fails if the folder is already there, and then it isn't mine.
        fs::create_dir(&top).unwrap();
        fs::create_dir(&yard).unwrap();
        for (name, place) in [
            ("HOME", "home"),
            ("XDG_DATA_HOME", "home/data"),
            ("XDG_CONFIG_HOME", "home/config"),
            ("XDG_RUNTIME_DIR", "run"),
        ] {
            let folder = top.join(place);
            fs::create_dir_all(&folder).unwrap();
            env::set_var(name, folder);
        }
        // Nothing in here may talk to real drives or printers.
        env::set_var("DBUS_SYSTEM_BUS_ADDRESS", "unix:path=/nowhere");
        let seed: u64 = env::var("TUXPLACE_SEED")
            .ok()
            .and_then(|text| text.parse().ok())
            .unwrap_or(4);
        Self {
            top,
            yard,
            model: Model::new(),
            dice: Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1),
            made: 0,
        }
    }

    fn things(&self) -> Vec<String> {
        let mut found = Vec::new();
        walk(&self.yard, &mut found);
        found.sort();
        found
            .iter()
            .map(|path| path.to_str().unwrap().to_owned())
            .collect()
    }

    /// What's in every real file, including the shredded ones.
    fn contents(&self) -> BTreeSet<String> {
        let mut found = Vec::new();
        walk(&self.yard, &mut found);
        walk(&self.top.join("home/data/Trash/files"), &mut found);
        found
            .iter()
            .filter(|path| fs::symlink_metadata(path).unwrap().is_file())
            .map(|path| fs::read_to_string(path).unwrap())
            .collect()
    }

    fn make(&mut self, folder: &str) -> String {
        self.made += 1;
        let place = Path::new(folder);
        if self.dice.roll(3) == 0 {
            let path = place.join(format!("folder {}", self.made));
            fs::create_dir(&path).unwrap();
            format!("mkdir {}", path.display())
        } else {
            let path = place.join(format!("file {}.txt", self.made));
            fs::write(&path, format!("text {}", self.made)).unwrap();
            format!("write {}", path.display())
        }
    }

    /// Does one random thing and says what it was.
    fn step(&mut self) -> String {
        let things = self.things();
        let mut folders: Vec<String> = things
            .iter()
            .filter(|path| fs::symlink_metadata(path).unwrap().is_dir())
            .cloned()
            .collect();
        folders.push(self.yard.to_str().unwrap().to_owned());
        let folder = self.dice.pick(&folders).clone();
        let room = things.len() < 60;
        let choice = self.dice.roll(20);
        if things.is_empty() || (choice < 6 && room) {
            return self.make(&folder);
        }
        let thing = self.dice.pick(&things).clone();
        let (x, y) = (self.dice.roll(500) as i32, self.dice.roll(500) as i32);
        let action = match choice {
            10 | 11 if room => "copy",
            12 | 13 => "shadow",
            _ => "move",
        };
        let (what, result) = match choice {
            14 => {
                self.made += 1;
                let name = format!("renamed {}", self.made);
                let result = self.model.rename(&thing, &name).map(|_| ());
                (format!("rename {thing} -> {name}"), result)
            }
            15 | 16 => {
                let result = self.model.shred(std::slice::from_ref(&thing)).map(|_| ());
                (format!("shred {thing}"), result)
            }
            17..=19 => ("undo".into(), self.model.undo().map(|_| ())),
            _ => {
                let result = self
                    .model
                    .drop_on(std::slice::from_ref(&thing), &folder, action, x, y)
                    .map(|_| ());
                (format!("{action} {thing} -> {folder}"), result)
            }
        };
        match result {
            Ok(()) => what,
            Err(error) => format!("{what} (refused: {error})"),
        }
    }

    /// If the object model knows where the original is, the link has to lead there.
    fn check_shadows(&self, log: &[String]) {
        for thing in self.things() {
            let path = Path::new(&thing);
            if !fs::symlink_metadata(path).unwrap().is_symlink() {
                continue;
            }
            let info = self.model.get(&thing).unwrap();
            assert!(info.is_shadow, "{thing} forgot that it's a shadow");
            assert!(
                info.target.is_empty() || !Path::new(&info.target).exists() || path.exists(),
                "{thing} should lead to {}\n{}",
                info.target,
                log.join("\n")
            );
        }
    }
}

impl Drop for World {
    fn drop(&mut self) {
        // `new` made this folder, and it has this test's process number in its name.
        let _ = fs::remove_dir_all(&self.top);
    }
}

#[test]
fn nothing_gets_lost() {
    let mut world = World::new();
    let mut log: Vec<String> = Vec::new();
    let mut worked = 0;
    let mut before = world.contents();
    for _ in 0..500 {
        let what = world.step();
        worked += usize::from(!what.contains("(refused"));
        log.push(what);
        if log.len() > 30 {
            log.remove(0);
        }
        let after = world.contents();
        let lost: Vec<_> = before.difference(&after).collect();
        assert!(lost.is_empty(), "lost {lost:?} after:\n{}", log.join("\n"));
        before = after;
        world.check_shadows(&log);
    }
    assert!(worked > 230, "only {worked} steps did something");
    strange_questions(&mut world);
}

/// Other programs can send anything over D-Bus. The object model may say no, but it must
/// not crash. This only asks questions. Strange names never go to anything that changes or
/// removes files, because a random name could belong to a real one.
fn strange_questions(world: &mut World) {
    let pieces = [
        "",
        "/",
        "..",
        "tp:",
        "tp:desktop",
        "tp:setting/",
        "tp:nope",
        "app:",
        "app:../../x",
        "win:",
        "win:-1",
        "win:99999999999999999999",
        "\0",
        "\n",
        "%s",
        "a",
        ".tuxplace",
        "=",
        "[",
        "\"",
        "\u{202e}",
        "ä",
        "-rf",
    ];
    for round in 0..4000 {
        let mut text = String::new();
        for _ in 0..world.dice.roll(5) {
            text.push_str(world.dice.pick::<&str>(&pieces));
        }
        if world.dice.roll(200) == 0 {
            text = text.repeat(2000);
        }
        let model = &world.model;
        match round % 5 {
            0 => drop(model.get(&text)),
            1 => drop(model.list(&text)),
            2 => drop(model.menu(&text)),
            3 => drop(model.pages(&text)),
            _ => drop(model.settings(&text)),
        }
    }
}
