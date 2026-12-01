//! `Node` is the running LOCAL OS instance: identity, database, listener,
//! discovery, peer registry, pending approval prompts and active transfers.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio_rustls::TlsAcceptor;
use uuid::Uuid;

use crate::ai::AiService;
use crate::client::{connect_session, Session};
use crate::clipboard::{ClipboardBackend, ClipboardService};
use crate::database::Db;
use crate::discovery::{Advertisement, Discovery, DiscoveryEvent};
use crate::error::{CoreError, Result};
use crate::events::EventSink;
use crate::model::{
    now_secs, Msg, NetworkStatus, PeerView, Settings, MAX_CLIPBOARD_BYTES, PREFERRED_PORT,
};
use crate::net::framing::{recv_msg, send_msg};
use crate::net::tls::{client_config, server_config};
use crate::security::identity::Identity;
use crate::security::pairing::pairing_code;
use crate::security::ratelimit::RateLimiter;
use crate::transfer::TransferCtl;

/// Upper bound on simultaneous inbound connections (transfers, probes, pairing).
pub const MAX_INBOUND_CONNECTIONS: usize = 64;
/// At most this many pairing prompts per source address per minute.
pub const PAIR_PROMPTS_PER_MINUTE: usize = 3;
/// At most this many approval dialogs can be open at once.
pub const MAX_PENDING_PROMPTS: usize = 8;

#[derive(Clone, Debug)]
pub struct NodeConfig {
    /// Where the database and identity live.
    pub data_dir: PathBuf,
    /// Parent for the default `LocalOS` download folder.
    pub default_download_dir: PathBuf,
    /// "macos" | "windows" | "linux" | ...
    pub device_kind: String,
    pub enable_discovery: bool,
    /// 0 = let the OS choose. Production uses `PREFERRED_PORT` with fallback.
    pub preferred_port: u16,
    pub default_device_name: Option<String>,
    /// Test hook: sleep this long after each chunk (0 in production).
    pub chunk_delay_ms: u64,
}

impl NodeConfig {
    pub fn new(data_dir: PathBuf, default_download_dir: PathBuf) -> Self {
        NodeConfig {
            data_dir,
            default_download_dir,
            device_kind: std::env::consts::OS.to_string(),
            enable_discovery: true,
            preferred_port: PREFERRED_PORT,
            default_device_name: None,
            chunk_delay_ms: 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PeerEntry {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub addrs: Vec<IpAddr>,
    pub port: u16,
    pub source: String,
    pub online: bool,
    pub fails: u8,
    pub fullname: Option<String>,
    pub last_seen: i64,
}

pub struct Node {
    pub config: NodeConfig,
    pub identity: Identity,
    pub db: Db,
    pub sink: Arc<dyn EventSink>,
    pub clipboard: ClipboardService,
    pub ai: AiService,
    pub(crate) peers: Mutex<HashMap<String, PeerEntry>>,
    pub(crate) prompts: Mutex<HashMap<String, oneshot::Sender<bool>>>,
    pub(crate) transfers: Mutex<HashMap<String, Arc<TransferCtl>>>,
    pub(crate) client_cfg: Arc<rustls::ClientConfig>,
    pub(crate) inbound_active: AtomicUsize,
    pair_limiter: Mutex<RateLimiter>,
    port: AtomicU16,
    discovery: Mutex<Option<Discovery>>,
}

/// Pure classification used by the UI to tell the three offline situations apart.
pub fn classify_network(has_lan: bool, peers_online: usize) -> &'static str {
    if !has_lan {
        "no_lan"
    } else if peers_online == 0 {
        "lan_no_devices"
    } else {
        "lan_with_devices"
    }
}

fn is_usable_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => !v4.is_unspecified() && !v4.is_multicast(),
        // Link-local IPv6 needs a scope id we do not have.
        IpAddr::V6(v6) => {
            !v6.is_unspecified() && !v6.is_multicast() && (v6.segments()[0] & 0xffc0) != 0xfe80
        }
    }
}

