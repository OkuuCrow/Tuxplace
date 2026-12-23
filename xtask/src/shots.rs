//! `cargo xtask screenshot-diff`: does the desktop still look the way it should?
//!
//! It starts the whole desktop without a screen, takes pictures of both eras and compares
//! them to the saved ones. Those saved pictures are called goldens. Fonts look a bit
//! different on every distro, so run this in the Debian container, like the goldens were.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use image::RgbImage;

use crate::{root, Result};

/// The clock, the free space and the processor change all the time, so they stay out.
const SETTINGS: &str = r#"first_run_done = true
[sound]
events = false
[center]
widgets = ["logo", "objects", "drawer", "windows", "pager"]
"#;

/// Colors may be this far apart (out of 255) before a pixel counts as different.
const TOLERANCE: i32 = 24;
/// How many pixels in a thousand may be different.
const ALLOWED: f64 = 4.0;

struct Scene {
    era: u8,
    retro: &'static str,
}

const SCENES: [Scene; 4] = [
    Scene { era: 3, retro: "" },
    Scene { era: 4, retro: "" },
    Scene {
        era: 3,
        retro: "640x480",
    },
    Scene {
        era: 4,
        retro: "640x480",
    },
];

/// A running desktop. It ends when this goes out of scope.
struct Desktop {
    child: Child,
    control: BufReader<UnixStream>,
    folder: PathBuf,
}

impl Desktop {
    fn start(scene: &Scene, programs: &Path) -> Result<Self> {
        let folder = root()
            .join("target/screenshots")
            .join(format!("run-{}", name(scene, "")));
        if folder.exists() {
            fs::remove_dir_all(&folder)?;
        }
        let (home, runtime) = (folder.join("home"), folder.join("run"));
        fs::create_dir_all(home.join("Desktop"))?;
        fs::create_dir_all(home.join(".config/tuxplace"))?;
        fs::create_dir_all(&runtime)?;
        let retro = format!("[screen]\nretro = \"{}\"\n", scene.retro);
        fs::write(
            home.join(".config/tuxplace/config.toml"),
            format!("{SETTINGS}{retro}"),
        )?;
        let socket = folder.join("control");
        let mut command = Command::new("dbus-run-session");
        command
            .arg("--")
            .arg(programs.join("tp-session"))
            .args(["--era", &scene.era.to_string(), "--"])
            .args(["--backend", "headless", "--size", "1024x768"])
            .env("HOME", &home)
            .env("XDG_RUNTIME_DIR", &runtime)
            .env("TUXPLACE_CONTROL", &socket)
            .env("TZ", "UTC")
            .env("LC_ALL", "C.UTF-8")
            .stdin(Stdio::null())
            .stdout(fs::File::create(folder.join("log"))?)
            .stderr(Stdio::from(fs::File::create(folder.join("errors"))?))
            // Its own group, so I can end every part of it at once.
            .process_group(0);
        for unwanted in [
            "WAYLAND_DISPLAY",
            "DISPLAY",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "DBUS_SESSION_BUS_ADDRESS",
        ] {
            command.env_remove(unwanted);
        }
        let mut child = command
            .spawn()
            .map_err(|e| format!("couldn't start dbus-run-session: {e}"))?;
        let start = Instant::now();
        let stream = loop {
            if let Ok(stream) = UnixStream::connect(&socket) {
                break stream;
            }
            if start.elapsed() > Duration::from_secs(20) || child.try_wait()?.is_some() {
                let _ = child.kill();
                return Err(format!("the desktop didn't start, see {}", folder.display()).into());
            }
            sleep(Duration::from_millis(50));
        };
        Ok(Self {
            child,
            control: BufReader::new(stream),
            folder,
        })
    }

    fn tell(&mut self, line: &str) -> Result<String> {
        writeln!(self.control.get_mut(), "{line}")?;
        let mut answer = String::new();
        self.control.read_line(&mut answer)?;
        if answer.starts_with("error") {
            return Err(format!("{line}: {}", answer.trim()).into());
        }
        Ok(answer.trim().to_owned())
    }

    fn picture(&mut self) -> Result<RgbImage> {
        let file = self.folder.join("shot.png");
        self.tell(&format!("shot {}", file.display()))?;
        Ok(image::open(&file)?.to_rgb8())
    }

    /// Takes pictures until nothing moves anymore.
    fn settled(&mut self) -> Result<RgbImage> {
        let start = Instant::now();
        let mut last = self.picture()?;
        let mut calm = 0;
        while calm < 3 {
            if start.elapsed() > Duration::from_secs(20) {
                return Err("the screen never stopped changing".into());
            }
            sleep(Duration::from_millis(400));
            let next = self.picture()?;
            calm = if next == last { calm + 1 } else { 0 };
            last = next;
        }
        Ok(last)
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let group = format!("-{}", self.child.id());
        let _ = Command::new("kill").args(["-TERM", "--", &group]).status();
        sleep(Duration::from_millis(500));
        let _ = Command::new("kill")
            .args(["-KILL", "--", &group])
            .stderr(Stdio::null())
            .status();
        let _ = self.child.wait();
    }
}

