# Changelog

## Unreleased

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
