//! ApnaDesk: writes the host's class recording into Videos\ApnaDesk. The class
//! page makes the picture and the sound (only the host's voice) and sends the
//! parts here as they come, so a long class does not fill the memory and a crash
//! loses only the last seconds.

use crate::apnadesk_webm;
use hbb_common::{chrono, log};
use std::{
    fs::File,
    io::Write,
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};

struct Recording {
    file: File,
    path: PathBuf,
    /// Not in the Videos folder, so the user needs the full path.
    other: bool,
    last: Instant,
}

static NOW: Mutex<Option<Recording>> = Mutex::new(None);
/// The page sends something every 2 seconds. After this, its window is gone.
const SILENCE: Duration = Duration::from_secs(40);

fn now() -> std::sync::MutexGuard<'static, Option<Recording>> {
    NOW.lock().unwrap_or_else(|e| e.into_inner())
}

/// Returns the file name, or the full path when the Videos folder refused it.
pub fn start(folders: &[PathBuf]) -> Result<String, String> {
    stop();
    let base = chrono::Local::now().format("Class %Y-%m-%d %H-%M-%S").to_string();
    let name = format!("{base}.webm");
    let mut made = Err("No folder".to_owned());
    for (n, folder) in folders.iter().enumerate() {
        let path = folder.join(&name);
        let file = std::fs::create_dir_all(folder)
            .and_then(|_| File::options().write(true).create_new(true).open(&path));
        match file {
            Ok(file) => {
                made = Ok((file, path, n > 0));
                break;
            }
            Err(e) => {
                log::error!("Class recording: {} refused: {e}", folder.display());
                if n == 0 {
                    made = Err(e.to_string());
                }
            }
        }
    }
    let (file, path, other) = made?;
    let name = if other { path.to_string_lossy().into_owned() } else { name };
    log::info!("Class recording started: {}", path.display());
    *now() = Some(Recording { file, path, other, last: Instant::now() });
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(5));
        let silent = match &*now() {
            Some(r) => r.last.elapsed() > SILENCE,
            None => return,
        };
        if silent {
            log::warn!("Class recording: the class window is gone");
            stop();
            return;
        }
    });
    Ok(name)
}

pub fn write(part: &[u8]) -> Result<(), String> {
    let mut now = now();
    let r = now.as_mut().ok_or("There is no recording.")?;
    r.last = Instant::now();
    r.file.write_all(part).map_err(|e| e.to_string())
}

/// Closes the file and adds its length and index, so players can jump in it.
/// Returns the file name, or nothing when there was no recording.
pub fn stop() -> Option<String> {
    let r = now().take()?;
    drop(r.file);
    let name = if r.other { r.path.as_os_str() } else { r.path.file_name()? };
    let name = name.to_string_lossy().into_owned();
    if std::fs::metadata(&r.path).map_or(0, |m| m.len()) == 0 {
        std::fs::remove_file(&r.path).ok();
        return None;
    }
    let part = r.path.with_extension("webm.part");
    match apnadesk_webm::finish(&r.path, &part).and_then(|_| std::fs::rename(&part, &r.path)) {
        Ok(()) => log::info!("Class recording saved: {}", r.path.display()),
        Err(e) => {
            // The file as the browser made it still plays, only without jumping.
            log::error!("Class recording: no index was added: {e}");
            std::fs::remove_file(&part).ok();
        }
    }
    Some(name)
}
