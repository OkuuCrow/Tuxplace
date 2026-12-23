# The object model

Everything in Tuxplace is an object, and `tp-om` is the program that keeps track of them. The
desktop, the folder windows and the panels only show what it tells them.

## What an object is

| Part | Example | What it's for |
|---|---|---|
| ID | `/home/me/notes.txt` or `tp:drives` | The name that programs use |
| Class | `TPDataFile` | What kind of thing it is, and so what it can do |
| Title | `notes.txt` | The name you see |
| Icon | `text-x-generic` | |
| Notes | `x`, `y`, `text-color` | Everything you changed about it |

Files use their path as the ID. Things that aren't files get a name with a prefix:

| ID | What it is |
|---|---|
| `tp:desktop`, `tp:shredder`, `tp:drives`, `tp:templates`, ... | System objects |
| `tp:setting/fonts` | A settings object from System Setup |
| `tp:drive/sda1` | One drive |
| `tp:printer/Office` | One printer |
| `app:firefox.desktop` | An installed program, by its `.desktop` file. When you type it, `app:firefox` is enough |
| `win:12` | A minimized window |

## Classes

A class says which menu items, settings pages and icon an object has, and what happens when
you drop something on it. A class that doesn't answer a question passes it on to its parent.
That's called inheritance.

```
TPObject
├─ TPFileSystem
│  ├─ TPDataFile ─ TPImageFile, TPProgramFile, TPStickyNote, ...
│  └─ TPFolder ─ TPDesktop, TPStartup, TPTemplates, TPDrives, TPPlace
├─ TPProgram      an installed program
├─ TPLink         a web address
├─ TPShadow       a live link to another object
├─ TPShredder     drop things here to throw them away
├─ TPDisk         a drive
├─ TPPrinter      a printer
├─ TPClock, TPPulse, TPViewer, TPTool, TPHelp
└─ TPSetting ─ TPPalette
```

Plugins can add more classes. [plugins.md](plugins.md) shows how.

## Where the notes are saved

For files they go into *extended attributes*. Those are small notes that the filesystem keeps
together with a file, so they survive when you move it. They all start with `user.tuxplace.`,
and you can look at them with `getfattr -d file`.

Some filesystems, like the FAT on most USB sticks, can't do that. Then the notes go into a
hidden folder called `.tuxplace` next to the file. Objects that aren't files keep theirs in
`~/.local/share/tuxplace/objects`.

## Dropping

| Keys while dragging | What happens |
|---|---|
| none | Moves it. From another drive it copies |
| Ctrl | Copies it |
| Shift | Always moves it |
| Ctrl + Shift | Makes a shadow |

The target's class decides the rest: a program opens the file, a printer prints it, and the
shredder shreds it.

Before anything moves, `tp-om` checks that it makes sense. You can't drop a folder into
itself, and your home folder and the desktop have to stay where they are.

## Shadows

A shadow is a symbolic link plus a note about the original's *inode*, which is the number the
filesystem uses for a file. When `tp-om` moves the original, it fixes all of its shadows right
away. If another program moved it, `tp-om` finds it again by that number.

## Undo

The last changes are kept in a list, and undo takes them back one by one. Shredding puts
things into the normal trash folder, so they're safe until you empty the shredder. Undo never
deletes anything for good.

A test called `random` in `crates/tp-om/tests` does hundreds of random moves, copies, shadows,
shreds and undos and checks that no file ever gets lost.

## Talking to it

`tp-om` listens on the session bus (D-Bus, the message system that Linux desktops use) as
`org.tuxplace.ObjectModel`, at `/org/tuxplace/ObjectModel`. The easy way is `tp-ctl`:

```sh
tp-ctl list tp:system        # what's in a folder
tp-ctl open tp:drives        # open something
tp-ctl shred old.txt         # throw it away
tp-ctl undo                  # get it back
```

And this works from any language that can use D-Bus:

```sh
gdbus call --session -d org.tuxplace.ObjectModel -o /org/tuxplace/ObjectModel \
    -m org.tuxplace.ObjectModel.List tp:templates
```

| Method | What it does |
|---|---|
| `List(folder)`, `Get(id)`, `Find(folder, text)` | Look at objects |
| `Menu(id)`, `Pages(id)`, `Act(id, action)` | What an object can do, and doing it |
| `Settings(id)`, `SetSetting(id, key, value)`, `SetPosition(id, x, y)` | Its notes |
| `Create(template, folder, x, y)`, `MakeTemplate(id)` | New objects |
| `Rename(id, title)`, `DropOn(sources, target, action, x, y)` | Moving things around |
| `Shred(ids)`, `Restore(token)`, `Undo()` | Throwing away and getting back |
| `DeleteForever(ids)`, `EmptyShredder()` | No way back from these |

The signal `Changed(folder)` says that something in a folder is different now.
