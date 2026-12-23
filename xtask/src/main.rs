//! Project chores for Tuxplace. Run them with `cargo xtask <command>`.
#![forbid(unsafe_code)]

mod audit;
mod ci;
mod distro;
mod install;
mod names;
mod package;
mod pot;
mod rules;
mod shots;

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use clap::{Parser, Subcommand};
use distro::Distro;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

#[derive(Parser)]
#[command(name = "cargo xtask", about = "Project chores for Tuxplace")]
struct Cli {
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Check every dependency against each distro's repos and the Rust 1.85 limit
    DepAudit {
        /// Only check these distros (the report is only saved when all are checked)
        #[arg(long, value_enum)]
        only: Vec<Distro>,
    },
    /// Build and test inside a container for each distro
    Ci {
        /// Only run these distros
        #[arg(long, value_enum)]
        only: Vec<Distro>,
    },
    /// Run formatting, lints, tests and cargo-deny on this machine
    Check,
    /// Look for names we must not ship
    CheckNames,
    /// Install the desktop on this computer, or take it out again
    Install(install::Options),
    /// Make a package for each distro
    Package {
        /// Only make packages for these distros
        #[arg(long, value_enum)]
        only: Vec<Distro>,
    },
    /// Collect all visible texts for translators
    Pot,
    /// Compare pictures of the desktop with the saved ones
    ScreenshotDiff {
        /// Save new pictures instead of comparing
        #[arg(long)]
        update: bool,
    },
}

fn main() -> ExitCode {
    let result = match Cli::parse().task {
        Task::DepAudit { only } => audit::run(&Distro::pick(&only)),
        Task::Ci { only } => ci::run(&Distro::pick(&only)),
        Task::Check => ci::check(),
        Task::CheckNames => names::run(),
        Task::Install(options) => install::run(&options),
        Task::Package { only } => package::run(&Distro::pick(&only)),
        Task::Pot => pot::run(),
        Task::ScreenshotDiff { update } => shots::run(update),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The top folder of the repo.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits inside the repo")
        .to_path_buf()
}

/// Runs a command and turns a failing exit code into an error.
fn run(command: &mut Command) -> Result<()> {
    let status = command
        .status()
        .map_err(|e| format!("could not start {command:?}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{command:?} failed with {status}").into())
    }
}
