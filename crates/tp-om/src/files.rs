//! Copying, moving and naming files.

use std::fs;
use std::io;
use std::os::unix::fs::{symlink, MetadataExt};
use std::path::{Component, Path, PathBuf};

use crate::store::{self, HIDDEN};
use crate::Result;

fn fail(path: &Path, error: &io::Error) -> String {
    format!("{}: {error}", path.display())
}

/// Checks a name that a person typed.
pub fn check_name(name: &str) -> Result<()> {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\0']) {
        return Err(format!("\"{name}\" can't be used as a file name"));
    }
    if name.len() > 255 {
        return Err("that name is too long".into());
    }
    Ok(())
}

/// Finds a free name, like "Notes (2).txt" when "Notes.txt" is taken.
pub fn free_path(folder: &Path, name: &str) -> PathBuf {
    let first = folder.join(name);
    if fs::symlink_metadata(&first).is_err() {
        return first;
    }
    // ".profile" doesn't have an extension, it just starts with a dot.
    let (stem, extension) = match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    (2..)
        .map(|number| folder.join(format!("{stem} ({number}){extension}")))
        .find(|path| fs::symlink_metadata(path).is_err())
        .expect("there's always another number")
}

/// True if `inner` is `outer` or somewhere inside it.
pub fn contains(outer: &Path, inner: &Path) -> bool {
    let real = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    real(inner).starts_with(real(outer))
}

/// A path that can't be used to sneak around with "..".
pub fn is_clean(path: &Path) -> bool {
    path.is_absolute()
        && path
            .components()
            .all(|part| matches!(part, Component::RootDir | Component::Normal(_)))
}

/// Copies a file, a link or a whole folder. The new place must not exist yet.
pub fn copy(from: &Path, to: &Path) -> Result<()> {
    let info = fs::symlink_metadata(from).map_err(|e| fail(from, &e))?;
    if fs::symlink_metadata(to).is_ok() {
        return Err(format!("{} already exists", to.display()));
    }
    if info.is_symlink() {
        let target = fs::read_link(from).map_err(|e| fail(from, &e))?;
        return symlink(target, to).map_err(|e| fail(to, &e));
    }
    if info.is_dir() {
        if contains(from, to.parent().unwrap_or(to)) {
            return Err("a folder can't be copied into itself".into());
        }
        fs::create_dir(to).map_err(|e| fail(to, &e))?;
        for entry in fs::read_dir(from).map_err(|e| fail(from, &e))? {
            let entry = entry.map_err(|e| fail(from, &e))?;
            copy(&entry.path(), &to.join(entry.file_name()))?;
        }
        fs::set_permissions(to, info.permissions()).map_err(|e| fail(to, &e))?;
    } else if info.is_file() {
        fs::copy(from, to).map_err(|e| fail(to, &e))?;
        if let (Ok(file), Ok(time)) = (fs::File::options().write(true).open(to), info.modified()) {
            let _ = file.set_modified(time);
        }
    } else {
        // Reading from a pipe or a device could hang forever.
        return Err(format!("{} isn't a normal file", from.display()));
    }
    copy_attributes(from, to);
    Ok(())
}

fn copy_attributes(from: &Path, to: &Path) {
    for name in xattr::list(from).into_iter().flatten() {
        let ours = name.to_string_lossy().starts_with("user.");
        if let (true, Ok(Some(value))) = (ours, xattr::get(from, &name)) {
            let _ = xattr::set(to, &name, &value);
        }
    }
}

/// Moves something, even to another drive. The new place must not exist yet.
pub fn move_to(from: &Path, to: &Path) -> Result<()> {
    if fs::symlink_metadata(to).is_ok() {
        return Err(format!("{} already exists", to.display()));
    }
    let info = fs::symlink_metadata(from).map_err(|e| fail(from, &e))?;
    if info.is_dir() && contains(from, to.parent().unwrap_or(to)) {
        return Err("a folder can't be moved into itself".into());
    }
    match fs::rename(from, to) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            // The original only goes away once the whole copy worked.
            if let Err(error) = copy(from, to) {
                let _ = delete(to);
                return Err(error);
            }
            delete(from)?;
        }
        Err(e) => return Err(fail(from, &e)),
    }
    store::moved(from, to);
    Ok(())
}

