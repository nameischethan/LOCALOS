//! End-to-end file transfer over real TLS connections on loopback.

mod common;

use std::sync::atomic::Ordering;
use std::time::Duration;

use common::*;
use localos_core::client::connect_session;
use localos_core::model::{FileEntry, Msg};
use localos_core::net::framing::{recv_msg, send_data, send_msg};

const WAIT: Duration = Duration::from_secs(60);

async fn paired() -> (TestNode, TestNode, String) {
    let a = spawn_node("sender").await;
    let b = spawn_node("receiver").await;
    let id = pair(&a, &b).await;
    (a, b, id)
}

#[tokio::test]
async fn single_file_arrives_intact() {
    let (a, b, b_id) = paired().await;
    let src = temp_dir("single-src");
    let data = pattern_bytes(3 * 1024 * 1024 + 123, 1); // not a multiple of the chunk size
    write_file(&src.join("report.bin"), &data);

    let id = a
        .node
        .send_files(&b_id, vec![src.join("report.bin")])
        .await
        .unwrap();
    let sent = wait_for_terminal(&a.node, &id, WAIT).await;
    let received = wait_for_terminal(&b.node, &id, WAIT).await;

    assert_eq!(sent.status, "completed", "{:?}", sent.error);
    assert_eq!(received.status, "completed", "{:?}", received.error);
    assert_eq!(
        hash_file(&b.download_dir().join("report.bin")),
        blake3::hash(&data).to_hex().to_string()
    );
    assert_eq!(sent.transferred_bytes, data.len() as u64);
}

#[tokio::test]
async fn multiple_files_and_folders_keep_structure() {
    let (a, b, b_id) = paired().await;
    let src = temp_dir("multi-src");
    write_file(&src.join("one.txt"), b"first");
    write_file(&src.join("album/a.jpg"), &pattern_bytes(5000, 2));
    write_file(&src.join("album/inner/b.jpg"), &pattern_bytes(70_000, 3));
    write_file(&src.join("album/empty.txt"), b"x");

    let id = a
        .node
        .send_files(&b_id, vec![src.join("one.txt"), src.join("album")])
        .await
        .unwrap();
    assert_eq!(
        wait_for_terminal(&a.node, &id, WAIT).await.status,
        "completed"
    );
    assert_eq!(
        wait_for_terminal(&b.node, &id, WAIT).await.status,
        "completed"
    );

    let out = b.download_dir();
    assert_eq!(std::fs::read(out.join("one.txt")).unwrap(), b"first");
    assert_eq!(
        hash_file(&out.join("album/a.jpg")),
        hash_file(&src.join("album/a.jpg"))
    );
    assert_eq!(
        hash_file(&out.join("album/inner/b.jpg")),
        hash_file(&src.join("album/inner/b.jpg"))
    );
    assert!(out.join("album/empty.txt").exists());
}

#[tokio::test]
async fn large_file_transfer() {
    let (a, b, b_id) = paired().await;
    let src = temp_dir("large-src");
    let data = pattern_bytes(96 * 1024 * 1024, 7);
    write_file(&src.join("big.iso"), &data);

    let id = a
        .node
        .send_files(&b_id, vec![src.join("big.iso")])
        .await
        .unwrap();
    let sent = wait_for_terminal(&a.node, &id, Duration::from_secs(300)).await;
    let received = wait_for_terminal(&b.node, &id, Duration::from_secs(300)).await;
    assert_eq!(sent.status, "completed", "{:?}", sent.error);
    assert_eq!(received.status, "completed", "{:?}", received.error);
    assert_eq!(
        hash_file(&b.download_dir().join("big.iso")),
        blake3::hash(&data).to_hex().to_string()
    );
    // No leftover partial data after success.
    let partial = b.download_dir().join(".localos-partial");
    let leftovers = if partial.exists() {
        std::fs::read_dir(&partial).unwrap().count()
    } else {
        0
    };
    assert_eq!(
        leftovers, 0,
        "staging area must be empty after a completed transfer"
    );
}

