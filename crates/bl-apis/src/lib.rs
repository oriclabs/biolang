//! The HTTP client the database clients go through, and the BioContainers
//! registry client.
//!
//! The database clients themselves (NCBI, Ensembl, UniProt and the rest) are
//! the `apis` package, written in BioLang (packages/apis). Its requests go
//! through `BaseClient` here, by bl-runtime's `api_get` and `api_post`: pacing
//! per host, retries, the disk cache and the cached-answer fallback, API keys
//! and the request guard.
//!
//! Blocking HTTP via `ureq` — suitable for direct use or wrapping
//! in `spawn_blocking` for async contexts. In WebAssembly the program around
//! the module sends the requests instead.

#[cfg(target_arch = "wasm32")]
pub mod around;
// WebAssembly keeps answers in memory and leaves the files' part unused.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub mod cache;
pub mod client;
pub mod config;
pub mod error;
#[cfg(not(target_arch = "wasm32"))]
pub mod net;
mod variable;

pub mod biocontainers;

pub use biocontainers::BioContainersClient;
pub use client::{describe_age, stale_uses_so_far, take_stale_uses, BaseClient, StaleUse};
pub use error::{ApiError, Result};
