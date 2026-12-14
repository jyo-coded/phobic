//! Core of PHOBIC, shared by the desktop app and the command line.
//!
//! Layers, bottom up:
//! - platform: `paths`, `settings`, `hw`, `job`, `exec`, `sandbox`
//! - models: `gguf`, `catalog`, `library`, `download`, `engine` (with the refusal switch), `profile`, `measure`,
//!   `studio` (builds files for the switch), `abliteration` (takes ready-made ones), `refusals` (models without any)
//! - protection, active in every mode: `policy`, `guard`, `proxy`
//! - work: `tools`, `changes` (diffs, undo), `syntax`, `checks`, `phobic` (the loop)
//! - `packages`: optional looks and companions for the desktop app
//! - `store` (history) and `hub`, the one entry point both the desktop app and the command line use

pub mod abliteration;
pub mod agent;
pub mod app;
pub mod catalog;
pub mod changes;
pub mod checks;
pub mod download;
pub mod effects;
pub mod engine;
pub mod exec;
pub mod gguf;
pub mod guard;
pub mod hub;
pub mod hw;
pub mod job;
pub mod library;
pub mod manners;
pub mod measure;
pub mod packages;
pub mod paths;
pub mod policy;
pub mod profile;
pub mod proxy;
pub mod refusals;
pub mod sandbox;
pub mod settings;
pub mod store;
pub mod studio;
pub mod syntax;
pub mod tools;

pub use engine::Mode;
