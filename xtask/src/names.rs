//! `cargo xtask check-names`: makes sure we never ship a name that isn't ours.

use std::fs;
use std::path::Path;

use crate::{root, Result};

/// Everything here either ships or ends up inside something that ships.
const SHIPPED: [&str; 6] = [
    "Cargo.toml",
    "LICENSES",
    "crates",
    "data",
    "install.sh",
    "packaging",
];

/// These only count as whole words, so "warped" or "timewarp" are fine.
const WORDS: [&str; 5] = ["ibm", "launchpad", "warp", "warpcenter", "wps"];

/// These count anywhere.
const PHRASES: [&str; 2] = ["os/2", "workplace shell"];

pub fn run() -> Result<()> {
    let mut problems = Vec::new();
    for path in SHIPPED.map(|name| root().join(name)) {
        if path.exists() {
            scan(&path, &mut problems)?;
        }
    }
    let readme = fs::read_to_string(root().join("README.md"))?.to_lowercase();
    if readme.matches("os/2").count() > 1 {
        problems.push("README.md: may mention the original system only once".to_owned());
    }
    if problems.is_empty() {
        println!("No forbidden names found.");
        Ok(())
    } else {
        Err(format!("found names we can't ship:\n  {}", problems.join("\n  ")).into())
    }
}

fn scan(path: &Path, problems: &mut Vec<String>) -> Result<()> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if let Some(bad) = forbidden(&name) {
        problems.push(format!("{}: the file name has \"{bad}\"", path.display()));
    }
    if path.is_dir() {
        for entry in fs::read_dir(path)? {
            scan(&entry?.path(), problems)?;
        }
    } else if let Ok(text) = String::from_utf8(fs::read(path)?) {
        for (number, line) in text.lines().enumerate() {
            if let Some(bad) = forbidden(line) {
                problems.push(format!("{}:{}: \"{bad}\"", path.display(), number + 1));
            }
        }
    }
    Ok(())
}

fn forbidden(text: &str) -> Option<&'static str> {
    let text = text.to_lowercase();
    let mut words = text.split(|c: char| !c.is_alphanumeric());
    PHRASES
        .into_iter()
        .find(|phrase| text.contains(phrase))
        .or_else(|| words.find_map(|word| WORDS.into_iter().find(|bad| *bad == word)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catches_forbidden_names() {
        assert_eq!(forbidden("Welcome to OS/2!"), Some("os/2"));
        assert_eq!(forbidden("the_warp_theme"), Some("warp"));
        assert_eq!(forbidden("Workplace Shell"), Some("workplace shell"));
    }

    #[test]
    fn leaves_normal_words_alone() {
        assert_eq!(forbidden("a warped tile in TuxPad"), None);
    }

    #[test]
    fn repo_is_clean() {
        run().unwrap();
    }
}
