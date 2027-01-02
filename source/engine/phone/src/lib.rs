//! The engine for the iPhone and iPad app. It is the program fka itself, without its command line: every file is packed, checked and saved in the same way.
#![allow(dead_code, unused_imports)]
#[path = "../../src/main.rs"]
mod engine;
pub use engine::phone::*;