impl Node {
    pub async fn start(
        config: NodeConfig,
        sink: Arc<dyn EventSink>,
        clipboard_backend: Arc<dyn ClipboardBackend>,
    ) -> Result<Arc<Node>> {
        std::fs::create_dir_all(&config.data_dir)?;
        let identity = Identity::load_or_create(&config.data_dir.join("identity"))?;
        let db = Db::open(&config.data_dir.join("localos.db"))?;

        let server_cfg = server_config(&identity)?;
        let client_cfg = client_config(&identity)?;

        let listener = match TcpListener::bind(("0.0.0.0", config.preferred_port)).await {
            Ok(l) => l,
            Err(e) => {
                log::warn!(
                    "port {} unavailable ({e}); using a random port",
                    config.preferred_port
                );
                TcpListener::bind(("0.0.0.0", 0)).await?
            }
        };
        let port = listener.local_addr()?.port();

        let node = Arc::new(Node {
            config,
            identity,
            db,
            sink,
            clipboard: ClipboardService::new(clipboard_backend),
            ai: AiService::new(),
            peers: Mutex::new(HashMap::new()),
            prompts: Mutex::new(HashMap::new()),
            transfers: Mutex::new(HashMap::new()),
            client_cfg,
            inbound_active: AtomicUsize::new(0),
            pair_limiter: Mutex::new(RateLimiter::new(
                PAIR_PROMPTS_PER_MINUTE,
                Duration::from_secs(60),
            )),
            port: AtomicU16::new(port),
            discovery: Mutex::new(None),
        });

        node.spawn_accept_loop(listener, TlsAcceptor::from(server_cfg));
        node.spawn_probe_loop();
        node.spawn_clipboard_loop();

        let settings = node.settings();
        if node.config.enable_discovery && settings.discover_on_launch {
            if let Err(e) = node.start_discovery() {
                // Discovery is best-effort: manual connect by IP still works.
                log::warn!("device discovery could not start: {e}");
                node.emit("discovery-error", json!({ "message": e.to_string() }));
            }
        }
        if settings.clipboard_enabled {
            node.clipboard.prime();
        }
        Ok(node)
    }

    pub fn emit(&self, event: &str, payload: Value) {
        self.sink.emit(event, payload);
    }

    pub fn port(&self) -> u16 {
        self.port.load(Ordering::SeqCst)
    }

    // ------------------------------------------------------------ settings

    /// Current settings with defaults filled in (device name, download folder).
    pub fn settings(&self) -> Settings {
        let mut s = self.db.load_settings().unwrap_or_default();
        if s.device_name.trim().is_empty() {
            s.device_name = self.config.default_device_name.clone().unwrap_or_else(|| {
                hostname::get()
                    .ok()
                    .and_then(|h| h.into_string().ok())
                    .filter(|h| !h.trim().is_empty())
                    .unwrap_or_else(|| "LOCAL OS device".to_string())
            });
        }
        if s.download_dir.trim().is_empty() {
            s.download_dir = self
                .config
                .default_download_dir
                .join("LocalOS")
                .to_string_lossy()
                .into_owned();
        }
        s
    }

    pub fn device_name(&self) -> String {
        self.settings().device_name
    }

    pub fn download_dir(&self) -> PathBuf {
        PathBuf::from(self.settings().download_dir)
    }

    pub fn update_settings(self: &Arc<Self>, mut new: Settings) -> Result<Settings> {
        let old = self.settings();

        new.device_name = new.device_name.trim().to_string();
        if new.device_name.is_empty()
            || new.device_name.chars().count() > 64
            || new.device_name.chars().any(char::is_control)
        {
            return Err(CoreError::Invalid(
                "device name must be 1–64 printable characters".into(),
            ));
        }
        if new.theme != "dark" && new.theme != "light" {
            return Err(CoreError::Invalid("theme must be 'dark' or 'light'".into()));
        }
        let dir = PathBuf::from(new.download_dir.trim());
        if new.download_dir.trim().is_empty() || !dir.is_absolute() {
            return Err(CoreError::Invalid(
                "download folder must be an absolute path".into(),
            ));
        }
        std::fs::create_dir_all(&dir)
            .map_err(|e| CoreError::Invalid(format!("cannot use that download folder: {e}")))?;
        new.download_dir = dir.to_string_lossy().into_owned();
        crate::ai::ollama::validate_url(&new.ollama_url)?;

        self.db.save_settings(&new)?;

        if new.clipboard_enabled && !old.clipboard_enabled {
            self.clipboard.prime();
        }
        if new.device_name != old.device_name
            || new.discoverable != old.discoverable
            || new.hide_device_kind != old.hide_device_kind
        {
            self.refresh_advertisement();
        }
        self.emit("settings-changed", json!({}));
        Ok(new)
    }

