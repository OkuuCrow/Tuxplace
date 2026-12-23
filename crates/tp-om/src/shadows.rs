//! Shadows are live links. On disk they're normal symbolic links, so other programs
//! understand them too. I also remember the original's inode number (its real identity on
//! the drive), so a shadow can find it again after it was moved or renamed.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tp_common::paths;

use crate::{files, Result};

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Record {
    target: PathBuf,
    drive: u64,
    inode: u64,
}

/// Every shadow, by its own path.
#[derive(Debug, Default)]
pub struct Shadows {
    records: Mutex<BTreeMap<String, Record>>,
}

/// Looking for a lost file stops after this many, so a huge home folder can't freeze us.
const SEARCH_LIMIT: usize = 50_000;

fn save_file() -> PathBuf {
    paths::user_data_dir().join("shadows.toml")
}

fn key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Goes through folders level by level until it finds the right inode.
fn search(start: &Path, wanted: (u64, u64)) -> Option<PathBuf> {
    let mut folders = std::collections::VecDeque::from([start.to_owned()]);
    let mut looked_at = 0;
    while let Some(folder) = folders.pop_front() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            looked_at += 1;
            if looked_at > SEARCH_LIMIT {
                return None;
            }
            let path = entry.path();
            if files::identity(&path) == Some(wanted) {
                return Some(path);
            }
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            if !hidden && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                folders.push_back(path);
            }
        }
    }
    None
}

impl Shadows {
    pub fn load() -> Self {
        let records = fs::read_to_string(save_file())
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default();
        Self {
            records: Mutex::new(records),
        }
    }

    fn change(&self, change: impl FnOnce(&mut BTreeMap<String, Record>)) {
        let mut records = self.records.lock().unwrap_or_else(|e| e.into_inner());
        change(&mut records);
        let saved = toml::to_string(&*records)
            .map_err(|e| e.to_string())
            .and_then(|text| {
                paths::write_atomic(&save_file(), text.as_bytes()).map_err(|e| e.to_string())
            });
        if let Err(error) = saved {
            tracing::error!("couldn't save the list of shadows: {error}");
        }
    }

    /// Makes a shadow of a file and gives back the shadow's path.
    pub fn create(&self, target: &Path, folder: &Path) -> Result<PathBuf> {
        // A shadow of a shadow points at the real thing.
        let target = if target.is_symlink() {
            self.follow(target).unwrap_or_else(|| target.to_owned())
        } else {
            target.to_owned()
        };
        let (drive, inode) = files::identity(&target)
            .ok_or_else(|| format!("{} doesn't exist", target.display()))?;
        let name = target.file_name().unwrap_or_default().to_string_lossy();
        let shadow = files::free_path(folder, &name);
        symlink(&target, &shadow).map_err(|e| format!("{}: {e}", shadow.display()))?;
        self.change(|records| {
            records.insert(
                key(&shadow),
                Record {
                    target,
                    drive,
                    inode,
                },
            );
        });
        Ok(shadow)
    }

    /// Finds a shadow's original. If it moved, this repairs the link on the way.
    pub fn follow(&self, shadow: &Path) -> Option<PathBuf> {
        let link = fs::read_link(shadow).ok()?;
        let link = shadow.parent()?.join(link);
        let record = {
            let records = self.records.lock().unwrap_or_else(|e| e.into_inner());
            records.get(&key(shadow)).cloned()
        };
        let Some(record) = record else {
            return fs::symlink_metadata(&link).is_ok().then_some(link);
        };
        let wanted = (record.drive, record.inode);
        if files::identity(&link) == Some(wanted) {
            return Some(link);
        }
        // Programs often save by writing a new file and renaming it over the old one. The
        // name is still right then, so I only have to remember the new number.
        if let Some((drive, inode)) = files::identity(&link) {
            self.change(|records| {
                if let Some(record) = records.get_mut(&key(shadow)) {
                    (record.drive, record.inode) = (drive, inode);
                }
            });
            return Some(link);
        }
        let near = record.target.parent().map(Path::to_owned);
        let found = near
            .into_iter()
            .chain([paths::desktop_dir(), paths::home()])
            .find_map(|start| search(&start, wanted))?;
        self.repoint(shadow, &found);
        Some(found)
    }

