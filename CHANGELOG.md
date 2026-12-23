# Changelog

## Unreleased

### Milestone 5: a first hello

- A short wizard greets you on the first start. It shows both eras side by side and lets you
  pick how dragging works. `tp-ctl show wizard` brings it back.

### Milestone 4: system objects

- `tp-lock` locks the screen and checks your password with PAM, the login system that every
  distro uses. If it crashes, the screen stays locked.
- `tp-notify` shows notifications, and a small bar when you change the volume or brightness.
- `tp-polkit` asks for a password when a program needs admin rights.
- System Setup is complete: eras, schemes, colors, fonts, screens, sound, power, network,
  Bluetooth, date, users and default apps.
- There's a clock, a system monitor, a task manager, sticky notes and a help viewer.
- `tp-wm` no longer throws out apps that hide a panel or popup. That was a bug in Smithay,
  the library underneath, so I work around it.

### Milestone 3: panels and eras

- `tp-pad` is the floating Era 3 panel. Drop objects on it, open its drawers, or drag it by
  the handle on its left.
- `tp-center` is the Era 4 bar with a menu, launchers, free space, windows, a pager, a
  system monitor, a tray, volume, battery, network and a clock.
- `tp-era set 3` and `tp-era set 4` change the whole look while your apps stay open.
- `tp-session` starts everything and restarts parts that crash. `tp-ctl` lets scripts control
  the desktop, and `tp-ctl doctor` finds out what's missing.
- All icons, pointers, wallpapers and sounds are drawn by `cargo run -p artgen`.

### Milestone 2: objects and folders

- `tp-om` keeps track of files, programs, drives, printers and system objects.
- `tp-shell` draws the desktop and folder windows with Icon, Tree and Details views.
- Drag with the right button to move, add Ctrl to copy, or Ctrl+Shift for a shadow.
- Every object has a settings notebook. Most pages are TOML files, so they're easy to add.
- Drag from Templates to make something new. The shredder has undo.

### Milestone 1: the compositor

- `tp-wm` runs inside another desktop, on bare hardware, or without a screen for tests.
- Every window gets our frame, including apps that would rather draw their own.
- Windows can be moved, resized, minimized, maximized and closed by mouse or keyboard.
- There's a system menu, a window list, an Alt+Tab switcher and virtual desktops.
- X11 apps work through XWayland.

### Milestone 0: groundwork

- Set up the workspace with all 13 crates. The programs are placeholders for now.
- Wrote the architecture plan and the description of both eras.
- Added `cargo xtask dep-audit`, which looks up every dependency on every distro.
- Added `cargo xtask ci`, which builds and tests in a container for each distro.
- Added checks for formatting, lints, licenses, known security holes and names we
  can't ship.
