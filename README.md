# Tuxplace

Tuxplace is a desktop environment for Linux where everything is an object: folders,
printers, the clock, even the shredder. It has chunky gray 3D windows, crisp little
icons and zero animations. It's inspired by OS/2, but all of the code and artwork is
original.

**Where it's at:** this is milestone 0, which is just the groundwork. The programs exist
but don't do anything yet, so there's no desktop to log in to. The first real windows
come in milestone 1.

## The parts

Each part is its own small program. So basically, `tp-om` is the part that keeps track
of every object on the desktop, like folders, files and the shredder. Think of it as
the desktop's memory. The full list is in [doc/architecture.md](doc/architecture.md).

There are two looks, called eras, and you'll be able to switch between them without
logging out. They're described in [doc/era-spec.md](doc/era-spec.md).

## Working on it

You need Rust, plus Docker or Podman for the container commands.

| Command | What it does |
|---|---|
| `cargo build` | Builds the programs |
| `cargo test` | Runs the tests |
| `cargo xtask dep-audit` | Looks up every package we need in each distro's repos |
| `cargo xtask ci` | Builds and tests in a container for every distro |
| `cargo xtask ci --only arch` | Same, but for just one distro |
| `cargo xtask check` | Runs every check right here (needs the libraries in [ci/deps.toml](ci/deps.toml) and `cargo-deny`) |

The first `cargo xtask ci` downloads several gigabytes. After that it reuses
everything, so it goes a lot faster.

## Supported distros

Debian 13, Arch, openSUSE Tumbleweed and Leap 16, and Fedora 44 and 45. The exact
package names and versions are in [doc/dep-audit.md](doc/dep-audit.md).

## License

The code is GPL-3.0-or-later, the artwork is CC-BY-SA-4.0 and the sounds are CC0-1.0.
The full texts are in [LICENSES](LICENSES).
