//! ApnaDesk: clears our own windows from the desktop while the host shares the
//! screen in a Live Class, and brings them back afterwards.

use hbb_common::log;
use std::{path::Path, sync::Mutex};
use winapi::{
    shared::{
        minwindef::{BOOL, DWORD, LPARAM, TRUE},
        windef::HWND,
    },
    um::{
        handleapi::CloseHandle,
        processthreadsapi::OpenProcess,
        winbase::QueryFullProcessImageNameW,
        winnt::PROCESS_QUERY_LIMITED_INFORMATION,
        winuser::*,
    },
};

/// Windows that we minimised, front window first. Others are never touched.
static HIDDEN: Mutex<Vec<usize>> = Mutex::new(Vec::new());

pub fn act(action: &str) {
    match action {
        "hide" => hide(),
        "show" => show(),
        "flash" => flash(),
        _ => {}
    }
}

/// Lower-case file name of the program that owns a window.
unsafe fn program(window: HWND) -> String {
    let mut pid: DWORD = 0;
    GetWindowThreadProcessId(window, &mut pid);
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if process.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as DWORD;
    let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
    CloseHandle(process);
    if ok == 0 {
        return String::new();
    }
    file_name(&String::from_utf16_lossy(&buf[..len as usize]))
}

fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or_default().to_lowercase()
}

unsafe fn title(window: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = GetWindowTextW(window, buf.as_mut_ptr(), buf.len() as i32).max(0);
    String::from_utf16_lossy(&buf[..len as usize])
}

/// The class page, in Edge or Chrome. The browser's own "is sharing your screen"
/// bar has another title and stays, because "Stop sharing" is on it.
fn is_class_window(program: &str, title: &str) -> bool {
    matches!(program, "msedge.exe" | "chrome.exe") && title.contains("Live Class")
}

fn ours() -> Vec<(HWND, bool)> {
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
        if IsWindowVisible(window) != 0 {
            (*(list as *mut Vec<HWND>)).push(window);
        }
        TRUE
    }
    let mut all: Vec<HWND> = Vec::new();
    unsafe {
        EnumWindows(Some(each), &mut all as *mut _ as LPARAM);
    }
    let me = std::env::current_exe()
        .ok()
        .and_then(|p| Path::new(&p).to_str().map(file_name))
        .unwrap_or_default();
    all.into_iter()
        .filter_map(|w| unsafe {
            let program = program(w);
            let title = title(w);
            let class = is_class_window(&program, &title);
            // Windows without a title are helpers that nobody sees.
            (class || (!me.is_empty() && program == me && !title.is_empty())).then_some((w, class))
        })
        .collect()
}

fn hide() {
    let mut hidden = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
    for (w, _) in ours() {
        unsafe {
            if IsIconic(w) == 0 {
                ShowWindowAsync(w, SW_SHOWMINNOACTIVE);
                if !hidden.contains(&(w as usize)) {
                    hidden.push(w as usize);
                }
            }
        }
    }
    log::info!("Live class: {} window(s) minimised", hidden.len());
}

fn show() {
    let list = std::mem::take(&mut *HIDDEN.lock().unwrap_or_else(|e| e.into_inner()));
    let class = ours().into_iter().find(|(_, class)| *class).map(|(w, _)| w as usize);
    // Back to front, and the class window last, so it ends on top.
    let order = list
        .iter()
        .rev()
        .filter(|w| Some(**w) != class)
        .chain(list.iter().filter(|w| Some(**w) == class));
    for &w in order {
        let w = w as HWND;
        unsafe {
            // Leave a window alone if the host opened or closed it meanwhile.
            if IsWindow(w) != 0 && IsIconic(w) != 0 {
                ShowWindowAsync(w, SW_RESTORE);
            }
        }
    }
}

/// Makes the taskbar button of the class window blink until it is opened.
fn flash() {
    for (w, class) in ours() {
        if class {
            let mut info = FLASHWINFO {
                cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
                hwnd: w,
                dwFlags: FLASHW_ALL | FLASHW_TIMERNOFG,
                uCount: 0,
                dwTimeout: 0,
            };
            unsafe {
                FlashWindowEx(&mut info);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_class_window_only() {
        assert!(is_class_window("msedge.exe", "ApnaDesk Live Class"));
        assert!(is_class_window("chrome.exe", "(2) wants to join - Live Class"));
        assert!(!is_class_window("msedge.exe", "127.0.0.1:38471 is sharing your screen."));
        assert!(!is_class_window("notepad.exe", "Live Class notes"));
        assert_eq!(file_name("C:\\Program Files\\ApnaDesk\\ApnaDesk.exe"), "apnadesk.exe");
    }
}
