//! ApnaDesk: the person being helped can record their own screen too.
//!
//! The picture is recorded by the server process. When that runs as a Windows
//! service, it writes to its own folder and never to a path given by a user
//! program. The user's own ApnaDesk window then copies finished files into
//! Videos\ApnaDesk and asks the service to delete its copy.

use hbb_common::log;
use scrap::record::apnadesk_state;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};

const GIVE_UP_SECS: u64 = 12;
static WANTED: AtomicBool = AtomicBool::new(false);

pub fn wanted() -> bool {
    WANTED.load(Ordering::SeqCst)
}

/// Called when a session ends, and by the button in the session window.
pub fn set(on: bool) {
    if WANTED.swap(on, Ordering::SeqCst) != on {
        log::info!("Recording by this PC's user: {on}");
        if on {
            apnadesk_state::armed();
        } else {
            apnadesk_state::disarmed();
        }
    }
}

/// People who can see this PC's screen now.
fn sessions() -> usize {
    crate::server::AUTHED_CONNS
        .lock()
        .unwrap()
        .iter()
        .filter(|c| c.conn_type == crate::server::AuthConnType::Remote)
        .count()
}

/// Ends a recording that cannot go on, so the button never hangs in "starting".
fn settle() {
    if !wanted() {
        return;
    }
    if !apnadesk_state::is_busy() {
        set(false); // the file could not be made; the reason is in the status
    } else if apnadesk_state::waiting_secs() > GIVE_UP_SECS {
        log::error!("Recording: no picture in {GIVE_UP_SECS} s");
        set(false);
    }
}

fn service_folder() -> Option<PathBuf> {
    crate::platform::is_root().then(|| PathBuf::from(crate::ui_interface::video_save_directory(true)))
}

fn is_ours(name: &str) -> bool {
    name.starts_with("incoming_")
        && [".webm", ".mkv", ".mp4"].iter().any(|e| name.ends_with(e))
        && !name.contains(['/', '\\', ':'])
        && !name.contains("..")
}

/// In the service: finished recordings that nobody has collected yet.
fn finished_files() -> String {
    let Some(dir) = service_folder() else {
        return String::new();
    };
    let Ok(items) = std::fs::read_dir(&dir) else {
        return String::new();
    };
    items
        .flatten()
        .filter(|e| {
            is_ours(&e.file_name().to_string_lossy())
                && !apnadesk_state::is_active(&e.path().to_string_lossy())
        })
        .map(|e| e.path().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

/// In the service: the user has their copy. Only a plain file name is accepted.
fn collected(name: &str) {
    let Some(dir) = service_folder() else {
        return;
    };
    let path = dir.join(name);
    if is_ours(name) && !apnadesk_state::is_active(&path.to_string_lossy()) {
        if let Err(e) = std::fs::remove_file(&path) {
            log::warn!("Could not remove the service's copy of {name}: {e}");
        }
    }
}

pub fn command(cmd: &str) -> bool {
    match cmd {
        "record=on" => set(true),
        "record=off" => set(false),
        _ => match cmd.strip_prefix("record-collected=") {
            Some(name) => collected(name),
            None => return false,
        },
    }
    true
}

/// In the user's own window: fetch finished files into Videos\ApnaDesk.
fn collect() -> String {
    static BUSY: Mutex<()> = Mutex::new(());
    let Ok(_busy) = BUSY.try_lock() else {
        return String::new();
    };
    let files = crate::ipc::get_config("apnadesk-record-files")
        .ok()
        .flatten()
        .unwrap_or_default();
    // The new path of each copied file, or "!" and the reason why it was not copied.
    let mut saved = Vec::new();
    for from in files.lines().filter(|l| !l.is_empty()) {
        match copy(Path::new(from)) {
            Ok((to, name)) => {
                crate::ipc::set_config("voice-call-input", format!("apnadesk:record-collected={name}"))
                    .ok();
                saved.push(to);
            }
            Err(e) => {
                log::error!("Could not save the recording {from}: {e}");
                saved.push(format!(
                    "!The recording could not be copied to your Videos folder ({e}). It is still here: {from}"
                ));
            }
        }
    }
    saved.join("\n")
}

fn copy(from: &Path) -> std::io::Result<(String, String)> {
    let name = from
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dir = PathBuf::from(crate::ui_interface::video_save_directory(false));
    std::fs::create_dir_all(&dir)?;
    let to = dir.join(&name);
    let part = dir.join(format!("{name}.{}.part", std::process::id()));
    std::fs::copy(from, &part)?;
    std::fs::rename(&part, &to)?;
    Ok((to.to_string_lossy().into_owned(), name))
}

pub fn status(key: &str) -> Option<String> {
    match key {
        "apnadesk-recording" => {
            settle();
            Some(apnadesk_state::status())
        }
        // So the person being helped always knows that the other side records.
        "apnadesk-peer-records" => Some(
            if crate::server::video_service::VIDEO_QOS.lock().unwrap().record() {
                "Y"
            } else {
                "N"
            }
            .into(),
        ),
        "apnadesk-sessions" => Some(sessions().to_string()),
        "apnadesk-record-files" => Some(finished_files()),
        "apnadesk-record-collect" => Some(collect()),
        _ => None,
    }
}