#[tokio::test]
async fn existing_files_are_never_overwritten() {
    let (a, b, b_id) = paired().await;
    let src = temp_dir("collide-src");
    write_file(&src.join("note.txt"), b"new content");
    write_file(&b.download_dir().join("note.txt"), b"precious original");

    let id = a
        .node
        .send_files(&b_id, vec![src.join("note.txt")])
        .await
        .unwrap();
    assert_eq!(
        wait_for_terminal(&b.node, &id, WAIT).await.status,
        "completed"
    );
    assert_eq!(
        std::fs::read(b.download_dir().join("note.txt")).unwrap(),
        b"precious original"
    );
    assert_eq!(
        std::fs::read(b.download_dir().join("note (1).txt")).unwrap(),
        b"new content"
    );
}

#[tokio::test]
async fn receiver_can_decline() {
    let (a, b, b_id) = paired().await;
    b.sink.accept_transfers.store(false, Ordering::SeqCst);
    let src = temp_dir("decline-src");
    write_file(&src.join("secret.txt"), b"nope");

    let id = a
        .node
        .send_files(&b_id, vec![src.join("secret.txt")])
        .await
        .unwrap();
    let sent = wait_for_terminal(&a.node, &id, WAIT).await;
    assert_eq!(sent.status, "rejected");
    assert_eq!(
        wait_for_terminal(&b.node, &id, WAIT).await.status,
        "rejected"
    );
    assert!(!b.download_dir().join("secret.txt").exists());
}

