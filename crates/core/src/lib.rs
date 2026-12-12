//! Core of the local coding agent (product name not chosen yet).
//!
//! Layers, bottom up:
//! - `paths`: where engines, models, profiles and logs live
//! - `hw`, `catalog`, `download`: hardware scan, model recommendation, verified downloads
//! - `engine`: the llama-server supervisor and the refusal toggle (`Mode` → explicit LoRA scale + cache slot)
//! - `policy`, `guard`, `proxy`: the protection layer, active in every mode
//! - `tools`, `agent`: the coding agent loop; every tool call passes the policy engine before it runs

pub mod agent;
pub mod app;
pub mod catalog;
pub mod download;
pub mod engine;
pub mod exec;
pub mod gguf;
pub mod guard;
pub mod hw;
pub mod job;
pub mod paths;
pub mod policy;
pub mod profile;
pub mod proxy;
pub mod sandbox;
pub mod settings;
pub mod studio;
pub mod tools;

pub use engine::Mode;
