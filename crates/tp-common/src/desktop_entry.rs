//! Reads `.desktop` files, which is how Linux apps describe themselves.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::{i18n, paths};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesktopEntry {
    /// Like `firefox.desktop`.
    pub id: String,
    pub path: PathBuf,
    pub kind: String,
    pub name: String,
    pub comment: String,
    pub icon: String,
    pub exec: String,
    pub try_exec: String,
    pub working_dir: String,
    pub url: String,
    pub wm_class: String,
    pub terminal: bool,
    pub hidden: bool,
    pub no_display: bool,
    pub categories: Vec<String>,
    pub mime_types: Vec<String>,
    pub only_show_in: Vec<String>,
    pub not_show_in: Vec<String>,
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

impl DesktopEntry {
    pub fn read(path: &Path) -> Option<Self> {
        let text = fs::read_to_string(path).ok()?;
        let mut entry = Self::parse(&text)?;
        entry.id = path.file_name()?.to_string_lossy().into_owned();
        entry.path = path.to_owned();
        Some(entry)
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut keys = BTreeMap::new();
        let mut inside = false;
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                inside = line == "[Desktop Entry]";
            } else if inside && !line.starts_with('#') {
                if let Some((key, value)) = line.split_once('=') {
                    keys.entry(key.trim()).or_insert_with(|| value.trim());
                }
            }
        }
        let plain = |key: &str| keys.get(key).map(|v| unescape(v)).unwrap_or_default();
        let translated = |key: &str| {
            i18n::languages()
                .iter()
                .find_map(|lang| keys.get(format!("{key}[{lang}]").as_str()))
                .or_else(|| keys.get(key))
                .map(|v| unescape(v))
                .unwrap_or_default()
        };
        let list = |key: &str| {
            plain(key)
                .split(';')
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let entry = Self {
            kind: plain("Type"),
            name: translated("Name"),
            comment: translated("Comment"),
            icon: translated("Icon"),
            exec: plain("Exec"),
            try_exec: plain("TryExec"),
            working_dir: plain("Path"),
            url: plain("URL"),
            wm_class: plain("StartupWMClass"),
            terminal: plain("Terminal") == "true",
            hidden: plain("Hidden") == "true",
            no_display: plain("NoDisplay") == "true",
            categories: list("Categories"),
            mime_types: list("MimeType"),
            only_show_in: list("OnlyShowIn"),
            not_show_in: list("NotShowIn"),
            ..Self::default()
        };
        (!entry.name.is_empty()).then_some(entry)
    }

    /// Whether this belongs in our Programs folder.
    pub fn is_shown(&self) -> bool {
        let ours = |list: &[String]| list.iter().any(|name| name == "Tuxplace");
        self.kind == "Application"
            && !self.hidden
            && !self.no_display
            && self.allowed_here(ours)
            && self.is_installed()
    }

    /// Whether an autostart entry should run in our session.
    pub fn should_autostart(&self) -> bool {
        let ours = |list: &[String]| list.iter().any(|name| name == "Tuxplace");
        !self.hidden && self.allowed_here(ours) && self.is_installed()
    }

    fn allowed_here(&self, ours: impl Fn(&[String]) -> bool) -> bool {
        (self.only_show_in.is_empty() || ours(&self.only_show_in)) && !ours(&self.not_show_in)
    }

    fn is_installed(&self) -> bool {
        self.try_exec.is_empty()
            || Path::new(&self.try_exec).is_file()
            || paths::find_program(&self.try_exec).is_some()
    }

    /// Our folder for this program, based on its categories.
    pub fn group(&self) -> &'static str {
        const GROUPS: [(&str, &str); 14] = [
            ("Game", "Games"),
            ("Network", "Internet"),
            ("WebBrowser", "Internet"),
            ("Email", "Internet"),
            ("Development", "Development"),
            ("Office", "Office"),
            ("Graphics", "Graphics"),
            ("AudioVideo", "Multimedia"),
            ("Audio", "Multimedia"),
            ("Video", "Multimedia"),
            ("Education", "Office"),
            ("Science", "Office"),
            ("Settings", "Utilities"),
            ("System", "Utilities"),
        ];
        GROUPS
            .iter()
            .find(|(category, _)| self.categories.iter().any(|c| c == category))
            .map_or("Utilities", |(_, group)| group)
    }

    /// Turns `Exec` into a real command with the files filled in. There can be more than
    /// one, because some apps can only open one file at a time.
    pub fn commands(&self, files: &[String]) -> Vec<Vec<String>> {
        let words = split_words(&self.exec);
        let single = words.iter().any(|word| word == "%f" || word == "%u");
        if single && files.len() > 1 {
            return files
                .iter()
                .map(|file| self.fill_in(&words, std::slice::from_ref(file)))
                .collect();
        }
        vec![self.fill_in(&words, files)]
    }

    fn fill_in(&self, words: &[String], files: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        let mut used_files = false;
        for word in words {
            match word.as_str() {
                "%f" | "%u" | "%F" | "%U" => {
                    used_files = true;
                    out.extend(files.iter().cloned());
                }
                "%i" if !self.icon.is_empty() => {
                    out.extend(["--icon".to_owned(), self.icon.clone()]);
                }
                "%i" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => {}
                "%c" => out.push(self.name.clone()),
                "%k" => out.push(self.path.to_string_lossy().into_owned()),
                _ => out.push(self.fill_word(word, files, &mut used_files)),
            }
        }
        // Dropping a file on a program should work even if it never asked for files.
        if !used_files {
            out.extend(files.iter().cloned());
        }
        out
    }

    fn fill_word(&self, word: &str, files: &[String], used_files: &mut bool) -> String {
        let mut out = String::new();
        let mut chars = word.chars();
        while let Some(c) = chars.next() {
            if c != '%' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('%') => out.push('%'),
                Some('f' | 'u' | 'F' | 'U') => {
                    *used_files = true;
                    out.push_str(files.first().map_or("", String::as_str));
                }
                Some('c') => out.push_str(&self.name),
                Some('k') => out.push_str(&self.path.to_string_lossy()),
                _ => {}
            }
        }
        out
    }
}

