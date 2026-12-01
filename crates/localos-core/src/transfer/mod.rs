//! File transfer: chunked, hashed, resumable, cancellable.
//!
//! Flow (one TLS connection per transfer):
//! ```text
//! sender                          receiver
//!   Hello/HelloAck  <------------>
//!   TransferOffer  ------------->   (validates paths, asks the user)
//!                  <-------------   TransferAccept{offsets} | TransferReject
//!   for each file:
//!     FileStart    ------------->
//!     data frames  ------------->   (1 MiB each, appended to a .part file)
//!     FileEnd{blake3} ---------->   (receiver verifies size + BLAKE3)
//!                  <-------------   FileResult{ok}
//!   TransferDone   ------------->
//! ```
//! Resume: the transfer ID is derived from the file list, so retrying the same
//! selection finds the receiver's `.part` files; the receiver reports how many
//! bytes it already has (`offsets`) and the sender skips them (while still
//! hashing them, so the final BLAKE3 covers the whole file).

pub mod progress;
pub mod receive;
pub mod send;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use serde_json::json;
use tokio::sync::Notify;

use crate::error::{CoreError, Result};
use crate::model::{now_secs, TransferView};
use crate::node::Node;
use progress::Snapshot;

pub struct TransferCtl {
    pub id: String,
    cancelled: AtomicBool,
    notify: Notify,
    pub(crate) view: Mutex<TransferView>,
}

impl TransferCtl {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.notify.notify_one();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// Resolves once the transfer has been cancelled.
    pub async fn cancelled(&self) {
        loop {
            if self.is_cancelled() {
                return;
            }
            self.notify.notified().await;
        }
    }

    pub(crate) fn snapshot(&self) -> TransferView {
        self.view.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
}

impl Node {
    pub(crate) fn register_transfer(&self, view: TransferView) -> Result<Arc<TransferCtl>> {
        let mut map = self.transfers.lock().unwrap_or_else(|p| p.into_inner());
        if map.contains_key(&view.id) {
            return Err(CoreError::Invalid(
                "this transfer is already in progress".into(),
            ));
        }
        let ctl = Arc::new(TransferCtl {
            id: view.id.clone(),
            cancelled: AtomicBool::new(false),
            notify: Notify::new(),
            view: Mutex::new(view),
        });
        map.insert(ctl.id.clone(), ctl.clone());
        drop(map);
        self.publish_transfer(&ctl);
        Ok(ctl)
    }

    pub(crate) fn publish_transfer(&self, ctl: &TransferCtl) {
        let view = ctl.snapshot();
        self.emit(
            "transfer-update",
            serde_json::to_value(view).unwrap_or_default(),
        );
    }

    pub(crate) fn mark_active(&self, ctl: &TransferCtl, already_done: u64) {
        {
            let mut v = ctl.view.lock().unwrap_or_else(|p| p.into_inner());
            v.status = "active".into();
            v.transferred_bytes = already_done;
        }
        self.publish_transfer(ctl);
    }

    pub(crate) fn update_progress(
        &self,
        ctl: &TransferCtl,
        snap: Snapshot,
        current_file: Option<&str>,
    ) {
        {
            let mut v = ctl.view.lock().unwrap_or_else(|p| p.into_inner());
            v.transferred_bytes = snap.done;
            v.speed_bps = snap.speed_bps;
            v.eta_secs = snap.eta_secs;
            if let Some(name) = current_file {
                v.current_file = Some(name.to_string());
            }
        }
        self.publish_transfer(ctl);
    }

