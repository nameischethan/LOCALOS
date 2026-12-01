//! LOCAL OS core library.
//!
//! Everything that is not UI lives here so it can be tested without a window
//! system: identity + pairing, mutual-TLS transport, discovery, chunked file
//! transfer, shares, clipboard sync, and local document Q&A.
//!
//! The Tauri shell (`src-tauri`) is a thin adapter over [`Node`].

pub mod ai;
pub mod client;
pub mod clipboard;
pub mod database;
pub mod discovery;
pub mod error;
pub mod events;
pub mod model;
pub mod net;
pub mod node;
pub mod security;
pub mod server;
pub mod shares;
pub mod transfer;

pub use clipboard::ClipboardBackend;
pub use error::{CoreError, Result};
pub use events::{EventSink, NullSink};
pub use node::{Node, NodeConfig};
