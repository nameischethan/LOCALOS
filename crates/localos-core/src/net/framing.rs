//! Frame format: `[kind: u8][len: u32 big-endian][payload]`.
//! kind 0 = JSON `Msg`, kind 1 = raw file data.

use std::io;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::error::{CoreError, Result};
use crate::model::{Msg, FRAME_DATA, FRAME_JSON, MAX_FRAME};

pub enum Frame {
    Msg(Msg),
    Data(Vec<u8>),
}

pub async fn write_frame<W: AsyncWrite + Unpin>(
    w: &mut W,
    kind: u8,
    payload: &[u8],
) -> io::Result<()> {
    if payload.len() > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "frame too large",
        ));
    }
    let mut header = [0u8; 5];
    header[0] = kind;
    header[1..].copy_from_slice(&(payload.len() as u32).to_be_bytes());
    w.write_all(&header).await?;
    w.write_all(payload).await?;
    w.flush().await
}

pub async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> io::Result<(u8, Vec<u8>)> {
    let mut header = [0u8; 5];
    r.read_exact(&mut header).await?;
    let len = u32::from_be_bytes([header[1], header[2], header[3], header[4]]) as usize;
    if len > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame too large",
        ));
    }
    let mut payload = vec![0u8; len];
    r.read_exact(&mut payload).await?;
    Ok((header[0], payload))
}

pub async fn send_msg<W: AsyncWrite + Unpin>(w: &mut W, msg: &Msg) -> Result<()> {
    let bytes = serde_json::to_vec(msg)?;
    write_frame(w, FRAME_JSON, &bytes).await?;
    Ok(())
}

pub async fn send_data<W: AsyncWrite + Unpin>(w: &mut W, data: &[u8]) -> Result<()> {
    write_frame(w, FRAME_DATA, data).await?;
    Ok(())
}

pub async fn recv_frame<R: AsyncRead + Unpin>(r: &mut R, wait: Duration) -> Result<Frame> {
    let (kind, payload) = tokio::time::timeout(wait, read_frame(r)).await??;
    match kind {
        FRAME_JSON => Ok(Frame::Msg(serde_json::from_slice(&payload)?)),
        FRAME_DATA => Ok(Frame::Data(payload)),
        other => Err(CoreError::Protocol(format!("unknown frame kind {other}"))),
    }
}

/// Receive a frame that must be a JSON message.
pub async fn recv_msg<R: AsyncRead + Unpin>(r: &mut R, wait: Duration) -> Result<Msg> {
    match recv_frame(r, wait).await? {
        Frame::Msg(m) => Ok(m),
        Frame::Data(_) => Err(CoreError::Protocol("expected a message, got data".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn message_roundtrip() {
        let (mut a, mut b) = tokio::io::duplex(64 * 1024);
        send_msg(&mut a, &Msg::Cancel { reason: "x".into() })
            .await
            .unwrap();
        match recv_msg(&mut b, Duration::from_secs(1)).await.unwrap() {
            Msg::Cancel { reason } => assert_eq!(reason, "x"),
            _ => panic!("wrong message"),
        }
    }

    #[tokio::test]
    async fn data_roundtrip_and_size_limit() {
        let (mut a, mut b) = tokio::io::duplex(64 * 1024);
        send_data(&mut a, &[1, 2, 3]).await.unwrap();
        match recv_frame(&mut b, Duration::from_secs(1)).await.unwrap() {
            Frame::Data(d) => assert_eq!(d, vec![1, 2, 3]),
            _ => panic!("expected data"),
        }
        // A hostile peer announcing a 1 GiB frame must be rejected before allocation.
        let mut header = [0u8; 5];
        header[1..].copy_from_slice(&(1u32 << 30).to_be_bytes());
        tokio::io::AsyncWriteExt::write_all(&mut a, &header)
            .await
            .unwrap();
        assert!(recv_frame(&mut b, Duration::from_secs(1)).await.is_err());
    }

    #[tokio::test]
    async fn times_out_when_peer_is_silent() {
        let (_a, mut b) = tokio::io::duplex(1024);
        let result = recv_frame(&mut b, Duration::from_millis(50)).await;
        assert!(matches!(result, Err(CoreError::Timeout)));
    }
}
