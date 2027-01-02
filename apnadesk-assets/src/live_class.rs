//! ApnaDesk Live Class launcher: `ApnaDesk.exe --live-class host` or
//! `ApnaDesk.exe --live-class student <host ID>`.
//! Runs as its own process and never touches remote control sessions.

use hbb_common::{
    anyhow::{anyhow, bail},
    apnadesk_tunnel::{is_set_up, Reason, Tunnel, Unreachable},
    base64::{engine::general_purpose::STANDARD, Engine as _},
    config::{Config, RENDEZVOUS_SERVERS},
    log,
    sodiumoxide::{self, crypto::sign},
    tokio::{
        self,
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    },
    ResultType,
};
use std::path::PathBuf;

/// Same port every time, so the window remembers its microphone permission.
const LOCAL_PORT: u16 = 38471;
pub const SIGN_REQUEST: &str = "apnadesk-class-sign:";
const SIGN_PREFIX: &[u8] = b"ApnaDesk-LiveClass-v1\0";

/// Runs in the process that owns the device key. Returns `id,public key,signature`.
/// The fixed prefix means this signature can never be used for anything else.
pub fn sign_request(nonce: &str) -> Option<String> {
    if nonce.len() != 64 || !nonce.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let (sk, pk) = Config::get_key_pair();
    let sk = sign::SecretKey::from_slice(&sk)?;
    let signature = sign::sign_detached(&[SIGN_PREFIX, nonce.as_bytes()].concat(), &sk);
    Some(format!(
        "{},{},{}",
        Config::get_id(),
        STANDARD.encode(pk),
        STANDARD.encode(signature.to_bytes())
    ))
}

pub fn run(args: &[String]) {
    let host = args.get(1).map(|s| s == "host").unwrap_or(false);
    let host_id = args.get(2).cloned().unwrap_or_default();
    if let Err(e) = start(host, &host_id) {
        log::error!("Live class: {e:#}");
        #[cfg(windows)]
        crate::platform::message_box(&format!("{e}\n\nLive Class did not start!"));
    }
}

#[tokio::main(flavor = "current_thread")]
async fn start(host: bool, host_id: &str) -> ResultType<()> {
    if !is_set_up() {
        bail!("This version was built without a class server.");
    }
    let tunnel = Tunnel::new(RENDEZVOUS_SERVERS[0])?;
    let nonce = first_challenge(&tunnel).await?;
    let answer = sign(&nonce)
        .await
        .ok_or_else(|| anyhow!("Open ApnaDesk, wait until it shows \"Ready\", then try again."))?;
    let mut parts = answer.split(',');
    let (id, pk, sig) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    let listener = match TcpListener::bind(("127.0.0.1", LOCAL_PORT)).await {
        Ok(l) => l,
        Err(_) => TcpListener::bind(("127.0.0.1", 0)).await?,
    };
    let port = listener.local_addr()?.port();
    let (control_port, control_key) = start_control(port).await;
    let url = format!(
        "http://127.0.0.1:{}/#role={}&id={}&pk={}&sig={}&nonce={}&host={}&app={}&ctl={}&ck={}",
        port,
        if host { "host" } else { "student" },
        escape(id),
        escape(pk),
        escape(sig),
        nonce,
        escape(host_id),
        escape(crate::apnadesk_voice::APP_VERSION.trim()),
        control_port,
        control_key
    );
    open_window(&url)?;
    tunnel.serve(listener, window_open).await
}

/// The class window opens on a page of the class server, so this must work first.
async fn first_challenge(tunnel: &Tunnel) -> ResultType<String> {
    const TRIES: u64 = 3;
    let mut tried = 0;
    loop {
        let e = match tunnel.challenge().await {
            Ok(nonce) => return Ok(nonce),
            Err(e) => e,
        };
        tried += 1;
        log::error!("Live class challenge {tried}: {e:#}");
        let reason = e
            .downcast_ref::<Unreachable>()
            .map_or(Reason::Other, |u| u.reason);
        if tried == TRIES || reason == Reason::Clock {
            bail!("{}", reason.text());
        }
        tokio::time::sleep(std::time::Duration::from_secs(tried * 2)).await;
    }
}

/// Asks the process that owns the device key. It may still be starting.
async fn sign(nonce: &str) -> Option<String> {
    let request = format!("{SIGN_REQUEST}{nonce}");
    for wait in [0, 1, 2, 3] {
        tokio::time::sleep(std::time::Duration::from_secs(wait)).await;
        if let Ok(Some(answer)) = crate::ipc::get_config_async(&request, 3_000).await {
            return Some(answer);
        }
    }
    None
}

