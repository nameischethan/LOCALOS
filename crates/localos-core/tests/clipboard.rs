//! Ghost Clipboard: consent on both sides, delivery, and no echo loops.

mod common;

use std::time::Duration;

use common::*;

async fn enable(t: &TestNode, send: bool, receive: bool) {
    let mut s = t.node.settings();
    s.clipboard_enabled = true;
    s.clipboard_send = send;
    s.clipboard_receive = receive;
    t.node.update_settings(s).unwrap();
}

async fn paired_with_sync() -> (TestNode, TestNode, String, String) {
    let a = spawn_node("laptop-a").await;
    let b = spawn_node("laptop-b").await;
    let b_id = pair(&a, &b).await;
    let a_id = a.node.identity.fingerprint.clone();
    enable(&a, true, true).await;
    enable(&b, true, true).await;
    a.node.db.set_clipboard_sync(&b_id, true).unwrap();
    b.node.db.set_clipboard_sync(&a_id, true).unwrap();
    (a, b, a_id, b_id)
}

async fn wait_for_text(t: &TestNode, expected: &str, max: Duration) -> bool {
    let deadline = tokio::time::Instant::now() + max;
    while tokio::time::Instant::now() < deadline {
        if t.clipboard.get().as_deref() == Some(expected) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

#[tokio::test]
async fn pushed_text_lands_on_the_other_device() {
    let (a, b, _a_id, b_id) = paired_with_sync().await;
    a.node.push_clipboard(&b_id, "hello from A").await.unwrap();
    assert_eq!(b.clipboard.get().as_deref(), Some("hello from A"));
    assert_eq!(b.node.db.list_clipboard_log(10).unwrap().len(), 1);
    assert_eq!(
        a.node.db.list_clipboard_log(10).unwrap()[0].direction,
        "sent"
    );
}

#[tokio::test]
async fn copying_locally_syncs_automatically_without_echo() {
    let (a, b, _a_id, _b_id) = paired_with_sync().await;
    a.clipboard.set("copied on A");
    assert!(
        wait_for_text(&b, "copied on A", Duration::from_secs(8)).await,
        "B should receive the text"
    );

    // B now holds the text, its watcher must NOT send it back (loop prevention).
    // A's clipboard is unchanged and B's log shows exactly one received entry.
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(a.clipboard.get().as_deref(), Some("copied on A"));
    let b_log = b.node.db.list_clipboard_log(20).unwrap();
    assert_eq!(
        b_log.iter().filter(|e| e.direction == "received").count(),
        1
    );
    assert_eq!(
        b_log.iter().filter(|e| e.direction == "sent").count(),
        0,
        "no echo back to A"
    );
}

#[tokio::test]
async fn existing_clipboard_is_not_broadcast_when_sync_is_enabled() {
    let a = spawn_node("laptop-a").await;
    let b = spawn_node("laptop-b").await;
    let b_id = pair(&a, &b).await;
    let a_id = a.node.identity.fingerprint.clone();
    a.clipboard.set("private thing copied before enabling");
    enable(&a, true, true).await;
    enable(&b, true, true).await;
    a.node.db.set_clipboard_sync(&b_id, true).unwrap();
    b.node.db.set_clipboard_sync(&a_id, true).unwrap();

    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert!(
        b.clipboard.get().is_none(),
        "content from before consent must stay private"
    );
}

#[tokio::test]
async fn receiver_can_refuse_clipboard() {
    let (a, b, _a_id, b_id) = paired_with_sync().await;
    enable(&b, true, false).await; // B no longer accepts incoming clipboard
    assert!(a.node.push_clipboard(&b_id, "nope").await.is_err());
    assert!(b.clipboard.get().is_none());
}

#[tokio::test]
async fn per_device_consent_is_required_on_both_sides() {
    let (a, b, a_id, b_id) = paired_with_sync().await;

    // Sender has not enabled sync for this device.
    a.node.db.set_clipboard_sync(&b_id, false).unwrap();
    assert!(a.node.push_clipboard(&b_id, "x").await.is_err());
    a.node.db.set_clipboard_sync(&b_id, true).unwrap();

    // Receiver has not enabled sync for the sender.
    b.node.db.set_clipboard_sync(&a_id, false).unwrap();
    assert!(a.node.push_clipboard(&b_id, "y").await.is_err());
    assert!(b.clipboard.get().is_none());
}

#[tokio::test]
async fn disabled_globally_means_nothing_is_sent() {
    let a = spawn_node("laptop-a").await;
    let b = spawn_node("laptop-b").await;
    let b_id = pair(&a, &b).await;
    // Default settings: clipboard sync is OFF.
    assert!(!a.node.settings().clipboard_enabled);
    assert!(a.node.push_clipboard(&b_id, "x").await.is_err());
}

#[tokio::test]
async fn empty_and_oversized_text_is_rejected() {
    let (a, _b, _a_id, b_id) = paired_with_sync().await;
    assert!(a.node.push_clipboard(&b_id, "").await.is_err());
    assert!(a
        .node
        .push_clipboard(&b_id, &"x".repeat(2 * 1024 * 1024))
        .await
        .is_err());
}

#[tokio::test]
async fn untrusting_a_device_turns_its_sync_off() {
    let (a, _b, _a_id, b_id) = paired_with_sync().await;
    a.node.disconnect_peer(&b_id).await.unwrap();
    let device = a.node.db.get_device(&b_id).unwrap().unwrap();
    assert!(!device.trusted);
    assert!(!device.clipboard_sync);
}
