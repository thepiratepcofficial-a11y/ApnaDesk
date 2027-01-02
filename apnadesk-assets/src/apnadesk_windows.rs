//! ApnaDesk: takes our own windows out of the way during a session or a Live
//! Class, and brings them back afterwards.

use hbb_common::log;
use std::{path::Path, sync::Mutex};
use winapi::{
    shared::{
        minwindef::{BOOL, DWORD, LPARAM, TRUE},
        windef::{HWND, POINT, RECT},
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
        // Everything, the class window too: the host shares the screen.
        "hide" => {
            hide(true);
            hide_browser_bar();
        }
        // The host clicked another program while sharing.
        "hide-class" => hide_class(),
        "show" => show(false),
        // A session or a class begins: only the other ApnaDesk windows.
        "hide-app" => hide(false),
        "show-class" => show(true),
        "flash" => flash(),
        "tuck" => tuck(),
        _ => {}
    }
}

/// The session window ("--cm").
fn is_session_window(title: &str) -> bool {
    title.ends_with(" - Connection Manager")
}

/// Minimises a window. The active one must hand over the focus: if it stays active
/// while minimised, a click on its taskbar button minimises it again and it never
/// comes back.
unsafe fn minimise(window: HWND) {
    let how = if GetForegroundWindow() == window {
        SW_MINIMIZE
    } else {
        SW_SHOWMINNOACTIVE
    };
    ShowWindowAsync(window, how);
}

/// Minimises this process's session window, also when it was not visible yet. It
/// keeps its taskbar button and opens again at the bottom right.
fn tuck() {
    for w in top_windows() {
        unsafe {
            let mut pid: DWORD = 0;
            GetWindowThreadProcessId(w, &mut pid);
            if pid != std::process::id() || !is_session_window(&title(w)) {
                continue;
            }
            let mut place: WINDOWPLACEMENT = std::mem::zeroed();
            place.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            let mut area: RECT = std::mem::zeroed();
            if GetWindowPlacement(w, &mut place) == 0
                || SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut area as *mut _ as _, 0) == 0
            {
                minimise(w);
                continue;
            }
            let r = place.rcNormalPosition;
            let (width, height) = (r.right - r.left, r.bottom - r.top);
            place.rcNormalPosition = RECT {
                left: area.right - width,
                top: area.bottom - height,
                right: area.right,
                bottom: area.bottom,
            };
            place.flags = 0;
            place.showCmd = if GetForegroundWindow() == w {
                SW_MINIMIZE
            } else {
                SW_SHOWMINNOACTIVE
            } as u32;
            SetWindowPlacement(w, &place);
        }
    }
}

pub fn class_window_open() -> bool {
    ours().iter().any(|(_, class)| *class)
}

/// Can the user see this window, or is it behind others? A click on the tray icon takes
/// the focus away, so the active window says nothing here.
unsafe fn in_front(window: HWND) -> bool {
    let mut r: RECT = std::mem::zeroed();
    if IsWindowVisible(window) == 0 || IsIconic(window) != 0 || GetWindowRect(window, &mut r) == 0 {
        return false;
    }
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let seen = [(2, 2), (1, 1), (3, 1), (1, 3), (3, 3)]
        .iter()
        .filter(|(x, y)| {
            let at = WindowFromPoint(POINT { x: r.left + w * x / 4, y: r.top + h * y / 4 });
            !at.is_null() && GetAncestor(at, GA_ROOT) == window
        })
        .count();
    seen >= 3
}

/// A click on the tray icon during a session: opens the session window, or minimises
/// it when it is open. False when there is none.
pub fn toggle_session_window() -> bool {
    let found = ours()
        .into_iter()
        .find(|(w, class)| !class && unsafe { is_session_window(&title(*w)) });
    if let Some((w, _)) = found {
        unsafe {
            if in_front(w) {
                minimise(w);
            } else {
                ShowWindow(w, SW_RESTORE);
                SetForegroundWindow(w);
            }
        }
    }
    found.is_some()
}

