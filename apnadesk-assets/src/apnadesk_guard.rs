//! ApnaDesk input guard (Windows only).
//!
//! 1. The technician's injected clicks and keys never reach an ApnaDesk window
//!    on the client's PC. Without this a connected technician could press
//!    Accept, tick a permission, or change ApnaDesk settings for the client.
//! 2. When the client uses their own mouse or keyboard, remote input pauses
//!    until they have been idle for LOCAL_IDLE_MS.
//!
//! Button-up and key-up events must always pass, or a key could stay held.

use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, Once, OnceLock,
    },
    time::Instant,
};
use winapi::{
    ctypes::c_int,
    shared::{
        minwindef::{DWORD, FALSE, LPARAM, LRESULT, WPARAM},
        windef::{HWND, POINT},
    },
    um::{
        handleapi::CloseHandle,
        libloaderapi::GetModuleHandleW,
        processthreadsapi::OpenProcess,
        winbase::QueryFullProcessImageNameW,
        winnt::PROCESS_QUERY_LIMITED_INFORMATION,
        winuser::*,
    },
};

const LOCAL_IDLE_MS: u64 = 2_000;
/// Ignores a mouse that only trembles on the desk.
const MOVE_THRESHOLD_PX: i32 = 6;
const MOVE_WINDOW_MS: u64 = 300;

static HOOKS: Once = Once::new();
/// Milliseconds since `clock()` started, plus one. 0 means "no local input yet".
static LAST_LOCAL: AtomicU64 = AtomicU64::new(0);
/// (x, y, time) where the current small movement began.
static ANCHOR: Mutex<(i32, i32, u64)> = Mutex::new((0, 0, 0));

fn now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

fn mark_local() {
    LAST_LOCAL.store(now_ms(), Ordering::Relaxed);
}

fn local_user_active() -> bool {
    local_input_within(LOCAL_IDLE_MS)
}

/// True if this PC's own mouse or keyboard was used in the last `ms`.
pub fn local_input_within(ms: u64) -> bool {
    let last = LAST_LOCAL.load(Ordering::Relaxed);
    last != 0 && now_ms().saturating_sub(last) < ms
}

/// `is_up`: button release. `needs_target`: button press or wheel.
pub fn allow_mouse(is_up: bool, needs_target: bool) -> bool {
    start_hooks();
    if is_up {
        return true;
    }
    if local_user_active() {
        return false;
    }
    !(needs_target && cursor_over_own_window())
}

pub fn allow_key(is_down: bool) -> bool {
    start_hooks();
    if !is_down {
        return true;
    }
    !local_user_active() && !own_window_has_focus()
}

fn cursor_over_own_window() -> bool {
    unsafe {
        let mut pt = POINT { x: 0, y: 0 };
        if GetCursorPos(&mut pt) == FALSE {
            return false;
        }
        let hwnd = WindowFromPoint(pt);
        !hwnd.is_null() && is_own_window(GetAncestor(hwnd, GA_ROOT))
    }
}

fn own_window_has_focus() -> bool {
    unsafe {
        let hwnd = GetForegroundWindow();
        !hwnd.is_null() && is_own_window(hwnd)
    }
}

/// True when the window belongs to any process started from this same exe
/// (main window, `--cm` accept popup, tray).
unsafe fn is_own_window(hwnd: HWND) -> bool {
    static OWN_EXE: OnceLock<String> = OnceLock::new();
    let own = OWN_EXE.get_or_init(|| {
        std::env::current_exe()
            .map(|p| p.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    });
    let mut pid: DWORD = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 || own.is_empty() {
        return false;
    }
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if process.is_null() {
        return false;
    }
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as DWORD;
    let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
    CloseHandle(process);
    ok != FALSE && String::from_utf16_lossy(&buf[..len as usize]).to_lowercase() == *own
}

pub fn start_hooks() {
    HOOKS.call_once(|| {
        std::thread::spawn(|| unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), module, 0);
            let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), module, 0);
            if mouse.is_null() || keyboard.is_null() {
                hbb_common::log::error!(
                    "ApnaDesk guard: local input hook failed: {}",
                    std::io::Error::last_os_error()
                );
            }
            // Low-level hooks are only called while this thread pumps messages.
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
        });
    });
}

unsafe extern "system" fn mouse_hook(code: c_int, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION {
        let ms = &*(lparam as *const MSLLHOOKSTRUCT);
        let injected = ms.flags & LLMHF_INJECTED != 0
            || ms.dwExtraInfo == enigo::ENIGO_INPUT_EXTRA_VALUE;
        if let Ok(mut anchor) = ANCHOR.lock() {
            let now = now_ms();
            if injected {
                // Follow the technician's cursor so the next local move is
                // measured from where the cursor really is.
                *anchor = (ms.pt.x, ms.pt.y, now);
            } else if wparam as u32 != WM_MOUSEMOVE {
                mark_local();
            } else if now.saturating_sub(anchor.2) > MOVE_WINDOW_MS {
                *anchor = (ms.pt.x, ms.pt.y, now);
            } else if (ms.pt.x - anchor.0).abs() + (ms.pt.y - anchor.1).abs() >= MOVE_THRESHOLD_PX {
                mark_local();
            }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

unsafe extern "system" fn keyboard_hook(code: c_int, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION {
        let ks = &*(lparam as *const KBDLLHOOKSTRUCT);
        if ks.flags & LLKHF_INJECTED == 0 && ks.dwExtraInfo != enigo::ENIGO_INPUT_EXTRA_VALUE {
            mark_local();
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}
