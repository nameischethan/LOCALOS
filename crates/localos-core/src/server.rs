//! Incoming connections.
//!
//! Every connection starts with TLS (client certificate required), then
//! Hello/HelloAck. After that, an *untrusted* peer may only send
//! `PairRequest`; everything else is refused until the local user has
//! approved that device's fingerprint.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio_rustls::TlsAcceptor;
use uuid::Uuid;

use crate::error::{CoreError, Result};
use crate::model::{Msg, PROTOCOL_VERSION};
use crate::net::framing::{recv_msg, send_msg};
use crate::net::tls::peer_fingerprint;
use crate::net::BoxedIo;
use crate::node::Node;
use crate::security::pairing::pairing_code;

#[derive(Clone, Debug)]
pub struct PeerCtx {
    pub fp: String,
    pub name: String,
    pub kind: String,
    pub trusted: bool,
    /// Remote IP and the port it says it listens on (0 = unknown).
    pub ip: Option<std::net::IpAddr>,
    pub port: u16,
}

/// Remote-supplied display strings: strip control characters and cap length.
pub fn clean_display(raw: &str, max_chars: usize) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(max_chars)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "Unknown device".to_string()
    } else {
        trimmed.to_string()
    }
}

pub async fn handle_connection(node: Arc<Node>, tcp: TcpStream, acceptor: TlsAcceptor) {
    if let Err(e) = handle_inner(node, tcp, acceptor).await {
        log::debug!("connection ended: {e}");
    }
}

async fn handle_inner(node: Arc<Node>, tcp: TcpStream, acceptor: TlsAcceptor) -> Result<()> {
    let _ = tcp.set_nodelay(true);
    let remote_ip = tcp.peer_addr().ok().map(|a| a.ip());
    let tls = tokio::time::timeout(Duration::from_secs(10), acceptor.accept(tcp)).await??;
    let fp = peer_fingerprint(tls.get_ref().1.peer_certificates())?;
    if fp == node.identity.fingerprint {
        return Err(CoreError::Denied("connection from ourselves".into()));
    }
    let mut io: BoxedIo = Box::new(tls);

    let (name, kind, listen_port) = match recv_msg(&mut io, Duration::from_secs(10)).await? {
        Msg::Hello {
            name,
            kind,
            version,
            port,
        } => {
            if version != PROTOCOL_VERSION {
                let _ = send_msg(
                    &mut io,
                    &Msg::Error {
                        message: "unsupported protocol version".into(),
                    },
                )
                .await;
                return Err(CoreError::Protocol("version mismatch".into()));
            }
            (clean_display(&name, 64), clean_display(&kind, 16), port)
        }
        _ => return Err(CoreError::Protocol("expected Hello".into())),
    };

    let trusted = node.db.is_trusted(&fp)?;
    let settings = node.settings();
    let our_kind = if settings.hide_device_kind {
        "unknown".to_string()
    } else {
        node.config.device_kind.clone()
    };
    send_msg(
        &mut io,
        &Msg::HelloAck {
            name: settings.device_name,
            kind: our_kind,
            version: PROTOCOL_VERSION,
            trusted,
        },
    )
    .await?;

    if trusted {
        // Keep the stored name/address fresh for devices the user already approved.
        let ip_text = remote_ip.map(|ip| ip.to_string());
        let port_opt = if listen_port != 0 {
            Some(listen_port)
        } else {
            None
        };
        let _ = node
            .db
            .touch_device(&fp, &name, &kind, ip_text.as_deref(), port_opt);
        if let (Some(ip), Some(port)) = (remote_ip, port_opt) {
            node.note_inbound_peer(&fp, &name, &kind, ip, port);
        }
    }
    let peer = PeerCtx {
        fp,
        name,
        kind,
        trusted,
        ip: remote_ip,
        port: listen_port,
    };

    let request = recv_msg(&mut io, Duration::from_secs(30)).await?;
    dispatch(node, io, peer, request).await
}

async fn dispatch(node: Arc<Node>, mut io: BoxedIo, peer: PeerCtx, request: Msg) -> Result<()> {
    match request {
        Msg::PairRequest => handle_pair_request(node, io, peer).await,
        Msg::Unpair => {
            if !peer.trusted {
                let message = "unpair request from an untrusted device".to_string();
                let _ = send_msg(
                    &mut io,
                    &Msg::Error {
                        message: message.clone(),
                    },
                )
                .await;
                return Err(CoreError::Denied(message));
            }

            node.db.set_trusted(&peer.fp, false)?;
            node.db.revoke_peer_from_shares(&peer.fp)?;
            node.emit("devices-changed", json!({}));
            node.emit("shares-changed", json!({}));

            // Confirm only after trust has been revoked.
            send_msg(&mut io, &Msg::UnpairAck).await?;
            Ok(())
        }
        // ---- everything below requires an approved device ----
        _ if !peer.trusted => {
            let _ = send_msg(
                &mut io,
                &Msg::Error {
                    message: "this device has not been approved".into(),
                },
            )
            .await;
            Err(CoreError::Denied(format!(
                "untrusted peer {} sent a privileged request",
                peer.fp
            )))
        }
        Msg::TransferOffer {
            transfer_id,
            files,
            total_bytes,
        } => {
            crate::transfer::receive::handle_offer(node, io, peer, transfer_id, files, total_bytes)
                .await
        }
        Msg::ClipboardPush { entry_id, text } => {
            handle_clipboard(node, io, peer, entry_id, text).await
        }
        Msg::ListShares => crate::shares::serve_list(node, io, peer).await,
        Msg::BrowseShare { share_id, rel_path } => {
            crate::shares::serve_browse(node, io, peer, share_id, rel_path).await
        }
        Msg::DownloadShare { share_id, rel_path } => {
            crate::shares::serve_download(node, io, peer, share_id, rel_path).await
        }
        _ => {
            let _ = send_msg(
                &mut io,
                &Msg::Error {
                    message: "unsupported request".into(),
                },
            )
            .await;
            Err(CoreError::Protocol("unsupported request".into()))
        }
    }
}

