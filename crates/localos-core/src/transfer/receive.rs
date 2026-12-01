//! Receiving side of a file transfer.
//!
//! Safety properties:
//! * every relative path is validated (no `..`, absolute, drive or control chars);
//! * files are written to `<download dir>/.localos-partial/...` first and only
//!   moved into place after their BLAKE3 hash matches;
//! * the final location is resolved without ever following a symlink that
//!   points outside the download directory;
//! * existing files are never overwritten (`name (1).ext`).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::sync::oneshot;

use super::progress::Progress;
use super::{summary_name, TransferCtl};
use crate::error::{CoreError, Result};
use crate::model::{now_secs, FileEntry, Msg, TransferView};
use crate::net::framing::{recv_frame, recv_msg, send_msg, Frame};
use crate::net::BoxedIo;
use crate::node::Node;
use crate::security::paths::{resolve_new_file_within, sanitize_rel_path, unique_path};
use crate::server::PeerCtx;

const MAX_FILES: usize = 200_000;
const DECISION_WAIT: Duration = Duration::from_secs(120);

async fn reject(io: &mut BoxedIo, reason: &str) -> Result<()> {
    let _ = send_msg(
        io,
        &Msg::TransferReject {
            reason: reason.to_string(),
        },
    )
    .await;
    Err(CoreError::Denied(reason.to_string()))
}

