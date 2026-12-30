//! Thin Tauri IPC adapters. Each module translates the IPC boundary
//! (`State`, `Window`) into owned values and delegates to domain modules.
//! No business logic lives here.

pub mod dictation;
pub mod history;
pub mod keys;
pub mod llm;
pub mod meeting;
pub mod models;
pub mod recordings;
pub mod settings;
pub mod status;
pub mod system;
pub mod update;
pub mod workspace;
