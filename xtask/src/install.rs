//! `cargo xtask install`: puts a finished build where Linux expects it.
//!
//! Distro packages use this too, with `--destdir`. A normal install also writes a list of
//! every file, so `--uninstall` removes exactly those and nothing else.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use clap::Args;

use crate::{root, Result};

pub const PROGRAMS: [&str; 11] = [
    "tp-center",
    "tp-ctl",
    "tp-era",
    "tp-lock",
    "tp-notify",
    "tp-om",
    "tp-pad",
    "tp-polkit",
    "tp-session",
    "tp-shell",
    "tp-wm",
];

const LIST: &str = "share/tuxplace/installed-files";

/// Login screens look here, no matter where the rest went.
const SESSIONS: &str = "/usr/share/wayland-sessions";

#[derive(Args, Debug)]
pub struct Options {
    /// Where everything goes
    #[arg(long, default_value = "/usr/local")]
    prefix: PathBuf,
    /// Pretend this folder is the top of the system. Packages need that
    #[arg(long)]
    destdir: Option<PathBuf>,
    /// Where the PAM file goes
    #[arg(long, default_value = "/etc")]
    sysconfdir: PathBuf,
    /// Use the programs that are already built
    #[arg(long)]
    no_build: bool,
    /// Take out what an earlier install put there
    #[arg(long, conflicts_with_all = ["destdir", "no_build"])]
    uninstall: bool,
}

fn plain(path: &Path, what: &str) -> Result<()> {
    let odd = path
        .components()
        .any(|part| matches!(part, Component::ParentDir | Component::CurDir));
    if !path.is_absolute() || odd || path == Path::new("/") {
        return Err(format!("{what} has to be a full path like /usr/local").into());
    }
    Ok(())
}

/// Everything that gets installed: where it comes from, where it goes and its permissions.
struct Plan {
    files: Vec<(Source, PathBuf, u32)>,
}

enum Source {
    File(PathBuf),
    Text(String),
}

impl Plan {
    fn file(&mut self, from: PathBuf, to: PathBuf, mode: u32) {
        self.files.push((Source::File(from), to, mode));
    }

    /// Copies a folder and everything below it.
    fn folder(&mut self, from: &Path, to: &Path) -> Result<()> {
        let entries = fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))?;
        for entry in entries {
            let entry = entry?;
            let (path, target) = (entry.path(), to.join(entry.file_name()));
            if path.is_dir() {
                self.folder(&path, &target)?;
            } else {
                self.file(path, target, 0o644);
            }
        }
        Ok(())
    }
}

fn plan(options: &Options, programs: &Path) -> Result<Plan> {
    let (root, prefix) = (root(), &options.prefix);
    let (data, share) = (root.join("data"), prefix.join("share"));
    let mut plan = Plan { files: Vec::new() };
    for name in PROGRAMS {
        plan.file(programs.join(name), prefix.join("bin").join(name), 0o755);
    }
    for folder in [
        "eras",
        "help",
        "notebook",
        "schemes",
        "skins",
        "sounds",
        "wallpapers",
    ] {
        plan.folder(&data.join(folder), &share.join("tuxplace").join(folder))?;
    }
    plan.folder(&data.join("icons"), &share.join("icons"))?;
    for theme in ["Tuxplace", "TuxplaceEra3"] {
        plan.folder(
            &data.join("themes").join(theme),
            &share.join("themes").join(theme),
        )?;
    }
    plan.folder(&data.join("themes/kvantum"), &share.join("Kvantum"))?;
    plan.folder(&data.join("themes/qss"), &share.join("tuxplace/qss"))?;
    plan.folder(&data.join("greeter"), &share.join("tuxplace/greeter"))?;
    plan.folder(&root.join("doc/man"), &share.join("man/man1"))?;
    plan.file(
        data.join("session/tuxplace-portals.conf"),
        share.join("xdg-desktop-portal/tuxplace-portals.conf"),
        0o644,
    );
    plan.file(
        data.join("session/tuxplace-session.target"),
        prefix.join("lib/systemd/user/tuxplace-session.target"),
        0o644,
    );
    let session = fs::read_to_string(data.join("session/tuxplace.desktop.in"))?
        .replace("@bindir@", &prefix.join("bin").to_string_lossy());
    let mut places = vec![share.join("wayland-sessions")];
    // Some login screens never look in /usr/local, so a second copy goes where they do.
    if options.destdir.is_none() && places[0] != Path::new(SESSIONS) {
        places.push(SESSIONS.into());
    }
    for place in places {
        plan.files.push((
            Source::Text(session.clone()),
            place.join("tuxplace.desktop"),
            0o644,
        ));
    }
    plan.file(
        data.join("pam/tuxplace"),
        options.sysconfdir.join("pam.d/tuxplace"),
        0o644,
    );
    Ok(plan)
}

