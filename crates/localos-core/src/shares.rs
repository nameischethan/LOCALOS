//! Shared Resources.
//!
//! Nothing is shared by default. The owner picks a file or folder, then picks
//! which connected devices may see it. Requests are checked on every call:
//! the share must exist, the requesting device (identified by its pinned
//! certificate fingerprint) must be on its allow-list, and the resolved path
//! must stay inside the shared root even after following symlinks.
//! Sharing is read-only: peers can browse and download, never modify.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

use crate::client::connect_session;
use crate::error::{CoreError, Result};
use crate::model::{now_secs, Msg, ShareEntry, ShareInfo, ShareRecord, TransferView, CHUNK_SIZE};
use crate::net::framing::{recv_frame, recv_msg, send_data, send_msg, Frame};
use crate::net::BoxedIo;
use crate::node::Node;
use crate::security::paths::{
    resolve_existing_within, resolve_new_file_within, sanitize_file_name,
    sanitize_rel_path_allow_empty, unique_path,
};
use crate::server::PeerCtx;
use crate::transfer::progress::Progress;

const MAX_ENTRIES: usize = 5000;

// ======================================================= owner-side (UI)

impl Node {
    pub fn add_share(&self, path: &str) -> Result<ShareRecord> {
        let canonical = Path::new(path)
            .canonicalize()
            .map_err(|_| CoreError::NotFound("that file or folder does not exist".into()))?;
        if canonical.parent().is_none() {
            return Err(CoreError::Invalid(
                "sharing a whole drive is not allowed — pick a folder".into(),
            ));
        }
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            if let Ok(home) = Path::new(&home).canonicalize() {
                if home == canonical {
                    return Err(CoreError::Invalid(
                        "sharing your entire home folder is not allowed — pick a subfolder".into(),
                    ));
                }
            }
        }
        // The data directory holds this device's private key.
        let data = self
            .config
            .data_dir
            .canonicalize()
            .unwrap_or_else(|_| self.config.data_dir.clone());
        if data.starts_with(&canonical) || canonical.starts_with(&data) {
            return Err(CoreError::Invalid(
                "that location contains LOCAL OS's private data and cannot be shared".into(),
            ));
        }

        let path_string = canonical.to_string_lossy().into_owned();
        if let Some(existing) = self
            .db
            .list_shares()?
            .into_iter()
            .find(|s| s.path == path_string)
        {
            return Ok(existing);
        }
        let meta = std::fs::metadata(&canonical)?;
        let name = canonical
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "shared".into());
        let record = ShareRecord {
            id: Uuid::new_v4().to_string(),
            path: path_string,
            name,
            is_dir: meta.is_dir(),
            allowed_peers: Vec::new(), // nobody until the owner chooses
            created_at: now_secs(),
        };
        self.db.add_share(&record)?;
        self.emit("shares-changed", json!({}));
        Ok(record)
    }

    pub fn list_shares(&self) -> Result<Vec<ShareRecord>> {
        self.db.list_shares()
    }

    pub fn remove_share(&self, id: &str) -> Result<()> {
        self.db.remove_share(id)?;
        self.emit("shares-changed", json!({}));
        Ok(())
    }

    /// Only devices that are currently trusted can be granted access.
    pub fn set_share_peers(&self, id: &str, peers: Vec<String>) -> Result<()> {
        if self.db.get_share(id)?.is_none() {
            return Err(CoreError::NotFound("share not found".into()));
        }
        let mut allowed = Vec::new();
        for peer in peers {
            if self.db.is_trusted(&peer)? && !allowed.contains(&peer) {
                allowed.push(peer);
            }
        }
        self.db.set_share_peers(id, &allowed)?;
        self.emit("shares-changed", json!({}));
        Ok(())
    }

    /// Resolve a request from `peer_fp` to a real path, enforcing every check.
    pub(crate) fn resolve_share_path(
        &self,
        peer_fp: &str,
        share_id: &str,
        rel: &str,
    ) -> Result<PathBuf> {
        let share = self
            .db
            .get_share(share_id)?
            .ok_or_else(|| CoreError::NotFound("share not found".into()))?;
        if !self.db.is_trusted(peer_fp)? || !share.allowed_peers.iter().any(|p| p == peer_fp) {
            return Err(CoreError::Denied(
                "you do not have access to this share".into(),
            ));
        }
        let rel =
            sanitize_rel_path_allow_empty(rel).map_err(|e| CoreError::Invalid(e.to_string()))?;
        if !share.is_dir && !rel.as_os_str().is_empty() {
            return Err(CoreError::Invalid("this share is a single file".into()));
        }
        let resolved =
            resolve_existing_within(Path::new(&share.path), &rel).map_err(|e| match e.kind() {
                std::io::ErrorKind::PermissionDenied => CoreError::Denied("access denied".into()),
                std::io::ErrorKind::NotFound => CoreError::NotFound("not found".into()),
                _ => CoreError::Other("could not read that location".into()),
            })?;
        let data = self
            .config
            .data_dir
            .canonicalize()
            .unwrap_or_else(|_| self.config.data_dir.clone());
        if resolved.starts_with(&data) {
            return Err(CoreError::Denied("access denied".into()));
        }
        Ok(resolved)
    }
}

