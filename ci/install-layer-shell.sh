#!/bin/sh
# Builds gtk4-layer-shell from source. Leap 16 is the only distro that needs this.
# It's version 1.0.4 because that's the oldest one we support (the Debian 13 version).
set -eu
version=1.0.4
sum=7fe327dc3740e4b6f5edfd855e23f84b1ac1ec6854b731047b95df7feb46498b
curl -fsSL --retry 3 -o /tmp/gls.tar.gz \
    "https://github.com/wmww/gtk4-layer-shell/archive/refs/tags/v$version.tar.gz"
echo "$sum  /tmp/gls.tar.gz" | sha256sum -c -
mkdir /tmp/gls
tar -xzf /tmp/gls.tar.gz -C /tmp/gls --strip-components=1
meson setup /tmp/gls/build /tmp/gls --prefix=/usr --buildtype=release \
    -Dexamples=false -Ddocs=false -Dtests=false -Dintrospection=false -Dvapi=false
meson install -C /tmp/gls/build
rm -r /tmp/gls /tmp/gls.tar.gz
