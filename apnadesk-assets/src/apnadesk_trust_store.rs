//! ApnaDesk saved access: the list of technicians a client always allows, and
//! the proof a technician's app must give. No I/O and no Windows calls here, so
//! every rule can be tested on its own.

use hbb_common::sodiumoxide::crypto::sign;
use serde_derive::{Deserialize, Serialize};

pub const MAX_SAVED: usize = 2;
pub const DAYS: i64 = 30;
pub const DAY: i64 = 24 * 60 * 60;
pub const NONCE_BYTES: usize = 32;
/// Makes this signature useless for anything else, Live Class included.
const PREFIX: &[u8] = b"ApnaDesk-SavedAccess-v1\0";

/// What the technician may do. The names are the ones of the session window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Perms {
    pub keyboard: bool,
    pub clipboard: bool,
    pub audio: bool,
    pub file: bool,
    pub restart: bool,
    pub recording: bool,
}

impl Perms {
    pub fn set(&mut self, name: &str, on: bool) -> bool {
        let field = match name {
            "keyboard" => &mut self.keyboard,
            "clipboard" => &mut self.clipboard,
            "audio" => &mut self.audio,
            "file" => &mut self.file,
            "restart" => &mut self.restart,
            "recording" => &mut self.recording,
            // Block input and privacy mode are never part of saved access.
            _ => return false,
        };
        *field = on;
        true
    }

    pub fn words(&self) -> String {
        let mut all = vec!["see the screen"];
        for (on, word) in [
            (self.keyboard, "use mouse and keyboard"),
            (self.file, "copy files"),
            (self.clipboard, "use the clipboard"),
            (self.audio, "hear sound"),
            (self.recording, "record"),
            (self.restart, "restart the PC"),
        ] {
            if on {
                all.push(word);
            }
        }
        all.join(", ")
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    /// The technician's public key in hex. This is what is trusted.
    pub key: String,
    /// For the client to read only. Both can be changed by the technician.
    pub id: String,
    pub name: String,
    pub saved_at: i64,
    pub expires_at: i64,
    pub perms: Perms,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Store {
    /// The latest time seen, so setting the clock back gives no extra days.
    clock: i64,
    entries: Vec<Entry>,
}

impl Store {
    /// Anything unreadable means: nobody is saved.
    pub fn parse(text: &str) -> Self {
        let mut store: Self = serde_json::from_str(text).unwrap_or_default();
        store.entries.retain(|e| decode_key(&e.key).is_some());
        store.entries.truncate(MAX_SAVED);
        store
    }

    pub fn to_text(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Call first with the PC's time. Drops and returns expired entries.
    pub fn tick(&mut self, system: i64) -> Vec<Entry> {
        if self.clock > system + 2 * DAY {
            // The clock is or was wrong, so no end date can be trusted.
            self.clock = system;
            return std::mem::take(&mut self.entries);
        }
        self.clock = self.clock.max(system);
        let now = self.clock;
        // An end more than 30 days away was not written by this app.
        let ok = |e: &Entry| e.expires_at > now && e.expires_at <= now + DAYS * DAY;
        let gone = self.entries.iter().filter(|e| !ok(e)).cloned().collect();
        self.entries.retain(ok);
        gone
    }

    pub fn list(&self) -> &[Entry] {
        &self.entries
    }

    pub fn get(&self, key: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| !key.is_empty() && e.key == key)
    }

    pub fn save(&mut self, key: &str, id: &str, name: &str, perms: Perms) -> Result<(), String> {
        if decode_key(key).is_none() {
            return Err("This technician's ApnaDesk did not prove its key.".into());
        }
        if self.get(key).is_none() && self.entries.len() >= MAX_SAVED {
            return Err(format!(
                "You already have {MAX_SAVED} saved technicians. Remove one first."
            ));
        }
        self.remove(key);
        self.entries.push(Entry {
            key: key.into(),
            id: clean(id),
            name: clean(name),
            saved_at: self.clock,
            expires_at: self.clock + DAYS * DAY,
            perms,
        });
        Ok(())
    }

    pub fn renew(&mut self, key: &str) -> bool {
        let end = self.clock + DAYS * DAY;
        match self.entries.iter_mut().find(|e| e.key == key) {
            Some(e) => {
                e.expires_at = end;
                true
            }
            None => false,
        }
    }

    pub fn remove(&mut self, key: &str) -> Option<Entry> {
        let i = self.entries.iter().position(|e| e.key == key)?;
        Some(self.entries.remove(i))
    }

    /// Returns true when something changed.
    pub fn set_perm(&mut self, key: &str, name: &str, on: bool) -> bool {
        match self.entries.iter_mut().find(|e| e.key == key) {
            Some(e) => {
                let old = e.perms;
                e.perms.set(name, on) && e.perms != old
            }
            None => false,
        }
    }
}

/// Text from the other PC, made safe to show in a list and in the log.
pub fn clean(text: &str) -> String {
    // Also marks that would show the rest of the line in another order.
    let hidden = |c: char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let s: String = text
        .chars()
        .filter(|c| !c.is_control() && !hidden(*c))
        .take(48)
        .collect();
    s.trim().to_owned()
}

pub fn encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn decode(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

fn decode_key(key: &str) -> Option<sign::PublicKey> {
    sign::PublicKey::from_slice(&decode(key)?)
}

/// The signed text: this one connection (nonce), and the PC that the technician
/// really dialled (its key and ID). So a third PC cannot pass a proof on.
fn message(nonce: &[u8], client_pk: &[u8], client_id: &str) -> Option<Vec<u8>> {
    (nonce.len() == NONCE_BYTES && client_pk.len() == sign::PUBLICKEYBYTES && !client_id.is_empty())
        .then(|| [PREFIX, nonce, client_pk, client_id.as_bytes()].concat())
}

pub fn prove(secret: &[u8], nonce: &[u8], client_pk: &[u8], client_id: &str) -> Option<Vec<u8>> {
    let secret = sign::SecretKey::from_slice(secret)?;
    let text = message(nonce, client_pk, client_id)?;
    Some(sign::sign_detached(&text, &secret).to_bytes().to_vec())
}

/// The technician's key in hex, only if the proof is right.
pub fn verify(
    pk: &[u8],
    signature: &[u8],
    nonce: &[u8],
    client_pk: &[u8],
    client_id: &str,
) -> Option<String> {
    let key = sign::PublicKey::from_slice(pk)?;
    let signature = sign::Signature::from_bytes(signature).ok()?;
    let text = message(nonce, client_pk, client_id)?;
    sign::verify_detached(&signature, &text, &key).then(|| encode(pk))
}