/// What a peer may see: only shares that list it.
fn visible_shares(node: &Node, peer_fp: &str) -> Result<Vec<ShareInfo>> {
    Ok(node
        .db
        .list_shares()?
        .into_iter()
        .filter(|s| s.allowed_peers.iter().any(|p| p == peer_fp))
        .map(|s| ShareInfo {
            id: s.id,
            name: s.name,
            is_dir: s.is_dir,
        })
        .collect())
}

/// Convert internal errors to something safe to show a remote peer.
fn remote_message(err: &CoreError) -> String {
    match err {
        CoreError::Denied(m) | CoreError::NotFound(m) | CoreError::Invalid(m) => m.clone(),
        _ => "the request failed".to_string(),
    }
}

// ===================================================== serving side (peer)

pub(crate) async fn serve_list(node: Arc<Node>, mut io: BoxedIo, peer: PeerCtx) -> Result<()> {
    let shares = visible_shares(&node, &peer.fp)?;
    send_msg(&mut io, &Msg::SharesList { shares }).await
}

pub(crate) async fn serve_browse(
    node: Arc<Node>,
    mut io: BoxedIo,
    peer: PeerCtx,
    share_id: String,
    rel: String,
) -> Result<()> {
    let result: Result<Vec<ShareEntry>> = async {
        let dir = node.resolve_share_path(&peer.fp, &share_id, &rel)?;
        let mut reader = tokio::fs::read_dir(&dir)
            .await
            .map_err(|_| CoreError::Invalid("not a folder".into()))?;
        let mut entries = Vec::new();
        while let Some(entry) = reader.next_entry().await? {
            let file_type = entry.file_type().await?;
            if file_type.is_symlink() {
                continue; // links could point outside the share
            }
            let is_dir = file_type.is_dir();
            let size = if is_dir {
                0
            } else {
                entry.metadata().await?.len()
            };
            entries.push(ShareEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                is_dir,
                size,
            });
            if entries.len() >= MAX_ENTRIES {
                break;
            }
        }
        entries.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(entries)
    }
    .await;

    match result {
        Ok(entries) => send_msg(&mut io, &Msg::ShareEntries { entries }).await,
        Err(e) => {
            log::debug!("browse denied for {}: {e}", peer.name);
            send_msg(
                &mut io,
                &Msg::Error {
                    message: remote_message(&e),
                },
            )
            .await
        }
    }
}

pub(crate) async fn serve_download(
    node: Arc<Node>,
    mut io: BoxedIo,
    peer: PeerCtx,
    share_id: String,
    rel: String,
) -> Result<()> {
    let path = match node.resolve_share_path(&peer.fp, &share_id, &rel) {
        Ok(p) => p,
        Err(e) => {
            log::debug!("download denied for {}: {e}", peer.name);
            return send_msg(
                &mut io,
                &Msg::Error {
                    message: remote_message(&e),
                },
            )
            .await;
        }
    };
    let meta = match tokio::fs::metadata(&path).await {
        Ok(m) if m.is_file() => m,
        _ => {
            return send_msg(
                &mut io,
                &Msg::Error {
                    message: "not a file".into(),
                },
            )
            .await
        }
    };
    let size = meta.len();
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());

    let view = TransferView {
        id: Uuid::new_v4().to_string(),
        direction: "upload".into(),
        peer_id: peer.fp.clone(),
        peer_name: peer.name.clone(),
        name: file_name.clone(),
        file_count: 1,
        total_bytes: size,
        transferred_bytes: 0,
        speed_bps: 0.0,
        eta_secs: None,
        status: "active".into(),
        error: None,
        current_file: Some(file_name.clone()),
        started_at: now_secs(),
        finished_at: None,
    };
    let ctl = node.register_transfer(view)?;

    let outcome: Result<()> = async {
        send_msg(
            &mut io,
            &Msg::FileMeta {
                size,
                name: file_name.clone(),
            },
        )
        .await?;
        let mut file = tokio::fs::File::open(&path).await?;
        let mut hasher = blake3::Hasher::new();
        let mut buffer = vec![0u8; CHUNK_SIZE];
        let mut progress = Progress::new(size, 0);
        loop {
            if ctl.is_cancelled() {
                let _ = send_msg(
                    &mut io,
                    &Msg::Cancel {
                        reason: "Stopped by the owner".into(),
                    },
                )
                .await;
                return Err(CoreError::Cancelled);
            }
            let n = file.read(&mut buffer).await?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
            send_data(&mut io, &buffer[..n]).await?;
            progress.advance(n as u64);
            if progress.should_emit() {
                let snapshot = progress.snapshot();
                node.update_progress(&ctl, snapshot, None);
            }
        }
        send_msg(
            &mut io,
            &Msg::FileEnd {
                index: 0,
                blake3: hasher.finalize().to_hex().to_string(),
            },
        )
        .await?;
        match recv_msg(&mut io, Duration::from_secs(60)).await? {
            Msg::FileResult { ok: true, .. } => Ok(()),
            _ => Err(CoreError::Integrity(
                "the downloader reported a failed check".into(),
            )),
        }
    }
    .await;

    match outcome {
        Ok(()) => node.finish_transfer(&ctl, "completed", None),
        Err(CoreError::Cancelled) => node.finish_transfer(&ctl, "cancelled", None),
        Err(e) => node.finish_transfer(&ctl, "failed", Some(e.to_string())),
    }
    Ok(())
}

