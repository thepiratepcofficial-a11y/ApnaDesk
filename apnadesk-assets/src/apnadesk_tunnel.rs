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
/// For each of two tries. The class page waits 20 seconds for an answer.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(6);
/// Silence alone does not mean that the class window was closed: a student may be
/// waiting for the teacher, or the laptop was asleep. See `serve`.
const IDLE_EXIT: Duration = Duration::from_secs(60);
/// The ApnaDesk ID server runs on the same machine. If it answers and the class
/// port does not, the internet of this PC is fine.
const ID_PORT: u16 = 21116;

/// Why the class server could not be reached, as precisely as this PC can tell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reason {
    /// Nothing answers, not even the ID server.
    Offline,
    /// The ID server answers, the class port does not.
    Port,
    /// The machine answers, but no class program is running on it.
    Stopped,
    /// This PC's date is wrong, so the server's certificate looks invalid.
    Clock,
    /// Something between this PC and the server changes the secure connection.
    Secure,
    Other,
}

impl Reason {
    /// The class page has its own text for each of these.
    pub fn code(self) -> &'static str {
        match self {
            Self::Offline => "offline",
            Self::Port => "port",
            Self::Stopped => "stopped",
            Self::Clock => "clock",
            Self::Secure => "secure",
            Self::Other => "other",
        }
    }

    /// For the message box, when the class window cannot open at all.
    pub fn text(self) -> &'static str {
        match self {
            Self::Offline => "The ApnaDesk server does not answer. Check the internet on this PC. If websites open, the server is off: tell the teacher.",
            Self::Port => "The ApnaDesk server answers, but its class part does not (port 7443). Either this network blocks it or the class server is stopped. Tell the teacher, or try another network.",
            Self::Stopped => "The class server is not running. Your internet is fine. Tell the teacher.",
            Self::Clock => "The date or time of this PC is wrong, so the secure connection fails. Open Windows Settings > Time & language > Date & time, turn on \"Set time automatically\" and try again.",
            Self::Secure => "Something on this PC or network changes the secure connection to the class server. This is often an antivirus with web scanning, a VPN or a proxy. Turn that off for ApnaDesk or try another network.",
            Self::Other => "The class server gave an unexpected answer. Try again in a minute.",
        }
    }
}

#[derive(Debug)]
pub struct Unreachable {
    pub reason: Reason,
    pub detail: String,
}

impl std::fmt::Display for Unreachable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.detail, self.reason.code())
    }
}
impl std::error::Error for Unreachable {}

/// `None`: only a silence, which needs a second look.
fn tcp_reason(e: &std::io::Error) -> Option<Reason> {
    // Windows: 10050 network down, 10051 no route, 10065 no route to the host.
    match (e.kind(), e.raw_os_error()) {
        (std::io::ErrorKind::ConnectionRefused, _) => Some(Reason::Stopped),
        #[cfg(windows)]
        (_, Some(10050 | 10051 | 10065)) => Some(Reason::Offline),
        #[cfg(unix)]
        (_, Some(100 | 101 | 113)) => Some(Reason::Offline),
        _ => None,
    }
}

