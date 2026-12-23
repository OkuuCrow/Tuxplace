//! Runs WebAssembly plugins in a sandbox. A plugin can't touch files or the network. It
//! can only take text in and give text back. doc/plugins.md explains how to write one.
#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use wasmi::{Config, Engine, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder};

/// Plugins say which version of these rules they were made for.
pub const VERSION: i32 = 1;

/// How much work one call may do. It's enough for a widget and stops endless loops.
const FUEL: u64 = 20_000_000;
const MAX_MEMORY: usize = 16 * 1024 * 1024;
const MAX_TEXT: usize = 256 * 1024;

pub struct Plugin {
    pub path: PathBuf,
    store: Store<StoreLimits>,
    instance: wasmi::Instance,
    memory: Memory,
}

impl Plugin {
    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::from_bytes(path, &bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn from_bytes(path: &Path, bytes: &[u8]) -> Result<Self, String> {
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, bytes).map_err(|e| e.to_string())?;
        let limits = StoreLimitsBuilder::new()
            .memory_size(MAX_MEMORY)
            .instances(1)
            .memories(1)
            .tables(4)
            .build();
        let mut store = Store::new(&engine, limits);
        store.limiter(|limits| limits);
        store.set_fuel(FUEL).map_err(|e| e.to_string())?;
        // The linker is empty, so a plugin that wants to import anything won't load.
        let instance = Linker::new(&engine)
            .instantiate(&mut store, &module)
            .and_then(|instance| instance.start(&mut store))
            .map_err(|e| e.to_string())?;
        let memory = instance
            .get_memory(&store, "memory")
            .ok_or("it doesn't export its memory")?;
        let mut plugin = Self {
            path: path.to_owned(),
            store,
            instance,
            memory,
        };
        let version = plugin
            .instance
            .get_typed_func::<(), i32>(&plugin.store, "tp_version")
            .and_then(|version| version.call(&mut plugin.store, ()))
            .map_err(|e| e.to_string())?;
        if version != VERSION {
            return Err(format!(
                "it needs plugin version {version}, and I have {VERSION}"
            ));
        }
        Ok(plugin)
    }

    pub fn has(&self, function: &str) -> bool {
        self.instance.get_func(&self.store, function).is_some()
    }

    /// Calls a function that takes nothing and gives back text.
    pub fn text(&mut self, function: &str) -> Result<String, String> {
        self.store.set_fuel(FUEL).map_err(|e| e.to_string())?;
        let packed = self
            .instance
            .get_typed_func::<(), i64>(&self.store, function)
            .and_then(|function| function.call(&mut self.store, ()))
            .map_err(|e| e.to_string())?;
        self.read(packed)
    }

    /// Calls a function that takes text and gives back text.
    pub fn text_with(&mut self, function: &str, input: &str) -> Result<String, String> {
        self.store.set_fuel(FUEL).map_err(|e| e.to_string())?;
        let length = i32::try_from(input.len()).map_err(|_| "the text is too long")?;
        let start = self
            .instance
            .get_typed_func::<i32, i32>(&self.store, "tp_alloc")
            .and_then(|alloc| alloc.call(&mut self.store, length))
            .map_err(|e| e.to_string())?;
        self.memory
            .write(&mut self.store, start as u32 as usize, input.as_bytes())
            .map_err(|e| e.to_string())?;
        let packed = self
            .instance
            .get_typed_func::<(i32, i32), i64>(&self.store, function)
            .and_then(|function| function.call(&mut self.store, (start, length)))
            .map_err(|e| e.to_string())?;
        self.read(packed)
    }

    /// Text comes back as one number: the top half is where it starts, the bottom half is
    /// how long it is.
    fn read(&self, packed: i64) -> Result<String, String> {
        let packed = packed as u64;
        let (start, length) = ((packed >> 32) as usize, (packed & 0xffff_ffff) as usize);
        if length > MAX_TEXT {
            return Err("it gave back way too much text".into());
        }
        let mut bytes = vec![0; length];
        self.memory
            .read(&self.store, start, &mut bytes)
            .map_err(|e| e.to_string())?;
        String::from_utf8(bytes).map_err(|_| "it gave back text that isn't UTF-8".into())
    }
}

/// Loads every plugin in a folder. Broken ones get skipped, along with the reason.
pub fn load_all(dir: &Path) -> (Vec<Plugin>, Vec<String>) {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "wasm"))
        .collect();
    paths.sort();
    let mut good = Vec::new();
    let mut bad = Vec::new();
    for path in paths {
        match Plugin::load(&path) {
            Ok(plugin) => good.push(plugin),
            Err(error) => bad.push(error),
        }
    }
    (good, bad)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin(text: &str) -> Result<Plugin, String> {
        Plugin::from_bytes(Path::new("test.wasm"), text.as_bytes())
    }

    const ECHO: &str = r#"(module
        (memory (export "memory") 1)
        (data (i32.const 8) "hello")
        (func (export "tp_version") (result i32) i32.const 1)
        (func (export "tp_alloc") (param i32) (result i32) i32.const 100)
        (func (export "hello") (result i64) i64.const 0x800000005)
        (func (export "far") (result i64) i64.const 0x7fffffff00000005)
        (func (export "forever") (result i64) (loop br 0) i64.const 0)
        (func (export "echo") (param i32 i32) (result i64)
            local.get 0 i64.extend_i32_u i64.const 32 i64.shl
            local.get 1 i64.extend_i32_u i64.or))"#;

    #[test]
    fn passes_text_both_ways() {
        let mut plugin = plugin(ECHO).unwrap();
        assert_eq!(plugin.text("hello").unwrap(), "hello");
        assert_eq!(plugin.text_with("echo", "penguin").unwrap(), "penguin");
        assert!(plugin.has("echo") && !plugin.has("nope"));
    }

    #[test]
    fn survives_bad_plugins() {
        let mut echo = plugin(ECHO).unwrap();
        assert!(echo.text("forever").is_err());
        assert!(echo.text("far").is_err());
        // It still works after one of its functions went wrong.
        assert_eq!(echo.text("hello").unwrap(), "hello");
        let wrong_version = r#"(module (memory (export "memory") 1)
            (func (export "tp_version") (result i32) i32.const 9))"#;
        assert!(plugin(wrong_version).is_err());
        let wants_import = r#"(module (import "env" "open" (func)) (memory (export "memory") 1)
            (func (export "tp_version") (result i32) i32.const 1))"#;
        assert!(plugin(wants_import).is_err());
        let greedy = r#"(module (memory (export "memory") 1000)
            (func (export "tp_version") (result i32) i32.const 1))"#;
        assert!(plugin(greedy).is_err());
    }
}
