//! Shared resources: nothing is exposed until the owner grants a specific
//! device access, and access can never escape the shared folder.

mod common;

use std::time::Duration;

use common::*;
use localos_core::shares::{browse_remote, download_remote, list_remote_shares};

const WAIT: Duration = Duration::from_secs(30);

struct Setup {
    owner: TestNode,
    viewer: TestNode,
    owner_id: String,
    viewer_id: String,
    share_id: String,
    folder: std::path::PathBuf,
}

async fn setup() -> Setup {
    let owner = spawn_node("owner").await;
    let viewer = spawn_node("viewer").await;
    pair(&owner, &viewer).await;
    let owner_id = owner.node.identity.fingerprint.clone();
    let viewer_id = viewer.node.identity.fingerprint.clone();

    let folder = temp_dir("shared-folder");
    write_file(&folder.join("readme.txt"), b"public readme");
    write_file(&folder.join("docs/guide.txt"), b"the guide");
    write_file(
        &folder.join("docs/deep/notes.bin"),
        &pattern_bytes(300_000, 5),
    );
    let share = owner.node.add_share(folder.to_str().unwrap()).unwrap();
    Setup {
        owner,
        viewer,
        owner_id,
        viewer_id,
        share_id: share.id,
        folder,
    }
}

#[tokio::test]
async fn nothing_is_visible_until_access_is_granted() {
    let s = setup().await;
    assert!(
        s.owner.node.list_shares().unwrap()[0]
            .allowed_peers
            .is_empty(),
        "new shares grant nobody"
    );
    assert!(list_remote_shares(&s.viewer.node, &s.owner_id)
        .await
        .unwrap()
        .is_empty());
    assert!(browse_remote(&s.viewer.node, &s.owner_id, &s.share_id, "")
        .await
        .is_err());

    s.owner
        .node
        .set_share_peers(&s.share_id, vec![s.viewer_id.clone()])
        .unwrap();
    let shares = list_remote_shares(&s.viewer.node, &s.owner_id)
        .await
        .unwrap();
    assert_eq!(shares.len(), 1);
    assert!(shares[0].is_dir);
}

#[tokio::test]
async fn browsing_lists_only_the_shared_folder() {
    let s = setup().await;
    s.owner
        .node
        .set_share_peers(&s.share_id, vec![s.viewer_id.clone()])
        .unwrap();

    let root = browse_remote(&s.viewer.node, &s.owner_id, &s.share_id, "")
        .await
        .unwrap();
    let names: Vec<&str> = root.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["docs", "readme.txt"],
        "folders first, then files"
    );
    let docs = browse_remote(&s.viewer.node, &s.owner_id, &s.share_id, "docs")
        .await
        .unwrap();
    assert!(docs.iter().any(|e| e.name == "deep" && e.is_dir));
    assert!(docs.iter().any(|e| e.name == "guide.txt" && e.size == 9));
}

#[tokio::test]
async fn path_traversal_is_denied() {
    let s = setup().await;
    s.owner
        .node
        .set_share_peers(&s.share_id, vec![s.viewer_id.clone()])
        .unwrap();
    for bad in [
        "..",
        "../",
        "docs/../..",
        "/etc",
        "docs/../../..",
        "a\\b",
        "C:/x",
    ] {
        assert!(
            browse_remote(&s.viewer.node, &s.owner_id, &s.share_id, bad)
                .await
                .is_err(),
            "browse of {bad:?} must fail"
        );
    }
    assert!(s.folder.exists());
}