// ================================================== requesting side (UI)

async fn open_session(node: &Arc<Node>, peer_id: &str) -> Result<crate::client::Session> {
    if !node.db.is_trusted(peer_id)? {
        return Err(CoreError::Denied("this device is not connected".into()));
    }
    let addrs = node.peer_addrs(peer_id)?;
    let session = connect_session(node, &addrs, Some(peer_id)).await?;
    if !session.peer_trusts_us {
        return Err(CoreError::Denied(
            "the other device does not trust this device".into(),
        ));
    }
    Ok(session)
}

pub async fn list_remote_shares(node: &Arc<Node>, peer_id: &str) -> Result<Vec<ShareInfo>> {
    let mut s = open_session(node, peer_id).await?;
    send_msg(&mut s.io, &Msg::ListShares).await?;
    match recv_msg(&mut s.io, Duration::from_secs(10)).await? {
        Msg::SharesList { shares } => Ok(shares),
        Msg::Error { message } => Err(CoreError::Denied(message)),
        _ => Err(CoreError::Protocol("unexpected reply".into())),
    }
}

pub async fn browse_remote(
    node: &Arc<Node>,
    peer_id: &str,
    share_id: &str,
    rel_path: &str,
) -> Result<Vec<ShareEntry>> {
    let mut s = open_session(node, peer_id).await?;
    send_msg(
        &mut s.io,
        &Msg::BrowseShare {
            share_id: share_id.to_string(),
            rel_path: rel_path.to_string(),
        },
    )
    .await?;
    match recv_msg(&mut s.io, Duration::from_secs(10)).await? {
        Msg::ShareEntries { entries } => Ok(entries),
        Msg::Error { message } => Err(CoreError::Denied(message)),
        _ => Err(CoreError::Protocol("unexpected reply".into())),
    }
}

/// Download one file from a peer's share into `<download dir>/<peer name>/`.
/// Returns the transfer ID; progress is reported like any other transfer.
pub async fn download_remote(
    node: &Arc<Node>,
    peer_id: &str,
    share_id: &str,
    rel_path: &str,
) -> Result<String> {
    // An empty path is valid: it means "the shared file itself" for single-file shares.
    let rel =
        sanitize_rel_path_allow_empty(rel_path).map_err(|e| CoreError::Invalid(e.to_string()))?;
    let peer_name = node
        .db
        .get_device(peer_id)?
        .map(|d| d.name)
        .unwrap_or_else(|| "device".into());
    let file_name = rel
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".into());

    let transfer_id = Uuid::new_v4().to_string();
    let view = TransferView {
        id: transfer_id.clone(),
        direction: "download".into(),
        peer_id: peer_id.to_string(),
        peer_name: peer_name.clone(),
        name: file_name.clone(),
        file_count: 1,
        total_bytes: 0,
        transferred_bytes: 0,
        speed_bps: 0.0,
        eta_secs: None,
        status: "waiting".into(),
        error: None,
        current_file: None,
        started_at: now_secs(),
        finished_at: None,
    };
    let ctl = node.register_transfer(view)?;

    let node = node.clone();
    let peer_id = peer_id.to_string();
    let share_id = share_id.to_string();
    let rel_string = rel.to_string_lossy().replace('\\', "/");
    let ctl_for_task = ctl.clone();
    tokio::spawn(async move {
        let result = run_download(
            &node,
            &ctl_for_task,
            &peer_id,
            &share_id,
            &rel_string,
            &peer_name,
            &file_name,
        )
        .await;
        match result {
            Ok(()) => node.finish_transfer(&ctl_for_task, "completed", None),
            Err(CoreError::Cancelled) => node.finish_transfer(&ctl_for_task, "cancelled", None),
            Err(CoreError::Denied(m)) => node.finish_transfer(&ctl_for_task, "rejected", Some(m)),
            Err(e) => node.finish_transfer(&ctl_for_task, "failed", Some(e.to_string())),
        }
    });
    Ok(transfer_id)
}

