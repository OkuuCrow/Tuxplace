# The two eras

Tuxplace has two looks, and I call them eras. Both get installed, and you can flip
between them without logging out. Era 4 is the default.

The main rule: **if a difference isn't listed on this page, there isn't one.** An era
may only change skin files, which panel runs, a few default settings and the icon
variant. All of it lives in `era3.toml` and `era4.toml`, so a third era would just be
one more file.

**Heads up about colors:** the prompt talks about five reference screenshots, but I
never got the images. Every value here comes from the written description. Rows
marked *guess* are my own picks, and they need checking against the real pictures.

## Side by side

| | Era 3 | Era 4 |
|---|---|---|
| Panel | TuxPad (`tp-pad`) | TuxCenter (`tp-center`) |
| Panel place | Floating, bottom center, can go to any edge | Full width at the top, can go to the bottom |
| Desktop | Flat teal `#00AAAA`, or sage `#7FB5A8` | Deep blue `#00007F` to `#1A2A9F` with a woven bump texture |
| Wallpaper logo | Big extruded blue/red "TUXPLACE" with a swirl of monitors | Slate-blue 3D italic "TUXPLACE" with a soft shadow, centered |
| Title bar buttons | Minimize, maximize | Minimize, maximize, close |
| Folder windows | No menu bar, menus by right-click | Menu bar, flat toolbar and status line |
| Icons | 32 px, about 16 colors, thick outline | 32 px and 16 px, dithered shading |
| Icon label | White on a dark-blue plate when selected | Colored plate when selected, clear when not |
| Quick Menu | None | Optional, off by default |
| Font | 9 pt sans, bitmap feel | 9 pt sans, slightly cleaner |

## Window frame

The frame is drawn with math instead of pictures, so it stays sharp at any scale.

| Part | Era 3 | Era 4 |
|---|---|---|
| Frame gray | `#CCCCCC` | `#C0C0C0` |
| Bevel light | `#FFFFFF` | `#FFFFFF` |
| Bevel shadow | `#808080` | `#808080` |
| Bevel dark edge | `#000000` *guess* | `#000000` *guess* |
| Bevel width | 4 px | 4 px |
| Title height | 20 px *guess* | 20 px *guess* |
| Title button size | 18 px *guess* | 18 px *guess* |
| Active title | `#5FAFAF`, black text *guess* | `#2A3F9F`, white text *guess* |
| Inactive title | flat `#CCCCCC` | flat `#C0C0C0` |

A *bevel* is the light edge on the top and left plus the dark edge on the bottom and
right. It's what makes a flat gray box look like it sticks out. Swap the two sides
and it looks pressed in.

## TuxPad (Era 3)

- Left side: a 2×2 grid of text buttons, which are Lockup, Find, Shut down and
  Window list.
- Right side: icon buttons, each with a thin tab above it with a small ▲. The tab
  opens a drawer of more icons.
- Drawers at the start: Drives, Command Prompts, Help and Shredder.

## TuxCenter (Era 4)

It's 22 px tall at normal scale. From left to right:

1. Logo button
2. Small icon buttons
3. Drive widget, like `C: 399 MB Free`, in a sunken field
4. Window list, one sunken tab per window
5. Status tray
6. Sunken clock, like `03:59:06 PM`

Hovering over anything shows yellow help text.

## Quick Menu (Era 4 only)

A cascading menu on the left edge: Info, System, Network Connections, Applications,
Task List, Disk, Find, Run, Preferences, Quit. It opens with `Super+Space` once it's
turned on.

## How an era gets picked

In this order, where the first one that is set wins:

1. The `TUXPLACE_ERA` variable at login (`3` or `4`)
2. The saved choice from the first-run wizard, `tp-era set`, or the Look Era object
3. The default, Era 4

If you switch eras during a session, that wins until you log out, even when
`TUXPLACE_ERA` is set.

## Names and artwork

Everything visual is original and drawn by our own generator. Shipped files never
use the old product's names or artwork, and `cargo xtask check-names` looks for that.