fn name(scene: &Scene, what: &str) -> String {
    let size = if scene.retro.is_empty() {
        "1024x768"
    } else {
        scene.retro
    };
    format!("era{}-{size}{what}", scene.era)
}

/// Mixes each pixel with its neighbors. Eyes do the same, so a letter that moved by half a
/// pixel shouldn't count as a difference.
fn blurred(picture: &RgbImage) -> Vec<[i32; 3]> {
    let (w, h) = picture.dimensions();
    let mut result = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let (mut sum, mut count) = ([0; 3], 0);
            for near_y in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for near_x in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let pixel = picture.get_pixel(near_x, near_y);
                    for channel in 0..3 {
                        sum[channel] += i32::from(pixel[channel]);
                    }
                    count += 1;
                }
            }
            result.push(sum.map(|channel| channel / count));
        }
    }
    result
}

/// How many pixels in a thousand look different, and a picture that marks them in red.
fn compare(golden: &RgbImage, now: &RgbImage) -> (f64, RgbImage) {
    let mut marked = now.clone();
    if golden.dimensions() != now.dimensions() {
        return (1000.0, marked);
    }
    let mut different = 0;
    let pairs = blurred(golden).into_iter().zip(blurred(now));
    for (pixel, (a, b)) in marked.pixels_mut().zip(pairs) {
        if (0..3).any(|channel| (a[channel] - b[channel]).abs() > TOLERANCE) {
            different += 1;
            *pixel = image::Rgb([255, 0, 0]);
        }
    }
    let all = f64::from(golden.width() * golden.height());
    (f64::from(different) * 1000.0 / all, marked)
}

fn check(name: &str, now: &RgbImage, update: bool) -> Result<bool> {
    let golden = root()
        .join("xtask/screenshot-diff/goldens")
        .join(format!("{name}.png"));
    if update {
        now.save(&golden)?;
        println!("{name}: saved");
        return Ok(true);
    }
    let saved = image::open(&golden)
        .map_err(|e| format!("{}: {e}. Try --update first.", golden.display()))?;
    let (different, marked) = compare(&saved.to_rgb8(), now);
    let good = different <= ALLOWED;
    println!(
        "{name}: {} ({different:.2} of 1000 pixels are different)",
        if good { "fine" } else { "CHANGED" }
    );
    if !good {
        let folder = root().join("target/screenshots");
        now.save(folder.join(format!("{name}-now.png")))?;
        marked.save(folder.join(format!("{name}-diff.png")))?;
    }
    Ok(good)
}

fn scene(scene: &Scene, programs: &Path, update: bool) -> Result<bool> {
    let mut desktop = Desktop::start(scene, programs)?;
    // The parts need a moment before there's anything to wait for.
    sleep(Duration::from_millis(1500));
    let picture = desktop.settled()?;
    let mut good = check(&name(scene, "-desktop"), &picture, update)?;
    // Opens the first icon, which is System.
    let y = if scene.era == 4 { 55 } else { 33 };
    desktop.tell(&format!("move 54 {y}"))?;
    for step in ["down left", "up left", "down left", "up left"] {
        desktop.tell(step)?;
        sleep(Duration::from_millis(40));
    }
    let start = Instant::now();
    while !desktop.tell("windows")?.contains("System") {
        if start.elapsed() > Duration::from_secs(10) {
            return Err("the System folder didn't open".into());
        }
        sleep(Duration::from_millis(100));
    }
    let picture = desktop.settled()?;
    good &= check(&name(scene, "-folder"), &picture, update)?;
    Ok(good)
}

pub fn run(update: bool) -> Result<()> {
    crate::run(
        Command::new(env!("CARGO"))
            .args(["build", "--workspace", "--bins", "--locked"])
            .current_dir(root()),
    )?;
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map_or_else(|| root().join("target"), PathBuf::from)
        .join("debug");
    let mut good = true;
    for one in &SCENES {
        good &= scene(one, &target, update)?;
    }
    if good {
        Ok(())
    } else {
        Err("some screens look different. The pictures are in target/screenshots.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_big_changes_only() {
        let plain = RgbImage::from_pixel(100, 100, image::Rgb([200, 200, 200]));
        assert!(compare(&plain, &plain).0 < 1e-9);
        let mut speck = plain.clone();
        speck.put_pixel(50, 50, image::Rgb([150, 150, 150]));
        assert!(compare(&plain, &speck).0 < 1e-9);
        let mut box_moved = plain.clone();
        for x in 10..40 {
            for y in 10..40 {
                box_moved.put_pixel(x, y, image::Rgb([0, 0, 0]));
            }
        }
        assert!(compare(&plain, &box_moved).0 > 80.0);
        let small = RgbImage::new(10, 10);
        assert!(compare(&plain, &small).0 > 999.0);
    }
}