    /// Final state: persists to history, removes from the active set, notifies the UI.
    pub(crate) fn finish_transfer(
        &self,
        ctl: &Arc<TransferCtl>,
        status: &str,
        error: Option<String>,
    ) {
        let view = {
            let mut v = ctl.view.lock().unwrap_or_else(|p| p.into_inner());
            v.status = status.to_string();
            v.error = error;
            v.speed_bps = 0.0;
            v.eta_secs = None;
            v.current_file = None;
            v.finished_at = Some(now_secs());
            if status == "completed" {
                v.transferred_bytes = v.total_bytes;
            }
            v.clone()
        };
        if let Err(e) = self.db.save_transfer(&view) {
            log::error!("could not save transfer history: {e}");
        }
        self.transfers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&ctl.id);
        self.emit(
            "transfer-update",
            serde_json::to_value(&view).unwrap_or_default(),
        );
        self.emit("history-changed", json!({}));
    }

    pub fn cancel_transfer(&self, id: &str) -> bool {
        let ctl = self
            .transfers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(id)
            .cloned();
        match ctl {
            Some(ctl) => {
                ctl.cancel();
                true
            }
            None => false,
        }
    }

    pub fn active_transfers(&self) -> Vec<TransferView> {
        let mut list: Vec<TransferView> = self
            .transfers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .values()
            .map(|c| c.snapshot())
            .collect();
        list.sort_by_key(|t| t.started_at);
        list
    }

    pub fn transfer_history(&self, limit: usize) -> Result<Vec<TransferView>> {
        self.db.list_transfers(limit)
    }

    pub fn clear_history(&self) -> Result<()> {
        self.db.clear_transfers()?;
        self.emit("history-changed", json!({}));
        Ok(())
    }
}

/// "report.pdf", "report.pdf and 3 more", "Photos (12 files)".
pub fn summary_name(rel_paths: &[String]) -> String {
    match rel_paths {
        [] => "(nothing)".to_string(),
        [only] => only.rsplit('/').next().unwrap_or(only).to_string(),
        many => {
            let first_dirs: Vec<&str> = many
                .iter()
                .map(|p| p.split('/').next().unwrap_or(""))
                .collect();
            let shared_top = first_dirs.iter().all(|d| *d == first_dirs[0])
                && many.iter().all(|p| p.contains('/'));
            if shared_top {
                format!("{} ({} files)", first_dirs[0], many.len())
            } else {
                let first = many[0].rsplit('/').next().unwrap_or(&many[0]);
                format!("{} and {} more", first, many.len() - 1)
            }
        }
    }
}

// ------------------------------------------------------------ UI helper

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PathInfo {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub file_count: u64,
}

/// Describe selected paths (name, total size, number of files) for the UI.
pub fn describe_paths(paths: &[String]) -> Vec<PathInfo> {
    paths
        .iter()
        .filter_map(|p| {
            let path = Path::new(p);
            let meta = std::fs::symlink_metadata(path).ok()?;
            if meta.file_type().is_symlink() {
                return None;
            }
            let name = path.file_name()?.to_string_lossy().into_owned();
            if meta.is_dir() {
                let (size, count) = dir_totals(path, 0);
                Some(PathInfo {
                    path: p.clone(),
                    name,
                    is_dir: true,
                    size,
                    file_count: count,
                })
            } else {
                Some(PathInfo {
                    path: p.clone(),
                    name,
                    is_dir: false,
                    size: meta.len(),
                    file_count: 1,
                })
            }
        })
        .collect()
}

fn dir_totals(dir: &Path, depth: usize) -> (u64, u64) {
    if depth > 64 {
        return (0, 0);
    }
    let mut size = 0;
    let mut count = 0;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                let (s, c) = dir_totals(&entry.path(), depth + 1);
                size += s;
                count += c;
            } else if ft.is_file() {
                size += entry.metadata().map(|m| m.len()).unwrap_or(0);
                count += 1;
            }
        }
    }
    (size, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_names() {
        assert_eq!(summary_name(&["a/b/report.pdf".into()]), "report.pdf");
        assert_eq!(
            summary_name(&["x.txt".into(), "y.txt".into(), "z.txt".into()]),
            "x.txt and 2 more"
        );
        assert_eq!(
            summary_name(&["Photos/1.jpg".into(), "Photos/sub/2.jpg".into()]),
            "Photos (2 files)"
        );
    }
}
