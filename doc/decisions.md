# Decisions

When the plan was unclear, or real life got in the way, I picked something and wrote
down why. Newest milestone goes at the bottom.

## Milestone 0

**The reference screenshots are missing.** The plan mentions five of them, but the PDF
has no images. I'm working from the written descriptions, and guessed values are
marked in [era-spec.md](era-spec.md). We need the real pictures by milestone 6,
because that's where we compare against them.

**Plugins use `wasmi`, not `wasmtime`.** Both run WebAssembly, the format our plugins
use. The newest wasmtime that builds with Rust 1.85 is version 34, and it has a long
list of known security holes, including ways out of the sandbox. That defeats the
whole point of a sandbox. `wasmi` 0.41.3 builds with Rust 1.82 and has no known holes
as of December 2026. It's slower because it runs plugins step by step instead of
turning them into machine code, but a clock widget won't notice. It's pinned to that
exact version because many later ones need a newer Rust or have a memory bug.

**Rust crates get bundled, not packaged.** The plan says every dependency must be
packaged on every distro, or else vendored (copied into our source package). Arch and
openSUSE don't package Rust crates, so I vendor all of them everywhere. That also
means every distro builds the exact same code.

**Some crates aren't the newest version.** Debian 13 has Rust 1.85, and newer releases
of gtk4, zbus, notify, image and others need more than that. Cargo picks the newest
version that fits by itself, and the audit fails if one slips through.

**Leap 16 builds `gtk4-layer-shell` from source.** It's the one library Leap doesn't
have. The source is pinned with a checksum. The milestone 7 package has to do this too.

**There are six test containers but four Containerfiles.** openSUSE and Fedora each
have two versions to test, and both versions share one file.

**`rust-toolchain.toml` says `stable`.** The Debian container already tests Rust 1.85
for real, so nobody has to download an old Rust just to work on this.

**`cargo-deny` is downloaded prebuilt.** It checks for security holes and bad licenses,
but new versions need a newer Rust than Debian has. The download has a checksum.

**CI has two small shell scripts.** They only run while a test container is being
built, before Rust is ready. Nothing we ship uses them.

**`dep-probe` is an extra crate.** It links every planned library and does nothing
else, so we learn right away if one won't build somewhere. Once the real crates use
all of those libraries, it can go.

**Folders from the plan show up when they have something in them.** `data/`,
`packaging/`, `install.sh` and `xtask/artgen/` come with the milestones that fill them.
