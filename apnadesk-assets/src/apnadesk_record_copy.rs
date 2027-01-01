//! ApnaDesk: brings a finished recording from the service's folder to the user.
//!
//! Two ApnaDesk windows can look for finished recordings at the same time, so a
//! file may be gone when we reach it: the other window already has it. That is
//! not an error. And Windows can refuse the Videos folder ("Controlled folder
//! access" answers with error 2, as if a file was missing), so there are others.

use std::{
    collections::HashMap,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub enum Outcome {
    Saved(PathBuf),
    /// Somebody else collected it.
    Gone,
    Failed(String),
}

/// Where a recording may go. Windows does not protect Downloads.
pub fn folders(first: PathBuf, home: Option<PathBuf>) -> Vec<PathBuf> {
    let mut all = vec![first];
    if let Some(home) = home {
        all.push(home.join("Downloads").join("ApnaDesk"));
        all.push(home.join("ApnaDesk Recordings"));
    }
    all
}

pub fn deliver(from: &Path, folders: &[PathBuf]) -> Outcome {
    let Some(name) = from.file_name().map(|n| n.to_string_lossy().into_owned()) else {
        return Outcome::Gone;
    };
    let mut why = String::new();
    for dir in folders {
        // The other window finished first. Its copy has its final name only when complete.
        if !from.exists() {
            break;
        }
        let part = dir.join(format!("{name}.{}.part", std::process::id()));
        let to = dir.join(&name);
        let done = std::fs::create_dir_all(dir)
            .and_then(|_| std::fs::copy(from, &part))
            .and_then(|_| std::fs::rename(&part, &to));
        match done {
            Ok(()) => return Outcome::Saved(to),
            Err(e) => {
                std::fs::remove_file(&part).ok();
                if why.is_empty() {
                    why = e.to_string(); // about the Videos folder, which the user knows
                }
            }
        }
    }
    // Only a clear "not there" counts as gone. "No access" is a real problem.
    match std::fs::metadata(from) {
        Err(e) if e.kind() == ErrorKind::NotFound => folders
            .iter()
            .map(|d| d.join(&name))
            .find(|p| p.is_file())
            .map_or(Outcome::Gone, Outcome::Saved),
        Err(e) if why.is_empty() => Outcome::Failed(e.to_string()),
        _ => Outcome::Failed(why),
    }
}

/// A file that cannot be copied is reported once. Later tries are silent and
/// rarer, so "Close" really closes the message.
#[derive(Default)]
pub struct Troubles(HashMap<String, (u32, Instant)>);

impl Troubles {
    pub fn due(&self, file: &str, now: Instant) -> bool {
        self.0.get(file).map_or(true, |(_, next)| now >= *next)
    }
    /// True when the user has to hear about it.
    pub fn failed(&mut self, file: &str, now: Instant) -> bool {
        let n = self.0.get(file).map_or(0, |(n, _)| *n) + 1;
        let wait = Duration::from_secs(60 * u64::from(n.min(10)));
        self.0.insert(file.to_owned(), (n, now + wait));
        n == 1
    }
    /// Forgets files that are no longer waiting.
    pub fn keep(&mut self, waiting: &[&str]) {
        self.0.retain(|f, _| waiting.contains(&f.as_str()));
    }
}
