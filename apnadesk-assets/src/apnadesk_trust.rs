//! ApnaDesk saved access ("Always allow this technician").
//!
//! Off unless the person at this PC ticks it. The list is kept and checked by
//! the ApnaDesk service, in a folder that normal programs and remote file
//! transfer cannot write to. Without the service (Store edition) there is no
//! such place, so there is no saved access.
//!
//! Every login carries a proof made with the technician's private key. Whenever
//! anything is missing or wrong, the client is asked to Accept as usual.

use crate::apnadesk_trust_store::*;
use base::message_proto::{login_request, message, LoginRequest, Message};
use hbb_common::{
    bytes::Bytes,
    chrono, get_time, log,
    config::Config,
    sodiumoxide::randombytes::randombytes,
};
use serde_json::json;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

const SIGN_REQUEST: &str = "apnadesk-access-sign:";
/// After the client presses Disconnect, the next connection asks again.
const PAUSE: Duration = Duration::from_secs(10 * 60);
const LOCAL_CLICK_MS: u64 = 10_000;
const LOG_LINES: usize = 200;

struct Session {
    /// Proven key in hex, or empty.
    key: String,
    id: String,
    name: String,
    perms: Perms,
    remote: bool,
    /// Came in without Accept.
    via_saved: bool,
}

lazy_static::lazy_static! {
    static ref SESSIONS: Mutex<HashMap<i32, Session>> = Default::default();
    static ref PAUSED: Mutex<HashMap<String, Instant>> = Default::default();
    static ref MESSAGE: Mutex<(u64, String)> = Default::default();
    /// Held for every read and write of the list.
    static ref FILE: Mutex<()> = Default::default();
}

fn say(text: impl Into<String>) {
    let mut m = MESSAGE.lock().unwrap();
    *m = (m.0 + 1, text.into());
}

// ---- the list ---------------------------------------------------------------

/// Empty when saved access can be used here, else the reason why not.
fn unavailable() -> &'static str {
    if crate::platform::is_root() {
        ""
    } else if hbb_common::config::is_store_app() {
        "Saved access is not available in the Microsoft Store edition, because that edition has \
         no ApnaDesk service to keep the list safe. Click Accept for each session."
    } else {
        "Saved access needs the ApnaDesk service, and it is not running. Install ApnaDesk with \
         its setup file, or restart this PC."
    }
}

fn store_path() -> PathBuf {
    Config::path("apnadesk-access.json")
}

fn log_path() -> PathBuf {
    Config::path("apnadesk-access.log")
}

fn write(store: &Store) -> std::io::Result<()> {
    let path = store_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = path.with_extension("part");
    std::fs::write(&part, store.to_text())?;
    std::fs::rename(&part, &path)
}

fn now() -> i64 {
    get_time() / 1000
}

/// Opens the list, drops expired entries, and saves it if `change` says so.
/// `Err` means the list could not be written.
fn with_store<T>(change: impl FnOnce(&mut Store) -> (T, bool)) -> std::io::Result<T> {
    let _held = FILE.lock().unwrap();
    let text = match std::fs::read_to_string(store_path()) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        // Another program may hold the file for a moment. An empty list here could
        // replace the real one at the next save.
        Err(e) => {
            log::error!("Saved access: the list was not read: {e}");
            return Err(e);
        }
    };
    let mut store = Store::parse(&text);
    let expired = store.tick(now());
    for e in &expired {
        note(&format!("Saved access ran out: {}", who(&e.name, &e.id)));
    }
    let (result, changed) = change(&mut store);
    if changed || !expired.is_empty() {
        if let Err(e) = write(&store) {
            log::error!("Saved access: the list was not written: {e}");
            return Err(e);
        }
    }
    Ok(result)
}

fn who(name: &str, id: &str) -> String {
    format!("{} (ID {})", clean(name), clean(id))
}

/// The dated log that the client can read.
fn note(text: &str) {
    log::info!("Saved access: {text}");
    static LOG: Mutex<()> = Mutex::new(());
    let _held = LOG.lock().unwrap();
    let old = std::fs::read_to_string(log_path()).unwrap_or_default();
    let line = format!("{}  {text}", chrono::Local::now().format("%Y-%m-%d %H:%M"));
    let mut lines: Vec<&str> = old.lines().collect();
    lines.push(&line);
    let from = lines.len().saturating_sub(LOG_LINES);
    if let Err(e) = std::fs::write(log_path(), lines[from..].join("\r\n")) {
        log::error!("Saved access: the log was not written: {e}");
    }
}

