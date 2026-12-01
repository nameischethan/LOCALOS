//! Sending side of a file transfer.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::AsyncReadExt;

use super::progress::Progress;
use super::{summary_name, TransferCtl};
use crate::client::connect_session;
use crate::error::{CoreError, Result};
use crate::model::{now_secs, FileEntry, Msg, TransferView, CHUNK_SIZE};
use crate::net::framing::{recv_msg, send_data, send_msg};
use crate::node::Node;

const MAX_FILES: usize = 200_000;
/// Time the receiver's user has to accept (the receiver itself waits 120 s).
const APPROVAL_WAIT: Duration = Duration::from_secs(150);

#[derive(Clone, Debug)]
pub struct LocalFile {
    pub rel_path: String,
    pub abs: PathBuf,
    pub size: u64,
}

/// Expand the user's selection (files and folders) into a flat file list.
/// Symlinks are skipped so a link can never smuggle in files from elsewhere.
/// Empty directories are not transferred.
pub fn collect_files(paths: &[PathBuf]) -> Result<Vec<LocalFile>> {
    let mut out = Vec::new();
    for path in paths {
        let meta = std::fs::symlink_metadata(path)
            .map_err(|e| CoreError::Invalid(format!("{}: {e}", path.display())))?;
        if meta.file_type().is_symlink() {
            continue;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| CoreError::Invalid(format!("{} has no file name", path.display())))?;
        if meta.is_file() {
            out.push(LocalFile {
                rel_path: name,
                abs: path.clone(),
                size: meta.len(),
            });
        } else if meta.is_dir() {
            walk(path, &name, &mut out, 0)?;
        }
        if out.len() > MAX_FILES {
            return Err(CoreError::Invalid("too many files in one transfer".into()));
        }
    }
    if out.is_empty() {
        return Err(CoreError::Invalid(
            "there is nothing to send (empty folder or unsupported items)".into(),
        ));
    }
    Ok(out)
}

fn walk(dir: &Path, prefix: &str, out: &mut Vec<LocalFile>, depth: usize) -> Result<()> {
    if depth > 64 {
        return Err(CoreError::Invalid("folder nesting is too deep".into()));
    }
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = format!("{prefix}/{name}");
        if file_type.is_dir() {
            walk(&entry.path(), &rel, out, depth + 1)?;
        } else if file_type.is_file() {
            out.push(LocalFile {
                rel_path: rel,
                abs: entry.path(),
                size: entry.metadata()?.len(),
            });
        }
        if out.len() > MAX_FILES {
            return Err(CoreError::Invalid("too many files in one transfer".into()));
        }
    }
    Ok(())
}

/// Deterministic ID: re-sending the same selection to the same peer resumes
/// the earlier attempt instead of starting from scratch.
fn stable_transfer_id(own_fingerprint: &str, peer_id: &str, files: &[LocalFile]) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(own_fingerprint.as_bytes());
    hasher.update(peer_id.as_bytes());
    for f in files {
        hasher.update(f.rel_path.as_bytes());
        hasher.update(&f.size.to_le_bytes());
    }
    hasher.finalize().to_hex().as_str()[..32].to_string()
}

