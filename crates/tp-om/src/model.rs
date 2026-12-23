//! Puts all the parts together: this is what the D-Bus interface talks to.

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use tp_common::bus::ObjectInfo;
use tp_common::desktop_entry::{self, DesktopEntry};
use tp_common::i18n::tr;
use tp_common::{paths, spawn, Config};

use crate::class::{Classes, Drop, MenuItem};
use crate::drives::{self, Drive};
use crate::shadows::Shadows;
use crate::store::{self, Notes};
use crate::system::{self, System};
use crate::{files, printers, trash, Result};

/// How many steps you can undo.
const UNDO_LIMIT: usize = 50;
const FIND_LIMIT: usize = 500;

#[derive(Clone, Debug)]
enum Step {
    Shredded(Vec<PathBuf>),
    Moved(Vec<(PathBuf, PathBuf)>),
    Created(Vec<PathBuf>),
}

#[derive(Default)]
struct History {
    steps: Vec<(u32, Step)>,
    last: u32,
}

pub struct Model {
    classes: Classes,
    system: System,
    shadows: Shadows,
    history: Mutex<History>,
    /// Folders that look different now, so everyone showing them needs to know.
    touched: Mutex<BTreeSet<String>>,
}

fn text_of(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn position(notes: &Notes) -> (i32, i32) {
    let number = |key: &str| notes.get(key).and_then(|text| text.parse().ok());
    match (number("x"), number("y")) {
        (Some(x), Some(y)) => (x, y),
        _ => (-1, -1),
    }
}

/// Checks a name against a pattern like `*.txt`.
fn matches(pattern: &str, name: &str) -> bool {
    let (pattern, name): (Vec<char>, Vec<char>) = (
        pattern.to_lowercase().chars().collect(),
        name.to_lowercase().chars().collect(),
    );
    let (mut p, mut n) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while n < name.len() {
        if p < pattern.len() && pattern[p] == '*' {
            star = Some((p, n));
            p += 1;
        } else if p < pattern.len() && (pattern[p] == '?' || pattern[p] == name[n]) {
            p += 1;
            n += 1;
        } else if let Some((at, used)) = star {
            // Let the star swallow one more letter and try again.
            star = Some((at, used + 1));
            p = at + 1;
            n = used + 1;
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == '*')
}

/// Moving or deleting these would break the desktop or lose everything someone owns.
fn check_not_vital(path: &Path) -> Result<()> {
    if !files::is_clean(path) {
        return Err(format!("{} isn't a full path", path.display()));
    }
    let vital = [
        paths::home(),
        paths::desktop_dir(),
        paths::user_data_dir(),
        paths::config_dir(),
        system::templates_dir(),
        paths::xdg_config_home().join("autostart"),
    ];
    if vital.iter().any(|vital| vital.starts_with(path)) {
        return Err(format!("{} has to stay where it is", path.display()));
    }
    Ok(())
}

impl Default for Model {
    fn default() -> Self {
        Self::new()
    }
}

impl Model {
    pub fn new() -> Self {
        if let Err(error) = system::prepare() {
            tracing::error!("couldn't set up the desktop folders: {error}");
        }
        let mut classes = Classes::default();
        for dir in [paths::shared_dir(), paths::user_data_dir()] {
            classes.load_plugins(&dir.join("plugins"));
        }
        Self {
            classes,
            system: System::load(),
            shadows: Shadows::load(),
            history: Mutex::default(),
            touched: Mutex::default(),
        }
    }

    fn touch(&self, folder: impl AsRef<Path>) {
        let folder = system::canonical(&folder.as_ref().to_string_lossy());
        let mut touched = self.touched.lock().unwrap_or_else(|e| e.into_inner());
        touched.insert(folder);
    }

    fn touch_parent(&self, path: &Path) {
        if trash::is_inside(path) {
            self.touch(system::SHREDDER);
        } else if let Some(parent) = path.parent() {
            self.touch(parent);
        }
    }

    /// The folders that changed since the last time someone asked.
    pub fn take_touched(&self) -> Vec<String> {
        let mut touched = self.touched.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *touched).into_iter().collect()
    }

    fn remember(&self, step: Step) -> u32 {
        let mut history = self.history.lock().unwrap_or_else(|e| e.into_inner());
        history.last += 1;
        let token = history.last;
        history.steps.push((token, step));
        let extra = history.steps.len().saturating_sub(UNDO_LIMIT);
        history.steps.drain(..extra);
        token
    }

    // Looking at objects

    fn base(&self, id: &str, class: &str, title: &str, icon: &str) -> ObjectInfo {
        let notes = store::read(id);
        self.with_notes(
            ObjectInfo {
                id: id.into(),
                class: class.into(),
                title: title.into(),
                icon: if icon.is_empty() {
                    self.classes.icon(class)
                } else {
                    icon.into()
                },
                is_folder: self.classes.is_a(class, "TPFolder") || class == "TPShredder",
                ..ObjectInfo::default()
            },
            &notes,
        )
    }

    fn with_notes(&self, mut info: ObjectInfo, notes: &Notes) -> ObjectInfo {
        (info.x, info.y) = position(notes);
        let note = |key: &str| notes.get(key).cloned();
        if let Some(icon) = note("icon") {
            info.icon = icon;
        }
        if let Some(title) = note("title") {
            info.title = title;
        }
        info.text_color = note("text-color").unwrap_or_default();
        info.font = note("font").unwrap_or_default();
        info
    }

    fn describe_entry(&self, entry: &DesktopEntry, id: String) -> ObjectInfo {
        let class = if entry.kind == "Link" {
            "TPLink"
        } else {
            "TPProgram"
        };
        ObjectInfo {
            path: text_of(&entry.path),
            ..self.base(&id, class, &entry.name, &entry.icon)
        }
    }

    fn describe_drive(&self, drive: &Drive) -> ObjectInfo {
        let name = match (drive.label.as_str(), drive.mounted_at.as_deref()) {
            ("", Some(path)) if path == Path::new("/") => tr("System"),
            ("", _) => drive.device.clone(),
            (label, _) => label.to_owned(),
        };
        let icon = match (drive.optical, drive.removable) {
            (true, _) => "drive-optical",
            (_, true) => "drive-removable-media",
            _ => "drive-harddisk",
        };
        ObjectInfo {
            path: drive.mounted_at.as_deref().map(text_of).unwrap_or_default(),
            size: drive.size,
            is_folder: true,
            ..self.base(
                &format!("tp:drive/{}", drive.device),
                "TPDisk",
                &format!("{}: {name}", drive.letter),
                icon,
            )
        }
    }

    fn describe_file(&self, path: &Path) -> Result<ObjectInfo> {
        let info = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let id = text_of(path);
        let trashed = trash::is_inside(path);
        let named = if trashed { trash::origin(path) } else { None };
        let name = named
            .as_deref()
            .unwrap_or(path)
            .file_name()
            .map_or_else(|| "/".into(), |name| name.to_string_lossy().into_owned());
        let extension = Path::new(&name)
            .extension()
            .map(|ext| ext.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let entry = || {
            (extension == "desktop")
                .then(|| DesktopEntry::read(path))
                .flatten()
        };
        let mut object = if info.is_symlink() {
            let target = self.shadows.follow(path);
            let original = target
                .as_deref()
                .filter(|target| !target.is_symlink())
                .and_then(|target| self.describe_file(target).ok());
            let mut shadow = self.base(&id, "TPShadow", &name, "");
            if let Some(original) = original {
                shadow.icon = original.icon;
                shadow.is_folder = original.is_folder;
                shadow.size = original.size;
                if self.classes.is_a(&original.class, "TPProgram") {
                    shadow.title = original.title;
                }
            }
            shadow.target = target
                .or_else(|| fs::read_link(path).ok())
                .map(|target| text_of(&target))
                .unwrap_or_default();
            shadow.is_shadow = true;
            shadow
        } else if info.is_dir() {
            self.base(&id, "TPFolder", &name, "")
        } else if let Some(entry) = entry() {
            self.describe_entry(&entry, id)
        } else if let Some(object) = (extension == "tpo").then(|| system::read(path)).flatten() {
            let mut shadow = self.base(&id, "TPShadow", &object.title, &object.icon);
            if let Ok(original) = self.get(&object.shadow_of) {
                shadow.icon = original.icon;
                shadow.is_folder = original.is_folder;
            }
            shadow.target = object.shadow_of;
            shadow.is_shadow = true;
            shadow
        } else if info.permissions().mode() & 0o111 != 0 && info.is_file() {
            self.base(&id, "TPProgramFile", &name, "")
        } else {
            self.base(&id, self.classes.for_extension(&extension), &name, "")
        };
        object.path = text_of(path);
        if !info.is_dir() && !info.is_symlink() {
            object.size = info.len();
        }
        object.modified = info
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |time| time.as_secs() as i64);
        object.is_template = path.parent() == Some(&system::templates_dir());
        Ok(object)
    }

    pub fn get(&self, id: &str) -> Result<ObjectInfo> {
        let id = system::canonical(id);
        if id == system::DESKTOP {
            return Ok(ObjectInfo {
                path: text_of(&paths::desktop_dir()),
                ..self.base(&id, "TPDesktop", &tr("Desktop"), "")
            });
        }
        if let Some(object) = self.system.get(&id) {
            return Ok(ObjectInfo {
                path: system::real_folder(&id)
                    .map(|path| text_of(&path))
                    .unwrap_or_default(),
                ..self.base(&id, &object.class, &object.title, &object.icon)
            });
        }
        if store::is_file(&id) {
            let path = Path::new(&id);
            if !files::is_clean(path) {
                return Err(format!("{id} isn't a full path"));
            }
            return self.describe_file(path);
        }
        if let Some(name) = id.strip_prefix("app:") {
            // `app:foot` is easier to type, but the real ID is `app:foot.desktop`.
            return desktop_entry::find(name)
                .or_else(|| desktop_entry::find(&format!("{name}.desktop")))
                .map(|entry| self.describe_entry(&entry, format!("app:{}", entry.id)))
                .ok_or_else(|| format!("{name} isn't installed"));
        }
        if let Some(group) = id.strip_prefix("tp:programs/") {
            if system::GROUPS.contains(&group) {
                return Ok(self.base(&id, "TPFolder", &tr(group), ""));
            }
        }
        if id.starts_with("tp:drive/") {
            return self.drive(&id).map(|drive| self.describe_drive(&drive));
        }
        if let Some(name) = id.strip_prefix("tp:printer/") {
            if printers::list().iter().any(|printer| printer.name == name) {
                return Ok(self.base(&id, "TPPrinter", name, ""));
            }
        }
        Err(format!("there's no object called {id}"))
    }

    fn drive(&self, id: &str) -> Result<Drive> {
        let device = id.strip_prefix("tp:drive/").unwrap_or(id);
        drives::list()
            .into_iter()
            .find(|drive| drive.device == device)
            .ok_or_else(|| format!("the drive {device} is gone"))
    }

    /// The real folder behind an object, if it has one.
    pub fn real_folder(&self, id: &str) -> Option<PathBuf> {
        let id = system::canonical(id);
        if id.starts_with("tp:drive/") {
            return self.drive(&id).ok()?.mounted_at;
        }
        let path = system::real_folder(&id)?;
        if path.is_symlink() {
            return self.shadows.follow(&path).filter(|path| path.is_dir());
        }
        path.is_dir().then_some(path)
    }

    pub fn list(&self, folder: &str) -> Result<Vec<ObjectInfo>> {
        let id = system::canonical(folder);
        let mut found: Vec<ObjectInfo> = self
            .system
            .in_folder(&id)
            .into_iter()
            .filter_map(|object| self.get(&object.id).ok())
            .collect();
        match id.as_str() {
            system::SHREDDER => {
                found.extend(
                    trash::list()
                        .iter()
                        .filter_map(|path| self.describe_file(path).ok()),
                );
            }
            system::DRIVES => found.extend(drives::list().iter().map(|d| self.describe_drive(d))),
            system::PROGRAMS => {
                let installed = desktop_entry::installed();
                let used: BTreeSet<&str> = installed
                    .iter()
                    .filter(|entry| entry.is_shown())
                    .map(DesktopEntry::group)
                    .collect();
                found.extend(
                    system::GROUPS
                        .iter()
                        .filter(|group| used.contains(**group))
                        .filter_map(|group| self.get(&format!("tp:programs/{group}")).ok()),
                );
            }
            system::PRINTERS => found.extend(printers::list().iter().map(|printer| {
                self.base(
                    &format!("tp:printer/{}", printer.name),
                    "TPPrinter",
                    &printer.name,
                    "",
                )
            })),
            _ => {
                if let Some(group) = id.strip_prefix("tp:programs/") {
                    found.extend(
                        desktop_entry::installed()
                            .iter()
                            .filter(|entry| entry.is_shown() && entry.group() == group)
                            .map(|entry| self.describe_entry(entry, format!("app:{}", entry.id))),
                    );
                    found.sort_by_key(|object| object.title.to_lowercase());
                } else if let Some(path) = self.real_folder(&id) {
                    found.extend(self.list_real(&id, &path)?);
                } else if self.system.get(&id).is_none() {
                    // This gives a better reason than "that's empty".
                    let object = self.get(&id)?;
                    let title = object.title;
                    return Err(match object.class.as_str() {
                        "TPDisk" => format!("{title} isn't mounted"),
                        _ => format!("{title} isn't a folder"),
                    });
                }
            }
        }
        Ok(found)
    }

    fn list_real(&self, id: &str, path: &Path) -> Result<Vec<ObjectInfo>> {
        let notes = store::read(id);
        let pattern = notes.get("include").map(String::as_str).unwrap_or_default();
        let show_hidden = notes
            .get("show-hidden")
            .is_some_and(|value| value == "true");
        let mut paths = files::visible(path)?;
        if show_hidden {
            let everything = fs::read_dir(path).map_err(|e| e.to_string())?.flatten();
            paths = everything
                .map(|entry| entry.path())
                .filter(|path| path.file_name().is_some_and(|name| name != store::HIDDEN))
                .collect();
            paths.sort();
        }
        Ok(paths
            .iter()
            .filter(|path| {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                pattern.is_empty()
                    || path.is_dir()
                    || pattern
                        .split([',', ' '])
                        .any(|part| !part.is_empty() && matches(part, &name))
            })
            .filter_map(|path| self.describe_file(path).ok())
            .collect())
    }

    pub fn find(&self, folder: &str, text: &str) -> Result<Vec<ObjectInfo>> {
        let pattern = if text.contains(['*', '?']) {
            text.to_owned()
        } else {
            format!("*{text}*")
        };
        let Some(start) = self.real_folder(folder) else {
            return Ok(self
                .list(folder)?
                .into_iter()
                .filter(|object| matches(&pattern, &object.title))
                .collect());
        };
        let mut found = Vec::new();
        let mut folders = std::collections::VecDeque::from([start]);
        while let Some(folder) = folders.pop_front() {
            for path in files::visible(&folder).unwrap_or_default() {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                if matches(&pattern, &name) {
                    found.extend(self.describe_file(&path));
                    if found.len() >= FIND_LIMIT {
                        return Ok(found);
                    }
                }
                if path.is_dir() && !path.is_symlink() {
                    folders.push_back(path);
                }
            }
        }
        Ok(found)
    }

    // Settings and menus

    pub fn pages(&self, id: &str) -> Result<Vec<String>> {
        let object = self.get(id)?;
        let mut pages = self.classes.pages(&object);
        // These need a real file.
        if object.path.is_empty() {
            pages.retain(|page| page != "file" && page != "details");
        }
        Ok(pages)
    }

    /// Everything we know about an object, as TOML. Names that start with "fact." can't be
    /// changed.
    pub fn settings(&self, id: &str) -> Result<String> {
        let object = self.get(id)?;
        let mut notes = store::read(&object.id);
        let mut fact = |key: &str, value: String| {
            if !value.is_empty() {
                notes.insert(format!("fact.{key}"), value);
            }
        };
        fact("title", object.title.clone());
        fact("class", object.class.clone());
        fact("icon", object.icon.clone());
        fact("path", object.path.clone());
        fact("target", object.target.clone());
        fact("size", object.size.to_string());
        fact("modified", object.modified.to_string());
        let path = Path::new(&object.path);
        if !object.path.is_empty() {
            if let Ok(info) = fs::symlink_metadata(path) {
                use std::os::unix::fs::MetadataExt;
                fact("mode", format!("{:o}", info.mode() & 0o7777));
                fact("owner", info.uid().to_string());
                fact("inode", info.ino().to_string());
                fact("writable", (!info.permissions().readonly()).to_string());
            }
        }
        if object.class == "TPProgram" || object.class == "TPLink" {
            if let Some(entry) = DesktopEntry::read(path) {
                fact("exec", entry.exec);
                fact("working-dir", entry.working_dir);
                fact("comment", entry.comment);
                fact("terminal", entry.terminal.to_string());
                fact("url", entry.url);
                fact("types", entry.mime_types.join(";"));
                fact("categories", entry.categories.join(";"));
            }
        }
        if let Some(origin) = trash::is_inside(path)
            .then(|| trash::origin(path))
            .flatten()
        {
            fact("origin", text_of(&origin));
        }
        if object.class == "TPDisk" {
            let drive = self.drive(&object.id)?;
            fact("free", drive.free.to_string());
            fact("filesystem", drive.filesystem);
            fact("device", drive.device);
            fact("mounted", drive.mounted_at.is_some().to_string());
        }
        toml::to_string(&notes).map_err(|e| e.to_string())
    }

    pub fn set_setting(&self, id: &str, key: &str, value: &str) -> Result<()> {
        if key.starts_with("fact.") {
            return Err(format!("{key} can't be changed"));
        }
        let object = self.get(id)?;
        if let Some(key) = key.strip_prefix("entry.") {
            self.change_entry(&object, key, value)?;
        } else {
            store::write(&object.id, key, value)?;
        }
        self.touch(&object.id);
        self.touch_folders_of(&object);
        Ok(())
    }

    fn touch_folders_of(&self, object: &ObjectInfo) {
        if store::is_file(&object.id) {
            self.touch_parent(Path::new(&object.id));
        } else if let Some(system) = self.system.get(&object.id) {
            for folder in &system.folders {
                self.touch(folder);
            }
        } else if let Some((folder, _)) = object.id.rsplit_once('/') {
            self.touch(match folder {
                "tp:drive" => system::DRIVES,
                "tp:printer" => system::PRINTERS,
                other => other,
            });
        }
    }

    /// Changes a line in a program's `.desktop` file, like its name or its command.
    fn change_entry(&self, object: &ObjectInfo, key: &str, value: &str) -> Result<()> {
        const KEYS: [&str; 7] = ["Name", "Exec", "Path", "Icon", "URL", "Comment", "Terminal"];
        if !KEYS.contains(&key) || value.contains(['\n', '\r']) {
            return Err(format!("{key} can't be changed to that"));
        }
        if !object.id.ends_with(".desktop") || !store::is_file(&object.id) {
            return Err(tr(
                "Programs in the Programs folder belong to the system. Copy it somewhere else first.",
            ));
        }
        let path = Path::new(&object.id);
        let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let text = change_entry_text(&text, key, value);
        paths::write_atomic(path, text.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn set_position(&self, id: &str, x: i32, y: i32) -> Result<()> {
        let id = self.get(id)?.id;
        let text = |number: i32| {
            if x < 0 {
                String::new()
            } else {
                number.max(0).to_string()
            }
        };
        store::write(&id, "x", &text(x))?;
        store::write(&id, "y", &text(y))
    }

    pub fn menu(&self, id: &str) -> Result<Vec<MenuItem>> {
        let object = self.get(id)?;
        let mut menu: Vec<MenuItem> = Vec::new();
        let mut add = |action: &str, label: &str| {
            let label: Vec<String> = label.split('|').map(tr).collect();
            menu.push((action.to_owned(), label.join("|")));
        };
        if trash::is_inside(Path::new(&object.id)) {
            add("restore", "Restore");
            add("-", "-");
            add("settings", "Settings");
            add("delete", "Delete forever...");
            return Ok(menu);
        }
        let mut own = self.classes.menu(&object);
        let mut source = &object;
        // A shadow can do what its original can do.
        let original;
        if object.is_shadow {
            if let Ok(found) = self.get(&object.target) {
                original = found;
                let mut items = self.classes.menu(&original);
                items.append(&mut own);
                own = items;
                source = &original;
            }
        }
        if !source.is_folder || source.class == "TPShredder" {
            add("open", "Open|Open now");
        }
        let (opens, rest): (Vec<_>, Vec<_>) = own
            .into_iter()
            .partition(|(action, _)| action.starts_with("open:"));
        for (action, label) in &opens {
            add(action, label);
        }
        add("settings", "Open|Settings");
        for (action, label) in &rest {
            add(action, label);
        }
        if source.class == "TPDisk" {
            let drive = self.drive(&source.id)?;
            match (&drive.mounted_at, drive.removable) {
                (None, _) => add("mount", "Mount"),
                (Some(path), true) if path != Path::new("/") => add("eject", "Eject"),
                (Some(path), false) if path != Path::new("/") => add("unmount", "Unmount"),
                _ => {}
            }
        }
        if object.id == system::DESKTOP {
            return Ok(menu);
        }
        add("-", "-");
        if store::is_file(&object.id) {
            add("rename", "Rename");
            add("copy", "Make a copy");
        }
        add("shadow", "Create shadow");
        if store::is_file(&object.id) {
            if !object.is_template {
                add("template", "Make template");
            }
            add("-", "-");
            add("shred", "Shred");
        }
        Ok(menu)
    }

    // Changing things

    /// A place for new files. Folders that aren't real can't hold any.
    fn target_folder(&self, folder: &str) -> Result<PathBuf> {
        self.real_folder(folder).ok_or_else(|| {
            let title = self
                .get(folder)
                .map_or_else(|_| folder.to_owned(), |o| o.title);
            format!("{title} can't hold files")
        })
    }

    fn place(&self, path: &Path, x: i32, y: i32) {
        let id = text_of(path);
        // Old positions come from another folder, so they'd be wrong here.
        if let Err(error) = self.set_position(&id, x, y) {
            tracing::debug!("couldn't save where {id} sits: {error}");
        }
        self.touch_parent(path);
    }

    /// Makes a new object from a template.
    pub fn create(&self, template: &str, folder: &str, x: i32, y: i32) -> Result<String> {
        let source = self.get(template)?;
        if !source.is_template {
            return Err(format!("{} isn't a template", source.title));
        }
        let target = files::free_path(
            &self.target_folder(folder)?,
            &Path::new(&source.id)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy(),
        );
        files::copy(Path::new(&source.id), &target)?;
        self.place(&target, x, y);
        self.remember(Step::Created(vec![target.clone()]));
        Ok(text_of(&target))
    }

    pub fn make_template(&self, id: &str) -> Result<String> {
        let object = self.get(id)?;
        let dir = system::templates_dir();
        let path = if store::is_file(&object.id) && !object.is_shadow {
            let source = Path::new(&object.id);
            let name = source.file_name().unwrap_or_default().to_string_lossy();
            let path = files::free_path(&dir, &name);
            files::copy(source, &path)?;
            path
        } else {
            self.shadow(&object, &dir)?
        };
        self.place(&path, -1, -1);
        self.remember(Step::Created(vec![path.clone()]));
        Ok(text_of(&path))
    }

    pub fn rename(&self, id: &str, title: &str) -> Result<String> {
        let object = self.get(id)?;
        let title = title.trim();
        if title.is_empty() || title.contains('\n') {
            return Err("a name can't be empty".into());
        }
        if !store::is_file(&object.id) {
            store::write(&object.id, "title", title)?;
            self.touch_folders_of(&object);
            return Ok(object.id);
        }
        let from = Path::new(&object.id);
        check_not_vital(from)?;
        if matches!(object.class.as_str(), "TPProgram" | "TPLink") {
            self.change_entry(&object, "Name", title)?;
            self.touch_folders_of(&object);
            return Ok(object.id);
        }
        // The ".tpo" of a shadow never shows, so it shouldn't get lost either.
        let hidden_end = object.id.ends_with(".tpo") && object.is_shadow;
        if hidden_end {
            store::write(&object.id, "title", title)?;
            self.touch_folders_of(&object);
            return Ok(object.id);
        }
        files::check_name(title)?;
        let to = from.with_file_name(title);
        if to == from {
            return Ok(object.id);
        }
        self.relocate(from, &to)?;
        self.remember(Step::Moved(vec![(from.to_owned(), to.clone())]));
        Ok(text_of(&to))
    }

    /// Moves a file and keeps everything that points at it working.
    fn relocate(&self, from: &Path, to: &Path) -> Result<()> {
        files::move_to(from, to)?;
        for folder in self.shadows.moved(from, to) {
            self.touch(folder);
        }
        self.touch_parent(from);
        self.touch_parent(to);
        Ok(())
    }

    fn shadow(&self, object: &ObjectInfo, folder: &Path) -> Result<PathBuf> {
        let file = match object.id.strip_prefix("app:") {
            // Startup only understands real entries, so programs link to theirs.
            Some(_) => PathBuf::from(&object.path),
            None => PathBuf::from(&object.id),
        };
        if file.is_absolute() && !object.id.ends_with(".tpo") {
            return self.shadows.create(&file, folder);
        }
        let shadow_of = match object.target.as_str() {
            "" => object.id.clone(),
            target => target.to_owned(),
        };
        let name = object.title.replace(['/', '\0'], "-");
        let path = files::free_path(folder, &format!("{name}.tpo"));
        let descriptor = system::Descriptor {
            class: "TPShadow".into(),
            title: object.title.clone(),
            icon: object.icon.clone(),
            shadow_of,
            ..system::Descriptor::default()
        };
        let text = toml::to_string(&descriptor).map_err(|e| e.to_string())?;
        paths::write_atomic(&path, text.as_bytes())
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(path)
    }

    /// Drops objects on something. The action is "move", "copy", "shadow", or empty for
    /// whatever makes the most sense.
    pub fn drop_on(
        &self,
        sources: &[String],
        target: &str,
        action: &str,
        x: i32,
        y: i32,
    ) -> Result<Vec<String>> {
        if !["", "move", "copy", "shadow"].contains(&action) {
            return Err(format!("I don't know how to {action}"));
        }
        let mut target = self.get(target)?;
        if target.is_shadow && !target.target.is_empty() {
            target = self.get(&target.target)?;
        }
        if sources.is_empty() {
            return Ok(Vec::new());
        }
        if sources.iter().any(|id| system::canonical(id) == target.id) {
            return Err(tr("You can't drop something on itself."));
        }
        let objects: Vec<ObjectInfo> = sources
            .iter()
            .map(|id| self.get(id))
            .collect::<Result<_>>()?;
        let paths = || -> Result<Vec<PathBuf>> {
            objects
                .iter()
                .map(|object| match object.target.as_str() {
                    target if object.is_shadow && store::is_file(target) => Ok(target.into()),
                    _ if store::is_file(&object.path) => Ok(PathBuf::from(&object.path)),
                    _ => Err(format!("{} isn't a file", object.title)),
                })
                .collect()
        };
        match self.classes.on_drop(&target.class) {
            Drop::Refuse => Err(format!("{} doesn't take anything", target.title)),
            Drop::Shred => {
                let ids: Vec<String> = objects.into_iter().map(|object| object.id).collect();
                self.shred(&ids)?;
                Ok(Vec::new())
            }
            Drop::Print => {
                for path in paths()? {
                    printers::print(&target.title, &path)?;
                }
                Ok(Vec::new())
            }
            Drop::Run => {
                let files: Vec<String> = paths()?.iter().map(|path| text_of(path)).collect();
                run(&target, &files)?;
                Ok(Vec::new())
            }
            Drop::IntoFolder => {
                let mut action = action;
                if target.class == "TPDisk" {
                    drives::mount(&self.drive(&target.id)?)?;
                    if action.is_empty() {
                        action = "copy";
                    }
                }
                self.drop_into(&objects, &target, action, x, y)
            }
        }
    }

    fn drop_into(
        &self,
        objects: &[ObjectInfo],
        target: &ObjectInfo,
        action: &str,
        x: i32,
        y: i32,
    ) -> Result<Vec<String>> {
        let folder = self.target_folder(&target.id);
        let mut results = Vec::new();
        let mut moved = Vec::new();
        let mut made = Vec::new();
        let mut problem = None;
        for object in objects {
            let source = Path::new(&object.id);
            let is_file = store::is_file(&object.id);
            let here = if is_file {
                source
                    .parent()
                    .map(|p| system::canonical(&p.to_string_lossy()))
                    == Some(target.id.clone())
            } else {
                self.system
                    .get(&object.id)
                    .is_some_and(|system| system.folders.contains(&target.id))
            };
            // Moving inside of one folder only changes where the icon sits.
            if here && matches!(action, "" | "move") {
                if let Err(error) = self.set_position(&object.id, x, y) {
                    problem = Some(error);
                }
                results.push(object.id.clone());
                continue;
            }
            let done = folder.clone().and_then(|folder| {
                if object.is_template && action != "shadow" {
                    return Ok((self.create(&object.id, &target.id, x, y)?.into(), None));
                }
                if action == "shadow" || !is_file {
                    return Ok((self.shadow(object, &folder)?, Some(false)));
                }
                let name = source.file_name().unwrap_or_default().to_string_lossy();
                let to = files::free_path(&folder, &name);
                if action == "copy" {
                    files::copy(source, &to)?;
                    return Ok((to, Some(false)));
                }
                check_not_vital(source)?;
                self.relocate(source, &to)?;
                Ok((to, Some(true)))
            });
            match done {
                Ok((path, how)) => {
                    match how {
                        Some(true) => moved.push((source.to_owned(), path.clone())),
                        Some(false) => made.push(path.clone()),
                        // Creating from a template already remembered itself.
                        None => {}
                    }
                    self.place(&path, x, y);
                    results.push(text_of(&path));
                }
                Err(error) => problem = Some(error),
            }
        }
        if !moved.is_empty() {
            self.remember(Step::Moved(moved));
        }
        if !made.is_empty() {
            self.remember(Step::Created(made));
        }
        match problem {
            Some(error) => Err(error),
            None => Ok(results),
        }
    }

    pub fn shred(&self, ids: &[String]) -> Result<u32> {
        let mut paths = Vec::new();
        // Check everything first, so we don't stop halfway.
        for id in ids {
            let object = self.get(id)?;
            if !store::is_file(&object.id) {
                return Err(format!(
                    "{} is part of the system and can't be shredded",
                    object.title
                ));
            }
            let path = PathBuf::from(&object.id);
            check_not_vital(&path)?;
            paths.push(path);
        }
        let mut kept = Vec::new();
        let mut problem = None;
        for path in paths {
            match trash::put(&path) {
                Ok(place) => {
                    // Shadows of it follow along, so restoring fixes them too.
                    for folder in self.shadows.moved(&path, &place) {
                        self.touch(folder);
                    }
                    self.touch_parent(&path);
                    kept.push(place);
                }
                Err(error) => {
                    problem = Some(error);
                    break;
                }
            }
        }
        self.touch(system::SHREDDER);
        let token = if kept.is_empty() {
            0
        } else {
            self.remember(Step::Shredded(kept))
        };
        problem.map_or(Ok(token), Err)
    }

    fn put_back(&self, kept: &Path) -> Result<String> {
        let path = trash::restore(kept)?;
        for folder in self.shadows.moved(kept, &path) {
            self.touch(folder);
        }
        self.touch(system::SHREDDER);
        self.touch_parent(&path);
        Ok(text_of(&path))
    }

    /// Brings back what one `shred` call took away.
    pub fn restore(&self, token: u32) -> Result<Vec<String>> {
        let step = {
            let mut history = self.history.lock().unwrap_or_else(|e| e.into_inner());
            let index = history
                .steps
                .iter()
                .position(|(t, step)| *t == token && matches!(step, Step::Shredded(_)))
                .ok_or("that can't be restored anymore")?;
            history.steps.remove(index).1
        };
        self.reverse(step)
    }

    pub fn undo(&self) -> Result<Vec<String>> {
        let step = {
            let mut history = self.history.lock().unwrap_or_else(|e| e.into_inner());
            history
                .steps
                .pop()
                .ok_or_else(|| tr("There's nothing to undo."))?
                .1
        };
        self.reverse(step)
    }

    fn reverse(&self, step: Step) -> Result<Vec<String>> {
        match step {
            Step::Shredded(kept) => kept.iter().map(|kept| self.put_back(kept)).collect(),
            Step::Moved(moves) => moves
                .iter()
                .rev()
                .map(|(from, to)| {
                    self.relocate(to, from)?;
                    Ok(text_of(from))
                })
                .collect(),
            // Someone might have put work into it already, so it only goes to the shredder.
            Step::Created(made) => {
                for path in made
                    .iter()
                    .filter(|path| fs::symlink_metadata(path).is_ok())
                {
                    let kept = trash::put(path)?;
                    self.shadows.moved(path, &kept);
                    self.touch_parent(path);
                }
                self.touch(system::SHREDDER);
                Ok(Vec::new())
            }
        }
    }

    pub fn delete_forever(&self, ids: &[String]) -> Result<()> {
        for id in ids {
            let object = self.get(id)?;
            let path = Path::new(&object.id);
            if !store::is_file(&object.id) {
                return Err(format!(
                    "{} is part of the system and can't be deleted",
                    object.title
                ));
            }
            check_not_vital(path)?;
            if trash::is_inside(path) {
                trash::destroy(path)?;
            } else {
                files::delete(path)?;
            }
            self.shadows.forget(path);
            self.touch_parent(path);
        }
        Ok(())
    }

    pub fn empty_shredder(&self) -> Result<()> {
        self.touch(system::SHREDDER);
        let mut history = self.history.lock().unwrap_or_else(|e| e.into_inner());
        history
            .steps
            .retain(|(_, step)| !matches!(step, Step::Shredded(_)));
        trash::empty()
    }

    /// Runs a menu entry that isn't about windows. The answer is a path to open or a
    /// message to show, and it's often empty.
    pub fn act(&self, id: &str, action: &str) -> Result<String> {
        let mut object = self.get(id)?;
        let shadow = object.clone();
        if object.is_shadow && store::read(&object.id).is_empty() || action == "original" {
            if let Ok(original) = self.get(&object.target) {
                object = original;
            }
        }
        match action {
            "original" => {
                if object.id == shadow.id {
                    return Err(tr("The original is gone."));
                }
                Ok(Path::new(&object.path)
                    .parent()
                    .map(|parent| system::canonical(&parent.to_string_lossy()))
                    .unwrap_or_default())
            }
            "mount" => drives::mount(&self.drive(&object.id)?).map(|path| text_of(&path)),
            "unmount" | "eject" => {
                let drive = self.drive(&object.id)?;
                self.touch(system::DRIVES);
                if action == "eject" {
                    drives::eject(&drive)?;
                } else {
                    drives::unmount(&drive)?;
                }
                Ok(String::new())
            }
            "make-default" => printers::make_default(&object.title).map(|()| String::new()),
            "print" => {
                let printers = printers::list();
                let printer = printers
                    .iter()
                    .find(|printer| printer.is_default)
                    .or_else(|| printers.first())
                    .ok_or_else(|| tr("There's no printer set up yet."))?;
                printers::print(&printer.name, Path::new(&object.path))?;
                Ok(tr("Sent to the printer."))
            }
            "restore" => {
                let path = Path::new(&shadow.id);
                self.put_back(path)
            }
            "arrange" => {
                for item in self.list(&object.id)? {
                    self.set_position(&item.id, -1, -1)?;
                }
                self.touch(&object.id);
                Ok(String::new())
            }
            "wallpaper" => {
                let path = object.path.clone();
                Config::update(|config| config.desktop.wallpaper = path)?;
                Ok(String::new())
            }
            _ => self
                .classes
                .act(&object, action)
                .unwrap_or_else(|| Err(format!("{} can't do {action}", object.title))),
        }
    }

    /// Another program moved a file, and the file watcher noticed.
    pub fn noticed_move(&self, from: &Path, to: &Path) {
        for folder in self.shadows.moved(from, to) {
            self.touch(folder);
        }
    }
}

fn change_entry_text(text: &str, key: &str, value: &str) -> String {
    let mut out = Vec::new();
    let mut inside = false;
    let mut done = false;
    let line = format!("{key}={}", value.replace('\\', "\\\\"));
    for old in text.lines() {
        let trimmed = old.trim();
        if trimmed.starts_with('[') {
            if inside && !done {
                out.push(line.clone());
                done = true;
            }
            inside = trimmed == "[Desktop Entry]";
        } else if inside {
            let name = trimmed.split('=').next().unwrap_or_default().trim();
            // Translated names would hide the new one, so they go away too.
            if name == key || name.starts_with(&format!("{key}[")) {
                if !done {
                    out.push(line.clone());
                    done = true;
                }
                continue;
            }
        }
        out.push(old.to_owned());
    }
    if !done {
        if !inside {
            out.push("[Desktop Entry]".into());
        }
        out.push(line);
    }
    out.join("\n") + "\n"
}

fn run(target: &ObjectInfo, files: &[String]) -> Result<()> {
    let result = if target.class == "TPProgram" {
        let entry = DesktopEntry::read(Path::new(&target.path))
            .ok_or_else(|| format!("{} is broken", target.title))?;
        spawn::entry(&entry, files)
    } else {
        let mut words = vec![target.path.clone()];
        words.extend(files.iter().cloned());
        spawn::words(&words, None)
    };
    result.map_err(|e| format!("{}: {e}", target.title))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::Playground;

    #[test]
    fn patterns_match() {
        for (pattern, name, expected) in [
            ("*.txt", "Notes.TXT", true),
            ("*.txt", "notes.txt.bak", false),
            ("n?te*", "notes", true),
            ("*a*b*", "xxaxxbxx", true),
            ("", "", true),
            ("*", "anything", true),
            ("abc", "ab", false),
        ] {
            assert_eq!(matches(pattern, name), expected, "{pattern} {name}");
        }
    }

    #[test]
    fn changes_only_the_right_line() {
        let text =
            "[Desktop Entry]\nName=Old\nName[de]=Alt\nExec=a\n[Desktop Action x]\nName=Keep\n";
        let new = change_entry_text(text, "Name", "New");
        assert_eq!(
            new,
            "[Desktop Entry]\nName=New\nExec=a\n[Desktop Action x]\nName=Keep\n"
        );
        let new = change_entry_text(text, "Path", "/tmp");
        assert!(new.contains("Exec=a\nPath=/tmp\n[Desktop Action x]"));
    }

    /// This is the milestone's checklist: create, drag in, shadow, shred, restore.
    #[test]
    fn the_whole_story() {
        let play = Playground::new("story");
        let model = Model::new();
        let place = play.dir.to_str().unwrap();
        let template = |class: &str| {
            let list = model.list(system::TEMPLATES).unwrap();
            list.into_iter().find(|o| o.class == class).unwrap().id
        };
        let folder = model.create(&template("TPFolder"), place, 40, 50).unwrap();
        assert_eq!(
            (model.get(&folder).unwrap().x, model.get(&folder).unwrap().y),
            (40, 50)
        );
        let note = text_of(&play.file("note.txt", "hello"));
        let inside = model
            .drop_on(std::slice::from_ref(&note), &folder, "", 10, 10)
            .unwrap()
            .remove(0);
        assert!(!Path::new(&note).exists());
        let shadow = model
            .drop_on(std::slice::from_ref(&inside), place, "shadow", 5, 5)
            .unwrap()
            .remove(0);
        assert!(model.get(&shadow).unwrap().is_shadow);
        assert_eq!(fs::read_to_string(&shadow).unwrap(), "hello");

        let token = model.shred(std::slice::from_ref(&inside)).unwrap();
        assert!(!Path::new(&inside).exists());
        assert_eq!(model.restore(token).unwrap(), std::slice::from_ref(&inside));
        assert_eq!(fs::read_to_string(&shadow).unwrap(), "hello");
        assert!(model.restore(token).is_err());

        // Renaming keeps the shadow alive, and undo brings the old name back.
        let renamed = model.rename(&inside, "other.txt").unwrap();
        assert_eq!(fs::read_to_string(&shadow).unwrap(), "hello");
        assert_eq!(model.undo().unwrap(), std::slice::from_ref(&inside));
        assert!(!Path::new(&renamed).exists());
        assert!(!model.take_touched().is_empty());
    }

    #[test]
    fn protects_important_places() {
        let _play = Playground::new("vital");
        let model = Model::new();
        for id in [
            text_of(&paths::home()),
            text_of(&paths::desktop_dir()),
            "/".into(),
        ] {
            assert!(model.shred(std::slice::from_ref(&id)).is_err(), "{id}");
            assert!(
                model.delete_forever(std::slice::from_ref(&id)).is_err(),
                "{id}"
            );
        }
        for id in ["tp:shredder", "tp:drives", "tp:system"] {
            assert!(model.shred(&[id.into()]).is_err());
            assert!(model.delete_forever(&[id.into()]).is_err());
        }
        assert!(model.get("/etc/../etc").is_err());
    }

    #[test]
    fn every_system_object_works() {
        let _play = Playground::new("system");
        let model = Model::new();
        let desktop = model.list(system::DESKTOP).unwrap();
        assert!(desktop.iter().any(|object| object.id == system::SHREDDER));
        for object in desktop.iter().chain(&model.list("tp:system").unwrap()) {
            assert!(!model.menu(&object.id).unwrap().is_empty(), "{}", object.id);
            assert!(
                !model.pages(&object.id).unwrap().is_empty(),
                "{}",
                object.id
            );
            model.settings(&object.id).unwrap();
            if object.is_folder {
                model.list(&object.id).unwrap();
            }
        }
    }

    #[test]
    fn system_objects_can_have_shadows() {
        let play = Playground::new("tpo");
        let model = Model::new();
        let place = play.dir.to_str().unwrap();
        let ids = model
            .drop_on(&["tp:shredder".into()], place, "", 1, 2)
            .unwrap();
        let shadow = model.get(&ids[0]).unwrap();
        assert!(shadow.is_shadow);
        assert_eq!(shadow.target, "tp:shredder");
        // Dropping on the shadow does what dropping on the real thing would do.
        let file = play.file("bye.txt", "");
        model
            .drop_on(&[text_of(&file)], &shadow.id, "", 0, 0)
            .unwrap();
        assert!(!file.exists());
        model.shred(&[shadow.id]).unwrap();
        assert!(model.get("tp:shredder").is_ok());
    }
}