/// `/usr/bin/x` inside `/tmp/package` is `/tmp/package/usr/bin/x`.
fn inside(destdir: Option<&Path>, path: &Path) -> PathBuf {
    match destdir {
        Some(top) => top.join(path.strip_prefix("/").unwrap_or(path)),
        None => path.to_path_buf(),
    }
}

/// Writes next to the old file and then swaps them. Programs that are running keep the old
/// one, and a full disk can't leave half a file behind.
fn put(source: &Source, target: &Path, mode: u32) -> Result<()> {
    let fail = |e: std::io::Error| format!("{}: {e}", target.display());
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(fail)?;
    }
    let mut name = target.file_name().unwrap_or(OsStr::new("file")).to_owned();
    name.push(".tuxplace-new");
    let fresh = target.with_file_name(name);
    match source {
        Source::File(from) => {
            fs::copy(from, &fresh).map_err(|e| format!("{}: {e}", from.display()))?;
        }
        Source::Text(text) => fs::write(&fresh, text).map_err(fail)?,
    }
    fs::set_permissions(&fresh, fs::Permissions::from_mode(mode)).map_err(fail)?;
    fs::rename(&fresh, target).map_err(fail)?;
    Ok(())
}

fn listed(list: &Path) -> BTreeSet<PathBuf> {
    fs::read_to_string(list)
        .map(|text| text.lines().map(PathBuf::from).collect())
        .unwrap_or_default()
}

/// Removes a file, and the folders above it if that left them empty.
fn remove(path: &Path, stop: &[&Path]) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("{}: {e}", path.display()).into()),
    }
    let mut folder = path.parent();
    while let Some(here) = folder {
        // `remove_dir` only works on empty folders, so other people's files are safe.
        if stop.contains(&here) || fs::remove_dir(here).is_err() {
            break;
        }
        folder = here.parent();
    }
    Ok(())
}

fn uninstall(options: &Options) -> Result<()> {
    let list = options.prefix.join(LIST);
    let files = listed(&list);
    if files.is_empty() {
        return Err(format!(
            "there's no Tuxplace in {}, because {} is missing",
            options.prefix.display(),
            list.display()
        )
        .into());
    }
    let pam = options.sysconfdir.join("pam.d/tuxplace");
    let ours = fs::read(root().join("data/pam/tuxplace"))?;
    let stop = [options.prefix.as_path(), Path::new("/usr/share")];
    let mut count = 0;
    for file in &files {
        plain(file, "every line in the list")?;
        if *file == pam && fs::read(file).is_ok_and(|text| text != ours) {
            println!("I'm keeping {}, because you changed it.", file.display());
            continue;
        }
        remove(file, &stop)?;
        count += 1;
    }
    remove(&list, &stop)?;
    println!("Removed {count} files. Your own settings and files are still there.");
    Ok(())
}

