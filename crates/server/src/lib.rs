//! SuperMorph server library. `main.rs` is a thin CLI over this.

pub mod agents;
pub mod api;
pub mod apk_files;
pub mod app;
pub mod apps;
pub mod auth;
pub mod automation;
pub mod backup;
pub mod builds;
pub mod config;
pub mod error;
pub mod github;
pub mod mcp;
pub mod metadata;
pub mod morphe;
pub mod notifications;
pub mod option_files;
pub mod profiles;
pub mod repo;
pub mod secrets;
pub mod selection;
pub mod settings;
pub mod signing;
pub mod sources;
pub mod state;
pub mod storage;
pub mod stores;
pub mod versions;

pub use config::Config;
pub use state::AppState;
