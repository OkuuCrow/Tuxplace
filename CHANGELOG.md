# Changelog

## Unreleased

### Milestone 0: groundwork

- Set up the workspace with all 13 crates. The programs are placeholders for now.
- Wrote the architecture plan and the description of both eras.
- Added `cargo xtask dep-audit`, which looks up every dependency on every distro.
- Added `cargo xtask ci`, which builds and tests in a container for each distro.
- Added checks for formatting, lints, licenses, known security holes and names we
  can't ship.