fn window_open() -> bool {
    #[cfg(windows)]
    return crate::apnadesk_windows::class_window_open();
    #[cfg(not(windows))]
    false
}

/// The class window cannot move other windows or write files, so it asks this
/// small local service: to minimise and restore ApnaDesk windows, to blink when
/// somebody needs the host, to save the host's recording in Videos\ApnaDesk, and to
/// sign in again.
/// Only the class page with the key can use it.
async fn start_control(page_port: u16) -> (u16, String) {
    let key: String = sodiumoxide::randombytes::randombytes(16)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let Ok(listener) = TcpListener::bind(("127.0.0.1", 0)).await else {
        return (0, key);
    };
    let port = listener.local_addr().map_or(0, |a| a.port());
    let expected = key.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let expected = expected.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let Some(end) = read_head(&mut stream, &mut buf).await else {
                    return;
                };
                let head = String::from_utf8_lossy(&buf[..end]).into_owned();
                let origin = page_origin(&head, page_port);
                let action = origin.as_ref().and_then(|_| control_action(&head, &expected));
                let (status, text) = match action {
                    Some(action) => {
                        // Read the rest only after the key was checked.
                        let Some(data) = read_body(&mut stream, &head, buf.split_off(end)).await
                        else {
                            return;
                        };
                        if action == "sign" {
                            // A new login for the same window, for example after the
                            // laptop was asleep. Only this PC's own ID can be signed.
                            let nonce = String::from_utf8_lossy(&data).into_owned();
                            answer(sign(&nonce).await.ok_or("ApnaDesk is not ready.".into()))
                        } else {
                            tokio::task::spawn_blocking(move || control(action, &data))
                                .await
                                .unwrap_or(("500 Internal Server Error", String::new()))
                        }
                    }
                    None => ("403 Forbidden", String::new()),
                };
                let answer = format!(
                    "HTTP/1.1 {status}\r\nAccess-Control-Allow-Origin: {}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                    origin.unwrap_or_else(|| "null".into()),
                    text.len()
                );
                stream.write_all(answer.as_bytes()).await.ok();
                stream.shutdown().await.ok();
            });
        }
    });
    (port, key)
}

type Answer = (&'static str, String);

/// Runs one request of the class page.
fn control(action: &'static str, data: &[u8]) -> Answer {
    #[cfg(windows)]
    use crate::apnadesk_class_record as record;
    let _ = data;
    match action {
        #[cfg(windows)]
        "rec-start" => answer(record::start(&crate::apnadesk_record::user_folders())),
        #[cfg(windows)]
        "rec-data" => answer(record::write(data).map(|_| String::new())),
        #[cfg(windows)]
        "rec-stop" => answer(Ok(record::stop().unwrap_or_default())),
        _ => {
            #[cfg(windows)]
            crate::apnadesk_windows::act(action);
            answer(Ok(String::new()))
        }
    }
}

fn answer(result: Result<String, String>) -> Answer {
    match result {
        Ok(text) => ("200 OK", text),
        Err(e) => {
            log::error!("Live class: {e}");
            ("500 Internal Server Error", e)
        }
    }
}

const READ_TIME: std::time::Duration = std::time::Duration::from_secs(5);
const MAX_HEAD: usize = 8192;
/// A part of a recording is far smaller: it holds 2 seconds.
const MAX_BODY: usize = 64 << 20;

/// Reads until the empty line and returns where it ends.
async fn read_head(stream: &mut (impl AsyncReadExt + Unpin), buf: &mut Vec<u8>) -> Option<usize> {
    let read = async {
        loop {
            if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                return Some(at + 4);
            }
            let mut part = [0u8; 4096];
            match stream.read(&mut part).await {
                Ok(n) if n > 0 && buf.len() < MAX_HEAD => buf.extend(&part[..n]),
                _ => return None,
            }
        }
    };
    tokio::time::timeout(READ_TIME, read).await.ok().flatten()
}

