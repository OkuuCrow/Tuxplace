//! The Object Model: classes, settings, templates, shadows and the shredder. The daemon in
//! `main.rs` puts all of it on D-Bus.
#![forbid(unsafe_code)]

pub mod class;
pub mod drives;
pub mod files;
pub mod model;
pub mod printers;
pub mod shadows;
pub mod store;
pub mod system;
pub mod trash;

pub use model::Model;

pub type Result<T> = std::result::Result<T, String>;
