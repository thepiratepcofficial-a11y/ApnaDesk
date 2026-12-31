//! ApnaDesk: remembers what the screen recorder is doing, so the windows can
//! show a timer, "Saved to ...", or the reason why nothing was saved. It also
//! hands the sound to every file that is being written.
use super::apnadesk_mkv::Mkv;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Default)]
struct State {
    armed: Option<Instant>,
    active: HashMap<String, Instant>,
    /// Counts finished recordings, so a window can see that a new one arrived.
    results: usize,
    saved: String,
    error: String,
    note: String,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static FILES: Mutex<Vec<Arc<Mutex<Mkv>>>> = Mutex::new(Vec::new());

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(s.get_or_insert_with(State::default))
}

/// Recording was switched on; no picture has been written yet.
pub fn armed() {
    with(|s| {
        s.armed = Some(Instant::now());
        s.error.clear();
        s.note.clear();
    });
}

/// Recording was switched off before any picture was written.
pub fn disarmed() {
    with(|s| {
        if s.armed.take().is_some() && s.active.is_empty() {
            s.results += 1;
            s.saved.clear();
            s.error = "Nothing was recorded, because no picture arrived. Try again.".into();
        }
    });
}

pub fn started(path: &str) {
    with(|s| {
        s.armed = None;
        s.active.insert(path.to_owned(), Instant::now());
    });
}

pub fn finished(path: &str, kept: bool, heard: bool) {
    with(|s| {
        let long = s
            .active
            .remove(path)
            .map_or(false, |t| t.elapsed() > Duration::from_secs(1));
        s.results += 1;
        if kept {
            s.saved = path.to_owned();
            s.error.clear();
            s.note = if heard {
                ""
            } else {
                "It has no sound, because nothing was heard. Voices are recorded during a voice call."
            }
            .into();
        } else {
            s.saved.clear();
            s.error = if long {
                "The recording could not be written. Check the free space on this PC."
            } else {
                "The recording was shorter than one second, so it was not saved."
            }
            .into();
        }
    });
}

pub fn failed(path: &str, why: &str) {
    with(|s| {
        s.armed = None;
        s.active.remove(path);
        s.results += 1;
        s.saved.clear();
        s.error = format!("The recording did not start: {why}");
    });
}

pub fn is_active(path: &str) -> bool {
    with(|s| s.active.contains_key(path))
}

/// Is a recording waiting or running?
pub fn is_busy() -> bool {
    with(|s| s.armed.is_some() || !s.active.is_empty())
}

/// How long a recording has been waiting for its first picture.
pub fn waiting_secs() -> u64 {
    with(|s| match s.armed {
        Some(t) if s.active.is_empty() => t.elapsed().as_secs(),
        _ => 0,
    })
}

pub fn add_file(file: &Arc<Mutex<Mkv>>) {
    if let Ok(mut all) = FILES.lock() {
        all.push(file.clone());
    }
}

pub fn remove_file(file: &Arc<Mutex<Mkv>>) {
    if let Ok(mut all) = FILES.lock() {
        all.retain(|f| !Arc::ptr_eq(f, file));
    }
}

/// 20 ms of sound as one Opus packet, for every running recording.
pub fn sound(packet: &[u8], at: Instant, heard: bool) {
    let files = FILES.lock().map(|f| f.clone()).unwrap_or_default();
    for f in files {
        if let Ok(mut f) = f.lock() {
            f.audio(packet, at, heard);
        }
    }
}

/// Six lines: idle|waiting|recording, seconds, results, saved path, error, note.
pub fn status() -> String {
    with(|s| {
        let running = s.active.values().map(|t| t.elapsed().as_secs()).max();
        let (state, secs) = match (running, s.armed) {
            (Some(n), _) => ("recording", n),
            (None, Some(t)) => ("waiting", t.elapsed().as_secs()),
            _ => ("idle", 0),
        };
        format!(
            "{state}\n{secs}\n{}\n{}\n{}\n{}",
            s.results, s.saved, s.error, s.note
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_from_start_to_end() {
        armed();
        assert!(status().starts_with("waiting\n0\n0\n"));
        started("a.webm");
        assert!(is_active("a.webm"));
        assert!(status().starts_with("recording\n"));
        finished("a.webm", true, true);
        assert_eq!(status(), "idle\n0\n1\na.webm\n\n");
        armed();
        disarmed();
        assert!(status().starts_with("idle\n0\n2\n\nNothing"));
        started("b.webm");
        finished("b.webm", false, false);
        assert!(status().contains("shorter than one second"));
    }
}
