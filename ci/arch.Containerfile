ARG BASE=docker.io/library/archlinux:latest
FROM ${BASE}
RUN pacman -Syu --noconfirm --needed \
        ca-certificates curl gcc git \
        rust pkgconf clang \
        wayland libxkbcommon libinput seatd systemd-libs \
        mesa libglvnd libdrm pixman \
        gtk4 gtk4-layer-shell pam dbus \
    && pacman -Scc --noconfirm
COPY install-cargo-deny.sh /tmp/
RUN sh /tmp/install-cargo-deny.sh
