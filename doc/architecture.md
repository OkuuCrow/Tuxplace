# How Tuxplace fits together

This is my plan for how the whole desktop is built. I wrote it before the code, so
if something here turns out wrong, I fix this file and write the reason in
[decisions.md](decisions.md).

## The big idea

In Tuxplace, everything you see is an *object*. A folder, a printer, the clock and
the shredder all have a class (what kind of thing it is), a title, an icon and a
Settings notebook (a window with tabs where you change how the object works).

A desktop is too big for one program, so I split it into several small ones. If the
panel crashes, your apps stay open, and `tp-session` just starts the panel again.

## The programs

| Program | Crate | What it does |
|---|---|---|
| `tp-wm` | `tp-wm` | The compositor: it puts every window on the screen, draws the window frames and handles the mouse and keyboard. |
| `tp-shell` | `tp-shell` | Draws the desktop background and icons, and hosts folder windows (`tp-folder`), menus and drag and drop. |
| `tp-pad` | `tp-pad` | TuxPad, the floating panel for Era 3. |
| `tp-center` | `tp-center` | TuxCenter, the full-width bar for Era 4. |
| `tp-om` | `tp-om` | The Object Model daemon (a background program). It keeps track of every object. |
| `tp-lock` | `tp-lock` | Lockup, the lock screen. |
| `tp-notify` | `tp-notify` | Notification pop-ups and the volume/brightness display. |
| `tp-polkit` | `tp-polkit` | The password box you see when something needs admin rights. |
| `tp-session` | `tp-session` | Starts everything, restarts crashed parts, and handles logout and shutdown. |
| `tp-ctl`, `tp-era` | `tp-ctl` | Command-line tools for scripting and for switching eras. |

Three more crates are libraries, meaning shared code with no program of their own:

- `tp-common`: shared types, config loading, era and skin files, and D-Bus names.
- `tp-panel-core`: widgets, drawers and the tray, used by both panels.
- `tp-notebook`: the Settings notebook widget.

## Who is allowed to use whom

```
tp-common  <- everybody
tp-panel-core <- tp-pad, tp-center
tp-notebook   <- tp-shell, tp-pad, tp-center
tp-wm         <- tp-session only
```

Nothing except `tp-session` may depend on `tp-wm`. That rule keeps the compositor
replaceable and stops window code from leaking into the rest. A test in `xtask`
reads the real dependency graph and fails if anyone breaks it.

## How the programs talk

There are two channels:

1. **Wayland** is the protocol (the agreed language) between apps and the
   compositor. Panels, the desktop surface and the lock screen are ordinary Wayland
   clients that use extra protocols: layer-shell to stick to screen edges,
   foreign-toplevel to list windows, and session-lock to lock safely.
2. **D-Bus** is the message system Linux desktops already use between programs.
   These are the names I'm reserving on the session bus:

| Bus name | Owner | Main job |
|---|---|---|
| `org.tuxplace.ObjectModel` | `tp-om` | Look up, create, move, copy, shadow and shred objects; signals when one changes |
| `org.tuxplace.Session` | `tp-session` | Era switching, restart, logout |
| `org.tuxplace.WindowManager` | `tp-wm` | Reload the skin, minimize mode, Retro Mode |
| `org.tuxplace.Shell` | `tp-shell` | Open objects, settings and dialogs |
| `org.freedesktop.Notifications` | `tp-notify` | The standard notification interface |

All methods of our own services are in `crates/tp-common/src/bus.rs`, and
[object-model.md](object-model.md) explains the biggest one.

### Switching eras live

1. `tp-era set 4` calls `org.tuxplace.Session`.
2. `tp-session` saves the choice, then sends an `EraChanged` signal.
3. `tp-wm` re-reads the skin and redraws the frames. `tp-shell` swaps the icons and
   wallpaper.
4. `tp-session` starts the new panel, waits until it is on screen, then stops the
   old one.

Normal apps never get restarted. The whole thing has to take less than a second.

## Where things are saved

| What | Where |
|---|---|
| Desktop objects | `~/Desktop` (or the XDG desktop folder), plus a hidden `.tuxplace/` folder |
| Info about one file | Extended attributes named `user.tuxplace.*` (small notes the filesystem attaches to a file) |
| Same, if the filesystem can't do that | `.tuxplace/<hash>.toml` next to the file |
| Objects that aren't files | `~/.local/share/tuxplace/objects/*.tpo` |
| User settings | `~/.config/tuxplace/` |
| Era, skin and other shared data | `/usr/share/tuxplace/` |

Only `tp-om` writes object info. Everyone else asks it over D-Bus, so two programs
can't overwrite each other's changes.

## Working without systemd

I use the `org.freedesktop.login1` D-Bus interface for shutdown and suspend, and
elogind provides that too. `tp-session` always starts everything by itself.

If systemd is there, `tp-session` also starts `tuxplace-session.target`. That's a small
file that only says "a desktop is running now". The portals (they let apps share the
screen or pick a file) wait for that.

## Unsafe code

Every crate has `#![forbid(unsafe_code)]`, which makes the compiler reject code that
skips Rust's memory checks. Only crates that talk straight to C or to hardware may
drop it, and each unsafe block there needs a comment saying why it is okay.

## Plugins

Rust has no stable ABI (compiled Rust libraries from different compilers don't fit
together), so plugins are WebAssembly modules that run in a sandbox. They cover
extra object classes and TuxCenter widgets. [plugins.md](plugins.md) has an example.

## Tests

- Every crate has unit tests.
- `crates/tp-om/tests/random.rs` moves, copies and shreds files at random and checks that
  none gets lost.
- `crates/tp-wm/tests/protocols.rs` starts the compositor without a screen and talks to it
  like a real app.
- `cargo xtask screenshot-diff` takes pictures of both eras and compares them with saved
  ones.

## Performance budget

- Idle compositor + shell: under 120 MB of RAM and under 1% CPU
- Cold session start: under 3 seconds on a 2018 laptop

Here's what I measured. "Without a graphics card" is the headless mode, and the virtual
machine draws everything with the CPU, so it keeps pictures in normal RAM that would
usually sit on the graphics card.

| | `tp-wm` | `tp-shell` | CPU while idle |
|---|---|---|---|
| Without a graphics card | 50 MB | 55 MB | |
| Virtual machine | 140 MB | 68 MB | 0.1% |

I haven't measured it on a real graphics card yet.
