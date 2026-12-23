//! The shredder. Shredded things go into the normal trash folder that every desktop uses,
//! so nothing is really gone until you empty it.

use std::fs;
use std::path::{Path, PathBuf};

use tp_common::paths;

use crate::{files, Result};

fn trash() -> PathBuf {
    paths::xdg_data_home().join("Trash")
}

fn encode(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str()
        .as_bytes()
        .iter()
        .map(|&byte| {
            if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

fn decode(text: &str) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        let hex = (bytes[index] == b'%')
            .then(|| text.get(index + 1..index + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                index += 3;
            }
            None => {
                out.push(bytes[index]);
                index += 1;
            }
        }
    }
    std::ffi::OsString::from_vec(out).into()
}

/// The date in the format the trash wants. It should be local time, but figuring that out
/// needs the whole timezone database, so I write UTC.
fn now() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs() as i64);
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // This turns a number of days into a date, using years that start in March.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// Shreds something and gives back where it ended up.
pub fn put(path: &Path) -> Result<PathBuf> {
    let (kept, info) = (trash().join("files"), trash().join("info"));
    for dir in [&kept, &info] {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    if files::contains(path, &trash()) || files::contains(&trash(), path) {
        return Err(format!("{} can't be shredded", path.display()));
    }
    let name = path
        .file_name()
        .ok_or_else(|| format!("{} can't be shredded", path.display()))?
        .to_string_lossy();
    // Shredding the same name twice must not mix up the two notes.
    let target = (0..)
        .map(|number| match number {
            0 => files::free_path(&kept, &name),
            _ => files::free_path(&kept, &format!("{name}.{number}")),
        })
        .find(|target| !note_for(target).exists())
        .expect("there's always another number");
    let text = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        encode(path),
        now()
    );
    let note = note_for(&target);
    fs::write(&note, text).map_err(|e| format!("{}: {e}", note.display()))?;
    if let Err(error) = files::move_to(path, &target) {
        let _ = fs::remove_file(note);
        return Err(error);
    }
    Ok(target)
}

fn note_for(kept: &Path) -> PathBuf {
    let mut name = kept.file_name().unwrap_or_default().to_os_string();
    name.push(".trashinfo");
    trash().join("info").join(name)
}

pub fn is_inside(path: &Path) -> bool {
    path.parent() == Some(&trash().join("files"))
}

/// Where a shredded thing came from.
pub fn origin(kept: &Path) -> Option<PathBuf> {
    fs::read_to_string(note_for(kept))
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("Path="))
        .map(decode)
        .filter(|path| path.is_absolute())
}

/// Puts something back where it was. If that name is taken now, it gets a new one.
pub fn restore(kept: &Path) -> Result<PathBuf> {
    if !is_inside(kept) {
        return Err(format!("{} isn't in the shredder", kept.display()));
    }
    let origin = origin(kept).ok_or("I don't know where that came from")?;
    let folder = origin.parent().unwrap_or(Path::new("/"));
    fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let name = origin.file_name().unwrap_or_default().to_string_lossy();
    let target = files::free_path(folder, &name);
    files::move_to(kept, &target)?;
    let _ = fs::remove_file(note_for(kept));
    Ok(target)
}

pub fn list() -> Vec<PathBuf> {
    let mut kept: Vec<PathBuf> = fs::read_dir(trash().join("files"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name != crate::store::HIDDEN)
        })
        .collect();
    kept.sort();
    kept
}

/// Deletes one shredded thing for good.
pub fn destroy(kept: &Path) -> Result<()> {
    if !is_inside(kept) {
        return Err(format!("{} isn't in the shredder", kept.display()));
    }
    files::delete(kept)?;
    let _ = fs::remove_file(note_for(kept));
    Ok(())
}

pub fn empty() -> Result<()> {
    let errors: Vec<String> = list()
        .iter()
        .filter_map(|kept| destroy(kept).err())
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::Playground;

    #[test]
    fn shreds_and_restores() {
        let play = Playground::new("trash");
        let file = play.file("50% ünïque.txt", "keep me");
        let kept = put(&file).unwrap();
        assert!(!file.exists());
        assert_eq!(origin(&kept), Some(file.clone()));
        assert!(list().contains(&kept));
        // Something else took the old name in the meantime.
        play.file("50% ünïque.txt", "new one");
        let back = restore(&kept).unwrap();
        assert_eq!(back.file_name().unwrap(), "50% ünïque (2).txt");
        assert_eq!(fs::read_to_string(back).unwrap(), "keep me");
        assert!(!list().contains(&kept));
    }

    #[test]
    fn only_touches_its_own_folder() {
        let play = Playground::new("trash-safe");
        let file = play.file("safe.txt", "");
        assert!(destroy(&file).is_err());
        assert!(restore(&file).is_err());
        assert!(put(&paths::home()).is_err());
        assert!(file.exists());
    }

    #[test]
    fn dates_look_right() {
        let date = now();
        assert_eq!(date.len(), 19);
        assert!(date.starts_with("20"));
    }
}