/// Splits a command into words. Double and single quotes keep words together.
pub fn split_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quote = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (Some('\''), _) => word.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                started = true;
            }
            (_, '\\') => {
                if let Some(next) = chars.next() {
                    word.push(next);
                    started = true;
                }
            }
            (None, c) if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            _ => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// Every installed program, sorted by name. The user's own entries win over system ones.
pub fn installed() -> Vec<DesktopEntry> {
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for dir in paths::xdg_data_dirs() {
        collect(&dir.join("applications"), "", &mut seen, &mut entries, 0);
    }
    entries.retain(DesktopEntry::is_shown);
    entries.sort_by_key(|entry| entry.name.to_lowercase());
    entries
}

fn collect(
    dir: &Path,
    prefix: &str,
    seen: &mut HashSet<String>,
    entries: &mut Vec<DesktopEntry>,
    depth: u8,
) {
    for file in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = file.path();
        let name = file.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            if depth < 4 {
                let prefix = format!("{prefix}{name}-");
                collect(&path, &prefix, seen, entries, depth + 1);
            }
        } else if name.ends_with(".desktop") && seen.insert(format!("{prefix}{name}")) {
            if let Some(mut entry) = DesktopEntry::read(&path) {
                entry.id = format!("{prefix}{name}");
                entries.push(entry);
            }
        }
    }
}

/// Finds one entry by its id, like `firefox.desktop`.
pub fn find(id: &str) -> Option<DesktopEntry> {
    if id.contains('/') {
        return DesktopEntry::read(Path::new(id));
    }
    paths::xdg_data_dirs()
        .iter()
        .map(|dir| dir.join("applications").join(id))
        .find_map(|path| DesktopEntry::read(&path))
        .or_else(|| installed().into_iter().find(|entry| entry.id == id))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
[Desktop Entry]
Type=Application
Name=Text Editor
Exec=edit --title \"My \\\"Editor\\\"\" %F
Categories=Utility;TextEditor;
[Desktop Action new]
Name=Wrong";

    #[test]
    fn parses_only_the_main_section() {
        let entry = DesktopEntry::parse(SAMPLE).unwrap();
        assert_eq!(entry.name, "Text Editor");
        assert_eq!(entry.group(), "Utilities");
        assert!(entry.is_shown());
    }

    #[test]
    fn splits_like_a_shell() {
        assert_eq!(split_words("a 'b c'  \"d\" \"\""), ["a", "b c", "d", ""]);
        assert_eq!(split_words(r"a\ b c"), ["a b", "c"]);
    }

    #[test]
    fn fills_in_files() {
        let mut entry = DesktopEntry {
            exec: "view --file=%f 100%%".into(),
            ..DesktopEntry::default()
        };
        let file = |name: &str| name.to_owned();
        assert_eq!(
            entry.commands(&[file("/a b")]),
            [["view", "--file=/a b", "100%"]]
        );
        entry.exec = "view %f".into();
        assert_eq!(entry.commands(&[file("1"), file("2")]).len(), 2);
        entry.exec = "view %F".into();
        assert_eq!(
            entry.commands(&[file("1"), file("2")]),
            [["view", "1", "2"]]
        );
        entry.exec = "view".into();
        assert_eq!(entry.commands(&[file("1")]), [["view", "1"]]);
    }
}