#[tokio::test]
async fn sender_can_cancel_midway() {
    let a = spawn_node_with("slow-sender", 25).await; // ~25 ms per MiB chunk
    let b = spawn_node("receiver").await;
    let b_id = pair(&a, &b).await;
    let src = temp_dir("cancel-src");
    write_file(&src.join("long.bin"), &pattern_bytes(80 * 1024 * 1024, 9));

    let id = a
        .node
        .send_files(&b_id, vec![src.join("long.bin")])
        .await
        .unwrap();
    // Wait until bytes are actually flowing, then cancel.
    let started = tokio::time::Instant::now();
    loop {
        let active = a.node.active_transfers();
        if active.iter().any(|t| t.id == id && t.transferred_bytes > 0) {
            break;
        }
        assert!(started.elapsed() < WAIT, "transfer never started");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(a.node.cancel_transfer(&id));

    assert_eq!(
        wait_for_terminal(&a.node, &id, WAIT).await.status,
        "cancelled"
    );
    let on_b = wait_for_terminal(&b.node, &id, WAIT).await;
    assert!(
        matches!(on_b.status.as_str(), "cancelled" | "failed"),
        "receiver saw {}",
        on_b.status
    );
    assert!(
        !b.download_dir().join("long.bin").exists(),
        "a cancelled transfer must not leave a final file"
    );
}

/// Send `file` once to learn the deterministic transfer ID, then clean up so
/// the next attempt starts from an empty receiver.
async fn learn_transfer_id(
    a: &TestNode,
    b: &TestNode,
    b_id: &str,
    file: &std::path::Path,
) -> String {
    let id = a
        .node
        .send_files(b_id, vec![file.to_path_buf()])
        .await
        .unwrap();
    assert_eq!(
        wait_for_terminal(&b.node, &id, WAIT).await.status,
        "completed"
    );
    std::fs::remove_file(b.download_dir().join(file.file_name().unwrap())).unwrap();
    a.node.clear_history().unwrap();
    b.node.clear_history().unwrap();
    b.sink.events.lock().unwrap().clear();
    id
}

fn seed_partial(b: &TestNode, a: &TestNode, id: &str, bytes: &[u8]) {
    let fp_prefix: String = a.node.identity.fingerprint.chars().take(16).collect();
    let dir = b
        .download_dir()
        .join(".localos-partial")
        .join(format!("{fp_prefix}-{id}"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("0.part"), bytes).unwrap();
}

#[tokio::test]
async fn interrupted_transfer_resumes_from_partial_data() {
    let (a, b, b_id) = paired().await;
    let src = temp_dir("resume-src");
    let data = pattern_bytes(10 * 1024 * 1024, 11);
    let file = src.join("resume.bin");
    write_file(&file, &data);
    let id = learn_transfer_id(&a, &b, &b_id, &file).await;

    // An earlier attempt "died" after 4 MiB, leaving a correct partial file.
    let have = 4 * 1024 * 1024;
    seed_partial(&b, &a, &id, &data[..have]);

    let id2 = a.node.send_files(&b_id, vec![file.clone()]).await.unwrap();
    assert_eq!(id2, id, "same selection must produce the same transfer ID");
    let result = wait_for_terminal(&b.node, &id2, WAIT).await;
    assert_eq!(result.status, "completed", "{:?}", result.error);
    assert_eq!(
        hash_file(&b.download_dir().join("resume.bin")),
        blake3::hash(&data).to_hex().to_string()
    );

    // The receiver really started from the existing offset instead of byte 0.
    let resumed_from_offset = b.sink.events_named("transfer-update").iter().any(|e| {
        e["id"] == id2.as_str() && e["status"] == "active" && e["transferredBytes"] == have as u64
    });
    assert!(
        resumed_from_offset,
        "receiver should report starting at {have} bytes"
    );
}

#[tokio::test]
async fn corrupt_partial_file_is_caught_then_retry_succeeds() {
    let (a, b, b_id) = paired().await;
    let src = temp_dir("badpart-src");
    let data = pattern_bytes(6 * 1024 * 1024, 13);
    let file = src.join("data.bin");
    write_file(&file, &data);
    let id = learn_transfer_id(&a, &b, &b_id, &file).await;

    // A partial file whose content does NOT match the source (e.g. the file changed).
    seed_partial(&b, &a, &id, &pattern_bytes(2 * 1024 * 1024, 99));

    let first = a.node.send_files(&b_id, vec![file.clone()]).await.unwrap();
    let t = wait_for_terminal(&b.node, &first, WAIT).await;
    assert_eq!(
        t.status, "failed",
        "a bad prefix must fail the integrity check"
    );
    assert!(
        !b.download_dir().join("data.bin").exists(),
        "corrupt data must never be saved as the final file"
    );

    // The bad partial was discarded, so a retry starts clean and succeeds.
    a.node.clear_history().unwrap();
    b.node.clear_history().unwrap();
    let second = a.node.send_files(&b_id, vec![file]).await.unwrap();
    assert_eq!(
        wait_for_terminal(&b.node, &second, WAIT).await.status,
        "completed"
    );
    assert_eq!(
        hash_file(&b.download_dir().join("data.bin")),
        blake3::hash(&data).to_hex().to_string()
    );
}

#[tokio::test]
async fn corrupted_data_is_detected_and_not_saved() {
    let (a, b, b_id) = paired().await;
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], b.node.port()));

    // Speak the protocol by hand and lie about the hash.
    let mut s = connect_session(&a.node, &[addr], Some(&b_id))
        .await
        .unwrap();
    let payload = b"the real bytes".to_vec();
    send_msg(
        &mut s.io,
        &Msg::TransferOffer {
            transfer_id: "corrupt-1".into(),
            files: vec![FileEntry {
                rel_path: "x.txt".into(),
                size: payload.len() as u64,
            }],
            total_bytes: payload.len() as u64,
        },
    )
    .await
    .unwrap();
    assert!(matches!(
        recv_msg(&mut s.io, WAIT).await.unwrap(),
        Msg::TransferAccept { .. }
    ));
    send_msg(&mut s.io, &Msg::FileStart { index: 0 })
        .await
        .unwrap();
    send_data(&mut s.io, &payload).await.unwrap();
    send_msg(
        &mut s.io,
        &Msg::FileEnd {
            index: 0,
            blake3: "0".repeat(64),
        },
    )
    .await
    .unwrap();

    match recv_msg(&mut s.io, WAIT).await.unwrap() {
        Msg::FileResult { ok, .. } => assert!(!ok, "bad hash must be reported"),
        other => panic!("unexpected {other:?}"),
    }
    let t = wait_for_terminal(&b.node, "corrupt-1", WAIT).await;
    assert_eq!(t.status, "failed");
    assert!(
        !b.download_dir().join("x.txt").exists(),
        "corrupt file must not be saved"
    );
}

