ARG BASE=docker.io/library/fedora:45
FROM ${BASE}
RUN dnf install -y --setopt=install_weak_deps=False \
        ca-certificates curl gcc git tar gzip \
        cargo rust clippy rustfmt pkgconf-pkg-config clang-devel \
        wayland-devel libxkbcommon-devel libinput-devel libseat-devel systemd-devel \
        mesa-libgbm-devel mesa-libEGL-devel libdrm-devel pixman-devel \
        gtk4-devel gtk4-layer-shell-devel pam-devel dbus-devel \
    && dnf clean all
COPY install-cargo-deny.sh /tmp/
RUN sh /tmp/install-cargo-deny.sh
