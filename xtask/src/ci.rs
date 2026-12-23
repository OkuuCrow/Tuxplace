//! `cargo xtask check` runs the checks here. `cargo xtask ci` runs them in containers.

use std::fs::{self, File};
use std::os::unix::fs::MetadataExt;
use std::process::Command;
use std::thread;
use std::time::Instant;

use crate::distro::{engine, Distro};
use crate::{root, Result};

/// Everything a change has to pass, using the Rust that's installed on this machine.
pub fn check() -> Result<()> {
    let steps: [&[&str]; 5] = [
        &["fmt", "--all", "--check"],
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
        ],
        &["test", "--workspace", "--locked"],
        // Building the probe for real makes the linker look for every C library.
        &["build", "--package", "dep-probe", "--locked"],
        &["deny", "--locked", "check"],
    ];
    for step in steps {
        println!("==> cargo {}", step.join(" "));
        crate::run(Command::new(env!("CARGO")).args(step).current_dir(root()))?;
    }
    crate::names::run()
}

pub fn run_all(distros: &[Distro], job: impl Fn(Distro) -> Result<()> + Sync) -> Result<()> {
    let failed: Vec<_> = thread::scope(|scope| {
        let jobs: Vec<_> = distros
            .iter()
            .map(|&distro| {
                let job = &job;
                let handle = scope.spawn(move || {
                    let start = Instant::now();
                    let result = job(distro);
                    let seconds = start.elapsed().as_secs();
                    match &result {
                        Ok(()) => println!("{:<11} passed in {seconds}s", distro.name()),
                        Err(e) => println!("{:<11} FAILED in {seconds}s: {e}", distro.name()),
                    }
                    result.is_ok()
                });
                (distro, handle)
            })
            .collect();
        jobs.into_iter()
            .filter_map(|(distro, handle)| {
                (!handle.join().unwrap_or(false)).then_some(distro.name())
            })
            .collect()
    });
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("failed on: {}", failed.join(", ")).into())
    }
}

/// Builds each distro's image, then runs `cargo xtask check` inside it.
pub fn run(distros: &[Distro]) -> Result<()> {
    let engine = engine()?;
    // The containers run side by side, so they share the CPU instead of fighting for it.
    let cores = thread::available_parallelism().map_or(2, usize::from);
    let jobs = (cores / distros.len()).max(1).to_string();
    run_all(distros, |distro| one(&engine, distro, &jobs))
}

/// Builds the container image with every library in it, and returns its name.
pub fn image(engine: &str, distro: Distro, log: &File) -> Result<String> {
    let tag = format!("tuxplace-ci:{}", distro.name());
    let mut build = Command::new(engine);
    build
        .args(["build", "--tag", &tag, "--file", distro.containerfile()])
        .args(["--build-arg", &format!("BASE={}", distro.image()), "ci"])
        .current_dir(root())
        .stdout(log.try_clone()?)
        .stderr(log.try_clone()?);
    crate::run(&mut build)?;
    Ok(tag)
}

fn one(engine: &str, distro: Distro, jobs: &str) -> Result<()> {
    let root = root();
    let folder = root.join("target/ci").join(distro.name());
    let cargo_home = root.join("target/ci/cargo-home");
    fs::create_dir_all(&folder)?;
    fs::create_dir_all(&cargo_home)?;
    let log_path = folder.join("log.txt");
    let log = File::create(&log_path)?;
    let see_log = |e| format!("{e}\n    the full log is in {}", log_path.display());

    let tag = image(engine, distro, &log).map_err(see_log)?;

    // Rootless podman already maps root to the normal user. Docker needs to be told.
    let owner = fs::metadata(&root)?;
    let user = if engine.ends_with("podman") {
        "0:0".to_owned()
    } else {
        format!("{}:{}", owner.uid(), owner.gid())
    };
    let mut check = Command::new(engine);
    check
        .args(["run", "--rm", "--security-opt", "label=disable"])
        .args(["--user", &user])
        .args(["--volume", &format!("{}:/src:ro", root.display())])
        .args(["--volume", &format!("{}:/build", folder.display())])
        .args(["--volume", &format!("{}:/cargo", cargo_home.display())])
        .args(["--env", "HOME=/build"])
        .args(["--env", "CARGO_HOME=/cargo"])
        .args(["--env", "CARGO_TARGET_DIR=/build/target"])
        // Without these, the six build folders take up more than 20 GB.
        .args(["--env", "CARGO_PROFILE_DEV_DEBUG=0"])
        .args(["--env", "CARGO_INCREMENTAL=0"])
        .args(["--env", &format!("CARGO_BUILD_JOBS={jobs}")])
        .args(["--workdir", "/src", &tag, "cargo", "xtask", "check"])
        .stdout(log.try_clone()?)
        .stderr(log);
    crate::run(&mut check).map_err(see_log)?;
    Ok(())
}
