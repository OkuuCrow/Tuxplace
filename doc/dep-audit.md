# Dependency audit

`cargo xtask dep-audit` writes this file, so don't edit it by hand.

## System packages

| What | Use | debian-13 | arch | tumbleweed | leap-16 | fedora-44 | fedora-45 |
|---|---|---|---|---|---|---|---|
| Rust compiler | build | `rustc` 1.85.1+dfsg1-1+deb13u1 | `rust` 1:1.100.1-2 | `rust` 1.100.1-1.1 | `rust` 1.100.0-160000.1.1 | `rust` 1.100.1 | `rust` 1.100.1 |
| cargo | build | `cargo` 1.85.1+dfsg1-1+deb13u1 | `rust` 1:1.100.1-2 | `cargo` 1.100.1-1.1 | `cargo` 1.100.0-160000.1.1 | `cargo` 1.100.1 | `cargo` 1.100.1 |
| pkg-config | build | `pkg-config` 1.8.1-4 | `pkgconf` 3.0.11-1 | `pkgconf-pkg-config` 2.5.1-2.1 | `pkgconf-pkg-config` 2.2.0-160000.2.2 | `pkgconf-pkg-config` 2.5.1 | `pkgconf-pkg-config` 2.5.1 |
| libclang | build | `libclang-dev` 1:19.0-63 | `clang` 23.1.7-4 | `clang-devel` 23-1.1 | `clang-devel` 21-bp160.1.1 | `clang-devel` 22.1.8 | `clang-devel` 23.1.8 |
| Wayland | build | `libwayland-dev` 1.23.1-3 | `wayland` 1.26.0-1 | `wayland-devel` 1.26.0-1.3 | `wayland-devel` 1.24.0-160000.1.2 | `wayland-devel` 1.26.0 | `wayland-devel` 1.26.0 |
| xkbcommon | build | `libxkbcommon-dev` 1.7.0-2 | `libxkbcommon` 1.13.3-1 | `libxkbcommon-devel` 1.13.3-1.1 | `libxkbcommon-devel` 1.8.0-160000.2.2 | `libxkbcommon-devel` 1.13.1 | `libxkbcommon-devel` 1.13.1 |
| libinput | build | `libinput-dev` 1.28.1-1+deb13u1 | `libinput` 1.33.1-1 | `libinput-devel` 1.33.1-1.1 | `libinput-devel` 1.28.1-160000.3.1 | `libinput-devel` 1.31.3 | `libinput-devel` 1.33.1 |
| libseat | build | `libseat-dev` 0.9.1-1 | `seatd` 0.9.3-1 | `seatd-devel` 0.9.3-2.2 | `seatd-devel` 0.8.0-bp160.1.13 | `libseat-devel` 0.9.3 | `libseat-devel` 0.9.3 |
| libudev | build | `libudev-dev` 257.13-1~deb13u1 | `systemd-libs` 262.3-1 | `systemd-devel` 262.2-2.2 | `systemd-devel` 257.13-160000.5.1 | `systemd-devel` 259.10 | `systemd-devel` 262.2 |
| GBM | build | `libgbm-dev` 25.0.7-2+deb13u1 | `mesa` 1:26.3.3-1 | `libgbm-devel` 26.2.8-1.1 | `libgbm-devel` 24.3.3-160000.3.1 | `mesa-libgbm-devel` 26.3.2 | `mesa-libgbm-devel` 26.3.2 |
| EGL | build | `libegl-dev` 1.7.0-1+b2 | `libglvnd` 1.7.1-1 | `Mesa-libEGL-devel` 26.2.8-1.1 | `Mesa-libEGL-devel` 24.3.3-160000.3.1 | `mesa-libEGL-devel` 26.3.2 | `mesa-libEGL-devel` 26.3.2 |
| libdrm | build | `libdrm-dev` 2.4.124-2 | `libdrm` 2.4.134-1 | `libdrm-devel` 2.4.134-2.3 | `libdrm-devel` 2.4.124-160000.3.2 | `libdrm-devel` 2.4.134 | `libdrm-devel` 2.4.134 |
| pixman | build | `libpixman-1-dev` 0.44.0-3 | `pixman` 0.46.4-1 | `libpixman-1-0-devel` 0.46.4-2.6 | `libpixman-1-0-devel` 0.43.4-160000.2.2 | `pixman-devel` 0.46.2 | `pixman-devel` 0.46.2 |
| GTK 4 | build | `libgtk-4-dev` 4.18.6+ds-2 | `gtk4` 1:4.24.2-1 | `gtk4-devel` 4.24.2-1.2 | `gtk4-devel` 4.18.6-160000.2.2 | `gtk4-devel` 4.22.5 | `gtk4-devel` 4.24.2 |
| gtk4-layer-shell | build | `libgtk4-layer-shell-dev` 1.0.4-2 | `gtk4-layer-shell` 1.3.0-1 | `gtk4-layer-shell-devel` 1.3.0+git21.cbfdd73-1.3 | vendored | `gtk4-layer-shell-devel` 1.3.0 | `gtk4-layer-shell-devel` 1.3.0 |
| PAM | build | `libpam0g-dev` 1.7.0-5 | `pam` 1.7.4-1 | `pam-devel` 1.7.4+git1-1.1 | `pam-devel` 1.7.1-160000.5.1 | `pam-devel` 1.7.2 | `pam-devel` 1.7.2 |
| D-Bus | build | `libdbus-1-dev` 1.16.6-0+deb13u1 | `dbus` 1.16.6-1 | `dbus-1-devel` 1.14.10-5.7 | `dbus-1-devel` 1.14.10-160000.2.2 | `dbus-devel` 1.16.6 | `dbus-devel` 1.16.6 |
| XWayland | runtime | `xwayland` 2:24.1.6-1 | `xorg-xwayland` 26.1.0-1 | `xwayland` 26.1.0-1.1 | `xwayland` 24.1.6-160000.8.1 | `xorg-x11-server-Xwayland` 24.1.15 | `xorg-x11-server-Xwayland` 24.1.15 |
| PipeWire audio | runtime | `pipewire-pulse` 1.4.2-1 | `pipewire-pulse` 1:1.6.12-1 | `pipewire-pulseaudio` 1.6.12-1.1 | `pipewire-pulseaudio` 1.4.6-160000.3.1 | `pipewire-pulseaudio` 1.6.12 | `pipewire-pulseaudio` 1.6.12 |
| WirePlumber | runtime | `wireplumber` 0.5.8-2 | `wireplumber` 0.5.21-1 | `wireplumber` 0.5.21-1.1 | `wireplumber` 0.5.10-160000.2.2 | `wireplumber` 0.5.19 | `wireplumber` 0.5.19 |
| NetworkManager | runtime | `network-manager` 1.52.1-1 | `networkmanager` 1.58.1-3 | `NetworkManager` 1.58.1-2.1 | `NetworkManager` 1.52.0-160000.5.1 | `NetworkManager` 1.56.1 | `NetworkManager` 1.58.1 |
| UPower | runtime | `upower` 1.90.9-1 | `upower` 1.91.6-1 | `upower` 1.91.5-1.2 | `upower` 1.90.7.13+git.4f1ef04-160000.2.2 | `upower` 1.91.5 | `upower` 1.91.6 |
| UDisks2 | runtime | `udisks2` 2.10.1-12.1+deb13u2 | `udisks2` 2.12.1-1 | `udisks2` 2.12.1-1.1 | `udisks2` 2.10.1-160000.4.1 | `udisks2` 2.11.2 | `udisks2` 2.12.0 |
| GTK portal | runtime | `xdg-desktop-portal-gtk` 1.15.3-1 | `xdg-desktop-portal-gtk` 1.15.3-2 | `xdg-desktop-portal-gtk` 1.15.3-1.7 | `xdg-desktop-portal-gtk` 1.15.3-160000.2.2 | `xdg-desktop-portal-gtk` 1.15.3 | `xdg-desktop-portal-gtk` 1.15.3 |
| wlr portal | runtime | `xdg-desktop-portal-wlr` 0.7.1-2 | `xdg-desktop-portal-wlr` 0.8.4-1 | `xdg-desktop-portal-wlr` 0.9.0-1.2 | `xdg-desktop-portal-wlr` 0.7.1-bp160.1.13 | `xdg-desktop-portal-wlr` 0.8.5 | `xdg-desktop-portal-wlr` 0.9.0 |
| polkit | runtime | `polkitd` 126-2 | `polkit` 128-2 | `polkit` 128-1.2 | `polkit` 123-160000.3.1 | `polkit` 127 | `polkit` 127 |
| AccountsService | runtime | `accountsservice` 23.13.9-7 | `accountsservice` 26.27.3-1 | `accountsservice` 26.27.3-1.1 | `accountsservice` 23.13.9-160000.2.2 | `accountsservice` 23.13.9 | `accountsservice` 26.27.3 |
| CUPS | runtime | `cups-client` 2.4.10-3+deb13u2 | `cups` 2:2.4.21-1 | `cups-client` 2.4.21-2.1 | `cups-client` 2.4.19-160000.2.1 | `cups-client` 2.4.21 | `cups-client` 2.4.21 |
| BlueZ | runtime | `bluez` 5.82-1.1 | `bluez` 5.88-1 | `bluez` 5.88-2.2 | `bluez` 5.79-160000.2.2 | `bluez` 5.88 | `bluez` 5.88 |
| Adwaita icons | runtime | `adwaita-icon-theme` 48.1-1 | `adwaita-icon-theme` 51.0-1 | `adwaita-icon-theme` 51.0-1.1 | `adwaita-icon-theme` 48.1-160000.1.1 | `adwaita-icon-theme` 50.0 | `adwaita-icon-theme` 51.0 |
| Kvantum, Qt 6 | runtime | `qt6-style-kvantum` 1.1.4-3 | `kvantum` 1.1.9-1 | `kvantum-qt6` 1.1.9-1.2 | `kvantum-qt6` 1.1.4-bp160.1.2 | `kvantum` 1.1.6 | `kvantum` 1.1.6 |
| Kvantum, Qt 5 | runtime | `qt5-style-kvantum` 1.1.4-3 | `kvantum-qt5` 1.1.9-1 | `kvantum-qt5` 1.1.9-1.1 | `kvantum-qt5` 1.1.4-bp160.1.2 | `kvantum-qt5` 1.1.6 | `kvantum-qt5` 1.1.6 |
| Nimbus Sans | runtime | `fonts-urw-base35` 20200910-8 | `gsfonts` 20200910-6 | `urw-base35-fonts` 20200910-2.4 | `urw-base35-fonts` 20200910-160000.3.1 | `urw-base35-nimbus-sans-fonts` 20200910 | `urw-base35-nimbus-sans-fonts` 20200910 |
| Liberation Sans | runtime | `fonts-liberation` 1:2.1.5-3 | `ttf-liberation` 2.1.5-2 | `liberation-fonts` 2.1.5-1.13 | `liberation-fonts` 2.1.5-160000.3.2 | `liberation-sans-fonts` 2.1.5 | `liberation-sans-fonts` 2.1.5 |
| DejaVu Sans | runtime | `fonts-dejavu-core` 2.37-8 | `ttf-dejavu` 2.37+18+g9b5d1b2f-8 | `dejavu-fonts` 2.37-2.4 | `dejavu-fonts` 2.37-160000.3.1 | `dejavu-sans-fonts` 2.37 | `dejavu-sans-fonts` 2.37 |
| Terminus | runtime | `xfonts-terminus` 4.48-3.1 | `terminus-font` 4.49.1-8 | `terminus-bitmap-fonts` 4.49.1-2.13 | `terminus-bitmap-fonts` 4.49.1-bp160.1.9 | `terminus-fonts` 4.49.1 | `terminus-fonts` 4.49.1 |

