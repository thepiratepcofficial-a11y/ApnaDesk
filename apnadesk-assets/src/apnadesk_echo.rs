//! ApnaDesk echo cancellation for voice calls, for people without a headset.
//!
//! What this PC plays (the "far" sound) is copied here just before it goes to
//! the speaker. The microphone hears it again through the air. WebRTC's AEC3
//! learns that path and removes it, so the other person does not hear
//! themselves. It works the same on the technician's and the client's PC.

use crate::audio_resampler::{AudioResampler, AudioResamplerConfig};
use aec3::voip::VoipAec3;
use hbb_common::log;
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Mutex,
    },
};

/// Both sides are cut into 10 ms pieces.
const PIECES_PER_SECOND: usize = 100;
/// If nobody collects the far sound, keep only this much of it.
const KEEP_MS: usize = 500;
/// Used only if AEC3 cannot start: while the speaker is loud, the microphone is
/// turned down to this level (half-duplex).
const DUCK: f32 = 0.03;
const DUCK_LEVEL: f32 = 0.004;
const DUCK_HOLD: usize = 25;

struct Far {
    id: usize,
    rate: u32,
    channels: usize,
    /// Mono samples at `rate`.
    samples: VecDeque<f32>,
}

static FAR: Mutex<Vec<Far>> = Mutex::new(Vec::new());
static WANTED: AtomicBool = AtomicBool::new(false);
static NEXT_ID: AtomicUsize = AtomicUsize::new(1);

/// Handle for one speaker stream. Sound is copied only during a voice call.
pub struct FarStream(usize, crate::apnadesk_record_audio::Tap);

impl FarStream {
    pub fn new(rate: u32, channels: u16) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut far) = FAR.lock() {
            far.push(Far {
                id,
                rate,
                channels: channels.max(1) as usize,
                samples: VecDeque::with_capacity(rate as usize * KEEP_MS / 1000 + 1),
            });
        }
        Self(id, crate::apnadesk_record_audio::Tap::new(rate, channels))
    }

    pub fn played(&self, samples: impl ExactSizeIterator<Item = f32> + Clone) {
        self.1.add(samples.clone());
        if !WANTED.load(Ordering::Relaxed) {
            return;
        }
        let Ok(mut far) = FAR.lock() else {
            return;
        };
        let Some(f) = far.iter_mut().find(|f| f.id == self.0) else {
            return;
        };
        let (mut sum, mut n) = (0.0, 0);
        for s in samples {
            sum += s;
            n += 1;
            if n == f.channels {
                f.samples.push_back(sum / n as f32);
                (sum, n) = (0.0, 0);
            }
        }
        let keep = f.rate as usize * KEEP_MS / 1000;
        while f.samples.len() > keep {
            f.samples.pop_front();
        }
    }
}

impl Drop for FarStream {
    fn drop(&mut self) {
        if let Ok(mut far) = FAR.lock() {
            far.retain(|f| f.id != self.0);
        }
    }
}

struct Source {
    id: usize,
    rate: u32,
    resampler: Option<AudioResampler>,
    /// Mono samples at the microphone's rate.
    ready: VecDeque<f32>,
}

pub struct EchoCanceller {
    rate: usize,
    channels: usize,
    aec: Option<VoipAec3>,
    sources: Vec<Source>,
    piece: Vec<f32>,
    out: Vec<f32>,
    duck: usize,
    failed: bool,
}

impl EchoCanceller {
    /// `rate` and `channels` of the microphone packets, 10 ms each.
    pub fn new(rate: u32, channels: u16) -> Self {
        let (rate, channels) = (rate as usize, channels.max(1) as usize);
        if let Ok(mut far) = FAR.lock() {
            far.iter_mut().for_each(|f| f.samples.clear());
        }
        WANTED.store(true, Ordering::SeqCst);
        let aec = VoipAec3::builder(rate, 1, channels)
            .enable_high_pass(true)
            .enable_noise_suppression(true)
            .build()
            .map_err(|e| log::error!("Echo canceller did not start, using half-duplex: {e}"))
            .ok();
        log::info!(
            "Echo canceller: {rate} Hz, {channels} channel(s), full duplex: {}",
            aec.is_some()
        );
        Self {
            rate,
            channels,
            aec,
            sources: Vec::new(),
            piece: vec![0.0; rate / PIECES_PER_SECOND],
            out: vec![0.0; rate / PIECES_PER_SECOND * channels],
            duck: 0,
            failed: false,
        }
    }