// ---- used by a connection on the client's PC ---------------------------------

pub fn nonce() -> Bytes {
    randombytes(NONCE_BYTES).into()
}

/// The key this technician proved, in hex, or empty.
pub fn proven_key(lr: &LoginRequest, nonce: &[u8], secured: bool) -> String {
    if !secured || lr.apnadesk_pk.is_empty() {
        return String::new();
    }
    let own_pk = Config::get_key_pair().1;
    let key = verify(&lr.apnadesk_pk, &lr.apnadesk_sig, nonce, &own_pk, &Config::get_id());
    if key.is_none() {
        log::warn!("Saved access: wrong proof from {}", clean(&lr.my_id));
    }
    key.unwrap_or_default()
}

/// The saved permissions, when this login needs no Accept.
pub fn allow(key: &str, lr: &LoginRequest) -> Option<Perms> {
    if key.is_empty() || !unavailable().is_empty() {
        return None;
    }
    {
        let mut paused = PAUSED.lock().unwrap();
        paused.retain(|_, since| since.elapsed() < PAUSE);
        if paused.contains_key(key) {
            return None;
        }
    }
    // Writes the time of this login too. If the list cannot be written, ask.
    let perms = with_store(|s| {
        let p = s.get(key).map(|e| e.perms);
        (p, p.is_some())
    })
    .ok()??;
    match &lr.union {
        None => Some(perms),
        Some(login_request::Union::FileTransfer(_)) if perms.file => Some(perms),
        // Terminal, camera and port forwarding always ask.
        _ => None,
    }
}

pub fn opened(conn: i32, key: &str, lr: &LoginRequest, perms: Perms, via_saved: bool) {
    crate::server::apnadesk_guard::start_hooks();
    let session = Session {
        key: key.into(),
        id: clean(&lr.my_id),
        name: clean(&lr.my_name),
        perms,
        remote: lr.union.is_none(),
        via_saved,
    };
    if via_saved {
        let kind = if session.remote { "Connected" } else { "File transfer" };
        // After a restart. Windows still asks for its own password or PIN.
        let place = if crate::platform::is_prelogin() { " at the Windows sign-in screen" } else { "" };
        note(&format!("{kind} with saved access{place}: {}", who(&session.name, &session.id)));
    }
    SESSIONS.lock().unwrap().insert(conn, session);
    keep_tray_icon();
}

/// The blinking icon at the clock tells the client that somebody is connected, so
/// it must be there during every session, also after the sign-in or if it was ended.
fn keep_tray_icon() {
    static RUNNING: AtomicBool = AtomicBool::new(false);
    if !crate::is_server() || RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| loop {
        if !crate::check_process("--tray", false) && !crate::platform::is_prelogin() {
            if let Err(e) = crate::platform::run_as_user(vec!["--tray"]) {
                log::warn!("The icon at the clock did not start: {e}");
            }
        }
        std::thread::sleep(Duration::from_secs(10));
        prune();
        if SESSIONS.lock().unwrap().is_empty() {
            RUNNING.store(false, Ordering::SeqCst);
            // A session may have started between the two lines above.
            if SESSIONS.lock().unwrap().is_empty() || RUNNING.swap(true, Ordering::SeqCst) {
                return;
            }
        }
    });
}

/// How many people are in now. The icon at the clock blinks for them.
pub fn people() -> usize {
    crate::server::AUTHED_CONNS.lock().unwrap().len()
}

/// Whether the newest login needs no Accept, so its window can start minimised.
static QUIET: AtomicBool = AtomicBool::new(false);

pub fn set_quiet(on: bool) {
    QUIET.store(on, Ordering::SeqCst);
}

/// The client changed a permission. For a saved technician that is kept.
pub fn perm_changed(conn: i32, name: &str, on: bool) {
    let key = match SESSIONS.lock().unwrap().get_mut(&conn) {
        Some(s) => {
            s.perms.set(name, on);
            // The buttons of a file transfer mean only that transfer.
            if s.remote { s.key.clone() } else { String::new() }
        }
        None => return,
    };
    if key.is_empty() {
        return;
    }
    let failed = with_store(|s| ((), s.set_perm(&key, name, on))).is_err();
    if failed {
        say("The new permissions were not saved for next time. Use Remove access if you want to be safe.");
    }
}

