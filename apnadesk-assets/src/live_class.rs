//! ApnaDesk Live Class launcher: `ApnaDesk.exe --live-class host` or
//! `ApnaDesk.exe --live-class student <host ID>`.
//! Runs as its own process and never touches remote control sessions.

use hbb_common::{
    anyhow::{anyhow, bail},
    apnadesk_tunnel::{is_set_up, Tunnel},
    base64::{engine::general_purpose::STANDARD, Engine as _},
    config::{Config, RENDEZVOUS_SERVERS},
    log,
    sodiumoxide::crypto::sign,
    tokio::{self, net::TcpListener},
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
    let nonce = tunnel.challenge().await.map_err(|e| {
        log::error!("Live class challenge: {e:#}");
        anyhow!("The class server cannot be reached. Check your internet and try again.")
    })?;
    let request = format!("{SIGN_REQUEST}{nonce}");
    let answer = crate::ipc::get_config_async(&request, 3_000)
        .await
        .ok()
        .flatten()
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
    let url = format!(
        "http://127.0.0.1:{}/#role={}&id={}&pk={}&sig={}&nonce={}&host={}&app={}",
        listener.local_addr()?.port(),
        if host { "host" } else { "student" },
        escape(id),
        escape(pk),
        escape(sig),
        nonce,
        escape(host_id),
        escape(crate::apnadesk_voice::APP_VERSION.trim())
    );
    open_window(&url)?;
    tunnel.serve(listener).await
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
        ])
        .spawn()?;
    Ok(())
}
