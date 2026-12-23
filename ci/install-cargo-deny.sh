#!/bin/sh
# Downloads cargo-deny. New versions can't be built with Debian's Rust, but this
# prebuilt one is static (it carries its own libraries), so it runs on every distro.
set -eu
version=0.22.3
sum=f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c
name=cargo-deny-$version-x86_64-unknown-linux-musl
curl -fsSL --retry 3 -o /tmp/deny.tar.gz \
    "https://github.com/EmbarkStudios/cargo-deny/releases/download/$version/$name.tar.gz"
echo "$sum  /tmp/deny.tar.gz" | sha256sum -c -
tar -xzf /tmp/deny.tar.gz -C /usr/local/bin --strip-components=1 "$name/cargo-deny"
rm /tmp/deny.tar.gz