pub(crate) async fn handle_offer(
    node: Arc<Node>,
    mut io: BoxedIo,
    peer: PeerCtx,
    transfer_id: String,
    files: Vec<FileEntry>,
    total_bytes: u64,
) -> Result<()> {
    // ---- validate everything the peer told us before touching the disk ----
    if files.is_empty() || files.len() > MAX_FILES {
        return reject(&mut io, "Invalid file list").await;
    }
    if transfer_id.is_empty()
        || transfer_id.len() > 64
        || !transfer_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return reject(&mut io, "Invalid transfer ID").await;
    }
    let mut rels: Vec<PathBuf> = Vec::with_capacity(files.len());
    for file in &files {
        match sanitize_rel_path(&file.rel_path) {
            Ok(p) => rels.push(p),
            Err(e) => {
                log::warn!("rejected unsafe path from {}: {e}", peer.name);
                return reject(&mut io, "The offer contained an unsafe file path").await;
            }
        }
    }
    let announced: u64 = files.iter().fold(0u64, |a, f| a.saturating_add(f.size));
    if announced != total_bytes {
        return reject(&mut io, "File sizes do not add up").await;
    }

    let download_dir = node.download_dir();
    tokio::fs::create_dir_all(&download_dir).await?;
    let partial_dir =
        download_dir
            .join(".localos-partial")
            .join(format!("{}-{}", &peer.fp[..16], transfer_id));

    let rel_strings: Vec<String> = rels
        .iter()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .collect();
    let view = TransferView {
        id: transfer_id.clone(),
        direction: "receive".into(),
        peer_id: peer.fp.clone(),
        peer_name: peer.name.clone(),
        name: summary_name(&rel_strings),
        file_count: files.len() as u32,
        total_bytes,
        transferred_bytes: 0,
        speed_bps: 0.0,
        eta_secs: None,
        status: "waiting".into(),
        error: None,
        current_file: None,
        started_at: now_secs(),
        finished_at: None,
    };
    let name = view.name.clone();
    let ctl = match node.register_transfer(view) {
        Ok(c) => c,
        Err(_) => return reject(&mut io, "This transfer is already in progress").await,
    };

    // ---- ask the user ----
    let (decision_tx, decision_rx) = oneshot::channel::<bool>();
    node.prompts
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(transfer_id.clone(), decision_tx);
    node.emit(
        "transfer-request",
        json!({
            "transferId": transfer_id,
            "peerId": peer.fp,
            "peerName": peer.name,
            "name": name,
            "fileCount": files.len(),
            "totalBytes": total_bytes,
            "preview": rel_strings.iter().take(5).collect::<Vec<_>>(),
            "destination": download_dir.to_string_lossy(),
        }),
    );
    let accepted = tokio::select! {
        r = tokio::time::timeout(DECISION_WAIT, decision_rx) => matches!(r, Ok(Ok(true))),
        _ = ctl.cancelled() => false,
    };
    node.prompts
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&transfer_id);
    node.emit(
        "transfer-request-closed",
        json!({ "transferId": transfer_id }),
    );

    if !accepted {
        let _ = send_msg(
            &mut io,
            &Msg::TransferReject {
                reason: "Declined by the receiving device".into(),
            },
        )
        .await;
        node.finish_transfer(&ctl, "rejected", None);
        return Ok(());
    }

    match receive_files(
        &node,
        &mut io,
        &ctl,
        &files,
        &rels,
        &download_dir,
        &partial_dir,
        total_bytes,
    )
    .await
    {
        Ok(()) => node.finish_transfer(&ctl, "completed", None),
        Err(CoreError::Cancelled) => {
            // The user asked to stop: do not keep partial data around.
            let _ = tokio::fs::remove_dir_all(&partial_dir).await;
            node.finish_transfer(&ctl, "cancelled", None);
        }
        Err(e) => {
            // Interrupted: keep the .part files so the sender can resume.
            node.finish_transfer(&ctl, "failed", Some(e.to_string()));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn receive_files(
    node: &Arc<Node>,
    io: &mut BoxedIo,
    ctl: &Arc<TransferCtl>,
    files: &[FileEntry],
    rels: &[PathBuf],
    download_dir: &Path,
    partial_dir: &Path,
    total_bytes: u64,
) -> Result<()> {
    tokio::fs::create_dir_all(partial_dir).await?;

    // How much of each file do we already have from an earlier attempt?
    let mut offsets: Vec<u64> = Vec::with_capacity(files.len());
    for (i, file) in files.iter().enumerate() {
        let part = partial_dir.join(format!("{i}.part"));
        let len = tokio::fs::metadata(&part)
            .await
            .map(|m| m.len())
            .unwrap_or(0);
        if len > file.size {
            let _ = tokio::fs::remove_file(&part).await;
            offsets.push(0);
        } else {
            offsets.push(len);
        }
    }
    send_msg(
        io,
        &Msg::TransferAccept {
            offsets: offsets.clone(),
        },
    )
    .await?;

    let already_done: u64 = offsets.iter().sum();
    node.mark_active(ctl, already_done);
    let mut progress = Progress::new(total_bytes, already_done);

    for (i, entry) in files.iter().enumerate() {
        match recv_msg(io, Duration::from_secs(60)).await? {
            Msg::FileStart { index } if index as usize == i => {}
            Msg::Cancel { .. } => return Err(CoreError::Cancelled),
            _ => return Err(CoreError::Protocol("expected FileStart".into())),
        }

        let part = partial_dir.join(format!("{i}.part"));
        let label = rels[i].to_string_lossy().into_owned();
        let mut hasher = blake3::Hasher::new();
        if offsets[i] > 0 {
            hash_existing(&part, offsets[i], &mut hasher).await?;
        }
        let mut out = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&part)
            .await?;
        let mut received = offsets[i];

        loop {
            if ctl.is_cancelled() {
                let _ = send_msg(
                    io,
                    &Msg::Cancel {
                        reason: "Cancelled by receiver".into(),
                    },
                )
                .await;
                return Err(CoreError::Cancelled);
            }
            // Race the read against cancellation so a stalled sender cannot
            // delay the user's Cancel by up to the 60 s read timeout.
            let frame = tokio::select! {
                f = recv_frame(io, Duration::from_secs(60)) => f?,
                _ = ctl.cancelled() => {
                    let _ = send_msg(io, &Msg::Cancel { reason: "Cancelled by receiver".into() }).await;
                    return Err(CoreError::Cancelled);
                }
            };
            match frame {
                Frame::Data(chunk) => {
                    received += chunk.len() as u64;
                    if received > entry.size {
                        return Err(CoreError::Protocol(
                            "peer sent more data than announced".into(),
                        ));
                    }
                    hasher.update(&chunk);
                    out.write_all(&chunk).await?;
                    progress.advance(chunk.len() as u64);
                    if progress.should_emit() {
                        let snapshot = progress.snapshot();
                        node.update_progress(ctl, snapshot, Some(&label));
                    }
                }
                Frame::Msg(Msg::FileEnd {
                    index,
                    blake3: expected,
                }) => {
                    if index as usize != i {
                        return Err(CoreError::Protocol("FileEnd for the wrong file".into()));
                    }
                    out.flush().await?;
                    drop(out);
                    let actual = hasher.finalize().to_hex().to_string();
                    if received != entry.size || actual != expected {
                        let _ = tokio::fs::remove_file(&part).await;
                        let _ = send_msg(
                            io,
                            &Msg::FileResult {
                                index,
                                ok: false,
                                error: Some(format!("integrity check failed for {label}")),
                            },
                        )
                        .await;
                        return Err(CoreError::Integrity(label));
                    }
                    let target = resolve_new_file_within(download_dir, &rels[i])?;
                    let target = unique_path(&target);
                    tokio::fs::rename(&part, &target).await?;
                    send_msg(
                        io,
                        &Msg::FileResult {
                            index,
                            ok: true,
                            error: None,
                        },
                    )
                    .await?;
                    break;
                }
                Frame::Msg(Msg::Cancel { .. }) => return Err(CoreError::Cancelled),
                Frame::Msg(_) => {
                    return Err(CoreError::Protocol(
                        "unexpected message during file data".into(),
                    ))
                }
            }
        }
    }

    match recv_msg(io, Duration::from_secs(30)).await? {
        Msg::TransferDone => {}
        _ => return Err(CoreError::Protocol("expected TransferDone".into())),
    }
    let _ = tokio::fs::remove_dir_all(partial_dir).await;
    let snapshot = progress.snapshot();
    node.update_progress(ctl, snapshot, None);
    Ok(())
}

async fn hash_existing(path: &Path, len: u64, hasher: &mut blake3::Hasher) -> Result<()> {
    let mut file = tokio::fs::File::open(path).await?;
    let mut buffer = vec![0u8; 256 * 1024];
    let mut remaining = len;
    while remaining > 0 {
        let want = remaining.min(buffer.len() as u64) as usize;
        let n = file.read(&mut buffer[..want]).await?;
        if n == 0 {
            return Err(CoreError::Other(
                "partial file is shorter than expected".into(),
            ));
        }
        hasher.update(&buffer[..n]);
        remaining -= n as u64;
    }
    Ok(())
}