async fn handle_pair_request(node: Arc<Node>, mut io: BoxedIo, peer: PeerCtx) -> Result<()> {
    if peer.trusted {
        send_msg(
            &mut io,
            &Msg::PairResult {
                accepted: true,
                reason: None,
            },
        )
        .await?;
        return Ok(());
    }

    let source = peer
        .ip
        .map(|ip| ip.to_string())
        .unwrap_or_else(|| peer.fp.clone());
    if !node.allow_pair_prompt(&source) {
        let _ = send_msg(
            &mut io,
            &Msg::PairResult {
                accepted: false,
                reason: Some("Too many connection requests. Try again in a minute.".into()),
            },
        )
        .await;
        return Ok(());
    }

    let request_id = Uuid::new_v4().to_string();
    let code = pairing_code(&node.identity.fingerprint, &peer.fp);
    let (tx, rx) = oneshot::channel::<bool>();
    node.prompts
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(request_id.clone(), tx);
    node.emit(
        "pair-request",
        json!({
            "requestId": request_id,
            "peerId": peer.fp,
            "name": peer.name,
            "kind": peer.kind,
            "code": code,
        }),
    );

    let accepted = matches!(
        tokio::time::timeout(Duration::from_secs(60), rx).await,
        Ok(Ok(true))
    );
    node.prompts
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(&request_id);
    node.emit("pair-resolved", json!({ "requestId": request_id }));

    if accepted {
        let ip_text = peer.ip.map(|ip| ip.to_string());
        let port_opt = if peer.port != 0 {
            Some(peer.port)
        } else {
            None
        };
        node.db.touch_device(
            &peer.fp,
            &peer.name,
            &peer.kind,
            ip_text.as_deref(),
            port_opt,
        )?;
        node.db.set_trusted(&peer.fp, true)?;
        if let (Some(ip), Some(port)) = (peer.ip, port_opt) {
            node.note_inbound_peer(&peer.fp, &peer.name, &peer.kind, ip, port);
        }
        node.emit("devices-changed", json!({}));
        send_msg(
            &mut io,
            &Msg::PairResult {
                accepted: true,
                reason: None,
            },
        )
        .await?;
    } else {
        let _ = send_msg(
            &mut io,
            &Msg::PairResult {
                accepted: false,
                reason: Some("The other device declined the connection".into()),
            },
        )
        .await;
    }
    Ok(())
}

async fn handle_clipboard(
    node: Arc<Node>,
    mut io: BoxedIo,
    peer: PeerCtx,
    entry_id: String,
    text: String,
) -> Result<()> {
    let settings = node.settings();
    let device = node.db.get_device(&peer.fp)?;
    let allowed = settings.clipboard_enabled
        && settings.clipboard_receive
        && device
            .map(|d| d.trusted && d.clipboard_sync)
            .unwrap_or(false);
    if !allowed {
        send_msg(
            &mut io,
            &Msg::ClipboardAck {
                accepted: false,
                reason: Some(
                    "The other device is not accepting clipboard sync from this device".into(),
                ),
            },
        )
        .await?;
        return Ok(());
    }

    let node2 = node.clone();
    let text2 = text.clone();
    let outcome =
        tokio::task::spawn_blocking(move || node2.clipboard.apply_remote(&entry_id, &text2))
            .await
            .map_err(|e| CoreError::Other(e.to_string()))?;
    match outcome {
        Ok(crate::clipboard::RemoteDecision::Apply) => {
            node.log_clipboard("received", &peer.name, &text);
            send_msg(
                &mut io,
                &Msg::ClipboardAck {
                    accepted: true,
                    reason: None,
                },
            )
            .await?;
        }
        Ok(crate::clipboard::RemoteDecision::Duplicate) => {
            send_msg(
                &mut io,
                &Msg::ClipboardAck {
                    accepted: true,
                    reason: Some("already up to date".into()),
                },
            )
            .await?;
        }
        Ok(other) => {
            send_msg(
                &mut io,
                &Msg::ClipboardAck {
                    accepted: false,
                    reason: Some(format!("clipboard content rejected ({other:?})")),
                },
            )
            .await?;
        }
        Err(e) => {
            send_msg(
                &mut io,
                &Msg::ClipboardAck {
                    accepted: false,
                    reason: Some(format!("could not write clipboard: {e}")),
                },
            )
            .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_strings_are_cleaned() {
        assert_eq!(
            clean_display("  Chethan's MacBook \n", 64),
            "Chethan's MacBook"
        );
        assert_eq!(clean_display("\u{0}\u{7}", 64), "Unknown device");
        assert_eq!(clean_display(&"x".repeat(200), 10).len(), 10);
    }
}