/// The client pressed Disconnect or closed the session window.
pub fn ended_by_client(conn: i32) {
    if let Some(s) = SESSIONS.lock().unwrap().get(&conn) {
        if !s.key.is_empty() {
            PAUSED.lock().unwrap().insert(s.key.clone(), Instant::now());
        }
    }
}

pub fn closed(conn: i32) {
    let session = SESSIONS.lock().unwrap().remove(&conn);
    if let Some(s) = session.filter(|s| s.via_saved) {
        note(&format!("Session ended: {}", who(&s.name, &s.id)));
    }
}

/// Sessions that ended without telling us.
fn prune() {
    let alive: Vec<i32> = crate::server::AUTHED_CONNS.lock().unwrap().iter().map(|c| c.conn_id).collect();
    let gone: Vec<i32> = SESSIONS.lock().unwrap().keys().filter(|c| !alive.contains(c)).copied().collect();
    gone.into_iter().for_each(closed);
}

// ---- buttons on the client's PC ----------------------------------------------

/// The technician's clicks never reach our windows (apnadesk_guard.rs). This is
/// the second lock: while someone is connected, this PC's own mouse or keyboard
/// must have been used just now.
fn clicked_here() -> bool {
    crate::server::AUTHED_CONNS.lock().unwrap().is_empty()
        || crate::server::apnadesk_guard::local_input_within(LOCAL_CLICK_MS)
}

fn save(conn: i32) {
    prune();
    let (key, id, name, perms) = match SESSIONS.lock().unwrap().get(&conn) {
        Some(s) if s.remote => (s.key.clone(), s.id.clone(), s.name.clone(), s.perms),
        _ => return say("Not saved: the session has ended."),
    };
    if !unavailable().is_empty() {
        return say(unavailable());
    }
    if !clicked_here() {
        log::warn!("Saved access: refused, no local input");
        return say("Not saved. Only the person at this PC can do this, with this PC's own mouse or keyboard.");
    }
    let result = with_store(|s| {
        let r = s.save(&key, &id, &name, perms);
        let ok = r.is_ok();
        (r, ok)
    });
    match result {
        Ok(Ok(())) => {
            PAUSED.lock().unwrap().remove(&key);
            note(&format!("Saved for {DAYS} days: {}. Allowed: {}", who(&name, &id), perms.words()));
            say("");
        }
        Ok(Err(why)) => say(why),
        Err(e) => say(format!("Not saved: the list could not be written ({e}).")),
    }
}

fn renew(key: &str) {
    if !clicked_here() {
        return say("Not renewed. Use this PC's own mouse or keyboard.");
    }
    let done = with_store(|s| {
        let ok = s.renew(key);
        (s.get(key).map(|e| who(&e.name, &e.id)).filter(|_| ok), ok)
    });
    match done {
        Ok(Some(name)) => {
            note(&format!("Renewed for {DAYS} days: {name}"));
            say("");
        }
        Ok(None) => say("This technician is not saved any more."),
        Err(e) => say(format!("Not renewed: the list could not be written ({e}).")),
    }
}

/// Always allowed: it can only make this PC safer.
fn remove(key: &str) {
    match with_store(|s| {
        let e = s.remove(key);
        let changed = e.is_some();
        (e, changed)
    }) {
        Ok(Some(e)) => {
            note(&format!("Removed: {}", who(&e.name, &e.id)));
            say("");
        }
        Ok(None) => say(""),
        // Better to lose the whole list than to keep somebody who was removed.
        Err(_) => match std::fs::remove_file(store_path()) {
            Ok(()) => {
                note("The list could not be changed, so every saved technician was removed");
                say("All saved technicians were removed.");
            }
            Err(e) => say(format!(
                "Access could NOT be removed ({e}). Uninstall ApnaDesk or keep this PC offline until this is solved."
            )),
        },
    }
    // Ask again next time even if a login is already on its way.
    PAUSED.lock().unwrap().insert(key.into(), Instant::now());
    let conns: Vec<i32> = SESSIONS
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, s)| s.key == key)
        .map(|(c, _)| *c)
        .collect();
    for c in crate::server::AUTHED_CONNS.lock().unwrap().iter() {
        if conns.contains(&c.conn_id) {
            c.sender
                .send(crate::ipc::Data::Config((END_SESSION.into(), None)))
                .ok();
        }
    }
}

/// Sent to a connection when its technician was removed.
pub const END_SESSION: &str = "apnadesk-access-end";
/// Sent to a connection when the session window is there.
pub const WINDOW_READY: &str = "apnadesk-window-ready";