"vendored" means the distro has no package, so we build it from source.

## Rust crates

We bundle these with `cargo vendor`. Cargo.lock has 441 crates in total, and 0 of them say they need a newer Rust than 1.85. Crates that don't state a version get tested by the real build on Debian 13.

| Crate | Locked | Needs Rust |
|---|---|---|
| async-channel | 2.5.0 | 1.60 |
| blocking | 1.7.0 | 1.68 |
| calloop | 0.13.0 | 1.63.0 |
| calloop | 0.14.4 | 1.71.1 |
| clap | 4.6.10 | 1.85 |
| gdk4-wayland | 0.10.3 | 1.83 |
| gtk4 | 0.10.3 | 1.83 |
| gtk4-layer-shell | 0.7.1 | 1.70 |
| hound | 3.5.1 | not stated |
| image | 0.25.9 | 1.85.0 |
| notify | 8.2.1 | 1.85 |
| pam-client | 0.5.0 | not stated |
| resvg | 0.50.0 | 1.85.0 |
| rustix | 0.38.44 | 1.63 |
| rustix | 1.1.7 | 1.65 |
| serde | 1.0.230 | 1.71 |
| serde_json | 1.0.157 | 1.71 |
| signal-hook | 0.4.6 | 1.66 |
| smithay | 0.7.1 | 1.80.1 |
| smithay-client-toolkit | 0.19.2 | not stated |
| smithay-client-toolkit | 0.20.0 | 1.65 |
| tiny-skia | 0.12.0 | not stated |
| toml | 1.2.3+spec-1.1.0 | 1.85 |
| tracing | 0.1.45 | 1.71.0 |
| tracing-subscriber | 0.3.24 | 1.71.0 |
| wasmi | 0.41.3 | 1.82 |
| xattr | 1.7.0 | 1.65 |
| xcursor | 0.3.12 | not stated |
| zbus | 5.13.2 | 1.85 |
