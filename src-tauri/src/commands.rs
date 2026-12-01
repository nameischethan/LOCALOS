//! Tauri commands: one-line adapters over `localos_core::Node`.
//! Errors are converted to plain strings so the UI can show them as-is.

use std::path::PathBuf;
use std::sync::Arc;

use localos_core::ai::ollama::{AiStatus, OllamaConfig};
use localos_core::ai::{AddResult, Answer, DocumentInfo};
use localos_core::model::{
    ClipboardLogEntry, NetworkStatus, PeerView, Settings, ShareEntry, ShareInfo, ShareRecord,
    TransferView,
};
use localos_core::transfer::{describe_paths as describe, PathInfo};
use localos_core::{shares, Node};
use serde::Serialize;
use tauri::State;

type NodeState<'a> = State<'a, Arc<Node>>;
type CmdResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn ollama_config(node: &Node) -> OllamaConfig {
    let s = node.settings();
    OllamaConfig {
        url: s.ollama_url,
        model: s.ollama_model,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub device_name: String,
    pub device_id: String,
    pub fingerprint_short: String,
    pub port: u16,
    pub addresses: Vec<String>,
    pub platform: String,
    pub version: String,
    pub discovery_active: bool,
}

// ------------------------------------------------------------------ general

#[tauri::command]
pub fn app_info(node: NodeState<'_>) -> AppInfo {
    AppInfo {
        device_name: node.device_name(),
        device_id: node.identity.fingerprint.clone(),
        fingerprint_short: node.identity.short_fingerprint(),
        port: node.port(),
        addresses: node.local_addresses(),
        platform: std::env::consts::OS.to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        discovery_active: node.discovery_active(),
    }
}

#[tauri::command]
pub fn get_settings(node: NodeState<'_>) -> Settings {
    node.settings()
}

#[tauri::command]
pub fn update_settings(node: NodeState<'_>, settings: Settings) -> CmdResult<Settings> {
    node.update_settings(settings).map_err(err)
}

#[tauri::command]
pub async fn network_status(node: NodeState<'_>) -> CmdResult<NetworkStatus> {
    Ok(node.network_status().await)
}

#[tauri::command]
pub fn set_discovery(node: NodeState<'_>, enabled: bool) -> CmdResult<()> {
    if enabled {
        node.start_discovery().map_err(err)
    } else {
        node.stop_discovery();
        Ok(())
    }
}

// ------------------------------------------------------------------ devices

#[tauri::command]
pub fn list_peers(node: NodeState<'_>) -> CmdResult<Vec<PeerView>> {
    node.peer_views().map_err(err)
}

#[tauri::command]
pub async fn connect_peer(node: NodeState<'_>, id: String) -> CmdResult<()> {
    node.inner().connect_peer(&id).await.map_err(err)
}

#[tauri::command]
pub async fn connect_manual(node: NodeState<'_>, ip: String, port: u16) -> CmdResult<String> {
    node.inner().connect_manual(&ip, port).await.map_err(err)
}

#[tauri::command]
pub async fn disconnect_peer(node: NodeState<'_>, id: String) -> CmdResult<()> {
    node.inner().disconnect_peer(&id).await.map_err(err)
}

#[tauri::command]
pub async fn forget_peer(node: NodeState<'_>, id: String) -> CmdResult<()> {
    node.inner().forget_peer(&id).await.map_err(err)
}

/// Answer an approval dialog (pairing request or incoming transfer).
#[tauri::command]
pub fn respond_prompt(node: NodeState<'_>, id: String, accept: bool) -> bool {
    node.respond(&id, accept)
}

// ---------------------------------------------------------------- transfers

#[tauri::command]
pub async fn describe_paths(paths: Vec<String>) -> CmdResult<Vec<PathInfo>> {
    tauri::async_runtime::spawn_blocking(move || describe(&paths))
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn send_files(
    node: NodeState<'_>,
    peer_id: String,
    paths: Vec<String>,
) -> CmdResult<String> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    node.inner().send_files(&peer_id, paths).await.map_err(err)
}

#[tauri::command]
pub fn cancel_transfer(node: NodeState<'_>, id: String) -> bool {
    node.cancel_transfer(&id)
}

#[tauri::command]
pub fn active_transfers(node: NodeState<'_>) -> Vec<TransferView> {
    node.active_transfers()
}

#[tauri::command]
pub fn transfer_history(node: NodeState<'_>, limit: Option<usize>) -> CmdResult<Vec<TransferView>> {
    node.transfer_history(limit.unwrap_or(100).min(1000))
        .map_err(err)
}

#[tauri::command]
pub fn clear_history(node: NodeState<'_>) -> CmdResult<()> {
    node.clear_history().map_err(err)
}

// ---------------------------------------------------------------- clipboard

#[tauri::command]
pub fn set_clipboard_device(node: NodeState<'_>, peer_id: String, enabled: bool) -> CmdResult<()> {
    node.db.set_clipboard_sync(&peer_id, enabled).map_err(err)?;
    node.emit("devices-changed", serde_json::json!({}));
    Ok(())
}

/// Send whatever is on this computer's clipboard to one connected device now.
#[tauri::command]
pub async fn push_clipboard_now(node: NodeState<'_>, peer_id: String) -> CmdResult<()> {
    let text = node
        .clipboard
        .read_current()
        .filter(|t| !t.is_empty())
        .ok_or_else(|| "The clipboard has no text to send".to_string())?;
    node.inner()
        .push_clipboard(&peer_id, &text)
        .await
        .map_err(err)
}

#[tauri::command]
pub fn clipboard_log(
    node: NodeState<'_>,
    limit: Option<usize>,
) -> CmdResult<Vec<ClipboardLogEntry>> {
    node.db
        .list_clipboard_log(limit.unwrap_or(50).min(100))
        .map_err(err)
}

// ------------------------------------------------------------------- shares

#[tauri::command]
pub fn add_share(node: NodeState<'_>, path: String) -> CmdResult<ShareRecord> {
    node.add_share(&path).map_err(err)
}

#[tauri::command]
pub fn list_shares(node: NodeState<'_>) -> CmdResult<Vec<ShareRecord>> {
    node.list_shares().map_err(err)
}

#[tauri::command]
pub fn remove_share(node: NodeState<'_>, id: String) -> CmdResult<()> {
    node.remove_share(&id).map_err(err)
}

#[tauri::command]
pub fn set_share_peers(node: NodeState<'_>, id: String, peers: Vec<String>) -> CmdResult<()> {
    node.set_share_peers(&id, peers).map_err(err)
}

#[tauri::command]
pub async fn list_remote_shares(node: NodeState<'_>, peer_id: String) -> CmdResult<Vec<ShareInfo>> {
    shares::list_remote_shares(node.inner(), &peer_id)
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn browse_remote(
    node: NodeState<'_>,
    peer_id: String,
    share_id: String,
    rel_path: String,
) -> CmdResult<Vec<ShareEntry>> {
    shares::browse_remote(node.inner(), &peer_id, &share_id, &rel_path)
        .await
        .map_err(err)
}

#[tauri::command]
pub async fn download_remote(
    node: NodeState<'_>,
    peer_id: String,
    share_id: String,
    rel_path: String,
) -> CmdResult<String> {
    shares::download_remote(node.inner(), &peer_id, &share_id, &rel_path)
        .await
        .map_err(err)
}

// ----------------------------------------------------------------- local AI

#[tauri::command]
pub async fn ai_status(node: NodeState<'_>) -> CmdResult<AiStatus> {
    let cfg = ollama_config(&node);
    Ok(node.ai.status(&cfg).await)
}

#[tauri::command]
pub async fn ai_add_documents(node: NodeState<'_>, paths: Vec<String>) -> CmdResult<AddResult> {
    Ok(node.ai.add_documents(paths).await)
}

#[tauri::command]
pub fn ai_list_documents(node: NodeState<'_>) -> Vec<DocumentInfo> {
    node.ai.list()
}

#[tauri::command]
pub fn ai_remove_document(node: NodeState<'_>, id: String) {
    node.ai.remove(&id);
}

#[tauri::command]
pub async fn ai_ask(
    node: NodeState<'_>,
    question: String,
    doc_ids: Vec<String>,
) -> CmdResult<Answer> {
    let cfg = ollama_config(&node);
    node.ai.ask(&cfg, &question, &doc_ids).await.map_err(err)
}

#[tauri::command]
pub async fn ai_summarize(node: NodeState<'_>, doc_id: String) -> CmdResult<Answer> {
    let cfg = ollama_config(&node);
    node.ai.summarize(&cfg, &doc_id).await.map_err(err)
}