fn tls_reason(e: &std::io::Error) -> Reason {
    use tokio_rustls::rustls::{CertificateError as C, Error};
    match e.get_ref().and_then(|e| e.downcast_ref::<Error>()) {
        Some(Error::InvalidCertificate(
            C::Expired | C::NotValidYet | C::ExpiredContext { .. } | C::NotValidYetContext { .. },
        )) => Reason::Clock,
        _ => Reason::Secure,
    }
}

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

    /// Two tries, because one lost packet on a busy Wi-Fi must not stop a student.
    async fn connect(&self) -> Result<TlsStream<TcpStream>, Unreachable> {
        let first = match self.connect_once().await {
            Ok(tls) => return Ok(tls),
            Err((Some(Reason::Clock), detail)) => {
                return Err(Unreachable { reason: Reason::Clock, detail })
            }
            Err((_, detail)) => detail,
        };
        sleep(Duration::from_millis(700)).await;
        let (reason, detail) = match self.connect_once().await {
            Ok(tls) => return Ok(tls),
            Err(e) => e,
        };
        let reason = match reason {
            Some(r) => r,
            None if self.id_server_answers().await => Reason::Port,
            None => Reason::Offline,
        };
        Err(Unreachable { reason, detail: format!("{detail}; before that: {first}") })
    }

    async fn connect_once(&self) -> Result<TlsStream<TcpStream>, (Option<Reason>, String)> {
        let tcp = match timeout(CONNECT_TIMEOUT, TcpStream::connect(&self.addr)).await {
            Ok(Ok(tcp)) => tcp,
            Ok(Err(e)) => return Err((tcp_reason(&e), e.to_string())),
            Err(_) => return Err((None, "no answer".into())),
        };
        tcp.set_nodelay(true).ok();
        let name = ServerName::try_from(CERT_NAME)
            .map_err(|e| (Some(Reason::Other), e.to_string()))?;
        let tls = TlsConnector::from(self.config.clone()).connect(name, tcp);
        match timeout(CONNECT_TIMEOUT, tls).await {
            Ok(Ok(tls)) => Ok(tls),
            Ok(Err(e)) => Err((Some(tls_reason(&e)), e.to_string())),
            Err(_) => Err((Some(Reason::Secure), "no secure connection in time".into())),
        }
    }

    async fn id_server_answers(&self) -> bool {
        let host = self.addr.rsplit_once(':').map_or("", |(h, _)| h);
        let try_it = TcpStream::connect(format!("{host}:{ID_PORT}"));
        matches!(timeout(Duration::from_secs(3), try_it).await, Ok(Ok(_)))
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

    /// Carries connections until `window_open` says that the class window is gone
    /// and nothing has used the connection for a while.
    pub async fn serve(
        self,
        listener: TcpListener,
        window_open: impl Fn() -> bool,
    ) -> ResultType<()> {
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
                            Err(e) => {
                                log::warn!("Live class server: {e}");
                                explain(&mut local, e.reason).await;
                            }
                        }
                        last.store(start.elapsed().as_secs(), Ordering::SeqCst);
                        open.fetch_sub(1, Ordering::SeqCst);
                    });
                }
                _ = sleep(Duration::from_secs(5)) => {
                    let quiet = start.elapsed().as_secs().saturating_sub(last.load(Ordering::SeqCst));
                    if open.load(Ordering::SeqCst) == 0 && quiet > IDLE_EXIT.as_secs() {
                        if !window_open() {
                            return Ok(());
                        }
                        // Look again in a minute, not every 5 seconds.
                        last.store(start.elapsed().as_secs(), Ordering::SeqCst);
                    }
                }
            }
        }
    }
}

/// Tells the page why there is no connection, instead of just hanging up.
async fn explain(local: &mut TcpStream, reason: Reason) {
    // Read the request first, or Windows may drop the answer.
    let read = async {
        let (mut seen, mut part) = (Vec::new(), [0u8; 8192]);
        loop {
            match local.read(&mut part).await {
                Ok(n) if n > 0 && seen.len() < 100_000 => seen.extend(&part[..n]),
                _ => return,
            }
            if complete(&seen) {
                return;
            }
        }
    };
    timeout(Duration::from_secs(1), read).await.ok();
    let body = format!("{{\"reason\":\"{}\"}}", reason.code());
    let answer = format!(
        "HTTP/1.1 503 Service Unavailable\r\nX-ApnaDesk-Bridge: 1\r\nContent-Type: application/json\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    local.write_all(answer.as_bytes()).await.ok();
    local.shutdown().await.ok();
}

/// Whether a whole HTTP request has arrived.
fn complete(data: &[u8]) -> bool {
    let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") else {
        return false;
    };
    let head = String::from_utf8_lossy(&data[..end]).to_ascii_lowercase();
    let body = head
        .lines()
        .find_map(|l| l.strip_prefix("content-length:"))
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(0);
    data.len() >= end + 4 + body
}
