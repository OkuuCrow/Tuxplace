//! The distros we support, and how to ask each one about its packages.

use std::process::Command;

use clap::ValueEnum;

use crate::{run, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Distro {
    #[value(name = "debian-13")]
    Debian13,
    #[value(name = "arch")]
    Arch,
    #[value(name = "tumbleweed")]
    Tumbleweed,
    #[value(name = "leap-16")]
    Leap16,
    #[value(name = "fedora-44")]
    Fedora44,
    #[value(name = "fedora-45")]
    Fedora45,
}

impl Distro {
    /// The distros the user asked for, or all of them if they didn't pick any.
    pub fn pick(only: &[Distro]) -> Vec<Distro> {
        if only.is_empty() {
            Self::value_variants().to_vec()
        } else {
            only.to_vec()
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Debian13 => "debian-13",
            Self::Arch => "arch",
            Self::Tumbleweed => "tumbleweed",
            Self::Leap16 => "leap-16",
            Self::Fedora44 => "fedora-44",
            Self::Fedora45 => "fedora-45",
        }
    }

    pub fn image(self) -> &'static str {
        match self {
            Self::Debian13 => "docker.io/library/debian:trixie",
            Self::Arch => "docker.io/library/archlinux:latest",
            Self::Tumbleweed => "docker.io/opensuse/tumbleweed:latest",
            Self::Leap16 => "docker.io/opensuse/leap:16.0",
            Self::Fedora44 => "docker.io/library/fedora:44",
            Self::Fedora45 => "docker.io/library/fedora:45",
        }
    }

    pub fn containerfile(self) -> &'static str {
        match self {
            Self::Debian13 => "ci/debian.Containerfile",
            Self::Arch => "ci/arch.Containerfile",
            Self::Tumbleweed | Self::Leap16 => "ci/opensuse.Containerfile",
            Self::Fedora44 | Self::Fedora45 => "ci/fedora.Containerfile",
        }
    }

    /// Shell commands that print the version of each package given as an argument.
    ///
    /// They print `name version` lines, except on openSUSE, where it's zypper's own table.
    ///
    /// A package that doesn't exist prints nothing. If the repo can't be reached, the
    /// script fails, so a network problem never looks like a missing package.
    pub fn query_script(self) -> &'static str {
        match self {
            Self::Debian13 => {
                r#"set -e
apt-get update -qq --error-on=any >&2
for p in "$@"; do
  apt-cache policy "$p" | awk -v p="$p" '/Candidate:/ && $2 != "(none)" {print p, $2}'
done"#
            }
            Self::Arch => {
                r#"set -e
pacman -Sy >&2
for p in "$@"; do
  { LC_ALL=C pacman -Si "$p" 2>/dev/null || true; } | awk -v p="$p" '/^Version/ {print p, $3; exit}'
done"#
            }
            // zypper prints a table, and `parse_versions` reads it. The Tumbleweed image has
            // no awk. Exit code 104 only means that nothing matched.
            Self::Tumbleweed | Self::Leap16 => {
                r#"set -e
zypper -n --gpg-auto-import-keys refresh >&2
zypper -n search -s -x -t package "$@" || [ $? -eq 104 ]"#
            }
            Self::Fedora44 | Self::Fedora45 => {
                r#"set -e
dnf -q repoquery --latest-limit=1 --qf '%{name} %{version}\n' "$@""#
            }
        }
    }
}

/// Finds podman or docker. Set `CONTAINER_ENGINE` to choose one yourself.
pub fn engine() -> Result<String> {
    if let Ok(engine) = std::env::var("CONTAINER_ENGINE") {
        return Ok(engine);
    }
    for engine in ["podman", "docker"] {
        let mut version = Command::new(engine);
        version.arg("version").stdout(std::process::Stdio::null());
        version.stderr(std::process::Stdio::null());
        if run(&mut version).is_ok() {
            return Ok(engine.to_owned());
        }
    }
    Err("this needs podman or docker, and neither one is working".into())
}
