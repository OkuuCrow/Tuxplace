#!/bin/sh
# Installs Tuxplace from this folder, or takes it out again:
#
#   ./install.sh                 build it and install it into /usr/local
#   ./install.sh --prefix /usr   install it somewhere else
#   ./install.sh --uninstall     remove it
#
# This script only gets the distro's packages. After that `cargo xtask install` does the
# real work. Running it twice is fine.
set -eu
cd "$(dirname "$0")"

export CARGO_TARGET_DIR="$PWD/target"
prefix=/usr/local
uninstall=no
while [ $# -gt 0 ]; do
    case $1 in
        --prefix) [ $# -gt 1 ] || { echo "--prefix needs a folder" >&2; exit 2; }
                  prefix=$2; shift ;;
        --prefix=*) prefix=${1#--prefix=} ;;
        --uninstall) uninstall=yes ;;
        -h|--help) sed -n '2,9s/^# \{0,1\}//p' "$0"; exit 0 ;;
        *) echo "I don't know \"$1\". Try --help." >&2; exit 2 ;;
    esac
    shift
done

if [ "$(id -u)" = 0 ]; then
    as_root() { "$@"; }
else
    command -v sudo >/dev/null || { echo "This needs sudo, or run it as root." >&2; exit 1; }
    as_root() { sudo "$@"; }
fi

if [ "$uninstall" = yes ]; then
    # The build may be gone by now, so this can build the small helper again.
    [ -x target/release/xtask ] || cargo build --release --locked --package xtask
    as_root target/release/xtask install --uninstall --prefix "$prefix"
    exit
fi

[ -r /etc/os-release ] || { echo "/etc/os-release is missing, so I can't tell which distro this is." >&2; exit 1; }
. /etc/os-release
echo "==> Installing packages for ${PRETTY_NAME:-$ID}"
layer_shell=package
case " $ID ${ID_LIKE:-} " in
    *" debian "*|*" ubuntu "*)
        as_root apt-get update
        as_root apt-get install -y \
            gcc cargo rustc pkg-config libclang-dev \
            libwayland-dev libxkbcommon-dev libinput-dev libseat-dev libudev-dev \
            libgbm-dev libegl-dev libdrm-dev libpixman-1-dev \
            libgtk-4-dev libgtk4-layer-shell-dev libpam0g-dev libdbus-1-dev \
            xwayland pipewire-pulse wireplumber network-manager wpasupplicant upower udisks2 \
            xdg-desktop-portal-gtk xdg-desktop-portal-wlr polkitd pkexec accountsservice \
            cups-client bluez adwaita-icon-theme qt6-style-kvantum qt5-style-kvantum \
            fonts-urw-base35 fonts-liberation fonts-dejavu-core foot xdg-utils \
            xdg-user-dirs libglib2.0-bin gsettings-desktop-schemas dbus-user-session \
            libgl1-mesa-dri libgles2 ;;
    *" arch "*)
        # Arch wants the whole system updated together with new packages.
        as_root pacman -Syu --needed --noconfirm \
            gcc rust pkgconf clang \
            wayland libxkbcommon libinput seatd systemd-libs mesa libglvnd libdrm pixman \
            gtk4 gtk4-layer-shell pam dbus \
            xorg-xwayland pipewire-pulse wireplumber networkmanager upower udisks2 \
            xdg-desktop-portal-gtk xdg-desktop-portal-wlr polkit accountsservice cups bluez \
            adwaita-icon-theme kvantum kvantum-qt5 gsfonts ttf-liberation ttf-dejavu foot \
            xdg-utils xdg-user-dirs glib2 gsettings-desktop-schemas ;;
    *" suse "*|*" opensuse "*|*" opensuse-tumbleweed "*|*" opensuse-leap "*)
        as_root zypper -n --gpg-auto-import-keys refresh
        as_root zypper -n install --no-recommends \
            gcc cargo rust pkgconf-pkg-config clang-devel \
            wayland-devel libxkbcommon-devel libinput-devel seatd-devel systemd-devel \
            libgbm-devel Mesa-libEGL-devel libdrm-devel libpixman-1-0-devel \
            gtk4-devel pam-devel dbus-1-devel \
            xwayland pipewire-pulseaudio wireplumber NetworkManager wpa_supplicant upower \
            udisks2 xdg-desktop-portal-gtk xdg-desktop-portal-wlr polkit /usr/bin/pkexec \
            accountsservice cups-client bluez adwaita-icon-theme kvantum-qt6 kvantum-qt5 urw-base35-fonts \
            liberation-fonts dejavu-fonts foot xdg-utils xdg-user-dirs glib2-tools \
            gsettings-desktop-schemas Mesa-dri Mesa-libEGL1
        if zypper -n search -x gtk4-layer-shell-devel >/dev/null 2>&1; then
            as_root zypper -n install --no-recommends gtk4-layer-shell-devel
        else
            layer_shell=source
        fi ;;
    *" fedora "*)
        as_root dnf install -y \
            gcc cargo rust pkgconf-pkg-config clang-devel \
            wayland-devel libxkbcommon-devel libinput-devel libseat-devel systemd-devel \
            mesa-libgbm-devel mesa-libEGL-devel libdrm-devel pixman-devel \
            gtk4-devel gtk4-layer-shell-devel pam-devel dbus-devel \
            xorg-x11-server-Xwayland pipewire-pulseaudio wireplumber NetworkManager-wifi \
            upower udisks2 xdg-desktop-portal-gtk xdg-desktop-portal-wlr polkit \
            accountsservice cups-client bluez adwaita-icon-theme kvantum kvantum-qt5 \
            urw-base35-nimbus-sans-fonts liberation-sans-fonts dejavu-sans-fonts foot \
            xdg-utils xdg-user-dirs glib2 gsettings-desktop-schemas mesa-dri-drivers ;;
    *)
        echo "I don't know this distro. Install what's in ci/deps.toml yourself, and then run:" >&2
        echo "  cargo build --release --locked && sudo target/release/xtask install --no-build" >&2
        exit 1 ;;
esac

if [ "$layer_shell" = source ] && ! pkg-config --exists gtk4-layer-shell-0; then
    echo "==> This distro has no gtk4-layer-shell, so I'm building it"
    as_root zypper -n install --no-recommends meson ninja wayland-protocols-devel
    as_root sh ci/install-layer-shell.sh
fi

echo "==> Building Tuxplace (this takes a few minutes)"
cargo build --release --locked
echo "==> Installing it into $prefix"
as_root target/release/xtask install --no-build --prefix "$prefix"
echo "==> Checking that everything is there"
# Some things only work inside a session, so problems here don't stop anything.
"$prefix/bin/tp-ctl" doctor || true