pub fn run(options: &Options) -> Result<()> {
    plain(&options.prefix, "--prefix")?;
    plain(&options.sysconfdir, "--sysconfdir")?;
    if options.uninstall {
        return uninstall(options);
    }
    if !options.no_build {
        crate::run(
            Command::new(env!("CARGO"))
                .args(["build", "--release", "--locked"])
                .current_dir(root()),
        )?;
    }
    let programs = std::env::var_os("CARGO_TARGET_DIR")
        .map_or_else(|| root().join("target"), PathBuf::from)
        .join("release");
    let destdir = options.destdir.as_deref();
    let plan = plan(options, &programs)?;
    let list = options.prefix.join(LIST);
    let before = listed(&list);
    let mut now = BTreeSet::new();
    for (source, target, mode) in &plan.files {
        let real = inside(destdir, target);
        now.insert(target.clone());
        // People may have changed this one, and it decides who can unlock the screen.
        if destdir.is_none() && target.ends_with("pam.d/tuxplace") && real.exists() {
            continue;
        }
        put(source, &real, *mode)?;
    }
    if destdir.is_none() {
        let stop = [options.prefix.as_path(), Path::new("/usr/share")];
        // An older version may have had files that this one doesn't.
        for old in before.difference(&now) {
            plain(old, "every line in the list")?;
            remove(old, &stop)?;
        }
        let lines: Vec<String> = now.iter().map(|file| file.display().to_string()).collect();
        let text = lines.join("\n") + "\n";
        put(&Source::Text(text), &list, 0o644)?;
        println!(
            "Installed {} files into {}.",
            now.len(),
            options.prefix.display()
        );
        println!("Log out and pick Tuxplace on the login screen.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(top: &Path) -> Options {
        Options {
            prefix: top.join("usr"),
            destdir: None,
            sysconfdir: top.join("etc"),
            no_build: true,
            uninstall: false,
        }
    }

    #[test]
    fn plans_every_file_once() {
        let mut wanted = options(Path::new("/tmp/x"));
        wanted.destdir = Some("/tmp/y".into());
        let plan = plan(&wanted, Path::new("/nowhere")).unwrap();
        let targets: BTreeSet<_> = plan.files.iter().map(|(_, to, _)| to.clone()).collect();
        assert_eq!(targets.len(), plan.files.len());
        for needed in [
            "usr/bin/tp-session",
            "usr/share/tuxplace/eras/era4.toml",
            "usr/share/icons/Tuxplace/index.theme",
            "usr/share/Kvantum/Tuxplace/Tuxplace.kvconfig",
            "usr/share/man/man1/tp-ctl.1",
            "usr/share/wayland-sessions/tuxplace.desktop",
            "etc/pam.d/tuxplace",
        ] {
            assert!(
                targets.contains(&Path::new("/tmp/x").join(needed)),
                "{needed}"
            );
        }
        for (source, _, mode) in &plan.files {
            if let Source::File(from) = source {
                assert!(*mode == 0o755 || from.is_file(), "{}", from.display());
            }
        }
    }

    #[test]
    fn removing_leaves_other_files_alone() {
        let top = std::env::temp_dir().join(format!("tuxplace-remove-{}", std::process::id()));
        let folder = top.join("share/a/b");
        put(&Source::Text("1".into()), &folder.join("ours"), 0o644).unwrap();
        put(
            &Source::Text("2".into()),
            &top.join("share/a/theirs"),
            0o644,
        )
        .unwrap();
        remove(&folder.join("ours"), &[&top]).unwrap();
        assert!(!folder.exists());
        assert!(top.join("share/a/theirs").is_file());
        // Doing it twice is fine.
        remove(&folder.join("ours"), &[&top]).unwrap();
        fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn refuses_strange_folders() {
        for bad in ["/", "usr", "/usr/../etc", ""] {
            assert!(plain(Path::new(bad), "x").is_err(), "{bad}");
        }
        assert!(plain(Path::new("/usr/local"), "x").is_ok());
        let inner = inside(Some(Path::new("/pkg")), Path::new("/usr/bin/x"));
        assert_eq!(inner, Path::new("/pkg/usr/bin/x"));
    }

    #[test]
    fn every_program_has_a_manual() {
        for program in PROGRAMS {
            let page = root().join("doc/man").join(format!("{program}.1"));
            let text = fs::read_to_string(&page).unwrap_or_default();
            assert!(text.starts_with(".TH "), "{} is missing", page.display());
        }
    }
}
