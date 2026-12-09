//! Native `TLS 1.3`-only `X25519MLKEM768` post-quantum listener for `axum::serve` (`D17`).

use std::io;
use std::net::SocketAddr;
use std::path::Path;

use axum::serve::Listener;
use statera_pqc::build_tls13_pqc_server_config;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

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
                    continue;
                };
                let acc = acceptor.clone();
                let tx_clone = tx.clone();
                tokio::spawn(async move {
                    if let Ok(tls_stream) = acc.accept(stream).await {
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
