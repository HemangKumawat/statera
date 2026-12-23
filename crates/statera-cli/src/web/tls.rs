//! Native `TLS 1.3`-only `X25519MLKEM768` post-quantum listener for `axum::serve` (`D17`).
//!
//! Enforces a 10s handshake timeout, accept-error backoff, and tracks live negotiated
//! hybrid post-quantum vs classical TLS handshakes atomically.

use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::extract::connect_info::Connected;
use axum::serve::{IncomingStream, Listener};
use statera_pqc::build_tls13_pqc_server_config;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

static TLS_HYBRID_HANDSHAKES: AtomicU64 = AtomicU64::new(0);
static TLS_CLASSICAL_HANDSHAKES: AtomicU64 = AtomicU64::new(0);

/// Observed count of live inbound TLS 1.3 handshakes negotiated as `(hybrid_pq, classical)`.
pub fn observed_tls_handshake_counts() -> (u64, u64) {
    (
        TLS_HYBRID_HANDSHAKES.load(Ordering::Relaxed),
        TLS_CLASSICAL_HANDSHAKES.load(Ordering::Relaxed),
    )
}

/// Concurrent `TLS 1.3`-only hybrid `X25519MLKEM768` listener implementing `axum::serve::Listener`.
pub struct Tls13PqcListener {
    local: SocketAddr,
    rx: mpsc::Receiver<(TlsStream<TcpStream>, SocketAddr)>,
}

impl std::fmt::Debug for Tls13PqcListener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tls13PqcListener")
            .field("local", &self.local)
            .finish_non_exhaustive()
    }
}

impl Tls13PqcListener {
    /// Bind a TCP socket and spawn a concurrent `TLS 1.3` PQC handshake acceptor task.
    pub async fn bind(
        addr: SocketAddr,
        cert_pem_path: &Path,
        key_pem_path: &Path,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let tls_cfg = build_tls13_pqc_server_config(cert_pem_path, key_pem_path)?;
        let acceptor = TlsAcceptor::from(tls_cfg);
        let tcp = TcpListener::bind(addr).await?;
        let local = tcp.local_addr()?;
        let (tx, rx) = mpsc::channel(128);

        tokio::spawn(async move {
            loop {
                let Ok((stream, peer)) = tcp.accept().await else {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                };
                let acc = acceptor.clone();
                let tx_clone = tx.clone();
                tokio::spawn(async move {
                    let hs = tokio::time::timeout(Duration::from_secs(10), acc.accept(stream)).await;
                    if let Ok(Ok(tls_stream)) = hs {
                        let is_hybrid = tls_stream
                            .get_ref()
                            .1
                            .negotiated_key_exchange_group()
                            .is_some_and(|g| {
                                matches!(
                                    g.name(),
                                    rustls::NamedGroup::X25519MLKEM768
                                        | rustls::NamedGroup::secp256r1MLKEM768
                                )
                            });
                        if is_hybrid {
                            TLS_HYBRID_HANDSHAKES.fetch_add(1, Ordering::Relaxed);
                        } else {
                            TLS_CLASSICAL_HANDSHAKES.fetch_add(1, Ordering::Relaxed);
                        }
                        let _ = tx_clone.send((tls_stream, peer)).await;
                    }
                });
            }
        });

        Ok(Self { local, rx })
    }
}

impl Listener for Tls13PqcListener {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        if let Some(pair) = self.rx.recv().await {
            pair
        } else {
            std::future::pending().await
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        Ok(self.local)
    }
}

/// Wrapper over peer `SocketAddr` implementing `axum::extract::connect_info::Connected`
/// for both `TcpListener` and `Tls13PqcListener`.
#[derive(Clone, Copy, Debug)]
pub struct PeerAddr(pub SocketAddr);

impl Connected<IncomingStream<'_, TcpListener>> for PeerAddr {
    fn connect_info(stream: IncomingStream<'_, TcpListener>) -> Self {
        Self(*stream.remote_addr())
    }
}

impl Connected<IncomingStream<'_, Tls13PqcListener>> for PeerAddr {
    fn connect_info(stream: IncomingStream<'_, Tls13PqcListener>) -> Self {
        Self(*stream.remote_addr())
    }
}
