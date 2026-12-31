//! ApnaDesk: remembers what the screen recorder is doing, so the windows can
//! show a timer, "Saved to ...", or the reason why nothing was saved.
use std::{
    collections::HashMap,
    sync::Mutex,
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
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(s.get_or_insert_with(State::default))
}

/// Recording was switched on; no picture has been written yet.
pub fn armed() {
    with(|s| {
        s.armed = Some(Instant::now());
        s.error.clear();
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

pub fn finished(path: &str, kept: bool) {
    with(|s| {
        let long = s
            .active
            .remove(path)
            .map_or(false, |t| t.elapsed() > Duration::from_secs(1));
        s.results += 1;
        if kept {
            s.saved = path.to_owned();
            s.error.clear();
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

/// Five lines: idle|waiting|recording, seconds, results, saved path, error.
pub fn status() -> String {
    with(|s| {
        let running = s.active.values().map(|t| t.elapsed().as_secs()).max();
        let (state, secs) = match (running, s.armed) {
            (Some(n), _) => ("recording", n),
            (None, Some(t)) => ("waiting", t.elapsed().as_secs()),
            _ => ("idle", 0),
        };
        format!("{state}\n{secs}\n{}\n{}\n{}", s.results, s.saved, s.error)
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
        finished("a.webm", true);
        assert_eq!(status(), "idle\n0\n1\na.webm\n");
        armed();
        disarmed();
        assert!(status().starts_with("idle\n0\n2\n\nNothing"));
        started("b.webm");
        finished("b.webm", false);
        assert!(status().contains("shorter than one second"));
    }
}
