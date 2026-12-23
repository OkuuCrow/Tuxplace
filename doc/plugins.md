# Plugins

A plugin can add a widget to the top bar, or a new class of objects. Plugins are WebAssembly
files (`.wasm`), which is a kind of program that runs inside a sandbox. That means a plugin
can't read your files, use the network or crash the panel. It only gets text and gives back
text.

They go into one of these folders, and Tuxplace loads them when it starts:

- `~/.local/share/tuxplace/plugins` for just you
- `/usr/share/tuxplace/plugins` for everyone

## The rules

Every plugin has to export:

| Name | What it does |
|---|---|
| `memory` | Its memory, so I can read the text |
| `tp_version() -> i32` | Has to return `1` |
| `tp_alloc(length: i32) -> i32` | Makes room for that many bytes and returns where. That's where the desktop puts text for you |

Functions that take text get two numbers: where it starts and how many bytes it has.
Functions that give back text return one 64-bit number. The top half is where the text starts
in memory, and the bottom half is how many bytes it has. The text has to be UTF-8.

A plugin can't import anything, may use up to 16 MB of memory, and gets stopped if one call
takes too long.

## A widget for the top bar

| Name | When it's called | What it returns |
|---|---|---|
| `tp_widget() -> i64` | Once at the start | TOML with `name` and `interval` (seconds between updates) |
| `tp_update(start: i32, length: i32) -> i64` | Every `interval` seconds | TOML with `text`, `tip` and `icon`. All of them are optional |
| `tp_click(start: i32, length: i32) -> i64` | When someone clicks it. You can leave this one out | Same as `tp_update` |

The text that `tp_update` and `tp_click` get is the time in seconds since 1970, because a plugin
can't look at the clock by itself.

To show the widget, add its name to the list in the Panels object, or to `center.widgets` in
`~/.config/tuxplace/config.toml`.

### Example

This one counts your clicks. Make a new library with `cargo new --lib clicks`, and put this
into its `Cargo.toml`:

```toml
[lib]
crate-type = ["cdylib"]
```

Then `src/lib.rs`:

```rust
use std::cell::{Cell, RefCell};

thread_local! {
    static CLICKS: Cell<u32> = const { Cell::new(0) };
    // The text has to stay in memory until the desktop has read it.
    static ANSWER: RefCell<String> = const { RefCell::new(String::new()) };
    // The desktop writes the text for us in here.
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

fn answer(text: String) -> i64 {
    ANSWER.with(|answer| {
        *answer.borrow_mut() = text;
        let answer = answer.borrow();
        ((answer.as_ptr() as i64) << 32) | answer.len() as i64
    })
}

fn show() -> i64 {
    answer(format!("text = \"{} clicks\"", CLICKS.get()))
}

#[no_mangle]
pub extern "C" fn tp_version() -> i32 {
    1
}

#[no_mangle]
pub extern "C" fn tp_alloc(length: i32) -> i32 {
    INPUT.with(|input| {
        *input.borrow_mut() = vec![0; length as usize];
        input.borrow().as_ptr() as i32
    })
}

#[no_mangle]
pub extern "C" fn tp_widget() -> i64 {
    answer("name = \"clicks\"\ninterval = 60".into())
}

#[no_mangle]
pub extern "C" fn tp_update(_start: i32, _length: i32) -> i64 {
    show()
}

#[no_mangle]
pub extern "C" fn tp_click(_start: i32, _length: i32) -> i64 {
    CLICKS.set(CLICKS.get() + 1);
    show()
}
```

Build it and put it in place:

```sh
cargo build --release --target wasm32-unknown-unknown
mkdir -p ~/.local/share/tuxplace/plugins
cp target/wasm32-unknown-unknown/release/clicks.wasm ~/.local/share/tuxplace/plugins/
```

## A new class of objects

| Name | What it does |
|---|---|
| `tp_class() -> i64` | Describes the class in TOML |
| `tp_act(start: i32, length: i32) -> i64` | Does one of your menu items |

`tp_class` returns something like this:

```toml
name = "RecipeFile"
parent = "TPDataFile"
icon = "text-x-generic"
extensions = ["recipe"]
menu = [["cook", "What do I need?"]]
```

Files that end in `.recipe` now have your class. When someone picks your menu item, `tp_act`
gets three lines of text: the action, the object's ID and its title. Whatever text it returns
is shown in a message.

Names that start with `TP` are taken by the built-in classes.
