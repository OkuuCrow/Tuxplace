//! Remembers things about objects, like where their icon sits or how a folder is sorted.
//!
//! For files this goes into extended attributes, which are small notes that the filesystem
//! keeps with a file. When that isn't possible, there's a TOML file in a hidden folder.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tp_common::paths;

use crate::Result;

pub type Notes = BTreeMap<String, String>;

const PREFIX: &str = "user.tuxplace.";
pub const HIDDEN: &str = ".tuxplace";

/// Makes sure two changes to the same file can't step on each other.
static WRITING: Mutex<()> = Mutex::new(());

/// A short name that's always the same for the same text (this is called FNV-1a).
fn hash(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

fn read_toml(path: &Path) -> Notes {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| toml::from_str(&text).ok())
        .unwrap_or_default()
}

fn write_toml(path: &Path, notes: &Notes) -> Result<()> {
    let result = if notes.len() <= usize::from(notes.contains_key("name")) {
        match fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    } else {
        let text = toml::to_string(notes).map_err(|e| e.to_string())?;
        paths::write_atomic(path, text.as_bytes())
    };
    result.map_err(|e| format!("{}: {e}", path.display()))
}

fn sidecar(file: &Path) -> Option<PathBuf> {
    let name = file.file_name()?.to_string_lossy();
    Some(
        file.parent()?
            .join(HIDDEN)
            .join(format!("{}.toml", hash(&name))),
    )
}

fn attributes(file: &Path) -> Notes {
    let Ok(names) = xattr::list(file) else {
        return Notes::new();
    };
    names
        .filter_map(|name| {
            let name = name.to_str()?.to_owned();
            let key = name.strip_prefix(PREFIX)?.to_owned();
            let value = String::from_utf8(xattr::get(file, &name).ok()??).ok()?;
            Some((key, value))
        })
        .collect()
}

/// Everything we know about an object that isn't a file.
fn virtual_file(id: &str) -> PathBuf {
    paths::objects_dir()
        .join("notes")
        .join(format!("{}.toml", hash(id)))
}

pub fn is_file(id: &str) -> bool {
    id.starts_with('/')
}

pub fn read(id: &str) -> Notes {
    if !is_file(id) {
        let mut notes = read_toml(&virtual_file(id));
        notes.remove("name");
        return notes;
    }
    let path = Path::new(id);
    let mut notes = sidecar(path)
        .map(|file| read_toml(&file))
        .unwrap_or_default();
    notes.remove("name");
    // A link can't have its own attributes. Reading them would give us the original's.
    if !path.is_symlink() {
        notes.extend(attributes(path));
    }
    notes
}

/// Saves one note. An empty value removes it.
pub fn write(id: &str, key: &str, value: &str) -> Result<()> {
    let fine = !key.is_empty()
        && key.len() < 64
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    if !fine || key == "name" {
        return Err(format!("\"{key}\" can't be used as a setting name"));
    }
    if value.len() > 16 * 1024 {
        return Err(format!("the value for {key} is too long"));
    }
    let _guard = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    if !is_file(id) {
        return change_toml(&virtual_file(id), id, key, value);
    }
    let path = Path::new(id);
    if fs::symlink_metadata(path).is_err() {
        return Err(format!("{id} doesn't exist"));
    }
    let sidecar = sidecar(path).ok_or_else(|| format!("{id} has no folder"))?;
    if !path.is_symlink() {
        let name = format!("{PREFIX}{key}");
        let saved = if value.is_empty() {
            // It's fine if there was nothing to remove.
            let _ = xattr::remove(path, &name);
            xattr::get(path, &name).map(|_| ())
        } else {
            xattr::set(path, &name, value.as_bytes())
        };
        if saved.is_ok() {
            // An old note in the other place would come back later, so it has to go too.
            if sidecar.exists() {
                change_toml(&sidecar, id, key, "")?;
            }
            return Ok(());
        }
    }
    change_toml(
        &sidecar,
        &path.file_name().unwrap_or_default().to_string_lossy(),
        key,
        value,
    )
}

fn change_toml(file: &Path, name: &str, key: &str, value: &str) -> Result<()> {
    let mut notes = read_toml(file);
    if value.is_empty() {
        notes.remove(key);
    } else {
        notes.insert("name".into(), name.to_owned());
        notes.insert(key.to_owned(), value.to_owned());
    }
    write_toml(file, &notes)
}

/// Brings notes along when a file moves. Attributes move by themselves, but the TOML file
/// needs help.
pub fn moved(from: &Path, to: &Path) {
    let (Some(old), Some(new)) = (sidecar(from), sidecar(to)) else {
        return;
    };
    let mut notes = read_toml(&old);
    if notes.is_empty() {
        return;
    }
    let _guard = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    notes.insert("name".into(), name.into_owned());
    if write_toml(&new, &notes).is_ok() {
        let _ = fs::remove_file(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::Playground;

    #[test]
    fn remembers_and_forgets() {
        let play = Playground::new("store");
        let file = play.file("a.txt", "hi");
        let id = file.to_str().unwrap();
        write(id, "x", "40").unwrap();
        write(id, "icon", "folder").unwrap();
        assert_eq!(read(id)["x"], "40");
        write(id, "x", "").unwrap();
        assert!(!read(id).contains_key("x"));
        write("tp:test-only", "view", "tree").unwrap();
        assert_eq!(read("tp:test-only")["view"], "tree");
    }

    #[test]
    fn links_have_their_own_notes() {
        let play = Playground::new("store-links");
        let file = play.file("real.txt", "hi");
        let link = play.dir.join("link");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        write(link.to_str().unwrap(), "x", "7").unwrap();
        assert_eq!(read(link.to_str().unwrap())["x"], "7");
        assert!(!read(file.to_str().unwrap()).contains_key("x"));
        let moved_link = play.dir.join("moved");
        fs::rename(&link, &moved_link).unwrap();
        moved(&link, &moved_link);
        assert_eq!(read(moved_link.to_str().unwrap())["x"], "7");
        assert!(read(link.to_str().unwrap()).is_empty());
    }

    #[test]
    fn rejects_odd_names() {
        for key in ["", "name", "a b", "../x", "é"] {
            assert!(write("tp:test-only", key, "1").is_err(), "{key}");
        }
        assert!(write("/no/such/file", "x", "1").is_err());
    }
}
