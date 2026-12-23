//! Tests for the project rules in doc/architecture.md.
#![cfg(test)]

use std::fs;
use std::path::PathBuf;

use crate::root;

/// Crates that talk to C or hardware directly may use unsafe code. None do yet.
const UNSAFE_ALLOWED: [&str; 0] = [];

fn crates() -> Vec<(String, PathBuf)> {
    fs::read_dir(root().join("crates"))
        .unwrap()
        .map(|entry| entry.unwrap())
        .map(|entry| (entry.file_name().into_string().unwrap(), entry.path()))
        .collect()
}

#[test]
fn only_tp_session_may_use_tp_wm() {
    for (name, path) in crates() {
        let text = fs::read_to_string(path.join("Cargo.toml")).unwrap();
        let manifest: toml::Table = toml::from_str(&text).unwrap();
        let uses_wm = ["dependencies", "dev-dependencies", "build-dependencies"]
            .iter()
            .filter_map(|section| manifest.get(*section)?.as_table())
            .any(|section| section.contains_key("tp-wm"));
        assert!(!uses_wm || name == "tp-session", "{name} depends on tp-wm");
    }
}

#[test]
fn crates_forbid_unsafe_code() {
    for (name, path) in crates() {
        if UNSAFE_ALLOWED.contains(&name.as_str()) {
            continue;
        }
        let src = path.join("src");
        let mut roots = vec![src.join("main.rs"), src.join("lib.rs")];
        if let Ok(bins) = fs::read_dir(src.join("bin")) {
            roots.extend(bins.map(|bin| bin.unwrap().path()));
        }
        for file in roots.iter().filter(|file| file.exists()) {
            let text = fs::read_to_string(file).unwrap();
            assert!(
                text.contains("#![forbid(unsafe_code)]"),
                "{} doesn't forbid unsafe code",
                file.display()
            );
        }
    }
}