    fn repoint(&self, shadow: &Path, target: &Path) {
        let temporary = shadow.with_file_name(format!(".tuxplace-link-{}", std::process::id()));
        let _ = fs::remove_file(&temporary);
        let swapped = symlink(target, &temporary).and_then(|()| fs::rename(&temporary, shadow));
        if let Err(error) = swapped {
            tracing::warn!("couldn't fix the shadow {}: {error}", shadow.display());
            return;
        }
        let Some((drive, inode)) = files::identity(target) else {
            return;
        };
        self.change(|records| {
            records.insert(
                key(shadow),
                Record {
                    target: target.to_owned(),
                    drive,
                    inode,
                },
            );
        });
    }

    /// Something moved. It could be an original, a shadow, or a folder with either inside.
    /// Gives back the folders whose shadows changed.
    pub fn moved(&self, from: &Path, to: &Path) -> Vec<PathBuf> {
        let new_place = |path: &Path| {
            path.strip_prefix(from).ok().map(|rest| {
                if rest.as_os_str().is_empty() {
                    to.to_owned()
                } else {
                    to.join(rest)
                }
            })
        };
        self.change(|records| {
            let moved: Vec<(String, String)> = records
                .keys()
                .filter_map(|old| Some((old.clone(), key(&new_place(Path::new(old))?))))
                .collect();
            for (old, new) in moved {
                if let Some(record) = records.remove(&old) {
                    records.insert(new, record);
                }
            }
        });
        let affected: Vec<(PathBuf, PathBuf)> = {
            let records = self.records.lock().unwrap_or_else(|e| e.into_inner());
            records
                .iter()
                .filter_map(|(shadow, record)| {
                    Some((PathBuf::from(shadow), new_place(&record.target)?))
                })
                .collect()
        };
        let mut folders = Vec::new();
        for (shadow, target) in affected {
            if shadow.is_symlink() {
                self.repoint(&shadow, &target);
                folders.extend(shadow.parent().map(Path::to_owned));
            }
        }
        folders
    }

    pub fn is_shadow(&self, path: &Path) -> bool {
        path.is_symlink()
    }

    pub fn forget(&self, shadow: &Path) {
        self.change(|records| {
            records.remove(&key(shadow));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::Playground;

    #[test]
    fn follows_renames_and_moves() {
        let play = Playground::new("shadows");
        let file = play.file("original.txt", "hi");
        fs::create_dir(play.dir.join("other")).unwrap();
        let shadows = Shadows::default();
        let shadow = shadows.create(&file, &play.dir.join("other")).unwrap();
        assert_eq!(shadows.follow(&shadow), Some(file.clone()));

        // We moved it ourselves, so we know exactly where it went.
        let renamed = play.dir.join("renamed.txt");
        fs::rename(&file, &renamed).unwrap();
        shadows.moved(&file, &renamed);
        assert_eq!(fs::read_to_string(&shadow).unwrap(), "hi");

        // Another program moved it, so we have to go look.
        let hidden = play.dir.join("other/far.txt");
        fs::rename(&renamed, &hidden).unwrap();
        assert!(!shadow.exists());
        assert_eq!(shadows.follow(&shadow), Some(hidden));
        assert_eq!(fs::read_to_string(&shadow).unwrap(), "hi");
    }

    #[test]
    fn deleting_a_shadow_keeps_the_original() {
        let play = Playground::new("shadows-delete");
        let file = play.file("original.txt", "hi");
        let shadows = Shadows::default();
        let shadow = shadows.create(&file, &play.dir).unwrap();
        files::delete(&shadow).unwrap();
        assert!(file.exists());
    }

    #[test]
    fn survives_a_save_that_replaces_the_file() {
        let play = Playground::new("shadows-save");
        let file = play.file("notes.txt", "old");
        let shadows = Shadows::default();
        let shadow = shadows.create(&file, &play.dir).unwrap();
        let new = play.file("new", "new text");
        fs::rename(new, &file).unwrap();
        assert_eq!(shadows.follow(&shadow), Some(file));
        assert_eq!(fs::read_to_string(&shadow).unwrap(), "new text");
    }
}
