ARG BASE=docker.io/library/debian:trixie
FROM ${BASE}
RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates curl gcc git \
        cargo rustc rust-clippy rustfmt pkg-config libclang-dev \
        libwayland-dev libxkbcommon-dev libinput-dev libseat-dev libudev-dev \
        libgbm-dev libegl-dev libdrm-dev libpixman-1-dev \
        libgtk-4-dev libgtk4-layer-shell-dev libpam0g-dev libdbus-1-dev \
    && rm -rf /var/lib/apt/lists/*
COPY install-cargo-deny.sh /tmp/
RUN sh /tmp/install-cargo-deny.sh