    /// Takes what was played since the last call, converted to our rate.
    fn collect(&mut self) {
        let mut fresh: Vec<(usize, u32, Vec<f32>)> = Vec::new();
        if let Ok(mut far) = FAR.lock() {
            for f in far.iter_mut() {
                fresh.push((f.id, f.rate, f.samples.drain(..).collect()));
            }
        }
        let rate = self.rate as u32;
        self.sources
            .retain(|s| fresh.iter().any(|(id, r, _)| *id == s.id && *r == s.rate));
        for (id, r, samples) in fresh {
            if !self.sources.iter().any(|s| s.id == id) {
                let resampler = (r != rate)
                    .then(|| {
                        AudioResampler::new(AudioResamplerConfig {
                            input_rate: r,
                            output_rate: rate,
                            channels: 1,
                        })
                        .map_err(|e| log::error!("Echo canceller resampler: {e}"))
                        .ok()
                    })
                    .flatten();
                self.sources.push(Source {
                    id,
                    rate: r,
                    resampler,
                    ready: VecDeque::new(),
                });
            }
            let Some(s) = self.sources.iter_mut().find(|s| s.id == id) else {
                continue;
            };
            match s.resampler.as_mut() {
                Some(re) if !samples.is_empty() => {
                    if let Ok(v) = re.process(&samples) {
                        s.ready.extend(v);
                    }
                }
                None if r == rate => s.ready.extend(samples),
                _ => {}
            }
        }
    }

    /// Cleans one 10 ms microphone packet.
    pub fn process(&mut self, mic: &[f32]) -> &[f32] {
        self.collect();
        let n = self.piece.len();
        let mut loud = false;
        // Usually one piece per packet; more after a hiccup, none in between.
        while self.sources.iter().any(|s| s.ready.len() >= n) {
            for (i, p) in self.piece.iter_mut().enumerate() {
                *p = 0.0;
                for s in self.sources.iter() {
                    if s.ready.len() >= n {
                        *p += s.ready[i];
                    }
                }
                *p = p.clamp(-1.0, 1.0);
            }
            for s in self.sources.iter_mut().filter(|s| s.ready.len() >= n) {
                s.ready.drain(..n);
            }
            loud |= self.piece.iter().map(|x| x * x).sum::<f32>() / n as f32
                > DUCK_LEVEL * DUCK_LEVEL;
            if let Some(aec) = self.aec.as_mut() {
                aec.handle_render_frame(&self.piece).ok();
            }
        }
        if mic.len() == self.out.len() {
            if let Some(aec) = self.aec.as_mut() {
                match aec.process_capture_frame(mic, false, &mut self.out) {
                    Ok(_) => return &self.out,
                    Err(e) if !self.failed => {
                        self.failed = true;
                        log::error!("Echo canceller: {e}");
                    }
                    Err(_) => {}
                }
            }
        }
        self.duck = if loud { DUCK_HOLD } else { self.duck.saturating_sub(1) };
        let gain = if self.duck > 0 { DUCK } else { 1.0 };
        self.out.clear();
        self.out.extend(mic.iter().map(|x| x * gain));
        self.out.resize(self.piece.len() * self.channels, 0.0);
        &self.out
    }
}

impl Drop for EchoCanceller {
    fn drop(&mut self) {
        WANTED.store(false, Ordering::SeqCst);
        if let Ok(mut far) = FAR.lock() {
            far.iter_mut().for_each(|f| f.samples.clear());
        }
    }
}
