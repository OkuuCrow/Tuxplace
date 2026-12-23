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
/// one, and a full disk can't leave half a file behind. Gives back the folders it made.
fn put(source: &Source, target: &Path, mode: u32) -> Result<Vec<PathBuf>> {
    let fail = |e: std::io::Error| format!("{}: {e}", target.display());
    let new: Vec<PathBuf> = target
        .ancestors()
        .skip(1)
        .take_while(|folder| !folder.exists())
        .map(Path::to_path_buf)
        .collect();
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
    Ok(new)
}

/// What an installation put on this computer.
#[derive(Default)]
struct Installed {
    files: BTreeSet<PathBuf>,
    /// Only the ones that weren't there before.
    folders: BTreeSet<PathBuf>,
}

impl Installed {
    /// The list has one path on each line, and folders end with a slash.
    fn read(list: &Path) -> Result<Self> {
        let mut installed = Self::default();
        for line in fs::read_to_string(list).unwrap_or_default().lines() {
            let (path, set) = match line.strip_suffix('/') {
                Some(folder) => (folder, &mut installed.folders),
                None => (line, &mut installed.files),
            };
            plain(Path::new(path), "every line in the list")?;
            set.insert(path.into());
        }
        Ok(installed)
    }

    fn text(&self) -> String {
        let files = self
            .files
            .iter()
            .map(|file| format!("{}\n", file.display()));
        let folders = self.folders.iter();
        files
            .chain(folders.map(|folder| format!("{}/\n", folder.display())))
            .collect()
    }

    /// Removes a file, and the folders above it if we made them and they're empty now.
    fn remove(&self, path: &Path) -> Result<()> {
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", path.display()).into()),
        }
        for folder in path.ancestors().skip(1) {
            // `remove_dir` only works on empty folders, so other people's files are safe.
            if !self.folders.contains(folder) || fs::remove_dir(folder).is_err() {
                break;
            }
        }
        Ok(())
    }
}

fn uninstall(options: &Options) -> Result<()> {
    let list = options.prefix.join(LIST);
    let installed = Installed::read(&list)?;
    if installed.files.is_empty() {
        return Err(format!(
            "there's no Tuxplace in {}, because {} is missing",
            options.prefix.display(),
            list.display()
        )
        .into());
    }
    let pam = options.sysconfdir.join("pam.d/tuxplace");
    let ours = fs::read(root().join("data/pam/tuxplace"))?;
    let mut count = 0;
    for file in &installed.files {
        if *file == pam && fs::read(file).is_ok_and(|text| text != ours) {
            println!("I'm keeping {}, because you changed it.", file.display());
            continue;
        }
        installed.remove(file)?;
        count += 1;
    }
    installed.remove(&list)?;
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
    let before = Installed::read(&list)?;
    let mut now = Installed {
        files: BTreeSet::new(),
        folders: before.folders.clone(),
    };
    for (source, target, mode) in &plan.files {
        let real = inside(destdir, target);
        now.files.insert(target.clone());
        // People may have changed this one, and it decides who can unlock the screen.
        if destdir.is_none() && target.ends_with("pam.d/tuxplace") && real.exists() {
            continue;
        }
        match put(source, &real, *mode) {
            Ok(new) => now.folders.extend(new),
            Err(error) => {
                // With a list, even half an installation can be removed again.
                now.files.extend(before.files);
                if destdir.is_none() {
                    put(&Source::Text(now.text()), &list, 0o644)?;
                }
                return Err(error);
            }
        }
    }
    if destdir.is_none() {
        // An older version may have had files that this one doesn't.
        for old in before.files.difference(&now.files) {
            now.remove(old)?;
        }
        put(&Source::Text(now.text()), &list, 0o644)?;
        println!(
            "Installed {} files into {}.",
            now.files.len(),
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
        // This one is empty, but the distro made it.
        let bin = top.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let (ours, theirs) = (top.join("share/a/b/ours"), top.join("share/a/theirs"));
        let mut installed = Installed::default();
        for file in [bin.join("tp-x"), ours.clone()] {
            let new = put(&Source::Text("1".into()), &file, 0o644).unwrap();
            installed.folders.extend(new);
            installed.files.insert(file);
        }
        fs::write(&theirs, "2").unwrap();
        let list = top.join("list");
        fs::write(&list, installed.text()).unwrap();
        let installed = Installed::read(&list).unwrap();
        assert_eq!((installed.files.len(), installed.folders.len()), (2, 3));
        for file in &installed.files {
            installed.remove(file).unwrap();
            // Doing it twice is fine.
            installed.remove(file).unwrap();
        }
        assert!(bin.is_dir() && !top.join("share/a/b").exists());
        assert!(theirs.is_file());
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
