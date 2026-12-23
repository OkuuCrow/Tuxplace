//! `cargo xtask dep-audit`: is every dependency really available on every distro?
//!
//! System packages get looked up in the live repos. Rust crates work differently: Arch
//! and openSUSE don't package them at all, so we bundle every crate with `cargo vendor`.
//! For crates, the audit checks that each one allows our oldest supported Rust.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::process::Command;
use std::thread;

use serde::Deserialize;

use crate::distro::{engine, Distro};
use crate::{root, Result};

/// Marks a library we build from source because the distro doesn't have it.
const VENDORED: &str = "vendored";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    package: Vec<Package>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Package {
    r#use: String,
    what: String,
    debian: String,
    arch: String,
    opensuse: String,
    leap: Option<String>,
    fedora: String,
}

impl Package {
    fn name_on(&self, distro: Distro) -> &str {
        match distro {
            Distro::Debian13 => &self.debian,
            Distro::Arch => &self.arch,
            Distro::Tumbleweed => &self.opensuse,
            Distro::Leap16 => self.leap.as_ref().unwrap_or(&self.opensuse),
            Distro::Fedora44 | Distro::Fedora45 => &self.fedora,
        }
    }
}

type Versions = BTreeMap<String, String>;

pub fn run(distros: &[Distro]) -> Result<()> {
    let text = std::fs::read_to_string(root().join("ci/deps.toml"))?;
    let manifest: Manifest = toml::from_str(&text)?;
    let engine = engine()?;

    // Each distro gets its own thread, since they're all just waiting on downloads.
    let found: Vec<Result<Versions>> = thread::scope(|scope| {
        let jobs: Vec<_> = distros
            .iter()
            .map(|&distro| {
                let (engine, manifest) = (&engine, &manifest);
                scope.spawn(move || query(engine, distro, manifest))
            })
            .collect();
        jobs.into_iter()
            .map(|job| job.join().expect("audit thread panicked"))
            .collect()
    });
    let found = found.into_iter().collect::<Result<Vec<_>>>()?;

    let (table, mut problems) = package_table(&manifest, distros, &found);
    let (crates, too_new) = check_crates()?;
    problems.extend(too_new);

    let report = format!(
        "# Dependency audit\n\n\
         `cargo xtask dep-audit` writes this file, so don't edit it by hand.\n\n\
         ## System packages\n\n{table}\n\
         \"vendored\" means the distro has no package, so we build it from source.\n\n\
         ## Rust crates\n\n{crates}"
    );
    print!("{report}");
    if !problems.is_empty() {
        return Err(format!("the audit found problems:\n  {}", problems.join("\n  ")).into());
    }
    if distros == Distro::pick(&[]) {
        std::fs::write(root().join("doc/dep-audit.md"), report)?;
    }
    println!("\nThe audit is green.");
    Ok(())
}

fn query(engine: &str, distro: Distro, manifest: &Manifest) -> Result<Versions> {
    let mut names: Vec<_> = manifest
        .package
        .iter()
        .map(|p| p.name_on(distro))
        .filter(|name| *name != VENDORED)
        .collect();
    names.sort_unstable();
    names.dedup();

    let output = Command::new(engine)
        .args(["run", "--rm", distro.image(), "bash", "-c"])
        .args([distro.query_script(), "query"])
        .args(&names)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "could not read the {} repos:\n{}",
            distro.name(),
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(parse_versions(&String::from_utf8(output.stdout)?))
}

/// Reads `name version` lines, or zypper's table: `status | name | type | version | ...`.
///
/// If a package shows up more than once, the first one wins, which is the newest.
fn parse_versions(text: &str) -> Versions {
    let mut versions = Versions::new();
    for line in text.lines() {
        let cells: Vec<_> = line.split('|').map(str::trim).collect();
        let (name, version) = match cells[..] {
            [_, name, "package", version, ..] => (name, version),
            [line] => match line.split_once(' ') {
                Some(pair) => pair,
                None => continue,
            },
            _ => continue,
        };
        versions
            .entry(name.to_owned())
            .or_insert_with(|| version.to_owned());
    }
    versions
}

fn package_table(
    manifest: &Manifest,
    distros: &[Distro],
    found: &[Versions],
) -> (String, Vec<String>) {
    let mut table = String::from("| What | Use |");
    for distro in distros {
        let _ = write!(table, " {} |", distro.name());
    }
    let _ = writeln!(table, "\n|---|---|{}", "---|".repeat(distros.len()));

    let mut problems = Vec::new();
    for package in &manifest.package {
        let _ = write!(table, "| {} | {} |", package.what, package.r#use);
        for (&distro, versions) in distros.iter().zip(found) {
            let name = package.name_on(distro);
            let cell = if name == VENDORED {
                VENDORED.to_owned()
            } else if let Some(version) = versions.get(name) {
                format!("`{name}` {version}")
            } else {
                problems.push(format!("{} has no package named {name}", distro.name()));
                format!("**`{name}` missing**")
            };
            let _ = write!(table, " {cell} |");
        }
        table.push('\n');
    }
    (table, problems)
}

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Crate>,
}