pub fn delete(path: &Path) -> Result<()> {
    let info = fs::symlink_metadata(path).map_err(|e| fail(path, &e))?;
    let result = if info.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    result.map_err(|e| fail(path, &e))
}

/// What a file really is, no matter what it's called: its drive and its number there.
pub fn identity(path: &Path) -> Option<(u64, u64)> {
    let info = fs::symlink_metadata(path).ok()?;
    Some((info.dev(), info.ino()))
}

/// The names in a folder that people should see.
pub fn visible(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut found: Vec<PathBuf> = fs::read_dir(folder)
        .map_err(|e| fail(folder, &e))?
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name != HIDDEN && !name.starts_with('.') && !name.ends_with('~')
        })
        .map(|entry| entry.path())
        .collect();
    found.sort();
    Ok(found)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A folder for one test. It cleans up after itself.
    pub struct Playground {
        pub dir: PathBuf,
    }

    impl Playground {
        pub fn new(name: &str) -> Self {
            let home = std::env::temp_dir().join(format!("tuxplace-tests-{}", std::process::id()));
            let dir = home.join(name);
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            // Tests must never touch the real settings of whoever runs them. Every test
            // sets the same value, so it doesn't matter which one gets here first.
            std::env::set_var("HOME", &home);
            std::env::remove_var("XDG_DATA_HOME");
            std::env::remove_var("XDG_CONFIG_HOME");
            Self { dir }
        }

        pub fn file(&self, name: &str, text: &str) -> PathBuf {
            let path = self.dir.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }
    }

    impl Drop for Playground {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn finds_free_names() {
        let play = Playground::new("names");
        play.file("Notes.txt", "");
        play.file("Notes (2).txt", "");
        play.file(".rc", "");
        let name = |wanted| {
            free_path(&play.dir, wanted)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        };
        assert_eq!(name("Notes.txt"), "Notes (3).txt");
        assert_eq!(name(".rc"), ".rc (2)");
        assert_eq!(name("New"), "New");
    }

    #[test]
    fn copies_whole_folders() {
        let play = Playground::new("copy");
        play.file("a/b/c.txt", "deep");
        symlink("b", play.dir.join("a/link")).unwrap();
        copy(&play.dir.join("a"), &play.dir.join("z")).unwrap();
        assert_eq!(
            fs::read_to_string(play.dir.join("z/b/c.txt")).unwrap(),
            "deep"
        );
        assert!(play.dir.join("z/link").is_symlink());
        assert!(play.dir.join("a/b/c.txt").exists());
    }

    #[test]
    fn never_puts_a_folder_into_itself() {
        let play = Playground::new("itself");
        play.file("a/b/c.txt", "deep");
        let (a, inside) = (play.dir.join("a"), play.dir.join("a/b/a"));
        assert!(copy(&a, &inside).is_err());
        assert!(move_to(&a, &inside).is_err());
        assert!(play.dir.join("a/b/c.txt").exists());
    }

    #[test]
    fn never_overwrites() {
        let play = Playground::new("overwrite");
        let (a, b) = (play.file("a", "1"), play.file("b", "2"));
        assert!(copy(&a, &b).is_err());
        assert!(move_to(&a, &b).is_err());
        assert_eq!(fs::read_to_string(b).unwrap(), "2");
    }

    #[test]
    fn checks_names() {
        for bad in ["", ".", "..", "a/b", "a\0b"] {
            assert!(check_name(bad).is_err());
        }
        assert!(check_name("..fine").is_ok());
        assert!(!is_clean(Path::new("/a/../b")));
        assert!(!is_clean(Path::new("a")));
        assert!(is_clean(Path::new("/a/b")));
    }
}
