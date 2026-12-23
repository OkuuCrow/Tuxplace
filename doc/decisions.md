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

## Milestones 1 and 2

**There are three crates the plan doesn't list.** `tp-draw` draws bevels and text without
any toolkit. The compositor uses it for window frames. `tp-ui` has the GTK helpers that all
our windows share. They're separate because Cargo builds each library once with every
feature anyone asked for, and I don't want GTK anywhere near the compositor. `tp-plugin`
runs WebAssembly plugins, because both `tp-om` and the panels need that.

**The current era is a tiny file.** `tp-session` writes it to
`$XDG_RUNTIME_DIR/tuxplace/era`, and every program watches it along with `config.toml`.
That way a program notices a new era even if it started before the session's D-Bus name was
ready. The order is: that file, then `TUXPLACE_ERA`, then the settings, then Era 4.

**The compositor draws its own menus.** The system menu, the window list and the Alt+Tab
switcher all come from `tp-wm`. If the shell crashes, you can still get to your windows.

**Panels ask us about windows, not Wayland.** They use our D-Bus interface.
`tp-wm` also has the `wlr-foreign-toplevel` protocol, but that's for other people's tools.

**One graphics card does all the drawing.** Screens on a second card just show the
finished picture. It's slower than letting each card draw, but far less can go wrong.

**Moving a system file makes a shadow instead.** If you drag a program out of the Programs
folder, moving its real file would need admin rights and break the program for everyone.
The same goes for objects that aren't files, like the shredder.

**Undoing a new object shreds it.** You could've written something into it already, so I
don't delete it for good.

**Shredding uses the normal trash folder.** Other desktops and file managers see the same
things in there. The dates in it are UTC, because local time would need another library.

**A shadow's original is found by its inode.** That's the number the drive uses for a file.
`tp-om` knows right away when it moves something itself or sees another program do it in a
folder it's watching. Otherwise it goes looking the next time you use the shadow, and it
stops after 50,000 files so it can't hang forever.

## Milestone 3

**`GTK_THEME` isn't set.** The plan says to set it, but GTK treats that variable as fixed
until the app closes, so apps couldn't follow a live era switch. I use the desktop settings
that GNOME apps read (`gsettings`) instead, and those change right away.

**Your Kvantum choice is safe.** Kvantum is what makes Qt apps match. `tp-session` only
changes its settings file if there isn't one yet or if it already says Tuxplace.

**The volume goes through `wpctl`.** That's the small command that comes with WirePlumber.
Using it means there's one less library to link, and the desktop still starts without sound.

**Our own programs draw with the processor.** GTK can use the graphics card, but that takes
a lot more memory per program, and flat gray boxes don't need it.

**Copy, move or shadow is picked when a drag starts.** Wayland apps only learn about the Ctrl
and Shift keys from the compositor, and mixed answers made some apps delete the original.
Now our side always says "copy" to other apps and does the moving itself.

**Dropping a system object on a panel button adds a launcher.** You can't put the clock
into the shredder anyway. Files still go to the object that you drop them on.

**The parts end together with `tp-session`.** The kernel can send a signal to a program when
its parent is gone. Without that, a killed session would leave a desktop that nobody controls.

## Milestone 4

**No PAM file, no lock.** PAM needs a small file that says how to check a password. If it's
missing, `tp-lock` refuses to start, because otherwise nobody could unlock the screen again.
Exit code 2 means "I never locked". Any other failure counts as a crash, and `tp-session`
restarts the lock screen every time.

**The compositor only listens to the first lock screen.** While that one is alive, another
program can't take over the lock and then open it.

**The PAM file says `include login`.** The common files have different names on each distro,
but the one for `login` exists everywhere.

**The lock screen doesn't use GTK.** The GTK library for lock screens isn't in Debian 13, so
I draw it myself with `smithay-client-toolkit`. It's small, and it starts fast.

**Passwords go to polkit's own helper.** `tp-polkit` only shows the dialog. The helper that
comes with polkit checks the password, through its socket or the older setuid program.

**Small tools live inside `tp-shell`.** The clock, the task manager and the notes would each
need about 40 MB as their own program. Inside the shell they cost almost nothing.

**A new user picks a password at the first login.** That way it never travels through our
settings page.

**Company Wi-Fi needs another program.** Networks with a user name and certificates have too
many options for one page, so I point to `nm-connection-editor` or `nmtui` for those.

**The desktop calls itself `Tuxplace:wlroots`.** We don't use wlroots, but that second name
makes the screen sharing portal pick the backend that works with us.

## Milestones 5 and 6

**Apps made with libadwaita keep their own look.** Many new GNOME apps, like Files and
Calculator, use that library, and it ignores themes on purpose. They get our frame, font and
pointer. Setting `GTK_THEME` would change them, but then switching eras couldn't reach apps
that are already open, and those apps often look broken with it.

**Schemes change everything, colors and fonts change one thing.** Dropping a scheme on the
desktop changes the whole desktop. Dropping a color only changes the thing under the pointer.

**The saved pictures come from one container.** Fonts look a bit different on each distro, so
`screenshot-diff` always runs in the Debian one.

## Milestone 7

**No theme for SDDM.** Its themes are written in QML, and this project is all Rust.
[login.md](login.md) explains what you can do instead.

**Only one list of files.** Every package calls `cargo xtask install`. Otherwise I'd have to
keep five lists the same.

**The openSUSE Leap package brings its own `gtk4-layer-shell`.** Leap doesn't have that
library. The copy is in a private folder, so it can't get in the way of anything.

**Random tests only ask questions with garbage.** The test for `tp-om` sends strange names to
the calls that look things up. Moving and shredding only happen with files that it made
itself, so a bug can't eat your home folder.

**The second lock screen is told no by its connection.** At first I looked at whether the
first one covered a screen already. That left a short moment where another program could take
over, so now `tp-wm` remembers which program holds the lock.