    // ------------------------------------------------------------ listener

    fn spawn_accept_loop(self: &Arc<Self>, listener: TcpListener, acceptor: TlsAcceptor) {
        let weak = Arc::downgrade(self);
        tokio::spawn(async move {
            loop {
                let (tcp, _addr) = match listener.accept().await {
                    Ok(pair) => pair,
                    Err(e) => {
                        log::warn!("accept failed: {e}");
                        tokio::time::sleep(Duration::from_millis(200)).await;
                        continue;
                    }
                };
                let Some(node) = weak.upgrade() else { break };
                // Connection cap: beyond the limit the socket is simply dropped.
                if node.inbound_active.fetch_add(1, Ordering::SeqCst) >= MAX_INBOUND_CONNECTIONS {
                    node.inbound_active.fetch_sub(1, Ordering::SeqCst);
                    log::warn!("too many inbound connections; refusing one");
                    continue;
                }
                let acceptor = acceptor.clone();
                tokio::spawn(async move {
                    let counter = node.clone();
                    crate::server::handle_connection(node, tcp, acceptor).await;
                    counter.inbound_active.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
    }

    /// Decide whether a pairing request from `source` (IP or fingerprint) may
    /// open an approval dialog. Prevents a LAN host from spamming the user.
    pub(crate) fn allow_pair_prompt(&self, source: &str) -> bool {
        if self.prompts.lock().unwrap_or_else(|p| p.into_inner()).len() >= MAX_PENDING_PROMPTS {
            return false;
        }
        self.pair_limiter
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .check(source)
    }

    // ----------------------------------------------------------- discovery

    pub fn discovery_active(&self) -> bool {
        self.discovery
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_some()
    }

    pub fn start_discovery(self: &Arc<Self>) -> Result<()> {
        let mut guard = self.discovery.lock().unwrap_or_else(|p| p.into_inner());
        if guard.is_some() {
            return Ok(());
        }
        let discovery = Discovery::new()?;
        let weak = Arc::downgrade(self);
        discovery.browse(self.identity.fingerprint.clone(), move |event| {
            if let Some(node) = weak.upgrade() {
                node.on_discovery_event(event);
            }
        })?;
        *guard = Some(discovery);
        drop(guard);
        self.refresh_advertisement();
        self.emit("devices-changed", json!({}));
        Ok(())
    }

    pub fn stop_discovery(&self) {
        let taken = self
            .discovery
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        if let Some(mut discovery) = taken {
            discovery.shutdown();
        }
        // Forget everything that was only known through discovery.
        {
            let mut peers = self.peers.lock().unwrap_or_else(|p| p.into_inner());
            peers.retain(|_, p| p.source == "manual");
            for p in peers.values_mut() {
                if p.source == "mdns" {
                    p.online = false;
                }
            }
        }
        self.emit("devices-changed", json!({}));
    }

    fn refresh_advertisement(&self) {
        let settings = self.settings();
        let mut guard = self.discovery.lock().unwrap_or_else(|p| p.into_inner());
        let Some(discovery) = guard.as_mut() else {
            return;
        };
        if settings.discoverable {
            let ad = Advertisement {
                id: self.identity.fingerprint.clone(),
                name: settings.device_name,
                kind: if settings.hide_device_kind {
                    None
                } else {
                    Some(self.config.device_kind.clone())
                },
                port: self.port(),
            };
            if let Err(e) = discovery.advertise(&ad) {
                log::warn!("could not advertise: {e}");
                self.emit("discovery-error", json!({ "message": e.to_string() }));
            }
        } else {
            discovery.stop_advertising();
        }
    }

    fn on_discovery_event(&self, event: DiscoveryEvent) {
        match event {
            DiscoveryEvent::Resolved {
                id,
                name,
                kind,
                addrs,
                port,
                fullname,
            } => {
                let addrs: Vec<IpAddr> = addrs.into_iter().filter(is_usable_ip).collect();
                if addrs.is_empty() {
                    return;
                }
                let name = crate::server::clean_display(&name, 64);
                let kind = crate::server::clean_display(&kind, 16);
                // Only already-known devices are written to disk; random devices
                // on the LAN stay in memory.
                if self.db.get_device(&id).ok().flatten().is_some() {
                    let _ = self.db.touch_device(
                        &id,
                        &name,
                        &kind,
                        Some(&addrs[0].to_string()),
                        Some(port),
                    );
                }
                self.peers.lock().unwrap_or_else(|p| p.into_inner()).insert(
                    id.clone(),
                    PeerEntry {
                        id,
                        name,
                        kind,
                        addrs,
                        port,
                        source: "mdns".into(),
                        online: true,
                        fails: 0,
                        fullname: Some(fullname),
                        last_seen: now_secs(),
                    },
                );
                self.emit("devices-changed", json!({}));
            }
            DiscoveryEvent::Removed { fullname } => {
                let mut changed = false;
                {
                    let mut peers = self.peers.lock().unwrap_or_else(|p| p.into_inner());
                    let id = peers
                        .values()
                        .find(|p| p.fullname.as_deref() == Some(fullname.as_str()))
                        .map(|p| p.id.clone());
                    if let Some(id) = id {
                        let trusted = self.db.is_trusted(&id).unwrap_or(false);
                        if trusted {
                            if let Some(p) = peers.get_mut(&id) {
                                p.online = false;
                            }
                        } else {
                            peers.remove(&id);
                        }
                        changed = true;
                    }
                }
                if changed {
                    self.emit("devices-changed", json!({}));
                }
            }
        }
    }

    /// Liveness probe: devices that vanish without an mDNS goodbye (crash,
    /// Wi-Fi drop) are marked offline after two failed probes.
    fn spawn_probe_loop(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(8)).await;
                let Some(node) = weak.upgrade() else { break };
                node.probe_peers().await;
            }
        });
    }

    pub async fn probe_peers(&self) {
        let targets: Vec<(String, Vec<SocketAddr>)> = {
            let peers = self.peers.lock().unwrap_or_else(|p| p.into_inner());
            peers
                .values()
                .map(|p| {
                    (
                        p.id.clone(),
                        p.addrs
                            .iter()
                            .map(|ip| SocketAddr::new(*ip, p.port))
                            .collect(),
                    )
                })
                .collect()
        };
        let mut changed = false;
        for (id, addrs) in targets {
            let mut reachable = false;
            for addr in addrs {
                if matches!(
                    tokio::time::timeout(Duration::from_millis(1000), TcpStream::connect(addr))
                        .await,
                    Ok(Ok(_))
                ) {
                    reachable = true;
                    break;
                }
            }
            let trusted = self.db.is_trusted(&id).unwrap_or(false);
            let mut peers = self.peers.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(entry) = peers.get_mut(&id) {
                if reachable {
                    entry.fails = 0;
                    entry.last_seen = now_secs();
                    if !entry.online {
                        entry.online = true;
                        changed = true;
                    }
                } else {
                    entry.fails = entry.fails.saturating_add(1);
                    if entry.fails >= 2 {
                        if entry.online {
                            entry.online = false;
                            changed = true;
                        }
                        if !trusted {
                            peers.remove(&id);
                            changed = true;
                        }
                    }
                }
            }
        }
        if changed {
            self.emit("devices-changed", json!({}));
        }
    }

    // --------------------------------------------------------------- peers

    pub(crate) fn peer_addrs(&self, id: &str) -> Result<Vec<SocketAddr>> {
        let from_registry = {
            let peers = self.peers.lock().unwrap_or_else(|p| p.into_inner());
            peers.get(id).map(|p| {
                p.addrs
                    .iter()
                    .map(|ip| SocketAddr::new(*ip, p.port))
                    .collect::<Vec<_>>()
            })
        };
        if let Some(addrs) = from_registry {
            if !addrs.is_empty() {
                return Ok(addrs);
            }
        }
        // Fall back to the last address we saw for a known device.
        if let Some(device) = self.db.get_device(id)? {
            if let (Some(ip), Some(port)) = (device.last_ip, device.last_port) {
                if let Ok(ip) = ip.parse::<IpAddr>() {
                    return Ok(vec![SocketAddr::new(ip, port)]);
                }
            }
        }
        Err(CoreError::NotFound(
            "no known address for this device".into(),
        ))
    }

    pub fn peer_views(&self) -> Result<Vec<PeerView>> {
        let known = self.db.list_devices()?;
        let peers = self.peers.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let mut seen = HashSet::new();
        let mut views = Vec::new();

        for p in peers.values() {
            let device = known.iter().find(|d| d.id == p.id);
            let trusted = device.map(|d| d.trusted).unwrap_or(false);
            let status = match (trusted, p.online) {
                (true, true) => "connected",
                (false, true) => "available",
                (true, false) => "offline",
                (false, false) => continue,
            };
            seen.insert(p.id.clone());
            views.push(PeerView {
                id: p.id.clone(),
                name: p.name.clone(),
                kind: p.kind.clone(),
                status: status.into(),
                trusted,
                addresses: p.addrs.iter().map(|a| a.to_string()).collect(),
                port: p.port,
                source: p.source.clone(),
                clipboard_sync: device.map(|d| d.clipboard_sync).unwrap_or(false),
                last_seen: p.last_seen,
                fingerprint_short: p.id.chars().take(8).collect(),
            });
        }
        for d in known.iter().filter(|d| d.trusted && !seen.contains(&d.id)) {
            views.push(PeerView {
                id: d.id.clone(),
                name: d.name.clone(),
                kind: d.kind.clone(),
                status: "offline".into(),
                trusted: true,
                addresses: d.last_ip.iter().cloned().collect(),
                port: d.last_port.unwrap_or(0),
                source: "known".into(),
                clipboard_sync: d.clipboard_sync,
                last_seen: d.last_seen,
                fingerprint_short: d.id.chars().take(8).collect(),
            });
        }
        views.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        Ok(views)
    }

    pub fn peers_online(&self) -> usize {
        self.peers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .values()
            .filter(|p| p.online)
            .count()
    }

    /// A trusted device connected to us and told us where it listens. Remember
    /// that so we can reach it back, unless mDNS already gave us an address.
    pub(crate) fn note_inbound_peer(
        &self,
        id: &str,
        name: &str,
        kind: &str,
        ip: IpAddr,
        port: u16,
    ) {
        if !is_usable_ip(&ip) {
            return;
        }
        let mut changed = false;
        {
            let mut peers = self.peers.lock().unwrap_or_else(|p| p.into_inner());
            match peers.get_mut(id) {
                Some(existing) => {
                    if !existing.online {
                        existing.online = true;
                        existing.fails = 0;
                        changed = true;
                    }
                    existing.last_seen = now_secs();
                }
                None => {
                    peers.insert(
                        id.to_string(),
                        PeerEntry {
                            id: id.to_string(),
                            name: name.to_string(),
                            kind: kind.to_string(),
                            addrs: vec![ip],
                            port,
                            source: "manual".into(),
                            online: true,
                            fails: 0,
                            fullname: None,
                            last_seen: now_secs(),
                        },
                    );
                    changed = true;
                }
            }
        }
        if changed {
            self.emit("devices-changed", json!({}));
        }
    }

    /// Resolve a pending approval prompt (pairing request or incoming transfer).
    pub fn respond(&self, id: &str, accept: bool) -> bool {
        let sender = self
            .prompts
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(id);
        match sender {
            Some(tx) => tx.send(accept).is_ok(),
            None => false,
        }
    }

    /// Ask a discovered device to connect. The other user must approve.
    pub async fn connect_peer(self: &Arc<Self>, id: &str) -> Result<()> {
        let addrs = self.peer_addrs(id)?;
        let session = connect_session(self, &addrs, Some(id)).await?;
        self.pair_on_session(session).await
    }

    /// Connect by IP when discovery is unavailable (e.g. mDNS blocked on the network).
    pub async fn connect_manual(self: &Arc<Self>, ip: &str, port: u16) -> Result<String> {
        let ip: IpAddr = ip
            .trim()
            .parse()
            .map_err(|_| CoreError::Invalid("that is not a valid IP address".into()))?;
        if port == 0 {
            return Err(CoreError::Invalid(
                "port must be between 1 and 65535".into(),
            ));
        }
        let session = connect_session(self, &[SocketAddr::new(ip, port)], None).await?;
        if session.peer_fp == self.identity.fingerprint {
            return Err(CoreError::Invalid("that address is this device".into()));
        }
        let id = session.peer_fp.clone();
        self.peers.lock().unwrap_or_else(|p| p.into_inner()).insert(
            id.clone(),
            PeerEntry {
                id: id.clone(),
                name: session.peer_name.clone(),
                kind: session.peer_kind.clone(),
                addrs: vec![ip],
                port,
                source: "manual".into(),
                online: true,
                fails: 0,
                fullname: None,
                last_seen: now_secs(),
            },
        );
        self.emit("devices-changed", json!({}));
        self.pair_on_session(session).await?;
        Ok(id)
    }

    async fn pair_on_session(self: &Arc<Self>, mut session: Session) -> Result<()> {
        let id = session.peer_fp.clone();
        self.db.touch_device(
            &id,
            &session.peer_name,
            &session.peer_kind,
            Some(&session.addr.ip().to_string()),
            Some(session.addr.port()),
        )?;
        let code = pairing_code(&self.identity.fingerprint, &id);
        self.emit(
            "pair-waiting",
            json!({ "peerId": id, "name": session.peer_name, "code": code }),
        );

        let outcome = async {
            send_msg(&mut session.io, &Msg::PairRequest).await?;
            match recv_msg(&mut session.io, Duration::from_secs(90)).await? {
                Msg::PairResult { accepted: true, .. } => Ok(()),
                Msg::PairResult {
                    accepted: false,
                    reason,
                } => Err(CoreError::Denied(reason.unwrap_or_else(|| {
                    "The other device declined the connection".into()
                }))),
                Msg::Error { message } => Err(CoreError::Protocol(message)),
                _ => Err(CoreError::Protocol(
                    "unexpected reply to pairing request".into(),
                )),
            }
        }
        .await;

        self.emit("pair-finished", json!({ "peerId": id }));
        outcome?;
        self.db.set_trusted(&id, true)?;
        self.emit("devices-changed", json!({}));
        Ok(())
    }

    /// Stop trusting a device (and tell it, if reachable). Revokes its share access.
    pub async fn disconnect_peer(self: &Arc<Self>, id: &str) -> Result<()> {
        if let Ok(addrs) = self.peer_addrs(id) {
            let node = self.clone();
            let id_owned = id.to_string();
            // Best effort: the other side learns it was unpaired if it is online.
            let _ = tokio::time::timeout(Duration::from_secs(4), async move {
                if let Ok(mut s) = connect_session(&node, &addrs, Some(&id_owned)).await {
                    if send_msg(&mut s.io, &Msg::Unpair).await.is_ok() {
                        match recv_msg(&mut s.io, Duration::from_secs(3)).await {
                            Ok(Msg::UnpairAck) => {}
                            Ok(Msg::Error { message }) => {
                                log::warn!("peer rejected unpair request: {message}");
                            }
                            Ok(_) => {
                                log::warn!("unexpected response to unpair request");
                            }
                            Err(e) => {
                                log::warn!("no unpair acknowledgement received: {e}");
                            }
                        }
                    }
                }
            })
            .await;
        }
        self.db.set_trusted(id, false)?;
        self.db.revoke_peer_from_shares(id)?;
        self.emit("devices-changed", json!({}));
        self.emit("shares-changed", json!({}));
        Ok(())
    }

    pub async fn forget_peer(self: &Arc<Self>, id: &str) -> Result<()> {
        self.disconnect_peer(id).await?;
        self.db.forget_device(id)?;
        let mut peers = self.peers.lock().unwrap_or_else(|p| p.into_inner());
        if peers
            .get(id)
            .map(|p| p.source != "mdns" || !p.online)
            .unwrap_or(false)
        {
            peers.remove(id);
        }
        drop(peers);
        self.emit("devices-changed", json!({}));
        Ok(())
    }

    // ------------------------------------------------------------- network

    pub fn local_addresses(&self) -> Vec<String> {
        lan_interfaces().into_iter().map(|(_, ip)| ip).collect()
    }

    /// Distinguishes: no LAN at all / LAN but nobody around / LAN with devices;
    /// internet reachability is reported separately because LOCAL OS does not need it.
    pub async fn network_status(&self) -> NetworkStatus {
        let interfaces: Vec<String> = lan_interfaces()
            .into_iter()
            .map(|(name, ip)| format!("{name} ({ip})"))
            .collect();
        let has_lan = !interfaces.is_empty();
        let has_internet = matches!(
            tokio::time::timeout(
                Duration::from_millis(1200),
                TcpStream::connect("1.1.1.1:443")
            )
            .await,
            Ok(Ok(_))
        );
        let peers_online = self.peers_online();
        NetworkStatus {
            has_lan,
            has_internet,
            interfaces,
            peers_online,
            state: classify_network(has_lan, peers_online).to_string(),
        }
    }

    // ----------------------------------------------------------- clipboard

    fn spawn_clipboard_loop(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(700)).await;
                let Some(node) = weak.upgrade() else { break };
                let settings = node.settings();
                if !(settings.clipboard_enabled && settings.clipboard_send) {
                    continue;
                }
                let node2 = node.clone();
                let text = tokio::task::spawn_blocking(move || node2.clipboard.poll())
                    .await
                    .ok()
                    .flatten();
                if let Some(text) = text {
                    node.broadcast_clipboard(&text).await;
                }
            }
        });
    }

    async fn broadcast_clipboard(self: &Arc<Self>, text: &str) {
        let targets: Vec<PeerView> = self
            .peer_views()
            .unwrap_or_default()
            .into_iter()
            .filter(|p| p.status == "connected" && p.clipboard_sync)
            .collect();
        for peer in targets {
            if let Err(e) = self.push_clipboard(&peer.id, text).await {
                log::debug!("clipboard push to {} failed: {e}", peer.name);
                self.emit(
                    "clipboard-error",
                    json!({ "peerName": peer.name, "message": e.to_string() }),
                );
            }
        }
    }

    /// Send `text` to one connected device. Fails if either side has not
    /// enabled clipboard sync for the other.
    pub async fn push_clipboard(self: &Arc<Self>, peer_id: &str, text: &str) -> Result<()> {
        if text.is_empty() || text.len() > MAX_CLIPBOARD_BYTES {
            return Err(CoreError::Invalid(
                "clipboard text is empty or larger than 1 MiB".into(),
            ));
        }
        let settings = self.settings();
        let device = self
            .db
            .get_device(peer_id)?
            .filter(|d| d.trusted)
            .ok_or_else(|| CoreError::Denied("this device is not connected".into()))?;
        if !settings.clipboard_enabled || !settings.clipboard_send || !device.clipboard_sync {
            return Err(CoreError::Denied(
                "clipboard sync is not enabled for this device".into(),
            ));
        }
        let addrs = self.peer_addrs(peer_id)?;
        let mut session = connect_session(self, &addrs, Some(peer_id)).await?;
        if !session.peer_trusts_us {
            return Err(CoreError::Denied(
                "the other device does not trust this device".into(),
            ));
        }
        send_msg(
            &mut session.io,
            &Msg::ClipboardPush {
                entry_id: Uuid::new_v4().to_string(),
                text: text.to_string(),
            },
        )
        .await?;
        match recv_msg(&mut session.io, Duration::from_secs(8)).await? {
            Msg::ClipboardAck { accepted: true, .. } => {
                self.log_clipboard("sent", &device.name, text);
                Ok(())
            }
            Msg::ClipboardAck {
                accepted: false,
                reason,
            } => Err(CoreError::Denied(reason.unwrap_or_else(|| {
                "the other device refused the clipboard".into()
            }))),
            Msg::Error { message } => Err(CoreError::Protocol(message)),
            _ => Err(CoreError::Protocol(
                "unexpected reply to clipboard push".into(),
            )),
        }
    }

    pub(crate) fn log_clipboard(&self, direction: &str, peer_name: &str, text: &str) {
        let preview = if self.settings().clipboard_log_previews {
            text.chars()
                .filter(|c| !c.is_control())
                .take(40)
                .collect::<String>()
        } else {
            String::new()
        };
        if let Err(e) = self
            .db
            .log_clipboard(direction, peer_name, &preview, text.chars().count())
        {
            log::warn!("could not log clipboard activity: {e}");
        }
        self.emit("clipboard-activity", json!({}));
    }
}

fn lan_interfaces() -> Vec<(String, String)> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback())
        .filter_map(|i| match i.ip() {
            IpAddr::V4(v4) if !v4.is_link_local() => Some((i.name.clone(), v4.to_string())),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_states_are_distinguished() {
        assert_eq!(classify_network(false, 0), "no_lan");
        assert_eq!(classify_network(false, 3), "no_lan");
        assert_eq!(classify_network(true, 0), "lan_no_devices");
        assert_eq!(classify_network(true, 2), "lan_with_devices");
    }

    #[test]
    fn unusable_addresses_are_filtered() {
        assert!(is_usable_ip(&"192.168.1.5".parse().unwrap()));
        assert!(!is_usable_ip(&"0.0.0.0".parse().unwrap()));
        assert!(!is_usable_ip(&"fe80::1".parse().unwrap()));
        assert!(is_usable_ip(&"fd00::1".parse().unwrap()));
    }
}