async fn read_body(
    stream: &mut (impl AsyncReadExt + Unpin),
    head: &str,
    mut data: Vec<u8>,
) -> Option<Vec<u8>> {
    let len = head
        .lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map_or(Some(0), |(_, v)| v.trim().parse::<usize>().ok())?;
    if len > MAX_BODY || data.len() > len {
        return None;
    }
    let have = data.len();
    data.resize(len, 0);
    tokio::time::timeout(READ_TIME * 4, stream.read_exact(&mut data[have..]))
        .await
        .ok()?
        .ok()?;
    Some(data)
}

/// The Origin header, if it is our own class page: 127.0.0.1 or r1.localhost,
/// r2.localhost... on the page's port.
fn page_origin(head: &str, port: u16) -> Option<String> {
    let origin = head
        .lines()
        .skip(1)
        .filter_map(|l| l.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("origin"))?
        .1
        .trim();
    let host = origin
        .strip_prefix("http://")?
        .strip_suffix(&format!(":{port}"))?;
    let ours = host == "127.0.0.1"
        || host
            .strip_prefix('r')
            .and_then(|h| h.strip_suffix(".localhost"))
            .map_or(false, |n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    ours.then(|| origin.to_owned())
}

fn control_action(head: &str, key: &str) -> Option<&'static str> {
    let path = head.strip_prefix("POST /")?.split(' ').next()?;
    let (action, given) = path.split_once('/')?;
    if given != key {
        return None;
    }
    [
        "hide", "show", "hide-app", "hide-class", "show-class", "flash", "rec-start", "rec-data", "rec-stop",
        "sign",
    ]
    .into_iter()
    .find(|a| *a == action)
}

fn escape(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Edge is part of Windows 10 and 11. Chrome is the second choice.
fn find_browser() -> Option<PathBuf> {
    let places = [
        ("ProgramFiles(x86)", "Microsoft\\Edge\\Application\\msedge.exe"),
        ("ProgramFiles", "Microsoft\\Edge\\Application\\msedge.exe"),
        ("ProgramFiles", "Google\\Chrome\\Application\\chrome.exe"),
        ("ProgramFiles(x86)", "Google\\Chrome\\Application\\chrome.exe"),
        ("LOCALAPPDATA", "Google\\Chrome\\Application\\chrome.exe"),
    ];
    places
        .iter()
        .filter_map(|(var, rest)| std::env::var(var).ok().map(|d| PathBuf::from(d).join(rest)))
        .find(|p| p.is_file())
}

fn open_window(url: &str) -> ResultType<()> {
    let browser = find_browser()
        .ok_or_else(|| anyhow!("Microsoft Edge was not found on this PC. Install Edge or Chrome."))?;
    // A separate profile keeps the class away from the user's own browser data.
    let profile = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("ApnaDesk")
        .join("live-class");
    std::fs::create_dir_all(&profile).ok();
    std::process::Command::new(browser)
        .arg(format!("--app={url}"))
        .arg(format!("--user-data-dir={}", profile.display()))
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-extensions",
            "--disable-sync",
            "--autoplay-policy=no-user-gesture-required",
            "--window-size=1180,760",
            // The class goes on while its window is minimised.
            "--disable-background-timer-throttling",
            "--disable-renderer-backgrounding",
            "--disable-backgrounding-occluded-windows",
        ])
        .spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_page_with_the_key_controls_windows() {
        let head = |origin: &str, path: &str| {
            format!("POST /{path} HTTP/1.1\r\nHost: 127.0.0.1:5\r\nOrigin: {origin}\r\n\r\n")
        };
        for good in ["http://127.0.0.1:38471", "http://r1.localhost:38471"] {
            assert_eq!(page_origin(&head(good, "hide/k"), 38471).as_deref(), Some(good));
        }
        for bad in [
            "https://evil.example",
            "http://127.0.0.1:80",
            "http://r1.localhost.evil.example:38471",
            "http://rx.localhost:38471",
            "http://r.localhost:38471",
            "null",
        ] {
            assert_eq!(page_origin(&head(bad, "hide/k"), 38471), None, "{bad}");
        }
        assert_eq!(control_action(&head("x", "hide/k"), "k"), Some("hide"));
        assert_eq!(control_action(&head("x", "hide/z"), "k"), None);
        assert_eq!(control_action(&head("x", "rec-data/k"), "k"), Some("rec-data"));
        for other in ["delete/k", "tuck/k", "rec-start/", "rec-start/k/../x"] {
            assert_eq!(control_action(&head("x", other), "k"), None, "{other}");
        }
        assert_eq!(control_action("GET /hide/k HTTP/1.1\r\n\r\n", "k"), None);
    }
}
