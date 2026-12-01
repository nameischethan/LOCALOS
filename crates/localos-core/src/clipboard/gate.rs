//! Clipboard de-duplication and loop prevention. Std-only.
//!
//! The rules:
//! * A local change is only forwarded if the text differs from the last text
//!   this device saw (whether copied locally or applied from a peer).
//! * Text applied from a peer is remembered *before* it is written to the OS
//!   clipboard, so the local watcher sees it as "already known" and never
//!   sends it back (no ping-pong between two devices).
//! * A given entry ID is applied at most once.

use std::collections::hash_map::DefaultHasher;
use std::collections::VecDeque;
use std::hash::{Hash, Hasher};

#[derive(Debug, PartialEq, Eq)]
pub enum RemoteDecision {
    Apply,
    Duplicate,
    Empty,
    TooLarge,
}

pub struct ClipboardGate {
    last_hash: Option<u64>,
    seen_ids: VecDeque<String>,
    max_bytes: usize,
}

const SEEN_ID_LIMIT: usize = 64;

pub fn hash_text(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

impl ClipboardGate {
    pub fn new(max_bytes: usize) -> Self {
        ClipboardGate {
            last_hash: None,
            seen_ids: VecDeque::new(),
            max_bytes,
        }
    }

    /// Returns true if `text` is new and should be sent to peers.
    pub fn on_local_change(&mut self, text: &str) -> bool {
        let hash = hash_text(text);
        if self.last_hash == Some(hash) {
            return false;
        }
        // Remember it even if we decline to send, so we do not re-evaluate it every poll.
        self.last_hash = Some(hash);
        !text.is_empty() && text.len() <= self.max_bytes
    }

    pub fn on_remote(&mut self, entry_id: &str, text: &str) -> RemoteDecision {
        if self.seen_ids.iter().any(|id| id == entry_id) {
            return RemoteDecision::Duplicate;
        }
        self.seen_ids.push_back(entry_id.to_string());
        if self.seen_ids.len() > SEEN_ID_LIMIT {
            self.seen_ids.pop_front();
        }
        if text.is_empty() {
            return RemoteDecision::Empty;
        }
        if text.len() > self.max_bytes {
            return RemoteDecision::TooLarge;
        }
        let hash = hash_text(text);
        if self.last_hash == Some(hash) {
            return RemoteDecision::Duplicate;
        }
        self.last_hash = Some(hash);
        RemoteDecision::Apply
    }

    /// After writing to the OS clipboard some platforms normalise the text
    /// (e.g. line endings). Record what we actually read back.
    pub fn note_read_back(&mut self, text: &str) {
        self.last_hash = Some(hash_text(text));
    }

    /// Prime the gate with whatever is on the clipboard at startup, so the
    /// pre-existing content is not broadcast the moment sync is enabled.
    pub fn prime(&mut self, text: &str) {
        self.last_hash = Some(hash_text(text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_text_is_sent_once() {
        let mut gate = ClipboardGate::new(1024);
        assert!(gate.on_local_change("hello"));
        assert!(!gate.on_local_change("hello"));
        assert!(gate.on_local_change("world"));
    }

    #[test]
    fn remote_text_is_not_echoed_back() {
        let mut gate = ClipboardGate::new(1024);
        assert_eq!(gate.on_remote("e1", "from-peer"), RemoteDecision::Apply);
        // The watcher now sees the text we just wrote; it must not be re-sent.
        assert!(!gate.on_local_change("from-peer"));
    }

    #[test]
    fn two_devices_do_not_ping_pong() {
        let mut a = ClipboardGate::new(1024);
        let mut b = ClipboardGate::new(1024);
        assert!(a.on_local_change("copied on A"));
        assert_eq!(b.on_remote("id-1", "copied on A"), RemoteDecision::Apply);
        assert!(!b.on_local_change("copied on A"));
        assert_eq!(
            a.on_remote("id-2", "copied on A"),
            RemoteDecision::Duplicate
        );
    }

    #[test]
    fn duplicate_entry_ids_are_ignored() {
        let mut gate = ClipboardGate::new(1024);
        assert_eq!(gate.on_remote("e1", "one"), RemoteDecision::Apply);
        assert_eq!(gate.on_remote("e1", "two"), RemoteDecision::Duplicate);
    }

    #[test]
    fn rejects_empty_and_oversized() {
        let mut gate = ClipboardGate::new(8);
        assert_eq!(gate.on_remote("e1", ""), RemoteDecision::Empty);
        assert_eq!(gate.on_remote("e2", "123456789"), RemoteDecision::TooLarge);
        assert!(!gate.on_local_change("123456789"));
        assert!(!gate.on_local_change(""));
    }

    #[test]
    fn primed_content_is_not_broadcast() {
        let mut gate = ClipboardGate::new(1024);
        gate.prime("already there");
        assert!(!gate.on_local_change("already there"));
        assert!(gate.on_local_change("new"));
    }

    #[test]
    fn id_history_is_bounded() {
        let mut gate = ClipboardGate::new(1024);
        for i in 0..200 {
            gate.on_remote(&format!("id-{i}"), &format!("text-{i}"));
        }
        assert!(gate.seen_ids.len() <= SEEN_ID_LIMIT);
    }
}
