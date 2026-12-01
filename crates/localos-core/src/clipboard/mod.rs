//! Ghost Clipboard.
//!
//! Text sync only (v1). The payload type is `ClipboardPush { text }` on the
//! wire; adding images/files later means adding new message variants and a new
//! `ClipboardBackend` method without touching the gate or the permission model.
//!
//! Platform note: reading/writing the OS clipboard is delegated to a
//! `ClipboardBackend` (the Tauri shell uses `tauri-plugin-clipboard-manager`).
//! There is no clipboard-change notification API that works everywhere, so the
//! node polls the backend every ~700 ms while sync is enabled.

pub mod gate;

use std::sync::{Arc, Mutex};

use crate::model::MAX_CLIPBOARD_BYTES;
pub use gate::{ClipboardGate, RemoteDecision};

pub trait ClipboardBackend: Send + Sync {
    fn read_text(&self) -> Option<String>;
    fn write_text(&self, text: &str) -> std::result::Result<(), String>;
}

pub struct ClipboardService {
    gate: Mutex<ClipboardGate>,
    backend: Arc<dyn ClipboardBackend>,
}

impl ClipboardService {
    pub fn new(backend: Arc<dyn ClipboardBackend>) -> Self {
        ClipboardService {
            gate: Mutex::new(ClipboardGate::new(MAX_CLIPBOARD_BYTES)),
            backend,
        }
    }

    fn gate(&self) -> std::sync::MutexGuard<'_, ClipboardGate> {
        self.gate.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Remember the current clipboard so it is not broadcast when sync is switched on.
    pub fn prime(&self) {
        if let Some(text) = self.backend.read_text() {
            self.gate().prime(&text);
        }
    }

    /// Returns new local clipboard text that should be sent to peers, if any.
    pub fn poll(&self) -> Option<String> {
        let text = self.backend.read_text()?;
        if self.gate().on_local_change(&text) {
            Some(text)
        } else {
            None
        }
    }

    /// Current clipboard content (for "send my clipboard now").
    pub fn read_current(&self) -> Option<String> {
        self.backend.read_text()
    }

    /// Apply text received from a peer. Returns the gate's decision, or an
    /// error string if the OS clipboard could not be written.
    pub fn apply_remote(
        &self,
        entry_id: &str,
        text: &str,
    ) -> std::result::Result<RemoteDecision, String> {
        let decision = self.gate().on_remote(entry_id, text);
        if decision == RemoteDecision::Apply {
            // The gate already remembers this text, so the watcher will not echo it.
            self.backend.write_text(text)?;
            if let Some(read_back) = self.backend.read_text() {
                self.gate().note_read_back(&read_back);
            }
        }
        Ok(decision)
    }
}