#[tokio::test]
async fn malicious_paths_in_an_offer_are_rejected() {
    let (a, b, b_id) = paired().await;
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], b.node.port()));

    for (i, bad) in [
        "../escape.txt",
        "/etc/passwd",
        "a/../../b.txt",
        "C:/Windows/x.txt",
        "ok/../../../x",
    ]
    .iter()
    .enumerate()
    {
        let mut s = connect_session(&a.node, &[addr], Some(&b_id))
            .await
            .unwrap();
        send_msg(
            &mut s.io,
            &Msg::TransferOffer {
                transfer_id: format!("evil-{i}"),
                files: vec![FileEntry {
                    rel_path: bad.to_string(),
                    size: 1,
                }],
                total_bytes: 1,
            },
        )
        .await
        .unwrap();
        match recv_msg(&mut s.io, WAIT).await.unwrap() {
            Msg::TransferReject { .. } => {}
            other => panic!("path {bad:?} was not rejected: {other:?}"),
        }
    }
    assert!(
        b.sink.events_named("transfer-request").is_empty(),
        "the user is never prompted for unsafe offers"
    );
    let parent = b.download_dir().parent().unwrap().to_path_buf();
    assert!(!parent.join("escape.txt").exists());
}

#[tokio::test]
async fn announced_sizes_must_add_up() {
    let (a, b, b_id) = paired().await;
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], b.node.port()));
    let mut s = connect_session(&a.node, &[addr], Some(&b_id))
        .await
        .unwrap();
    send_msg(
        &mut s.io,
        &Msg::TransferOffer {
            transfer_id: "lie-1".into(),
            files: vec![FileEntry {
                rel_path: "a.txt".into(),
                size: 10,
            }],
            total_bytes: 999,
        },
    )
    .await
    .unwrap();
    assert!(matches!(
        recv_msg(&mut s.io, WAIT).await.unwrap(),
        Msg::TransferReject { .. }
    ));
}

#[tokio::test]
async fn sending_to_unconnected_device_is_refused() {
    let a = spawn_node("alice").await;
    let src = temp_dir("noconn-src");
    write_file(&src.join("a.txt"), b"hi");
    assert!(a
        .node
        .send_files("f".repeat(64).as_str(), vec![src.join("a.txt")])
        .await
        .is_err());
}

#[tokio::test]
async fn sending_nothing_or_missing_files_is_an_error() {
    let (a, _b, b_id) = paired().await;
    let src = temp_dir("nothing-src");
    std::fs::create_dir_all(src.join("empty-dir")).unwrap();
    assert!(a
        .node
        .send_files(&b_id, vec![src.join("empty-dir")])
        .await
        .is_err());
    assert!(a
        .node
        .send_files(&b_id, vec![src.join("missing.txt")])
        .await
        .is_err());
}

#[tokio::test]
async fn unreachable_peer_marks_transfer_failed_not_hung() {
    let (a, b, b_id) = paired().await;
    let src = temp_dir("offline-src");
    write_file(&src.join("a.txt"), b"hi");
    // Bob goes away entirely (listener dropped when the node is dropped).
    let TestNode { node, .. } = b;
    drop(node);
    tokio::time::sleep(Duration::from_millis(300)).await;

    let id = a
        .node
        .send_files(&b_id, vec![src.join("a.txt")])
        .await
        .unwrap();
    let t = wait_for_terminal(&a.node, &id, Duration::from_secs(40)).await;
    assert_eq!(t.status, "failed");
    assert!(t.error.is_some(), "the failure reason is recorded");
}
