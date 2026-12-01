//! Shared helpers: spin up real nodes on loopback with an auto-answering UI.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use localos_core::{ClipboardBackend, EventSink, Node, NodeConfig};
use serde_json::Value;

static COUNTER: AtomicU32 = AtomicU32::new(0);

pub fn temp_dir(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("localos-it-{}-{}-{}", tag, std::process::id(), n));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// In-memory clipboard standing in for the OS clipboard.
#[derive(Default)]
pub struct MemClipboard {
    pub text: Mutex<Option<String>>,
}

impl MemClipboard {
    pub fn set(&self, text: &str) {
        *self.text.lock().unwrap() = Some(text.to_string());
    }
    pub fn get(&self) -> Option<String> {
        self.text.lock().unwrap().clone()
    }
}

impl ClipboardBackend for MemClipboard {
    fn read_text(&self) -> Option<String> {
        self.get()
    }
    fn write_text(&self, text: &str) -> Result<(), String> {
        self.set(text);
        Ok(())
    }
}

/// Plays the role of the human clicking Accept / Decline.
pub struct TestSink {
    node: Mutex<Weak<Node>>,
    pub accept_pairs: AtomicBool,
    pub accept_transfers: AtomicBool,
    pub events: Mutex<Vec<(String, Value)>>,
}

impl TestSink {
    pub fn events_named(&self, name: &str) -> Vec<Value> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
            .collect()
    }
}

impl EventSink for TestSink {
    fn emit(&self, event: &str, payload: Value) {
        self.events
            .lock()
            .unwrap()
            .push((event.to_string(), payload.clone()));
        let node = self.node.lock().unwrap().upgrade();
        let Some(node) = node else { return };
        match event {
            "pair-request" => {
                if let Some(id) = payload["requestId"].as_str() {
                    node.respond(id, self.accept_pairs.load(Ordering::SeqCst));
                }
            }
            "transfer-request" => {
                if let Some(id) = payload["transferId"].as_str() {
                    node.respond(id, self.accept_transfers.load(Ordering::SeqCst));
                }
            }
            _ => {}
        }
    }
}

pub struct TestNode {
    pub node: Arc<Node>,
    pub sink: Arc<TestSink>,
    pub clipboard: Arc<MemClipboard>,
    pub root: PathBuf,
}

impl TestNode {
    pub fn download_dir(&self) -> PathBuf {
        self.node.download_dir()
    }
}

pub async fn spawn_node(name: &str) -> TestNode {
    spawn_node_with(name, 0).await
}

/// `chunk_delay_ms` slows the sender down so cancellation can be tested.
pub async fn spawn_node_with(name: &str, chunk_delay_ms: u64) -> TestNode {
    let root = temp_dir(name);
    let mut config = NodeConfig::new(root.join("data"), root.join("downloads"));
    config.enable_discovery = false; // mDNS is covered by manual testing
    config.preferred_port = 0;
    config.default_device_name = Some(name.to_string());
    config.device_kind = "linux".into();
    config.chunk_delay_ms = chunk_delay_ms;

    let sink = Arc::new(TestSink {
        node: Mutex::new(Weak::new()),
        accept_pairs: AtomicBool::new(true),
        accept_transfers: AtomicBool::new(true),
        events: Mutex::new(Vec::new()),
    });
    let clipboard = Arc::new(MemClipboard::default());
    let node = Node::start(
        config,
        sink.clone() as Arc<dyn EventSink>,
        clipboard.clone() as Arc<dyn ClipboardBackend>,
    )
    .await
    .expect("node starts");
    *sink.node.lock().unwrap() = Arc::downgrade(&node);
    TestNode {
        node,
        sink,
        clipboard,
        root,
    }
}

/// `a` asks `b` to connect; `b`'s "user" accepts. Returns b's device ID.
pub async fn pair(a: &TestNode, b: &TestNode) -> String {
    a.node
        .connect_manual("127.0.0.1", b.node.port())
        .await
        .expect("pairing succeeds")
}

pub async fn wait_for_terminal(
    node: &Arc<Node>,
    id: &str,
    max: Duration,
) -> localos_core::model::TransferView {
    let deadline = tokio::time::Instant::now() + max;
    loop {
        if let Some(t) = node
            .transfer_history(200)
            .unwrap()
            .into_iter()
            .find(|t| t.id == id)
        {
            if !matches!(t.status.as_str(), "waiting" | "active") {
                return t;
            }
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "transfer {id} did not finish in time"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Deterministic pseudo-random bytes (no `rand` dependency).
pub fn pattern_bytes(len: usize, seed: u64) -> Vec<u8> {
    let mut state = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    let mut out = Vec::with_capacity(len);
    while out.len() < len {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        out.extend_from_slice(&state.to_le_bytes());
    }
    out.truncate(len);
    out
}

pub fn write_file(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, bytes).unwrap();
}

pub fn hash_file(path: &Path) -> String {
    blake3::hash(&std::fs::read(path).unwrap())
        .to_hex()
        .to_string()
}
