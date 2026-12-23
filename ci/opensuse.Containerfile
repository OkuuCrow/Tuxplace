# One file for both Tumbleweed and Leap. The only difference is gtk4-layer-shell,
# which Leap 16 doesn't have, so there we build it from source.
ARG BASE=docker.io/opensuse/tumbleweed:latest
FROM ${BASE}
COPY install-cargo-deny.sh install-layer-shell.sh /tmp/
RUN zypper -n --gpg-auto-import-keys refresh \
    && zypper -n install --no-recommends \
        ca-certificates-mozilla curl gawk gcc git tar gzip \
        cargo rust pkgconf-pkg-config clang-devel \
        wayland-devel libxkbcommon-devel libinput-devel seatd-devel systemd-devel \
        libgbm-devel Mesa-libEGL-devel libdrm-devel libpixman-1-0-devel \
        gtk4-devel pam-devel dbus-1-devel \
    && if zypper -n search -x gtk4-layer-shell-devel; then \
        zypper -n install --no-recommends gtk4-layer-shell-devel; \
    else \
        zypper -n install --no-recommends meson ninja wayland-protocols-devel \
        && sh /tmp/install-layer-shell.sh; \
    fi \
    && zypper clean --all
RUN sh /tmp/install-cargo-deny.sh
