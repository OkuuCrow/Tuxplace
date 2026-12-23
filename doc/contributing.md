# Contributing

## Before you commit

1. `cargo fmt --all`
2. `cargo clippy --all-targets -- -D warnings`
3. `cargo test`
4. `cargo xtask ci`, which does all of that on every distro and also checks licenses
   and known security holes
5. `cargo xtask screenshot-diff`, if you changed how something looks. If the new look is
   what you want, add `--update` and commit the new pictures
6. `cargo xtask pot`, if you changed a text that people can see. A test reminds you

## Rules

- **Only original artwork and names.** `cargo xtask check-names` looks for names we
  can't use. It can't look at pictures, so please never trace or copy old icons.
- **Everything is Rust 2021 and has to build with Rust 1.85.**
- **No unsafe code**, except in crates that talk to C or hardware. Those are listed in
  `xtask/src/rules.rs`, and each unsafe block needs a comment saying why it's okay.
- **Only `tp-session` may depend on `tp-wm`.** A test checks this.
- **No code just for one distro.** Differences belong in the packaging.

## Adding a dependency

1. A system library goes in `ci/deps.toml` with its name on every distro, and in the
   Containerfiles. A crate goes in `[workspace.dependencies]` and in `xtask/dep-probe`.
2. Run `cargo xtask dep-audit`. It has to be green, and it updates
   [dep-audit.md](dep-audit.md) for you.

## Packages

`cargo xtask package` makes a real package for each distro in its own container, and puts
them into `target/package`. The recipes are in `packaging`. All of them call
`cargo xtask install`, so the list of files is only in one place, `xtask/src/install.rs`.

## Translating

1. Copy `po/tuxplace.pot` to `po/de.po` (or your language) and fill in every `msgstr`. An
   editor like Poedit makes that easy.
2. Try it out:

```sh
mkdir -p ~/.local/share/locale/de/LC_MESSAGES
msgfmt po/de.po -o ~/.local/share/locale/de/LC_MESSAGES/tuxplace.mo
```

## Commit messages

Use the conventional format, like `feat(wm): draw window frames`, and keep commits
small. Add a line to `CHANGELOG.md` at the end of each milestone.
