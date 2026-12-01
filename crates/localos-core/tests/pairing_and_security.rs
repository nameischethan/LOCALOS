//! Connection approval, rejection, identity pinning and untrusted-peer limits.

mod common;

use std::sync::atomic::Ordering;
use std::time::Duration;

use common::*;
use localos_core::client::connect_session;
use localos_core::model::Msg;
use localos_core::net::framing::{recv_msg, send_msg};

#[tokio::test]
async fn pairing_requires_approval_and_trusts_both_sides() {
    let a = spawn_node("alice").await;
    let b = spawn_node("bob").await;

    let b_id = pair(&a, &b).await;
    assert_eq!(b_id, b.node.identity.fingerprint);

    assert!(a.node.db.is_trusted(&b.node.identity.fingerprint).unwrap());
    assert!(b.node.db.is_trusted(&a.node.identity.fingerprint).unwrap());
    assert_eq!(
        b.sink.events_named("pair-request").len(),
        1,
        "bob was asked"
    );

    // Both devices must show the same verification code.
    let code_on_b = b.sink.events_named("pair-request")[0]["code"]
        .as_str()
        .unwrap()
        .to_string();
    let code_on_a = a.sink.events_named("pair-waiting")[0]["code"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(code_on_a, code_on_b);

    let views = a.node.peer_views().unwrap();
    let bob = views.iter().find(|p| p.id == b_id).expect("bob listed");
    assert_eq!(bob.status, "connected");
    assert_eq!(bob.name, "bob");
}

#[tokio::test]
async fn rejected_connection_stays_untrusted() {
    let a = spawn_node("alice").await;
    let b = spawn_node("bob").await;
    b.sink.accept_pairs.store(false, Ordering::SeqCst);

    let result = a.node.connect_manual("127.0.0.1", b.node.port()).await;
    assert!(result.is_err(), "declined pairing must fail");
    assert!(!a.node.db.is_trusted(&b.node.identity.fingerprint).unwrap());
    assert!(!b.node.db.is_trusted(&a.node.identity.fingerprint).unwrap());
}

#[tokio::test]
async fn untrusted_peer_cannot_send_privileged_requests() {
    let a = spawn_node("alice").await;
    let b = spawn_node("bob").await;
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], b.node.port()));

    // Alice connects at the TLS level but is never approved.
    let mut session = connect_session(&a.node, &[addr], None).await.unwrap();
    assert!(!session.peer_trusts_us);

    for request in [
        Msg::ListShares,
        Msg::ClipboardPush {
            entry_id: "x".into(),
            text: "evil".into(),
        },
        Msg::TransferOffer {
            transfer_id: "t1".into(),
            files: vec![],
            total_bytes: 0,
        },
    ] {
        let mut s = connect_session(&a.node, &[addr], None).await.unwrap();
        send_msg(&mut s.io, &request).await.unwrap();
        match recv_msg(&mut s.io, Duration::from_secs(3)).await {
            Ok(Msg::Error { .. }) | Err(_) => {}
            Ok(other) => panic!("untrusted request was answered with {other:?}"),
        }
    }
    drop(session.io);
    assert!(b.clipboard.get().is_none(), "clipboard must be untouched");
    assert!(
        b.sink.events_named("transfer-request").is_empty(),
        "no prompt for untrusted devices"
    );
}

#[tokio::test]
async fn pinned_identity_blocks_impersonation() {
    let a = spawn_node("alice").await;
    let b = spawn_node("bob").await;
    let mallory = spawn_node("mallory").await;
    let b_id = pair(&a, &b).await;

    // Mallory answers at the address Alice expects Bob to be at.
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], mallory.node.port()));
    let result = connect_session(&a.node, &[addr], Some(&b_id)).await;
    assert!(result.is_err(), "certificate mismatch must be refused");
}

#[tokio::test]
async fn disconnect_revokes_trust_on_both_sides() {
    let a = spawn_node("alice").await;
    let b = spawn_node("bob").await;
    let b_id = pair(&a, &b).await;

    a.node.disconnect_peer(&b_id).await.unwrap();
    assert!(!a.node.db.is_trusted(&b.node.identity.fingerprint).unwrap());
    assert!(
        !b.node.db.is_trusted(&a.node.identity.fingerprint).unwrap(),
        "bob is told to unpair"
    );

    let dir = temp_dir("after-unpair");
    write_file(&dir.join("x.txt"), b"hello");
    assert!(a
        .node
        .send_files(&b_id, vec![dir.join("x.txt")])
        .await
        .is_err());
}

#[tokio::test]
async fn manual_connect_validates_input() {
    let a = spawn_node("alice").await;
    assert!(a.node.connect_manual("not-an-ip", 47600).await.is_err());
    assert!(a.node.connect_manual("127.0.0.1", 0).await.is_err());
    // Nothing is listening here: must fail cleanly rather than hang or panic.
    assert!(a.node.connect_manual("127.0.0.1", 1).await.is_err());
}

#[tokio::test]
async fn pairing_prompts_are_rate_limited_per_source() {
    let a = spawn_node("spammer").await;
    let b = spawn_node("victim").await;
    b.sink.accept_pairs.store(false, Ordering::SeqCst);

    let mut messages = Vec::new();
    for _ in 0..5 {
        let err = a
            .node
            .connect_manual("127.0.0.1", b.node.port())
            .await
            .unwrap_err();
        messages.push(err.to_string());
    }
    // Only the first few attempts ever reach the user.
    assert_eq!(
        b.sink.events_named("pair-request").len(),
        localos_core::node::PAIR_PROMPTS_PER_MINUTE
    );
    assert!(
        messages.last().unwrap().contains("Too many"),
        "got: {}",
        messages.last().unwrap()
    );
}

#[tokio::test]
async fn connecting_to_yourself_is_refused() {
    let a = spawn_node("alice").await;
    assert!(a
        .node
        .connect_manual("127.0.0.1", a.node.port())
        .await
        .is_err());
}
