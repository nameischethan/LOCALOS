//! Wire protocol messages and the data types shared with the UI.
//!
//! Wire messages use snake_case JSON (`Msg`). Types sent to the UI use
//! camelCase so they map directly onto the TypeScript interfaces.

use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;
/// mDNS / DNS-SD service type.
pub const SERVICE_TYPE: &str = "_localos._tcp.local.";
/// Port we try first so manual "connect by IP" has a sensible default.
pub const PREFERRED_PORT: u16 = 47600;
/// File data is sent in chunks of this size.
pub const CHUNK_SIZE: usize = 1024 * 1024;
/// Hard cap for a single frame; protects against memory exhaustion.
pub const MAX_FRAME: usize = 4 * 1024 * 1024;
/// Max clipboard text we are willing to sync.
pub const MAX_CLIPBOARD_BYTES: usize = 1024 * 1024;

pub const FRAME_JSON: u8 = 0;
pub const FRAME_DATA: u8 = 1;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FileEntry {
    /// Relative path using `/` separators. Validated on the receiving side.
    pub rel_path: String,
    pub size: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ShareInfo {
    pub id: String,
    pub name: String,
    pub is_dir: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ShareEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

/// One request per connection, after the Hello / HelloAck exchange.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "type")]
pub enum Msg {
    /// `port` is the sender's *listening* port, so the other side can reach it
    /// back even when it was not found through mDNS (manual connect).
    Hello {
        name: String,
        kind: String,
        version: u32,
        #[serde(default)]
        port: u16,
    },
    HelloAck {
        name: String,
        kind: String,
        version: u32,
        trusted: bool,
    },

    PairRequest,
    PairResult {
        accepted: bool,
        reason: Option<String>,
    },
    Unpair,
    UnpairAck,

    TransferOffer {
        transfer_id: String,
        files: Vec<FileEntry>,
        total_bytes: u64,
    },
    TransferAccept {
        offsets: Vec<u64>,
    },
    TransferReject {
        reason: String,
    },
    FileStart {
        index: u32,
    },
    FileEnd {
        index: u32,
        blake3: String,
    },
    FileResult {
        index: u32,
        ok: bool,
        error: Option<String>,
    },
    TransferDone,
    Cancel {
        reason: String,
    },

    ClipboardPush {
        entry_id: String,
        text: String,
    },
    ClipboardAck {
        accepted: bool,
        reason: Option<String>,
    },

    ListShares,
    SharesList {
        shares: Vec<ShareInfo>,
    },
    BrowseShare {
        share_id: String,
        rel_path: String,
    },
    ShareEntries {
        entries: Vec<ShareEntry>,
    },
    DownloadShare {
        share_id: String,
        rel_path: String,
    },
    FileMeta {
        size: u64,
        #[serde(default)]
        name: String,
    },

    Error {
        message: String,
    },
}

// ---------------------------------------------------------------- UI types

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct TransferView {
    pub id: String,
    /// "send" | "receive" | "download" | "upload"
    pub direction: String,
    pub peer_id: String,
    pub peer_name: String,
    pub name: String,
    pub file_count: u32,
    pub total_bytes: u64,
    pub transferred_bytes: u64,
    pub speed_bps: f64,
    pub eta_secs: Option<u64>,
    /// "waiting" | "active" | "completed" | "failed" | "cancelled" | "rejected"
    pub status: String,
    pub error: Option<String>,
    pub current_file: Option<String>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DeviceRecord {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub trusted: bool,
    pub clipboard_sync: bool,
    pub last_ip: Option<String>,
    pub last_port: Option<u16>,
    pub last_seen: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PeerView {
    pub id: String,
    pub name: String,
    pub kind: String,
    /// "connected" (trusted + reachable) | "available" (discovered, not trusted)
    /// | "offline" (trusted, not reachable now)
    pub status: String,
    pub trusted: bool,
    pub addresses: Vec<String>,
    pub port: u16,
    /// "mdns" | "manual" | "known"
    pub source: String,
    pub clipboard_sync: bool,
    pub last_seen: i64,
    pub fingerprint_short: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ShareRecord {
    pub id: String,
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub allowed_peers: Vec<String>,
    pub created_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardLogEntry {
    pub id: i64,
    pub direction: String,
    pub peer_name: String,
    pub preview: String,
    pub length: usize,
    pub at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct NetworkStatus {
    pub has_lan: bool,
    pub has_internet: bool,
    pub interfaces: Vec<String>,
    pub peers_online: usize,
    /// "no_lan" | "lan_no_devices" | "lan_with_devices"
    pub state: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub device_name: String,
    pub download_dir: String,
    /// Advertise this device via mDNS so others can find it.
    pub discoverable: bool,
    /// Browse for other devices when the app starts.
    pub discover_on_launch: bool,
    /// Hide device type (laptop/desktop) from mDNS advertisements.
    pub hide_device_kind: bool,
    pub theme: String,
    pub clipboard_enabled: bool,
    pub clipboard_send: bool,
    pub clipboard_receive: bool,
    /// Keep a short text preview of synced clipboard entries in the activity log.
    pub clipboard_log_previews: bool,
    pub ollama_url: String,
    pub ollama_model: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            device_name: String::new(),
            download_dir: String::new(),
            discoverable: true,
            discover_on_launch: true,
            hide_device_kind: false,
            theme: "dark".into(),
            clipboard_enabled: false,
            clipboard_send: true,
            clipboard_receive: true,
            clipboard_log_previews: false,
            ollama_url: "http://127.0.0.1:11434".into(),
            ollama_model: String::new(),
        }
    }
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
