# Tuxplace

Tuxplace is a desktop environment for Linux where everything is an object: folders,
printers, the clock, even the shredder. It has chunky gray 3D windows, crisp little
icons and zero animations. It's inspired by OS/2, but all of the code and artwork is
original.

| Era 3 | Era 4 |
|---|---|
| ![A teal desktop with a small floating panel](xtask/screenshot-diff/goldens/era3-1024x768-folder.png) | ![A deep blue desktop with a bar at the top](xtask/screenshot-diff/goldens/era4-1024x768-folder.png) |

There are two looks, called eras. You can switch between them any time, and your apps
stay open.

## What it can do

- **Objects.** Every object has a menu and a settings notebook. Drag with the right mouse
  button to move, add Ctrl to copy, or Ctrl+Shift to make a shadow (a live link).
- **Folders that remember.** Each one keeps its own size, place, view, color and font.
- **Templates.** Drag one out to make a new file or folder.
- **A shredder with undo.** Things land in the normal trash first.
- **Drives, networks, Bluetooth, sound, printers and users** all have their own object.
- **Your normal apps.** It's built on Wayland, the modern way to put windows on a screen,
  and older X11 apps run too. GTK and Qt apps get our look. Newer GNOME apps keep their own
  buttons and only get our frame and font.

## Installing it

From this folder:

```sh
./install.sh
```

That gets the libraries from your distro, builds everything and installs it into
`/usr/local`. Then log out and pick **Tuxplace** on the login screen. `./install.sh
--uninstall` takes it out again, and your own settings stay.

If you'd rather have a real package, this makes one for each distro and puts it into
`target/package`. It needs Docker or Podman:

```sh
cargo xtask package --only debian-13
```

`tp-ctl doctor` tells you if something is missing. For login screens, see
[doc/login.md](doc/login.md).

### Trying it without installing

This opens the whole desktop in a window:

```sh
cargo build && target/debug/tp-session -- --backend winit
```

The lock screen won't start like this, because it needs a small file in `/etc/pam.d`.

## Supported distros

| Distro | Package | Installs with |
|---|---|---|
| Debian 13 | `.deb` | `apt install ./tuxplace_*.deb` |
| Arch | `.pkg.tar.zst` | `pacman -U tuxplace-*.pkg.tar.zst` |
| openSUSE Tumbleweed and Leap 16 | `.rpm` | `zypper install ./tuxplace-*.rpm` |
| Fedora 44 and 45 | `.rpm` | `dnf install ./tuxplace-*.rpm` |

The exact names and versions of everything we need are in
[doc/dep-audit.md](doc/dep-audit.md).

## The parts

Each part is its own small program. So basically, `tp-om` is the part that keeps track
of every object on the desktop, like folders, files and the shredder. Think of it as
the desktop's memory. If a part crashes, `tp-session` starts it again and your apps don't
notice. The full list is in [doc/architecture.md](doc/architecture.md).

## More to read

- [doc/object-model.md](doc/object-model.md): how objects work inside
- [doc/era-spec.md](doc/era-spec.md): what each era looks like
- [doc/plugins.md](doc/plugins.md): add your own widgets to the top bar
- [doc/selinux.md](doc/selinux.md): notes about SELinux and AppArmor
- [doc/decisions.md](doc/decisions.md): why I did things the way I did
- [doc/contributing.md](doc/contributing.md): how to help

## Working on it

You need Rust 1.85 or newer, plus Docker or Podman for the container commands.

| Command | What it does |
|---|---|
| `cargo build` | Builds the programs |
| `cargo test` | Runs the tests |
| `cargo xtask check` | Runs every check right here (needs the libraries in [ci/deps.toml](ci/deps.toml) and `cargo-deny`) |
| `cargo xtask ci` | Builds and tests in a container for every distro |
| `cargo xtask dep-audit` | Looks up every package we need in each distro's repos |
| `cargo xtask screenshot-diff` | Compares both eras with saved pictures |
| `cargo xtask package` | Makes packages for every distro |
| `cargo run -p artgen` | Draws all the artwork again |

The first `cargo xtask ci` downloads several gigabytes. After that it reuses
everything, so it goes a lot faster.

## License

The code is GPL-3.0-or-later, the artwork is CC-BY-SA-4.0 and the sounds are CC0-1.0.
The full texts are in [LICENSES](LICENSES).