async fn run_download(
    node: &Arc<Node>,
    ctl: &Arc<crate::transfer::TransferCtl>,
    peer_id: &str,
    share_id: &str,
    rel: &str,
    peer_name: &str,
    file_name: &str,
) -> Result<()> {
    let mut s = open_session(node, peer_id).await?;
    send_msg(
        &mut s.io,
        &Msg::DownloadShare {
            share_id: share_id.to_string(),
            rel_path: rel.to_string(),
        },
    )
    .await?;
    let (size, announced_name) = match recv_msg(&mut s.io, Duration::from_secs(15)).await? {
        Msg::FileMeta { size, name } => (size, name),
        Msg::Error { message } => return Err(CoreError::Denied(message)),
        _ => return Err(CoreError::Protocol("unexpected reply".into())),
    };
    // Prefer the owner's file name (needed for single-file shares); it is
    // sanitised because it comes from a remote device.
    let display_name: String = if announced_name.trim().is_empty() {
        sanitize_file_name(file_name)
    } else {
        sanitize_file_name(&announced_name)
    };
    let file_name: &str = &display_name;
    {
        let mut v = ctl.view.lock().unwrap_or_else(|p| p.into_inner());
        v.total_bytes = size;
        v.name = display_name.clone();
    }
    node.mark_active(ctl, 0);

    let download_dir = node.download_dir();
    let part_dir = download_dir.join(".localos-partial");
    tokio::fs::create_dir_all(&part_dir).await?;
    let part = part_dir.join(format!("dl-{}.part", ctl.id));

    let outcome: Result<()> = async {
        let mut out = tokio::fs::File::create(&part).await?;
        let mut hasher = blake3::Hasher::new();
        let mut received = 0u64;
        let mut progress = Progress::new(size, 0);
        loop {
            tokio::select! {
                _ = ctl.cancelled() => return Err(CoreError::Cancelled),
                frame = recv_frame(&mut s.io, Duration::from_secs(60)) => match frame? {
                    Frame::Data(chunk) => {
                        received += chunk.len() as u64;
                        if received > size {
                            return Err(CoreError::Protocol("peer sent more data than announced".into()));
                        }
                        hasher.update(&chunk);
                        out.write_all(&chunk).await?;
                        progress.advance(chunk.len() as u64);
                        if progress.should_emit() {
                            let snapshot = progress.snapshot();
                            node.update_progress(ctl, snapshot, Some(file_name));
                        }
                    }
                    Frame::Msg(Msg::FileEnd { blake3: expected, .. }) => {
                        out.flush().await?;
                        if received != size || hasher.finalize().to_hex().as_str() != expected {
                            let _ = send_msg(&mut s.io, &Msg::FileResult { index: 0, ok: false, error: Some("integrity check failed".into()) }).await;
                            return Err(CoreError::Integrity(file_name.to_string()));
                        }
                        break;
                    }
                    Frame::Msg(Msg::Cancel { .. }) => return Err(CoreError::Cancelled),
                    Frame::Msg(Msg::Error { message }) => return Err(CoreError::Protocol(message)),
                    Frame::Msg(_) => return Err(CoreError::Protocol("unexpected message".into())),
                }
            }
        }
        drop(out);

        let dest_root = download_dir.join(sanitize_file_name(peer_name));
        tokio::fs::create_dir_all(&dest_root).await?;
        let target = resolve_new_file_within(&dest_root, Path::new(&sanitize_file_name(file_name)))?;
        let target = unique_path(&target);
        tokio::fs::rename(&part, &target).await?;
        send_msg(&mut s.io, &Msg::FileResult { index: 0, ok: true, error: None }).await?;
        Ok(())
    }
    .await;

    if outcome.is_err() {
        let _ = tokio::fs::remove_file(&part).await;
    }
    outcome
}
