//! Local AI (without Ollama), offline state classification and persistence.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use localos_core::ai::ollama::OllamaConfig;
use localos_core::ai::AiService;
use localos_core::node::classify_network;
use localos_core::{Node, NodeConfig, NullSink};

/// Nothing listens on port 1, so this models "Ollama is not installed".
fn no_ollama() -> OllamaConfig {
    OllamaConfig {
        url: "http://127.0.0.1:1".into(),
        model: String::new(),
    }
}

fn notes_file() -> std::path::PathBuf {
    let dir = temp_dir("ai-docs");
    write_file(
        &dir.join("hostel.txt"),
        b"Hostel mess timings: breakfast at 8 am, lunch at 1 pm and dinner at 8 pm.\n\n\
          Quiet hours begin at 10 pm. Visitors must register at the front desk.\n\n\
          The laundry room is on the second floor and is open until midnight.",
    );
    dir.join("hostel.txt")
}

#[tokio::test]
async fn status_reports_when_no_model_is_available() {
    let ai = AiService::new();
    let status = ai.status(&no_ollama()).await;
    assert_eq!(status.state, "unavailable");
    assert!(!status.message.is_empty());
}

#[tokio::test]
async fn supported_question_returns_matching_passages_without_a_model() {
    let ai = AiService::new();
    let added = ai
        .add_documents(vec![notes_file().to_string_lossy().into_owned()])
        .await;
    assert_eq!(added.added.len(), 1, "{:?}", added.errors);

    let answer = ai
        .ask(&no_ollama(), "When is dinner served?", &[])
        .await
        .unwrap();
    assert_eq!(answer.kind, "excerpts");
    assert!(answer.answer.to_lowercase().contains("dinner"));
    assert_eq!(answer.sources[0].doc_name, "hostel.txt");
}

#[tokio::test]
async fn unsupported_question_is_flagged_not_invented() {
    let ai = AiService::new();
    ai.add_documents(vec![notes_file().to_string_lossy().into_owned()])
        .await;
    let answer = ai
        .ask(&no_ollama(), "What is the capital of Mongolia?", &[])
        .await
        .unwrap();
    assert_eq!(answer.kind, "unsupported");
    assert!(answer.sources.is_empty());
}

#[tokio::test]
async fn summary_works_without_a_model() {
    let ai = AiService::new();
    let added = ai
        .add_documents(vec![notes_file().to_string_lossy().into_owned()])
        .await;
    let id = added.added[0].id.clone();
    let summary = ai.summarize(&no_ollama(), &id).await.unwrap();
    assert_eq!(summary.kind, "excerpts");
    assert!(summary.answer.contains('•'));
}

#[tokio::test]
async fn non_local_ai_servers_are_never_contacted() {
    let ai = AiService::new();
    ai.add_documents(vec![notes_file().to_string_lossy().into_owned()])
        .await;
    let remote = OllamaConfig {
        url: "http://example.com:11434".into(),
        model: String::new(),
    };
    assert_eq!(ai.status(&remote).await.state, "unavailable");
    // Still answers from local excerpts; the remote URL is rejected before any request.
    let answer = ai.ask(&remote, "When is dinner?", &[]).await.unwrap();
    assert_eq!(answer.kind, "excerpts");
}

#[tokio::test]
async fn bad_documents_are_reported_individually() {
    let ai = AiService::new();
    let dir = temp_dir("ai-bad");
    write_file(&dir.join("binary.bin"), &[0, 1, 2, 3, 0, 0]);
    write_file(&dir.join("empty.txt"), b"   ");
    let good = notes_file();
    let result = ai
        .add_documents(vec![
            dir.join("binary.bin").to_string_lossy().into_owned(),
            dir.join("empty.txt").to_string_lossy().into_owned(),
            dir.join("missing.txt").to_string_lossy().into_owned(),
            good.to_string_lossy().into_owned(),
        ])
        .await;
    assert_eq!(result.added.len(), 1);
    assert_eq!(result.errors.len(), 3);
    assert_eq!(ai.list().len(), 1);
}

