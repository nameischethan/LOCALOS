//! Transport layer: framing + mutual TLS with pinned self-signed certificates.
//!
//! The transfer protocol is deliberately small (length-prefixed frames over a
//! TLS stream) and isolated here, so replacing it with QUIC later only means
//! providing a different `Io` implementation and `connect`/`accept` pair.

pub mod framing;
pub mod tls;

use tokio::io::{AsyncRead, AsyncWrite};

/// Any bidirectional byte stream we can speak the protocol over.
pub trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

pub type BoxedIo = Box<dyn Io>;
