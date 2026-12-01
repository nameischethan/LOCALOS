//! LOCAL OS desktop shell.
//!
//! This crate is deliberately thin: it starts a `localos_core::Node`, forwards
//! the node's events to the webview, adapts the OS clipboard, and exposes the
//! node's operations as Tauri commands. All business logic (pairing, transfer,
//! sharing, AI, permissions) lives in `localos-core` and is tested there.

mod commands;

use std::sync::Arc;

use localos_core::{ClipboardBackend, EventSink, Node, NodeConfig};
use tauri::{AppHandle, Emitter, Manager, RunEvent};
use tauri_plugin_clipboard_manager::ClipboardExt;

/// Forwards core events (device list changed, transfer progress, approval
/// prompts, ...) to the frontend.
struct TauriSink(AppHandle);

impl EventSink for TauriSink {
    fn emit(&self, event: &str, payload: serde_json::Value) {
        if let Err(e) = self.0.emit(event, payload) {
            log::warn!("could not emit '{event}' to the UI: {e}");
        }
    }
}

/// OS clipboard via the official Tauri plugin (text only).
///
/// Platform notes: macOS and Windows work through the system pasteboard. On
/// Linux, X11 works; Wayland compositors may refuse background clipboard reads
/// while the window is unfocused, in which case Ghost Clipboard cannot see
/// local copies there. This is a platform limitation, not something we hide.
struct OsClipboard(AppHandle);

impl ClipboardBackend for OsClipboard {
    fn read_text(&self) -> Option<String> {
        // An empty or non-text clipboard is reported as an error by the plugin.
        self.0.clipboard().read_text().ok()
    }

    fn write_text(&self, text: &str) -> Result<(), String> {
        self.0
            .clipboard()
            .write_text(text.to_string())
            .map_err(|e| e.to_string())
    }
}

pub fn run() {
    let _ = env_logger::try_init();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let data_dir = app.path().app_data_dir()?;
            let download_dir = app
                .path()
                .download_dir()
                .unwrap_or_else(|_| data_dir.join("downloads"));

            let config = NodeConfig::new(data_dir, download_dir);
            let node = tauri::async_runtime::block_on(Node::start(
                config,
                Arc::new(TauriSink(handle.clone())),
                Arc::new(OsClipboard(handle)),
            ))?;
            app.manage(node);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::get_settings,
            commands::update_settings,
            commands::list_peers,
            commands::connect_peer,
            commands::connect_manual,
            commands::disconnect_peer,
            commands::forget_peer,
            commands::respond_prompt,
            commands::network_status,
            commands::set_discovery,
            commands::describe_paths,
            commands::send_files,
            commands::cancel_transfer,
            commands::active_transfers,
            commands::transfer_history,
            commands::clear_history,
            commands::set_clipboard_device,
            commands::push_clipboard_now,
            commands::clipboard_log,
            commands::add_share,
            commands::list_shares,
            commands::remove_share,
            commands::set_share_peers,
            commands::list_remote_shares,
            commands::browse_remote,
            commands::download_remote,
            commands::ai_status,
            commands::ai_add_documents,
            commands::ai_list_documents,
            commands::ai_remove_document,
            commands::ai_ask,
            commands::ai_summarize,
        ])
        .build(tauri::generate_context!())
        .expect("error while building the LOCAL OS application");

    app.run(|handle, event| {
        // Shutdown: withdraw our mDNS advertisement so other devices see us
        // leave immediately instead of waiting for the record to expire.
        if let RunEvent::Exit = event {
            if let Some(node) = handle.try_state::<Arc<Node>>() {
                node.stop_discovery();
            }
        }
    });
}
