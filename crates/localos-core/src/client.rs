//! Outgoing connections: TLS connect, fingerprint pinning, Hello exchange.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use crate::error::{CoreError, Result};
use crate::model::{Msg, PROTOCOL_VERSION};
use crate::net::framing::{recv_msg, send_msg};
use crate::net::tls::{peer_fingerprint, server_name};
use crate::net::BoxedIo;
use crate::node::Node;

pub struct Session {
    pub io: BoxedIo,
    /// Fingerprint of the certificate the peer actually presented.
    pub peer_fp: String,
    pub peer_name: String,
    pub peer_kind: String,
    /// Whether the peer currently trusts *us* (it answered `trusted: true`).
    pub peer_trusts_us: bool,
    pub addr: SocketAddr,
}

/// Connect to the first reachable address. When `expected_fp` is given, the
/// peer's certificate must match it exactly; this is what stops someone from
/// impersonating a device you already trust.
pub async fn connect_session(
    node: &Arc<Node>,
    addrs: &[SocketAddr],
    expected_fp: Option<&str>,
) -> Result<Session> {
    if addrs.is_empty() {
        return Err(CoreError::NotFound(
            "no known address for this device".into(),
        ));
    }
    let connector = TlsConnector::from(node.client_cfg.clone());
    let mut last_error = CoreError::Timeout;

    for addr in addrs {
        let tcp = match tokio::time::timeout(Duration::from_secs(3), TcpStream::connect(addr)).await
        {
            Ok(Ok(tcp)) => tcp,
            Ok(Err(e)) => {
                last_error = e.into();
                continue;
            }
            Err(_) => {
                last_error = CoreError::Timeout;
                continue;
            }
        };
        let _ = tcp.set_nodelay(true);

        let tls = match tokio::time::timeout(
            Duration::from_secs(8),
            connector.connect(server_name(), tcp),
        )
        .await
        {
            Ok(Ok(tls)) => tls,
            Ok(Err(e)) => {
                last_error = CoreError::Tls(e.to_string());
                continue;
            }
            Err(_) => {
                last_error = CoreError::Timeout;
                continue;
            }
        };

        let peer_fp = peer_fingerprint(tls.get_ref().1.peer_certificates())?;
        if let Some(expected) = expected_fp {
            if peer_fp != expected {
                return Err(CoreError::Denied(
                    "the device at this address is not the one you paired with (identity mismatch)"
                        .into(),
                ));
            }
        }

        let mut io: BoxedIo = Box::new(tls);
        let settings = node.settings();
        let kind = if settings.hide_device_kind {
            "unknown".to_string()
        } else {
            node.config.device_kind.clone()
        };
        send_msg(
            &mut io,
            &Msg::Hello {
                name: settings.device_name,
                kind,
                version: PROTOCOL_VERSION,
                port: node.port(),
            },
        )
        .await?;
        match recv_msg(&mut io, Duration::from_secs(10)).await? {
            Msg::HelloAck {
                name,
                kind,
                version,
                trusted,
            } => {
                if version != PROTOCOL_VERSION {
                    return Err(CoreError::Protocol(format!(
                        "peer speaks protocol v{version}, we speak v{PROTOCOL_VERSION}"
                    )));
                }
                return Ok(Session {
                    io,
                    peer_fp,
                    peer_name: crate::server::clean_display(&name, 64),
                    peer_kind: crate::server::clean_display(&kind, 16),
                    peer_trusts_us: trusted,
                    addr: *addr,
                });
            }
            Msg::Error { message } => return Err(CoreError::Protocol(message)),
            _ => return Err(CoreError::Protocol("unexpected reply to Hello".into())),
        }
    }
    Err(last_error)
}