/// A click on the tray icon while the main window is open: closes it to the icon, like
/// its X. False when it is not open or not in front, so the caller opens it.
pub fn close_main_window() -> bool {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let class = wide(crate::platform::FLUTTER_RUNNER_WIN32_WINDOW_CLASS);
    let name = wide(&crate::get_app_name());
    unsafe {
        let window = FindWindowW(class.as_ptr(), name.as_ptr());
        !window.is_null() && in_front(window) && PostMessageW(window, WM_CLOSE, 0, 0) != 0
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

/// The class page, in Edge or Chrome.
fn is_class_window(program: &str, title: &str) -> bool {
    matches!(program, "msedge.exe" | "chrome.exe") && title.contains("Live Class")
}

/// The browser puts a bar "... is sharing your screen | Stop sharing | Hide" on the
/// screen: always on top, in the middle of the lower edge, wide and low. Its title
/// depends on the language, so it is known by its place. Sizes are in pixels.
fn is_browser_bar(bar: &RECT, area: &RECT) -> bool {
    let (w, h) = (bar.right - bar.left, bar.bottom - bar.top);
    let (aw, ah) = (area.right - area.left, area.bottom - area.top);
    let off_centre = ((bar.left + bar.right) - (area.left + area.right)).abs() / 2;
    h > 0 && w >= h * 3 && h * 100 <= ah * 14 && off_centre * 100 <= aw * 4
        && (area.bottom - bar.bottom).abs() * 100 <= ah * 6
}

/// Does what "Hide" on that bar does, so it is not in the recording and not on the
/// students' screens. Only for the browser process of the class window. The host
/// stops with "Stop sharing" in the class window.
fn hide_browser_bar() {
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    use std::{sync::atomic::Ordering::SeqCst, time::{Duration, Instant}};
    if BUSY.swap(true, SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let start = Instant::now();
        let mut hidden = 0;
        // The bar can come a moment after the share has started.
        while start.elapsed() < Duration::from_secs(15) {
            for bar in unsafe { browser_bars() } {
                unsafe { ShowWindowAsync(bar, SW_HIDE) };
                hidden += 1;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if hidden == 0 {
            log::warn!("The browser's sharing bar was not found");
        } else {
            log::info!("The browser's sharing bar is hidden");
        }
        BUSY.store(false, SeqCst);
    });
}

unsafe fn browser_bars() -> Vec<HWND> {
    let owner = |w: HWND| {
        let mut pid: DWORD = 0;
        GetWindowThreadProcessId(w, &mut pid);
        pid
    };
    let classes: Vec<HWND> = ours().into_iter().filter(|(_, c)| *c).map(|(w, _)| w).collect();
    let browsers: Vec<DWORD> = classes.iter().map(|w| owner(*w)).collect();
    top_windows()
        .into_iter()
        .filter(|w| {
            if IsWindowVisible(*w) == 0
                || classes.contains(w)
                || !browsers.contains(&owner(*w))
                || GetWindowLongW(*w, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0
            {
                return false;
            }
            let mut bar: RECT = std::mem::zeroed();
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            GetWindowRect(*w, &mut bar) != 0
                && GetMonitorInfoW(MonitorFromWindow(*w, MONITOR_DEFAULTTONEAREST), &mut info) != 0
                && is_browser_bar(&bar, &info.rcWork)
        })
        .collect()
}

fn top_windows() -> Vec<HWND> {
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
        (*(list as *mut Vec<HWND>)).push(window);
        TRUE
    }
    let mut all: Vec<HWND> = Vec::new();
    unsafe {
        EnumWindows(Some(each), &mut all as *mut _ as LPARAM);
    }
    all
}

/// Our visible windows, and whether each one is the class window.
fn ours() -> Vec<(HWND, bool)> {
    let me = std::env::current_exe()
        .ok()
        .and_then(|p| Path::new(&p).to_str().map(file_name))
        .unwrap_or_default();
    top_windows()
        .into_iter()
        .filter(|w| unsafe { IsWindowVisible(*w) != 0 })
        .filter_map(|w| unsafe {
            let program = program(w);
            let title = title(w);
            let class = is_class_window(&program, &title);
            // Windows without a title are helpers that nobody sees.
            (class || (!me.is_empty() && program == me && !title.is_empty())).then_some((w, class))
        })
        .collect()
}

fn hide(class_too: bool) {
    let mut hidden = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
    for (w, class) in ours() {
        unsafe {
            // The session window has its own rules: it may be asking for Accept.
            if (class && !class_too) || (!class && is_session_window(&title(w))) {
                continue;
            }
            if IsIconic(w) == 0 {
                minimise(w);
                if !hidden.contains(&(w as usize)) {
                    hidden.push(w as usize);
                }
            }
        }
    }
    log::info!("{} ApnaDesk window(s) minimised", hidden.len());
}

fn hide_class() {
    let mut hidden = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
    for (w, class) in ours() {
        if class && unsafe { IsIconic(w) } == 0 {
            unsafe { minimise(w) };
            if !hidden.contains(&(w as usize)) {
                hidden.push(w as usize);
            }
        }
    }
}

fn show(class_only: bool) {
    let class = ours().into_iter().find(|(_, class)| *class).map(|(w, _)| w as usize);
    let list: Vec<usize> = {
        let mut hidden = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
        let (now, later) = std::mem::take(&mut *hidden)
            .into_iter()
            .partition(|w| !class_only || Some(*w) == class);
        *hidden = later;
        now
    };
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
                // Without a class the user may be typing somewhere else by now.
                let how = if class.is_some() { SW_RESTORE } else { SW_SHOWNOACTIVATE };
                ShowWindowAsync(w, how);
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
    fn finds_the_right_window() {
        assert!(is_session_window("ApnaDesk - Connection Manager"));
        assert!(!is_session_window("ApnaDesk"));
        assert!(is_class_window("msedge.exe", "ApnaDesk Live Class"));
        assert!(is_class_window("chrome.exe", "(2) wants to join - Live Class"));
        assert!(!is_class_window("msedge.exe", "127.0.0.1:38471 is sharing your screen."));
        let area = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        let at = |left, top, right, bottom| is_browser_bar(&RECT { left, top, right, bottom }, &area);
        assert!(at(700, 992, 1220, 1040)); // the bar
        assert!(at(560, 950, 1360, 1036)); // large text
        assert!(!at(1500, 900, 1900, 1030)); // a notice in the corner
        assert!(!at(600, 300, 1320, 400)); // a question in the middle
        assert!(!at(800, 700, 1120, 1040)); // a menu
        assert!(!is_class_window("notepad.exe", "Live Class notes"));
        assert_eq!(file_name("C:\\Program Files\\ApnaDesk\\ApnaDesk.exe"), "apnadesk.exe");
    }
}

/// A notice at the clock.
pub fn notify(title: &str, text: &str) {
    let (title, text) = (title.to_owned(), text.to_owned());
    std::thread::spawn(move || unsafe { balloon(&title, &text) });
}

fn copy_text(to: &mut [u16], text: &str) {
    let max = to.len() - 1; // the last one stays 0
    for (t, c) in to[..max].iter_mut().zip(text.encode_utf16()) {
        *t = c;
    }
}

unsafe fn balloon(title: &str, text: &str) {
    use winapi::um::{libloaderapi::GetModuleHandleW, shellapi::*};
    const SECONDS: u64 = 12;
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    let module = GetModuleHandleW(std::ptr::null());
    let owner = CreateWindowExW(
        0,
        class.as_ptr(),
        std::ptr::null(),
        0,
        0,
        0,
        0,
        0,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        module,
        std::ptr::null_mut(),
    );
    if owner.is_null() {
        return;
    }
    const APP_ICON: u16 = 101; // IDI_APP_ICON in the Flutter runner
    let mut icon = LoadIconW(module, MAKEINTRESOURCEW(APP_ICON));
    if icon.is_null() {
        icon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
    }
    let mut data: NOTIFYICONDATAW = std::mem::zeroed();
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as DWORD;
    data.hWnd = owner;
    data.uID = 1;
    data.uFlags = NIF_ICON | NIF_TIP | NIF_INFO;
    data.hIcon = icon;
    data.dwInfoFlags = NIIF_INFO;
    copy_text(&mut data.szTip, "ApnaDesk");
    copy_text(&mut data.szInfoTitle, title);
    copy_text(&mut data.szInfo, text);
    if Shell_NotifyIconW(NIM_ADD, &mut data) == 0 {
        log::warn!("The notice was not shown: {}", std::io::Error::last_os_error());
    }
    let start = std::time::Instant::now();
    while start.elapsed().as_secs() < SECONDS {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            DispatchMessageW(&msg);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Shell_NotifyIconW(NIM_DELETE, &mut data);
    DestroyWindow(owner);
}
