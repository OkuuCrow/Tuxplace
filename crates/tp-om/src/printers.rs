//! Printers, through the command line tools that come with CUPS.

use std::path::Path;
use std::process::Command;

use crate::Result;

#[derive(Clone, Debug, PartialEq)]
pub struct Printer {
    pub name: String,
    pub is_default: bool,
}

fn run(program: &str, args: &[&str]) -> Result<String> {
    let output = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

pub fn list() -> Vec<Printer> {
    let default = run("lpstat", &["-d"]).unwrap_or_default();
    let default = default.rsplit(": ").next().unwrap_or_default().trim();
    run("lpstat", &["-e"])
        .unwrap_or_default()
        .lines()
        .map(|name| Printer {
            name: name.trim().to_owned(),
            is_default: name.trim() == default,
        })
        .filter(|printer| !printer.name.is_empty())
        .collect()
}

pub fn print(printer: &str, file: &Path) -> Result<()> {
    let file = file.to_string_lossy();
    run("lp", &["-d", printer, "--", &file]).map(|_| ())
}

pub fn make_default(printer: &str) -> Result<()> {
    run("lpoptions", &["-d", printer]).map(|_| ())
}
