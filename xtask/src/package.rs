//! `cargo xtask package`: makes real packages, each inside its own distro's container.
//!
//! First it packs the last commit and every Rust crate we use. Then each container builds
//! from those two files without downloading any crates, just like a distro's builders do.

use std::fs::{self, File};
use std::path::Path;
use std::process::{Command, Stdio};

use crate::distro::{engine, Distro};
use crate::{root, Result};

const NAME: &str = concat!("tuxplace-", env!("CARGO_PKG_VERSION"));
const LAYER_SHELL: &str = "v1.0.4.tar.gz";

/// What to run in each container. The packed files are in /in, and results go to /out.
fn script(distro: Distro) -> &'static str {
    match distro {
        Distro::Debian13 => {
            r#"set -e
apt-get update -qq; apt-get install -y -qq --no-install-recommends debhelper dpkg-dev fakeroot xz-utils
mkdir /work; cd /work
tar -xf /in/$NAME.tar.gz; cd $NAME; tar -xf /in/$NAME-vendor.tar.xz
cp -r packaging/debian debian
apt-get build-dep -y -qq --no-install-recommends ./
DEB_BUILD_OPTIONS="nocheck parallel=$JOBS" dpkg-buildpackage -b -us -uc
cp /work/*.deb /out/"#
        }
        Distro::Arch => {
            r#"set -e
pacman -Syu --noconfirm --needed base-devel
useradd -m builder; mkdir /work
cp /in/$NAME.tar.gz /in/$NAME-vendor.tar.xz /work/
tar -xOf /in/$NAME.tar.gz $NAME/packaging/arch/PKGBUILD > /work/PKGBUILD
chown -R builder /work; cd /work
su builder -c "CARGO_BUILD_JOBS=$JOBS makepkg --nocheck --nodeps --noconfirm"
cp /work/*.pkg.tar.zst /out/"#
        }
        Distro::Tumbleweed | Distro::Leap16 => {
            r#"set -e
zypper -n install --no-recommends rpm-build xz wayland-protocols-devel meson
mkdir -p /work/SOURCES; cp /in/* /work/SOURCES/
tar -xOf /in/$NAME.tar.gz $NAME/packaging/opensuse/tuxplace.spec > /work/tuxplace.spec
CARGO_BUILD_JOBS=$JOBS rpmbuild -bb --nocheck --nodeps --define "_topdir /work" /work/tuxplace.spec
cp /work/RPMS/*/*.rpm /out/"#
        }
        Distro::Fedora44 | Distro::Fedora45 => {
            r#"set -e
dnf install -y -q rpm-build xz
mkdir -p /work/SOURCES; cp /in/* /work/SOURCES/
tar -xOf /in/$NAME.tar.gz $NAME/packaging/fedora/tuxplace.spec > /work/tuxplace.spec
CARGO_BUILD_JOBS=$JOBS rpmbuild -bb --nocheck --define "_topdir /work" /work/tuxplace.spec
cp /work/RPMS/*/*.rpm /out/"#
        }
    }
}

fn pack(folder: &Path) -> Result<()> {
    let root = root();
    let changed = Command::new("git")
        .args(["status", "--porcelain", "--untracked-files=no"])
        .current_dir(&root)
        .output()?;
    if !changed.stdout.is_empty() {
        println!("Note: only the last commit gets packed, not the changes after it.");
    }
    let source = folder.join(format!("{NAME}.tar.gz"));
    crate::run(
        Command::new("git")
            .args(["archive", "--format=tar.gz", "--output"])
            .arg(&source)
            .arg(format!("--prefix={NAME}/"))
            .arg("HEAD")
            .current_dir(&root),
    )?;

    // Packing the crates takes a while, so I only do it when Cargo.lock changed.
    let lock = fs::read_to_string(root.join("Cargo.lock"))?;
    let stamp = root.join("target/package/vendored-for");
    let crates = folder.join(format!("{NAME}-vendor.tar.xz"));
    if !crates.is_file() || fs::read_to_string(&stamp).unwrap_or_default() != lock {
        let place = root.join("target/package/crates");
        fs::create_dir_all(&place)?;
        let output = Command::new(env!("CARGO"))
            .args(["vendor", "--locked", "--quiet", "--manifest-path"])
            .arg(root.join("Cargo.toml"))
            .arg("vendor")
            .current_dir(&place)
            .stderr(Stdio::inherit())
            .output()?;
        if !output.status.success() {
            return Err("cargo vendor failed".into());
        }
        fs::write(place.join("vendor/cargo-config.toml"), output.stdout)?;
        crate::run(
            Command::new("tar")
                .args(["--sort=name", "--owner=0", "--group=0", "-I", "xz -T0 -3"])
                .arg("-cf")
                .arg(&crates)
                .arg("vendor")
                .current_dir(&place),
        )?;
        fs::write(&stamp, lock)?;
    }
    let library = folder.join(LAYER_SHELL);
    if !library.is_file() {
        crate::run(
            Command::new("curl")
                .args(["-fsSL", "--retry", "3", "-o"])
                .arg(&library)
                .arg(format!(
                    "https://github.com/wmww/gtk4-layer-shell/archive/refs/tags/{LAYER_SHELL}"
                )),
        )?;
    }
    Ok(())
}

pub fn run(distros: &[Distro]) -> Result<()> {
    let engine = engine()?;
    let top = root().join("target/package");
    let input = top.join("sources");
    fs::create_dir_all(&input)?;
    pack(&input)?;
    let cores = std::thread::available_parallelism().map_or(2, usize::from);
    let jobs = (cores / distros.len()).max(2).to_string();
    crate::ci::run_all(distros, |distro| {
        let out = top.join(distro.name());
        if out.exists() {
            fs::remove_dir_all(&out)?;
        }
        fs::create_dir_all(&out)?;
        let log_path = top.join(format!("{}.log", distro.name()));
        let log = File::create(&log_path)?;
        let see_log = |e: Box<dyn std::error::Error + Send + Sync>| {
            format!("{e}\n    the full log is in {}", log_path.display())
        };
        let tag = crate::ci::image(&engine, distro, &log).map_err(see_log)?;
        let mut build = Command::new(&engine);
        build
            .args(["run", "--rm", "--security-opt", "label=disable"])
            .args(["--volume", &format!("{}:/in:ro", input.display())])
            .args(["--volume", &format!("{}:/out", out.display())])
            .args(["--env", &format!("NAME={NAME}")])
            .args(["--env", &format!("JOBS={jobs}")])
            .args([&tag, "bash", "-c", script(distro)])
            .stdout(log.try_clone()?)
            .stderr(log);
        if !build.status()?.success() {
            return Err(see_log("the build failed".into()).into());
        }
        for file in fs::read_dir(&out)? {
            println!("  {}", file?.path().display());
        }
        Ok(())
    })
}
