//! SuperMorph server library. `main.rs` is a thin CLI over this.

pub mod api;
pub mod app;
pub mod auth;
pub mod config;
pub mod error;
pub mod github;
pub mod metadata;
pub mod morphe;
pub mod sources;
pub mod state;
pub mod storage;

pub use config::Config;
pub use state::AppState;
