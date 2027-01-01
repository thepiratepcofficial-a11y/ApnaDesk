//! ApnaDesk voice call devices: remembers the chosen microphone and speaker,
//! falls back to the Windows default, follows devices that are plugged in or
//! pulled out during a call, mutes, and keeps a plain message when one fails.

use crate::audio_service::{get_voice_call_input_device, set_voice_call_input_device};
use cpal::traits::{DeviceTrait, HostTrait};
use hbb_common::{config::LocalConfig, log};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Mutex, Weak,
    },
    time::Duration,
};

/// Written by apply-patches.py from apnadesk-assets/VERSION.
pub const APP_VERSION: &str = include_str!("apnadesk_version.txt");
const MIC: &str = "apnadesk-voice-mic";
const SPEAKER: &str = "apnadesk-voice-speaker";
const ERROR: &str = "apnadesk-voice-error";
const COMMAND: &str = "apnadesk:";
const CHECK_EVERY: Duration = Duration::from_secs(2);

static ACTIVE: AtomicBool = AtomicBool::new(false);
static WATCHING: AtomicBool = AtomicBool::new(false);
static MUTED: AtomicBool = AtomicBool::new(false);
static OUTPUT_CHANGES: AtomicUsize = AtomicUsize::new(0);
static LAST_ERROR: Mutex<String> = Mutex::new(String::new());

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// In a call without a microphone, the audio service would send this PC's own
/// sound. That contains the other person's voice, so they would hear themselves.
pub fn silent() -> bool {
    muted() || (active() && get_voice_call_input_device().map_or(true, |d| d.is_empty()))
}

pub fn muted() -> bool {
    MUTED.load(Ordering::Relaxed)
}

fn set_error(text: String) {
    if let Ok(mut e) = LAST_ERROR.lock() {
        if *e != text {
            if !text.is_empty() {
                log::warn!("Voice call: {text}");
            }
            *e = text;
        }
    }
}

/// Called with the result of every attempt to open the capture device.
pub fn capture_result(error: Option<String>) {
    if !ACTIVE.load(Ordering::SeqCst) {
        return;
    }
    let Some(error) = error else {
        return set_error(String::new());
    };
    log::error!("Voice call microphone: {error}");
    let mic = get_voice_call_input_device().unwrap_or_default();
    set_error(format!(
        "The microphone \"{mic}\" could not start. In Windows Settings > Privacy & security > \
         Microphone, turn on access for desktop apps, or choose another microphone."
    ));
}

/// The saved microphone if it is connected, else the Windows default.
fn preferred_input() -> Option<String> {
    let saved = LocalConfig::get_option(MIC);
    if !saved.is_empty() {
        if let Ok(mut devices) = cpal::default_host().input_devices() {
            if devices.any(|d| d.name().map_or(false, |n| n == saved)) {
                return Some(saved);
            }
        }
    }
    crate::get_default_sound_input()
}

/// Starts voice call capture. `None` means this PC has no microphone; the call
/// still works for listening, and starts sending once one is connected.
pub fn begin() -> Option<String> {
    MUTED.store(false, Ordering::SeqCst);
    ACTIVE.store(true, Ordering::SeqCst);
    set_error(String::new());
    let mic = preferred_input();
    log::info!("Voice call started, microphone: {mic:?}");
    if mic.is_none() {
        set_error("No microphone was found. Connect one and it will be used automatically.".into());
    }
    set_voice_call_input_device(mic.clone(), false);
    if !WATCHING.swap(true, Ordering::SeqCst) {
        std::thread::spawn(watch_input);
    }
    mic
}

pub fn end() {
    ACTIVE.store(false, Ordering::SeqCst);
    MUTED.store(false, Ordering::SeqCst);
    set_error(String::new());
}