pub fn command(cmd: &str) -> bool {
    if let Some(conn) = cmd.strip_prefix("access-save=") {
        save(conn.parse().unwrap_or(-1));
    } else if let Some(key) = cmd.strip_prefix("access-renew=") {
        renew(key);
    } else if let Some(key) = cmd.strip_prefix("access-remove=") {
        remove(key);
    } else {
        return false;
    }
    true
}

fn overview() -> String {
    prune();
    let why = unavailable();
    let entries = if why.is_empty() {
        with_store(|s| (s.list().to_vec(), false)).unwrap_or_default()
    } else {
        Vec::new()
    };
    let sessions = SESSIONS.lock().unwrap();
    let saved: Vec<_> = entries
        .iter()
        .map(|e| {
            json!({
                "key": e.key,
                "id": e.id,
                "name": e.name,
                "until": e.expires_at,
                "may": e.perms.words(),
                "on": sessions.values().any(|s| s.key == e.key),
            })
        })
        .collect();
    let open: serde_json::Map<String, serde_json::Value> = sessions
        .iter()
        .map(|(c, s)| {
            let value = json!({"key": s.key, "remote": s.remote, "via": s.via_saved});
            (c.to_string(), value)
        })
        .collect();
    let message = MESSAGE.lock().unwrap();
    json!({
        "why": why,
        "max": MAX_SAVED,
        "days": DAYS,
        "saved": saved,
        "sessions": open,
        "local": crate::server::apnadesk_guard::local_input_within(3_000),
        "message": message.1,
        "message_no": message.0,
    })
    .to_string()
}

pub fn status(key: &str) -> Option<String> {
    if let Some(request) = key.strip_prefix(SIGN_REQUEST) {
        return sign(request);
    }
    if let Some(name) = key.strip_prefix("apnadesk-access-notice:") {
        crate::apnadesk_windows::notify(
            "Connected with saved access",
            &format!("{} is connected to this PC. Click the blinking ApnaDesk icon to see or end it.", clean(name)),
        );
        return Some(String::new());
    }
    if let Some(name) = key.strip_prefix("apnadesk-session-notice:") {
        crate::apnadesk_windows::notify(
            "Session started",
            &format!("{} is connected. Click the blinking ApnaDesk icon to chat, record or disconnect.", clean(name)),
        );
        return Some(String::new());
    }
    match key {
        "apnadesk-access-quiet" => Some(if QUIET.load(Ordering::SeqCst) { "Y" } else { "N" }.into()),
        "apnadesk-access" => Some(overview()),
        "apnadesk-access-log" => Some(std::fs::read_to_string(log_path()).unwrap_or_default()),
        _ => None,
    }
}

// ---- on the technician's PC ----------------------------------------------------

/// Runs in the process that owns the device key. Returns `public key:signature`.
fn sign(request: &str) -> Option<String> {
    let mut parts = request.splitn(3, ':');
    let nonce = decode(parts.next()?)?;
    let client_pk = decode(parts.next()?)?;
    let client_id = parts.next()?;
    let (secret, pk) = Config::get_key_pair();
    let signature = prove(&secret, &nonce, &client_pk, client_id)?;
    Some(format!("{}:{}", encode(&pk), encode(&signature)))
}

/// Adds the proof to a login. `client_pk` is the key of the PC at the other end,
/// known only on an encrypted connection whose identity was checked. On any
/// problem the login goes out without a proof and the client has to Accept.
pub async fn add_proof(login: &mut Message, nonce: &[u8], client_pk: Option<&[u8]>) {
    let (Some(client_pk), Some(message::Union::LoginRequest(lr))) =
        (client_pk, login.union.as_mut())
    else {
        return;
    };
    if nonce.len() != NONCE_BYTES {
        return; // the other PC has an older version
    }
    let request = format!("{SIGN_REQUEST}{}:{}:{}", encode(nonce), encode(client_pk), lr.username);
    let answer = crate::ipc::get_config_async(&request, 2_000).await.ok().flatten();
    let proof = answer.as_deref().and_then(|a| a.split_once(':'));
    match proof.and_then(|(pk, sig)| Some((decode(pk)?, decode(sig)?))) {
        Some((pk, sig)) => {
            lr.apnadesk_pk = pk.into();
            lr.apnadesk_sig = sig.into();
        }
        None => log::warn!("Saved access: this PC's ApnaDesk service gave no proof"),
    }
}
