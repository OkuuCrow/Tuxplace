//! `cargo xtask pot`: collects every text that people can see into `po/tuxplace.pot`.
//! Translators start from that file.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::{root, Result};

const POT: &str = "po/tuxplace.pot";
/// These keys in the settings pages hold text. The others are for the program.
const VISIBLE: [&str; 5] = ["label", "minor", "tab", "text", "title"];

type Texts = BTreeMap<String, BTreeSet<String>>;

pub fn run() -> Result<()> {
    let target = root().join(POT);
    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder)?;
    }
    let texts = collect()?;
    fs::write(&target, pot(&texts))?;
    println!("Saved {} texts in {POT}.", texts.len());
    Ok(())
}

fn collect() -> Result<Texts> {
    let mut texts = Texts::new();
    let mut files = Vec::new();
    find(&root().join("crates"), "rs", &mut files)?;
    find(&root().join("data/notebook"), "toml", &mut files)?;
    for file in files {
        let text = fs::read_to_string(&file)?;
        let place = file.strip_prefix(root())?.display().to_string();
        let found = if file.extension().is_some_and(|end| end == "rs") {
            from_rust(&text)
        } else {
            let mut found = Vec::new();
            from_toml("", &toml::from_str(&text)?, &mut found);
            found
        };
        for text in found.into_iter().filter(|text| !text.is_empty()) {
            texts.entry(text).or_default().insert(place.clone());
        }
    }
    Ok(texts)
}

fn find(folder: &Path, end: &str, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            // Nobody sees the texts in tests.
            if !path.ends_with("tests") {
                find(&path, end, files)?;
            }
        } else if path.extension().is_some_and(|found| found == end) {
            files.push(path);
        }
    }
    files.sort();
    Ok(())
}

fn from_toml(key: &str, value: &toml::Value, found: &mut Vec<String>) {
    match value {
        toml::Value::String(text) if VISIBLE.contains(&key) => found.push(text.clone()),
        toml::Value::Table(table) => {
            for (key, value) in table {
                from_toml(key, value, found);
            }
        }
        // Each option is a pair of what gets saved and what people see.
        toml::Value::Array(list) if key == "options" => found.extend(
            list.iter()
                .filter_map(|pair| Some(pair.get(1)?.as_str()?.to_owned())),
        ),
        toml::Value::Array(list) => list.iter().for_each(|item| from_toml("", item, found)),
        _ => {}
    }
}

/// `tr("this")` is easy. `tr(name)` means that the text comes from a table somewhere in the
/// same file, so then I take everything that looks like it's meant for people.
fn from_rust(code: &str) -> Vec<String> {
    let code = code.split("#[cfg(test)]").next().unwrap_or_default();
    let (literals, rest) = literals(code);
    let mut direct = BTreeSet::new();
    let mut from_tables = false;
    for (at, _) in rest.match_indices("tr(") {
        if rest[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let inside = rest[at + 3..].trim_start_matches('&');
        match inside
            .strip_prefix('\u{1}')
            .and_then(|text| text.split_once('\u{1}'))
        {
            Some((number, _)) => _ = direct.insert(number.to_owned()),
            None => from_tables = true,
        }
    }
    literals
        .into_iter()
        .enumerate()
        .filter(|(index, text)| {
            direct.contains(&index.to_string()) || (from_tables && for_people(text))
        })
        .map(|(_, text)| text)
        .collect()
}

fn for_people(text: &str) -> bool {
    let first = text.trim_start_matches(['_', '\u{201c}']).chars().next();
    first.is_some_and(char::is_uppercase)
        && text.chars().any(char::is_lowercase)
        && !text.contains("::")
        && !text.contains(['{', '\n'])
        // Names like `TPFolder` and `ActiveState` belong to programs.
        && (text.contains(' ') || !text.chars().skip(2).any(char::is_uppercase))
}

/// Takes the strings out of Rust code. In what's left, each one is just its number.
fn literals(code: &str) -> (Vec<String>, String) {
    let (mut found, mut rest) = (Vec::new(), String::new());
    let mut chars = code.chars().peekable();
    let mut before = ' ';
    while let Some(c) = chars.next() {
        match c {
            '/' if chars.peek() == Some(&'/') => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            // The characters '"' and '\"' don't start a string.
            '\'' if chars.peek() == Some(&'"') => {
                chars.next();
            }
            '\'' if chars.peek() == Some(&'\\') => {
                chars.next();
                chars.next();
            }
            '"' => {
                let mut text = String::new();
                while let Some(c) = chars.next().filter(|&c| c != '"') {
                    if c != '\\' || before == 'r' {
                        text.push(c);
                        continue;
                    }
                    match chars.next() {
                        Some('n') => text.push('\n'),
                        Some('t') => text.push('\t'),
                        Some('\n') => while chars.next_if(|c| c.is_whitespace()).is_some() {},
                        Some('u') => {
                            let code: String =
                                chars.by_ref().skip(1).take_while(|&c| c != '}').collect();
                            text.extend(
                                u32::from_str_radix(&code, 16).ok().and_then(char::from_u32),
                            );
                        }
                        Some(other) => text.push(other),
                        None => {}
                    }
                }
                rest.push_str(&format!("\u{1}{}\u{1}", found.len()));
                found.push(text);
            }
            // Spaces don't matter, and without them `tr(\n    "x"` is easy to find.
            c if c.is_whitespace() => {}
            c => rest.push(c),
        }
        before = c;
    }
    (found, rest)
}

fn quoted(text: &str) -> String {
    let text = text
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\t', "\\t");
    format!("\"{text}\"")
}

fn pot(texts: &Texts) -> String {
    let mut out = String::from(
        "# Every text in Tuxplace. `cargo xtask pot` makes this file.\n\
         msgid \"\"\nmsgstr \"\"\n\
         \"Project-Id-Version: tuxplace\\n\"\n\
         \"MIME-Version: 1.0\\n\"\n\
         \"Content-Type: text/plain; charset=UTF-8\\n\"\n\
         \"Content-Transfer-Encoding: 8bit\\n\"\n",
    );
    for (text, places) in texts {
        out.push('\n');
        for place in places {
            out.push_str(&format!("#: {place}\n"));
        }
        out.push_str(&format!("msgid {}\nmsgstr \"\"\n", quoted(text)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_texts_in_code() {
        let code = r#"
            let a = tr("Hello \"you\""); // tr("not this")
            let b = tr(
                "One \
                 line",
            );
            let c = '"'; let d = attr("Nope"); let e = "Also nope";
        "#;
        assert_eq!(from_rust(code), ["Hello \"you\"", "One line"]);
        let table = r#"const A: [(&str, &str); 1] = [("some-id", "Real text")]; tr(name);"#;
        assert_eq!(from_rust(table), ["Real text"]);
    }

    #[test]
    fn the_saved_file_is_fresh() {
        let saved = fs::read_to_string(root().join(POT)).unwrap();
        assert!(
            saved == pot(&collect().unwrap()),
            "some texts changed, so run `cargo xtask pot`"
        );
    }
}
