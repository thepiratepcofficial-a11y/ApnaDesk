//! ApnaDesk: the sound of a recording. It mixes what this PC plays (the other
//! person) with what it sends (this PC's microphone, after echo cancelling and
//! mute) and gives the result to the running recordings, 20 ms at a time.

use crate::audio_resampler::{AudioResampler, AudioResamplerConfig};
use hbb_common::log;
use magnum_opus::{Application, Bitrate, Channels, Encoder};
use scrap::record::apnadesk_state;
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

const RATE: u32 = 48_000;
const FRAME: usize = 960;
const FRAME_TIME: Duration = Duration::from_millis(20);
/// Wait for this much before a source starts, because sound arrives in bursts.
const CUSHION: usize = FRAME * 3;
const TOO_MUCH: usize = FRAME * 15;
const HEARD: f32 = 0.003;

struct Source {
    id: usize,
    rate: u32,
    channels: usize,
    raw: VecDeque<f32>,
}

static SOURCES: Mutex<Vec<Source>> = Mutex::new(Vec::new());
static RUNNING: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicUsize = AtomicUsize::new(1);

/// One place where sound passes by. Costs nothing while nothing is recorded.
pub struct Tap(usize);

impl Tap {
    pub fn new(rate: u32, channels: u16) -> Self {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut all) = SOURCES.lock() {
            all.push(Source {
                id,
                rate,
                channels: channels.max(1) as usize,
                raw: VecDeque::new(),
            });
        }
        Self(id)
    }

    pub fn add(&self, samples: impl Iterator<Item = f32>) {
        if !RUNNING.load(Ordering::Relaxed) {
            return;
        }
        if let Ok(mut all) = SOURCES.lock() {
            if let Some(s) = all.iter_mut().find(|s| s.id == self.0) {
                s.raw.extend(samples);
                let keep = s.rate as usize * s.channels; // one second
                while s.raw.len() > keep {
                    s.raw.drain(..s.channels);
                }
            }
        }
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        if let Ok(mut all) = SOURCES.lock() {
            all.retain(|s| s.id != self.0);
        }
    }
}

/// Called when a recording starts. Ends by itself after the last one.
pub fn start() {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Ok(mut all) = SOURCES.lock() {
        all.iter_mut().for_each(|s| s.raw.clear());
    }
    let spawned = std::thread::Builder::new()
        .name("apnadesk-record-sound".into())
        .spawn(|| loop {
            if let Err(e) = run() {
                log::error!("Recording has no sound: {e}");
                RUNNING.store(false, Ordering::SeqCst);
                return;
            }
            RUNNING.store(false, Ordering::SeqCst);
            // A new recording may have started just now.
            if !apnadesk_state::is_busy() || RUNNING.swap(true, Ordering::SeqCst) {
                return;
            }
        });
    if let Err(e) = spawned {
        log::error!("Recording has no sound: {e}");
        RUNNING.store(false, Ordering::SeqCst);
    }
}

struct Lane {
    id: usize,
    resampler: Option<AudioResampler>,
    ready: VecDeque<f32>,
    playing: bool,
}

#[derive(Default)]
struct Mixer {
    lanes: Vec<Lane>,
}

impl Mixer {
    fn collect(&mut self) {
        let mut fresh = Vec::new();
        if let Ok(mut all) = SOURCES.lock() {
            for s in all.iter_mut() {
                let n = s.raw.len() / s.channels * s.channels;
                let mono: Vec<f32> = s
                    .raw
                    .drain(..n)
                    .collect::<Vec<_>>()
                    .chunks_exact(s.channels)
                    .map(|c| c.iter().sum::<f32>() / c.len() as f32)
                    .collect();
                fresh.push((s.id, s.rate, mono));
            }
        }
        self.lanes.retain(|l| fresh.iter().any(|f| f.0 == l.id));
        for (id, rate, mono) in fresh {
            if !self.lanes.iter().any(|l| l.id == id) {
                let resampler = if rate == RATE {
                    None
                } else {
                    match AudioResampler::new(AudioResamplerConfig {
                        input_rate: rate,
                        output_rate: RATE,
                        channels: 1,
                    }) {
                        Ok(r) => Some(r),
                        Err(e) => {
                            log::error!("Recording: sound at {rate} Hz cannot be used: {e}");
                            continue;
                        }
                    }
                };
                self.lanes.push(Lane {
                    id,
                    resampler,
                    ready: VecDeque::new(),
                    playing: false,
                });
            }
            let Some(l) = self.lanes.iter_mut().find(|l| l.id == id) else {
                continue;
            };
            if mono.is_empty() {
                continue;
            }
            match l.resampler.as_mut() {
                Some(r) => {
                    if let Ok(v) = r.process(&mono) {
                        l.ready.extend(v);
                    }
                }
                None => l.ready.extend(mono),
            }
            if l.ready.len() > TOO_MUCH {
                let extra = l.ready.len() - CUSHION;
                l.ready.drain(..extra);
            }
        }
    }

    fn mix(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        for l in &mut self.lanes {
            if !l.playing && l.ready.len() < CUSHION {
                continue;
            }
            l.playing = l.ready.len() >= out.len();
            let n = out.len().min(l.ready.len());
            for (o, s) in out.iter_mut().zip(l.ready.drain(..n)) {
                *o += s;
            }
        }
        for o in out.iter_mut() {
            *o = o.clamp(-1.0, 1.0);
        }
    }
}

fn run() -> Result<(), String> {
    let mut encoder = Encoder::new(RATE, Channels::Mono, Application::Audio).map_err(|e| e.to_string())?;
    encoder.set_bitrate(Bitrate::Bits(64_000)).ok();
    let mut mixer = Mixer::default();
    let mut frame = vec![0.0; FRAME];
    let mut next = Instant::now();
    let mut idle_since: Option<Instant> = None;
    loop {
        // Between two files, for example after the resolution changed, keep going.
        if apnadesk_state::is_busy() {
            idle_since = None;
        } else if idle_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(3) {
            return Ok(());
        }
        next += FRAME_TIME;
        let now = Instant::now();
        if let Some(wait) = next.checked_duration_since(now) {
            std::thread::sleep(wait);
        } else if now.duration_since(next) > Duration::from_secs(1) {
            next = now; // the PC was asleep
        }
        mixer.collect();
        mixer.mix(&mut frame);
        let heard = frame.iter().any(|s| s.abs() > HEARD);
        let packet = encoder
            .encode_vec_float(&frame, 1500)
            .map_err(|e| e.to_string())?;
        // What comes out now was heard about a cushion ago.
        let delay = Duration::from_micros((CUSHION as u64 + FRAME as u64) * 1_000_000 / RATE as u64);
        apnadesk_state::sound(&packet, next.checked_sub(delay).unwrap_or(next), heard);
    }
}