fn watch_input() {
    loop {
        std::thread::sleep(CHECK_EVERY);
        if !ACTIVE.load(Ordering::SeqCst) {
            WATCHING.store(false, Ordering::SeqCst);
            // A call may have started between the check and the line above.
            if !ACTIVE.load(Ordering::SeqCst) || WATCHING.swap(true, Ordering::SeqCst) {
                return;
            }
        }
        let current = get_voice_call_input_device();
        if current.as_deref() == Some("") {
            continue; // the user chose "System Sound"
        }
        match preferred_input() {
            Some(want) if current.as_deref() != Some(want.as_str()) => {
                if ACTIVE.load(Ordering::SeqCst) {
                    log::info!("Voice call microphone changed: {current:?} -> {want}");
                    set_error(String::new());
                    set_voice_call_input_device(Some(want), true);
                }
            }
            None => set_error(
                "The microphone was disconnected. Connect one and it will be used automatically."
                    .into(),
            ),
            _ => {}
        }
    }
}

fn find_output(name: &str) -> Option<cpal::Device> {
    cpal::default_host()
        .output_devices()
        .ok()?
        .find(|d| d.name().map_or(false, |n| n == name))
}

/// The saved speaker if it is connected, else the Windows default.
pub fn output_device() -> Option<cpal::Device> {
    let saved = LocalConfig::get_option(SPEAKER);
    if !saved.is_empty() {
        if let Some(d) = find_output(&saved) {
            return Some(d);
        }
    }
    cpal::default_host().default_output_device()
}

pub fn output_changes() -> usize {
    OUTPUT_CHANGES.load(Ordering::Relaxed)
}

/// Runs while an audio player is alive and tells it to reopen on a new speaker.
pub fn watch_output(alive: Weak<()>) {
    std::thread::spawn(move || {
        let name = || output_device().and_then(|d| d.name().ok());
        let mut last = name();
        while alive.upgrade().is_some() {
            std::thread::sleep(CHECK_EVERY);
            let now = name();
            if now.is_some() && now != last {
                log::info!("Speaker changed: {last:?} -> {now:?}");
                last = now;
                OUTPUT_CHANGES.fetch_add(1, Ordering::Relaxed);
            }
        }
    });
}

/// Requests from the call buttons. They use the existing "voice call input"
/// message, so the generated Flutter bridge does not change.
/// Returns false when `value` is a plain microphone name.
pub fn command(value: &str) -> bool {
    let Some(cmd) = value.strip_prefix(COMMAND) else {
        LocalConfig::set_option(MIC.into(), value.into());
        return false;
    };
    if crate::apnadesk_trust::command(cmd) || crate::apnadesk_record::command(cmd) {
        return true;
    }
    if let Some(name) = cmd.strip_prefix("speaker=") {
        LocalConfig::set_option(SPEAKER.into(), name.into());
    } else {
        MUTED.store(
            cmd == "mute" && ACTIVE.load(Ordering::SeqCst),
            Ordering::SeqCst,
        );
    }
    true
}

pub fn status(key: &str) -> Option<String> {
    match key {
        SPEAKER => Some(LocalConfig::get_option(SPEAKER)),
        ERROR => LAST_ERROR.lock().ok().map(|e| e.clone()),
        "apnadesk-voice-muted" => Some(if muted() { "Y" } else { "N" }.into()),
        "apnadesk-sound-outputs" => {
            // Not on the UI thread: it uses a different COM mode.
            std::thread::spawn(|| {
                cpal::default_host()
                    .output_devices()
                    .map(|all| all.filter_map(|d| d.name().ok()).collect::<Vec<_>>())
                    .unwrap_or_default()
                    .join("\n")
            })
            .join()
            .ok()
        }
        "apnadesk-class-ready" => {
            Some(if hbb_common::apnadesk_tunnel::is_set_up() { "Y" } else { "N" }.into())
        }
        "apnadesk-version" => Some(APP_VERSION.trim().into()),
        "apnadesk-windows:hide-app" | "apnadesk-windows:show" | "apnadesk-windows:tuck" => {
            crate::apnadesk_windows::act(key.rsplit(':').next().unwrap_or_default());
            Some(String::new())
        }
        _ => crate::apnadesk_trust::status(key).or_else(|| crate::apnadesk_record::status(key)),
    }
}