#[derive(Deserialize)]
struct Crate {
    name: String,
    version: String,
    rust_version: Option<String>,
    source: Option<String>,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
    path: Option<String>,
}

/// Compares every crate in Cargo.lock with the Rust version in our own Cargo.toml.
fn check_crates() -> Result<(String, Vec<String>)> {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--format-version=1", "--locked"])
        .current_dir(root())
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into());
    }
    let metadata: Metadata = serde_json::from_slice(&output.stdout)?;

    let (ours, theirs): (Vec<_>, Vec<_>) =
        metadata.packages.iter().partition(|c| c.source.is_none());
    let limit_text = ours
        .iter()
        .find_map(|c| c.rust_version.as_deref())
        .ok_or("no rust-version in our own crates")?;
    let limit = parse_rust_version(limit_text)?;

    let mut problems = Vec::new();
    for krate in &theirs {
        if let Some(needed) = &krate.rust_version {
            if parse_rust_version(needed)? > limit {
                problems.push(format!(
                    "crate {} {} needs Rust {needed}, but our limit is {limit_text}",
                    krate.name, krate.version
                ));
            }
        }
    }

    let mut direct: Vec<_> = ours
        .iter()
        .flat_map(|c| &c.dependencies)
        .filter(|d| d.path.is_none())
        .map(|d| d.name.as_str())
        .collect();
    direct.sort_unstable();
    direct.dedup();

    let mut text = format!(
        "We bundle these with `cargo vendor`. Cargo.lock has {} crates in total, and {} of \
         them say they need a newer Rust than {limit_text}. Crates that don't state a version \
         get tested by the real build on Debian 13.\n\n| Crate | Locked | Needs Rust |\n|---|---|---|\n",
        theirs.len(),
        problems.len()
    );
    for krate in theirs.iter().filter(|c| direct.contains(&c.name.as_str())) {
        let needs = krate.rust_version.as_deref().unwrap_or("not stated");
        let _ = writeln!(text, "| {} | {} | {needs} |", krate.name, krate.version);
    }
    Ok((text, problems))
}

fn parse_rust_version(text: &str) -> Result<(u32, u32, u32)> {
    let mut parts = text.split('.').map(str::parse::<u32>);
    let mut next = || parts.next().unwrap_or(Ok(0));
    Ok((next()?, next()?, next()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> Manifest {
        toml::from_str(
            r#"[[package]]
            use = "build"
            what = "Thing"
            debian = "libthing-dev"
            arch = "thing"
            opensuse = "thing-devel"
            leap = "vendored"
            fedora = "thing-devel""#,
        )
        .unwrap()
    }

    #[test]
    fn missing_package_is_a_problem() {
        let found = [parse_versions("other 1.0\n")];
        let (table, problems) = package_table(&manifest(), &[Distro::Debian13], &found);
        assert_eq!(problems, ["debian-13 has no package named libthing-dev"]);
        assert!(table.contains("missing"));
    }

    #[test]
    fn found_and_vendored_packages_are_fine() {
        let found = [parse_versions("thing 1:2.0-1\n"), Versions::new()];
        let distros = [Distro::Arch, Distro::Leap16];
        let (table, problems) = package_table(&manifest(), &distros, &found);
        assert!(problems.is_empty());
        assert!(table.contains("| `thing` 1:2.0-1 | vendored |"));
    }

    #[test]
    fn reads_zypper_tables() {
        let versions = parse_versions(
            "S  | Name  | Type    | Version | Arch   | Repository\n\
             ---+-------+---------+---------+--------+-----------\n   \
                | cargo | package | 1.100-1 | x86_64 | oss\n   \
                | cargo | package | 1.99-1  | x86_64 | oss\n",
        );
        assert_eq!(versions.get("cargo").unwrap(), "1.100-1");
        assert!(!versions.contains_key("Name"));
    }

    #[test]
    fn rust_versions_compare_as_numbers() {
        assert!(parse_rust_version("1.100").unwrap() > parse_rust_version("1.85.0").unwrap());
        assert_eq!(parse_rust_version("1.85").unwrap(), (1, 85, 0));
        assert!(parse_rust_version("one").is_err());
    }

    #[test]
    fn real_manifest_parses() {
        let text = std::fs::read_to_string(root().join("ci/deps.toml")).unwrap();
        assert!(!toml::from_str::<Manifest>(&text)
            .unwrap()
            .package
            .is_empty());
    }
}
