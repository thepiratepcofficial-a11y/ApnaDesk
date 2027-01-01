//! ApnaDesk: rings on the client's PC while a voice call waits for an answer.
//! It runs in the session window's process, so it also stops when that ends.

use hbb_common::log;
use std::{f32::consts::TAU, sync::Mutex, sync::OnceLock};
use winapi::um::playsoundapi::{PlaySoundW, SND_ASYNC, SND_LOOP, SND_MEMORY, SND_NODEFAULT};

const RATE: u32 = 22_050;
const SECONDS: f32 = 3.0;

/// Starts or stops the ring. Call it after every change; it knows its state.
pub fn update(ringing: bool) {
    static RINGING: Mutex<bool> = Mutex::new(false);
    let mut now = RINGING.lock().unwrap_or_else(|e| e.into_inner());
    if *now == ringing {
        return;
    }
    *now = ringing;
    unsafe {
        if ringing {
            static SOUND: OnceLock<Vec<u8>> = OnceLock::new(); // must live while it plays
            let wav = SOUND.get_or_init(melody);
            let flags = SND_MEMORY | SND_ASYNC | SND_LOOP | SND_NODEFAULT;
            if PlaySoundW(wav.as_ptr() as _, std::ptr::null_mut(), flags) == 0 {
                log::warn!("The ringtone could not play: {}", std::io::Error::last_os_error());
            }
        } else {
            PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0);
        }
    }
}

/// One round of our own ringtone as a WAV file: two rising runs, then a pause.
fn melody() -> Vec<u8> {
    const RUN: [f32; 6] = [659.3, 784.0, 987.8, 784.0, 987.8, 1174.7];
    let mut mix = vec![0f32; (RATE as f32 * SECONDS) as usize];
    for (run, offset) in [0.0, 1.0].into_iter().enumerate() {
        for (i, note) in RUN.iter().enumerate() {
            let start = ((offset + i as f32 * 0.13) * RATE as f32) as usize;
            let len = (0.45 * RATE as f32) as usize;
            for n in 0..len.min(mix.len() - start) {
                let t = n as f32 / RATE as f32;
                let fade = (t / 0.005).min(1.0) * (-t * 7.0).exp() * (1.0 - n as f32 / len as f32);
                let tone = (TAU * note * t).sin() + 0.35 * (TAU * note * 2.0 * t).sin();
                mix[start + n] += tone * fade * if run == 0 { 0.34 } else { 0.4 };
            }
        }
    }
    let data = mix.len() as u32 * 2;
    let mut wav = Vec::with_capacity(44 + data as usize);
    wav.extend(b"RIFF");
    wav.extend((36 + data).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes()); // PCM
    wav.extend(1u16.to_le_bytes()); // mono
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 2).to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(data.to_le_bytes());
    for s in mix {
        wav.extend(((s.clamp(-1.0, 1.0) * 32_000.0) as i16).to_le_bytes());
    }
    wav
}
