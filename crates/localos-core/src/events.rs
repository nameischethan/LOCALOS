use serde_json::Value;

/// Receives events the UI cares about (device list changed, transfer progress,
/// incoming pairing request, ...). The Tauri shell forwards them to the webview.
pub trait EventSink: Send + Sync {
    fn emit(&self, event: &str, payload: Value);
}

/// Sink that drops everything. Useful for headless use.
pub struct NullSink;

impl EventSink for NullSink {
    fn emit(&self, _event: &str, _payload: Value) {}
}