impl Node {
    /// Start sending `paths` to a connected device. Returns the transfer ID;
    /// progress and the final result are reported through events/history.
    pub async fn send_files(
        self: &Arc<Self>,
        peer_id: &str,
        paths: Vec<PathBuf>,
    ) -> Result<String> {
        if !self.db.is_trusted(peer_id)? {
            return Err(CoreError::Denied(
                "this device is not connected — connect to it first".into(),
            ));
        }
        let peer_name = self
            .db
            .get_device(peer_id)?
            .map(|d| d.name)
            .unwrap_or_else(|| "Unknown device".into());

        let files = tokio::task::spawn_blocking(move || collect_files(&paths))
            .await
            .map_err(|e| CoreError::Other(e.to_string()))??;
        let total: u64 = files.iter().map(|f| f.size).sum();
        let rel_paths: Vec<String> = files.iter().map(|f| f.rel_path.clone()).collect();
        let transfer_id = stable_transfer_id(&self.identity.fingerprint, peer_id, &files);

        let view = TransferView {
            id: transfer_id.clone(),
            direction: "send".into(),
            peer_id: peer_id.to_string(),
            peer_name,
            name: summary_name(&rel_paths),
            file_count: files.len() as u32,
            total_bytes: total,
            transferred_bytes: 0,
            speed_bps: 0.0,
            eta_secs: None,
            status: "waiting".into(),
            error: None,
            current_file: None,
            started_at: now_secs(),
            finished_at: None,
        };
        let ctl = self.register_transfer(view)?;

        let node = self.clone();
        let peer_id = peer_id.to_string();
        tokio::spawn(async move {
            let result = run_send(&node, &ctl, &peer_id, &files, total).await;
            match result {
                Ok(()) => node.finish_transfer(&ctl, "completed", None),
                Err(CoreError::Cancelled) => node.finish_transfer(&ctl, "cancelled", None),
                Err(CoreError::Denied(reason)) => {
                    node.finish_transfer(&ctl, "rejected", Some(reason))
                }
                Err(e) => node.finish_transfer(&ctl, "failed", Some(e.to_string())),
            }
        });
        Ok(transfer_id)
    }
}