#[tokio::test]
async fn asking_without_documents_is_an_error() {
    let ai = AiService::new();
    assert!(ai.ask(&no_ollama(), "anything?", &[]).await.is_err());
    assert!(ai.ask(&no_ollama(), "   ", &[]).await.is_err());
}

#[tokio::test]
async fn removed_documents_are_no_longer_searched() {
    let ai = AiService::new();
    let added = ai
        .add_documents(vec![notes_file().to_string_lossy().into_owned()])
        .await;
    ai.remove(&added.added[0].id);
    assert!(ai.list().is_empty());
    assert!(ai.ask(&no_ollama(), "When is dinner?", &[]).await.is_err());
}

// ---------------------------------------------------------------- offline

#[tokio::test]
async fn network_state_matches_connected_devices() {
    let a = spawn_node("alice").await;
    let before = a.node.network_status().await;
    assert_eq!(before.state, classify_network(before.has_lan, 0));

    let b = spawn_node("bob").await;
    pair(&a, &b).await;
    let after = a.node.network_status().await;
    assert_eq!(after.peers_online, 1);
    assert_eq!(after.state, classify_network(after.has_lan, 1));
}

#[test]
fn the_three_offline_situations_are_distinct() {
    let states = [
        classify_network(false, 0),
        classify_network(true, 0),
        classify_network(true, 3),
    ];
    assert_eq!(states, ["no_lan", "lan_no_devices", "lan_with_devices"]);
}

// ------------------------------------------------------------ persistence

#[tokio::test]
async fn identity_settings_and_trust_survive_a_restart() {
    let a = spawn_node("alice").await;
    let b = spawn_node("bob").await;
    let b_id = pair(&a, &b).await;

    let fingerprint = a.node.identity.fingerprint.clone();
    let root = a.root.clone();
    let mut settings = a.node.settings();
    settings.device_name = "Alice Renamed".into();
    a.node.update_settings(settings).unwrap();
    drop(a);
    tokio::time::sleep(Duration::from_millis(300)).await;

    let mut config = NodeConfig::new(root.join("data"), root.join("downloads"));
    config.enable_discovery = false;
    config.preferred_port = 0;
    let restarted = Node::start(
        config,
        Arc::new(NullSink),
        Arc::new(MemClipboard::default()),
    )
    .await
    .unwrap();

    assert_eq!(
        restarted.identity.fingerprint, fingerprint,
        "same device identity after restart"
    );
    assert_eq!(restarted.settings().device_name, "Alice Renamed");
    assert!(
        restarted.db.is_trusted(&b_id).unwrap(),
        "approved devices stay approved"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn private_key_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let a = spawn_node("alice").await;
    let identity_dir = a.root.join("data/identity");
    let key_mode = std::fs::metadata(identity_dir.join("key.der"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    let dir_mode = std::fs::metadata(&identity_dir)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(key_mode, 0o600);
    assert_eq!(dir_mode, 0o700);
}

#[tokio::test]
async fn invalid_settings_are_rejected() {
    let a = spawn_node("alice").await;
    let good = a.node.settings();

    let mut s = good.clone();
    s.device_name = "   ".into();
    assert!(a.node.update_settings(s).is_err());

    let mut s = good.clone();
    s.device_name = "x".repeat(65);
    assert!(a.node.update_settings(s).is_err());

    let mut s = good.clone();
    s.download_dir = "relative/path".into();
    assert!(a.node.update_settings(s).is_err());

    let mut s = good.clone();
    s.ollama_url = "http://192.168.1.50:11434".into();
    assert!(
        a.node.update_settings(s).is_err(),
        "AI server must be on this computer"
    );

    let mut s = good;
    s.theme = "neon".into();
    assert!(a.node.update_settings(s).is_err());
}