#[tokio::test]
async fn unknown_share_ids_are_denied() {
    let s = setup().await;
    s.owner
        .node
        .set_share_peers(&s.share_id, vec![s.viewer_id.clone()])
        .unwrap();
    assert!(
        browse_remote(&s.viewer.node, &s.owner_id, "not-a-real-share", "")
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_second_share_is_invisible_without_its_own_grant() {
    let s = setup().await;
    s.owner
        .node
        .set_share_peers(&s.share_id, vec![s.viewer_id.clone()])
        .unwrap();
    let other = temp_dir("other-share");
    write_file(&other.join("private.txt"), b"private");
    let other_share = s.owner.node.add_share(other.to_str().unwrap()).unwrap();

    let visible = list_remote_shares(&s.viewer.node, &s.owner_id)
        .await
        .unwrap();
    assert_eq!(visible.len(), 1);
    assert!(
        browse_remote(&s.viewer.node, &s.owner_id, &other_share.id, "")
            .await
            .is_err()
    );
}

#[tokio::test]
async fn download_arrives_intact() {
    let s = setup().await;
    s.owner
        .node
        .set_share_peers(&s.share_id, vec![s.viewer_id.clone()])
        .unwrap();

    let id = download_remote(
        &s.viewer.node,
        &s.owner_id,
        &s.share_id,
        "docs/deep/notes.bin",
    )
    .await
    .unwrap();
    let t = wait_for_terminal(&s.viewer.node, &id, WAIT).await;
    assert_eq!(t.status, "completed", "{:?}", t.error);
    let saved = s.viewer.download_dir().join("owner").join("notes.bin");
    assert_eq!(
        hash_file(&saved),
        hash_file(&s.folder.join("docs/deep/notes.bin"))
    );
    // The owner also sees an upload entry in its history.
    let up = s.owner.node.transfer_history(10).unwrap();
    assert!(up
        .iter()
        .any(|t| t.direction == "upload" && t.status == "completed"));
}

#[tokio::test]
async fn single_file_share_can_be_downloaded() {
    let owner = spawn_node("owner").await;
    let viewer = spawn_node("viewer").await;
    pair(&owner, &viewer).await;
    let dir = temp_dir("single-share");
    write_file(&dir.join("thesis.txt"), b"chapter one");
    let share = owner
        .node
        .add_share(dir.join("thesis.txt").to_str().unwrap())
        .unwrap();
    assert!(!share.is_dir);
    owner
        .node
        .set_share_peers(&share.id, vec![viewer.node.identity.fingerprint.clone()])
        .unwrap();

    let owner_id = owner.node.identity.fingerprint.clone();
    let id = download_remote(&viewer.node, &owner_id, &share.id, "")
        .await
        .unwrap();
    assert_eq!(
        wait_for_terminal(&viewer.node, &id, WAIT).await.status,
        "completed"
    );
    assert_eq!(
        std::fs::read(viewer.download_dir().join("owner").join("thesis.txt")).unwrap(),
        b"chapter one"
    );
}

#[tokio::test]
async fn revoking_access_takes_effect_immediately() {
    let s = setup().await;
    s.owner
        .node
        .set_share_peers(&s.share_id, vec![s.viewer_id.clone()])
        .unwrap();
    assert!(browse_remote(&s.viewer.node, &s.owner_id, &s.share_id, "")
        .await
        .is_ok());

    s.owner.node.set_share_peers(&s.share_id, vec![]).unwrap();
    assert!(browse_remote(&s.viewer.node, &s.owner_id, &s.share_id, "")
        .await
        .is_err());
    let id = download_remote(&s.viewer.node, &s.owner_id, &s.share_id, "readme.txt")
        .await
        .unwrap();
    assert_ne!(
        wait_for_terminal(&s.viewer.node, &id, WAIT).await.status,
        "completed"
    );
}

#[tokio::test]
async fn stop_sharing_removes_the_resource() {
    let s = setup().await;
    s.owner
        .node
        .set_share_peers(&s.share_id, vec![s.viewer_id.clone()])
        .unwrap();
    s.owner.node.remove_share(&s.share_id).unwrap();
    assert!(list_remote_shares(&s.viewer.node, &s.owner_id)
        .await
        .unwrap()
        .is_empty());
    assert!(browse_remote(&s.viewer.node, &s.owner_id, &s.share_id, "")
        .await
        .is_err());
    assert!(
        s.folder.join("readme.txt").exists(),
        "stopping a share never touches the files"
    );
}

#[tokio::test]
async fn disconnecting_a_device_revokes_its_share_access() {
    let s = setup().await;
    s.owner
        .node
        .set_share_peers(&s.share_id, vec![s.viewer_id.clone()])
        .unwrap();
    s.owner.node.disconnect_peer(&s.viewer_id).await.unwrap();
    assert!(s.owner.node.list_shares().unwrap()[0]
        .allowed_peers
        .is_empty());
    assert!(browse_remote(&s.viewer.node, &s.owner_id, &s.share_id, "")
        .await
        .is_err());
}

#[tokio::test]
async fn only_trusted_devices_can_be_granted_access() {
    let s = setup().await;
    s.owner
        .node
        .set_share_peers(&s.share_id, vec!["f".repeat(64), s.viewer_id.clone()])
        .unwrap();
    assert_eq!(
        s.owner.node.list_shares().unwrap()[0].allowed_peers,
        vec![s.viewer_id.clone()]
    );
}

#[cfg(unix)]
#[tokio::test]
async fn symlinks_cannot_escape_the_share() {
    let s = setup().await;
    s.owner
        .node
        .set_share_peers(&s.share_id, vec![s.viewer_id.clone()])
        .unwrap();
    let outside = temp_dir("outside-secrets");
    write_file(&outside.join("secret.txt"), b"TOP SECRET");
    std::os::unix::fs::symlink(outside.join("secret.txt"), s.folder.join("link.txt")).unwrap();
    std::os::unix::fs::symlink(&outside, s.folder.join("linkdir")).unwrap();

    let root = browse_remote(&s.viewer.node, &s.owner_id, &s.share_id, "")
        .await
        .unwrap();
    assert!(
        !root.iter().any(|e| e.name.starts_with("link")),
        "symlinks are not listed"
    );
    assert!(
        browse_remote(&s.viewer.node, &s.owner_id, &s.share_id, "linkdir")
            .await
            .is_err()
    );

    let id = download_remote(&s.viewer.node, &s.owner_id, &s.share_id, "link.txt")
        .await
        .unwrap();
    let t = wait_for_terminal(&s.viewer.node, &id, WAIT).await;
    assert_ne!(t.status, "completed");
    assert!(!s
        .viewer
        .download_dir()
        .join("owner")
        .join("link.txt")
        .exists());
}

#[tokio::test]
async fn dangerous_locations_cannot_be_shared() {
    let a = spawn_node("alice").await;
    assert!(a.node.add_share("/").is_err(), "whole drive");
    assert!(
        a.node
            .add_share(a.root.join("data").to_str().unwrap())
            .is_err(),
        "private key directory"
    );
    assert!(a
        .node
        .add_share(a.root.join("data/identity").to_str().unwrap())
        .is_err());
    assert!(
        a.node.add_share(a.root.to_str().unwrap()).is_err(),
        "a folder containing the private data"
    );
    assert!(a.node.add_share("/definitely/not/here").is_err());
}