async fn run_send(
    node: &Arc<Node>,
    ctl: &Arc<TransferCtl>,
    peer_id: &str,
    files: &[LocalFile],
    total: u64,
) -> Result<()> {
    let addrs = node.peer_addrs(peer_id)?;
    let mut session = tokio::select! {
        s = connect_session(node, &addrs, Some(peer_id)) => s?,
        _ = ctl.cancelled() => return Err(CoreError::Cancelled),
    };
    if !session.peer_trusts_us {
        return Err(CoreError::Denied(
            "the other device no longer trusts this device — reconnect to it".into(),
        ));
    }

    let entries: Vec<FileEntry> = files
        .iter()
        .map(|f| FileEntry {
            rel_path: f.rel_path.clone(),
            size: f.size,
        })
        .collect();
    send_msg(
        &mut session.io,
        &Msg::TransferOffer {
            transfer_id: ctl.id.clone(),
            files: entries,
            total_bytes: total,
        },
    )
    .await?;

    // The other person has to click "Accept"; allow cancelling while we wait.
    let reply = tokio::select! {
        r = recv_msg(&mut session.io, APPROVAL_WAIT) => r?,
        _ = ctl.cancelled() => return Err(CoreError::Cancelled),
    };
    let mut offsets = match reply {
        Msg::TransferAccept { offsets } => offsets,
        Msg::TransferReject { reason } => return Err(CoreError::Denied(reason)),
        Msg::Error { message } => return Err(CoreError::Protocol(message)),
        _ => {
            return Err(CoreError::Protocol(
                "unexpected reply to transfer offer".into(),
            ))
        }
    };
    if offsets.len() != files.len() {
        offsets = vec![0; files.len()];
    }
    for (offset, file) in offsets.iter_mut().zip(files) {
        if *offset > file.size {
            *offset = 0;
        }
    }

    let already_done: u64 = offsets.iter().sum();
    node.mark_active(ctl, already_done);
    let mut progress = Progress::new(total, already_done);
    let mut buffer = vec![0u8; CHUNK_SIZE];

    for (index, file) in files.iter().enumerate() {
        if ctl.is_cancelled() {
            let _ = send_msg(
                &mut session.io,
                &Msg::Cancel {
                    reason: "Cancelled by sender".into(),
                },
            )
            .await;
            return Err(CoreError::Cancelled);
        }
        send_msg(
            &mut session.io,
            &Msg::FileStart {
                index: index as u32,
            },
        )
        .await?;

        let mut handle = tokio::fs::File::open(&file.abs).await?;
        let mut hasher = blake3::Hasher::new();

        // Bytes the receiver already has still need to go through the hasher.
        let mut remaining = offsets[index];
        while remaining > 0 {
            let want = remaining.min(CHUNK_SIZE as u64) as usize;
            let n = handle.read(&mut buffer[..want]).await?;
            if n == 0 {
                return Err(CoreError::Other("file became shorter while sending".into()));
            }
            hasher.update(&buffer[..n]);
            remaining -= n as u64;
        }

        let mut sent = offsets[index];
        loop {
            if ctl.is_cancelled() {
                let _ = send_msg(
                    &mut session.io,
                    &Msg::Cancel {
                        reason: "Cancelled by sender".into(),
                    },
                )
                .await;
                return Err(CoreError::Cancelled);
            }
            let n = handle.read(&mut buffer).await?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
            send_data(&mut session.io, &buffer[..n]).await?;
            sent += n as u64;
            progress.advance(n as u64);
            if progress.should_emit() {
                let snapshot = progress.snapshot();
                node.update_progress(ctl, snapshot, Some(&file.rel_path));
            }
            if node.config.chunk_delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(node.config.chunk_delay_ms)).await;
            }
        }
        if sent != file.size {
            return Err(CoreError::Other(format!(
                "{} changed while it was being sent",
                file.rel_path
            )));
        }

        let digest = hasher.finalize().to_hex().to_string();
        send_msg(
            &mut session.io,
            &Msg::FileEnd {
                index: index as u32,
                blake3: digest,
            },
        )
        .await?;

        match recv_msg(&mut session.io, Duration::from_secs(60)).await? {
            Msg::FileResult { ok: true, .. } => {}
            Msg::FileResult {
                ok: false, error, ..
            } => {
                return Err(CoreError::Integrity(
                    error.unwrap_or_else(|| file.rel_path.clone()),
                ));
            }
            Msg::Cancel { .. } => return Err(CoreError::Cancelled),
            Msg::Error { message } => return Err(CoreError::Protocol(message)),
            _ => return Err(CoreError::Protocol("unexpected reply after file".into())),
        }
    }

    send_msg(&mut session.io, &Msg::TransferDone).await?;
    let snapshot = progress.snapshot();
    node.update_progress(ctl, snapshot, None);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("localos-send-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn collects_files_and_folders_with_relative_paths() {
        let dir = temp_dir("collect");
        std::fs::write(dir.join("single.txt"), b"1234").unwrap();
        std::fs::create_dir_all(dir.join("album/sub")).unwrap();
        std::fs::write(dir.join("album/a.jpg"), b"aa").unwrap();
        std::fs::write(dir.join("album/sub/b.jpg"), b"bbb").unwrap();

        let files = collect_files(&[dir.join("single.txt"), dir.join("album")]).unwrap();
        let rels: Vec<&str> = files.iter().map(|f| f.rel_path.as_str()).collect();
        assert_eq!(rels, vec!["single.txt", "album/a.jpg", "album/sub/b.jpg"]);
        assert_eq!(files.iter().map(|f| f.size).sum::<u64>(), 9);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_selection_is_an_error() {
        let dir = temp_dir("empty");
        std::fs::create_dir_all(dir.join("empty")).unwrap();
        assert!(collect_files(&[dir.join("empty")]).is_err());
        assert!(collect_files(&[dir.join("does-not-exist")]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_not_followed() {
        let dir = temp_dir("symlink");
        let outside = temp_dir("symlink-outside");
        std::fs::write(outside.join("secret.txt"), b"secret").unwrap();
        std::fs::create_dir_all(dir.join("share")).unwrap();
        std::fs::write(dir.join("share/ok.txt"), b"ok").unwrap();
        std::os::unix::fs::symlink(outside.join("secret.txt"), dir.join("share/link.txt")).unwrap();
        let files = collect_files(&[dir.join("share")]).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].rel_path, "share/ok.txt");
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn transfer_id_is_stable_and_selection_specific() {
        let f = |name: &str, size: u64| LocalFile {
            rel_path: name.into(),
            abs: PathBuf::new(),
            size,
        };
        let a = stable_transfer_id("me", "peer", &[f("a", 1), f("b", 2)]);
        assert_eq!(a, stable_transfer_id("me", "peer", &[f("a", 1), f("b", 2)]));
        assert_ne!(a, stable_transfer_id("me", "peer", &[f("a", 1), f("b", 3)]));
        assert_ne!(
            a,
            stable_transfer_id("me", "other", &[f("a", 1), f("b", 2)])
        );
        assert_eq!(a.len(), 32);
    }
}
