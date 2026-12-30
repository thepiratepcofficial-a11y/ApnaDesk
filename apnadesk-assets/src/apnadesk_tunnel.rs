//! ApnaDesk Live Class: a small bridge between the class window on this PC and
//! the class server. The window talks to 127.0.0.1; this code carries the bytes
//! to the server inside TLS and accepts only our own certificate authority, so
//! no domain name is needed and nobody on the way can read or change anything.

use crate::{
    anyhow::{anyhow, bail, Context},
    log, ResultType,
};
use std::{
    convert::TryFrom,
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{sleep, timeout},
};
use tokio_rustls::{
    client::TlsStream,
    rustls::{pki_types::ServerName, ClientConfig, RootCertStore},
    TlsConnector,
};

const CA_PEM: &[u8] = include_bytes!("apnadesk_class_ca.pem");
/// Must match the name in the server certificate made by `setup.sh`.
const CERT_NAME: &str = "apnadesk-class";
pub const PORT: u16 = 7443;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
/// The page asks for news every 2 seconds, so silence this long means it closed.
const IDLE_EXIT: Duration = Duration::from_secs(60);

pub fn is_set_up() -> bool {
    CA_PEM.windows(27).any(|w| w == b"-----BEGIN CERTIFICATE-----")
}

fn tls_config(ca: &[u8]) -> ResultType<Arc<ClientConfig>> {
    use rustls_pki_types::{pem::PemObject, CertificateDer};
    let mut roots = RootCertStore::empty();
    let ca = CertificateDer::from_pem_slice(ca).map_err(|e| anyhow!("class certificate: {e:?}"))?;
    roots.add(ca)?;
    Ok(Arc::new(
        ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth(),
    ))
}

#[derive(Clone)]
pub struct Tunnel {
    config: Arc<ClientConfig>,
    addr: String,
}

impl Tunnel {
    pub fn new(host: &str) -> ResultType<Self> {
        Self::with_ca(&format!("{host}:{PORT}"), CA_PEM)
    }

    pub fn with_ca(addr: &str, ca: &[u8]) -> ResultType<Self> {
        Ok(Self {
            config: tls_config(ca)?,
            addr: addr.to_owned(),
        })
    }

    async fn connect(&self) -> ResultType<TlsStream<TcpStream>> {
        let tcp = timeout(CONNECT_TIMEOUT, TcpStream::connect(&self.addr))
            .await
            .context("The class server did not answer")??;
        tcp.set_nodelay(true).ok();
        let name = ServerName::try_from(CERT_NAME)?;
        Ok(timeout(
            CONNECT_TIMEOUT,
            TlsConnector::from(self.config.clone()).connect(name, tcp),
        )
        .await
        .context("The class server did not finish the secure connection")??)
    }

    /// One-time number that this PC signs to prove which ApnaDesk ID it is.
    pub async fn challenge(&self) -> ResultType<String> {
        let mut tls = self.connect().await?;
        tls.write_all(b"GET /api/challenge HTTP/1.0\r\nHost: 127.0.0.1:1\r\n\r\n")
            .await?;
        let mut reply = Vec::new();
        timeout(
            CONNECT_TIMEOUT,
            (&mut tls).take(16 * 1024).read_to_end(&mut reply),
        )
        .await
        .context("The class server did not answer")?
        .ok();
        let reply = String::from_utf8_lossy(&reply);
        let nonce = reply
            .split("\"nonce\":\"")
            .nth(1)
            .and_then(|s| s.split('"').next())
            .unwrap_or_default();
        if nonce.len() != 64 || !nonce.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("The class server gave an unexpected answer");
        }
        Ok(nonce.to_owned())
    }

    /// Carries connections until the class window has been closed for a while.
    pub async fn serve(self, listener: TcpListener) -> ResultType<()> {
        let open = Arc::new(AtomicUsize::new(0));
        let start = Instant::now();
        let last = Arc::new(AtomicU64::new(0));
        loop {
            tokio::select! {
                accepted = listener.accept() => {
                    let (mut local, peer) = match accepted {
                        Ok(x) => x,
                        Err(e) => {
                            log::warn!("Live class accept: {e}");
                            sleep(Duration::from_millis(200)).await;
                            continue;
                        }
                    };
                    if !peer.ip().is_loopback() {
                        continue;
                    }
                    local.set_nodelay(true).ok();
                    open.fetch_add(1, Ordering::SeqCst);
                    let (tunnel, open, last) = (self.clone(), open.clone(), last.clone());
                    tokio::spawn(async move {
                        match tunnel.connect().await {
                            Ok(mut remote) => {
                                tokio::io::copy_bidirectional(&mut local, &mut remote).await.ok();
                            }
                            Err(e) => log::warn!("Live class server: {e:#}"),
                        }
                        last.store(start.elapsed().as_secs(), Ordering::SeqCst);
                        open.fetch_sub(1, Ordering::SeqCst);
                    });
                }
                _ = sleep(Duration::from_secs(5)) => {
                    let quiet = start.elapsed().as_secs().saturating_sub(last.load(Ordering::SeqCst));
                    if open.load(Ordering::SeqCst) == 0 && quiet > IDLE_EXIT.as_secs() {
                        return Ok(());
                    }
                }
            }
        }
    }
}
