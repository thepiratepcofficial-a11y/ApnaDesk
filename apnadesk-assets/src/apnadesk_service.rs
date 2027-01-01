//! ApnaDesk: the Windows service looks after itself, and the app looks after the
//! service, so nobody has to close and open ApnaDesk.

use hbb_common::log;
use std::{
    sync::{
        atomic::{AtomicU32, Ordering},
        Mutex, Once,
    },
    time::{Duration, Instant},
};
use windows_service::{
    service::{
        ServiceAccess, ServiceAction, ServiceActionType, ServiceFailureActions,
        ServiceFailureResetPeriod, ServiceState,
    },
    service_manager::{ServiceManager, ServiceManagerAccess},
};

fn open(access: ServiceAccess) -> windows_service::Result<windows_service::service::Service> {
    ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?
        .open_service(crate::get_app_name(), access)
}

// ---- in the service -----------------------------------------------------------

/// Counts the rounds of the service's main loop.
static ROUNDS: AtomicU32 = AtomicU32::new(0);

pub fn round() {
    ROUNDS.fetch_add(1, Ordering::Relaxed);
}

/// Windows starts the service again only when its process ends. Without this, a
/// service that failed stayed "running" and did nothing.
pub fn failed(why: &str) -> ! {
    log::error!("The service failed and will be started again by Windows: {why}");
    log::logger().flush();
    std::process::exit(1);
}

/// Called each time the service starts, so older installations get it too.
pub fn prepare() {
    std::thread::spawn(|| {
        if let Err(e) = restart_rules() {
            log::error!("The restart rules of the service were not set: {e}");
        }
        allow_start();
    });
    std::thread::spawn(|| {
        // Counts its own rounds, not time: both stand still while the PC sleeps.
        let (mut seen, mut still) = (0, 0);
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let now = ROUNDS.load(Ordering::Relaxed);
            still = if now == seen { still + 1 } else { 0 };
            seen = now;
            if still >= 36 {
                failed("its main loop has not moved for 3 minutes");
            }
        }
    });
}

fn restart_rules() -> windows_service::Result<()> {
    let service = open(ServiceAccess::CHANGE_CONFIG | ServiceAccess::START)?;
    let after = |secs| ServiceAction {
        action_type: ServiceActionType::Restart,
        delay: Duration::from_secs(secs),
    };
    service.update_failure_actions(ServiceFailureActions {
        reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(3600)),
        reboot_msg: None,
        command: None,
        // The last one is used for every further failure.
        actions: Some(vec![after(3), after(10), after(30)]),
    })?;
    service.set_failure_actions_on_non_crash_failures(true)
}

/// The Windows default rights, plus "start" for people who are signed in at this PC.
/// They still cannot stop or change the service without an administrator.
const RIGHTS: &str = "D:(A;;CCLCSWRPWPDTLOCRRC;;;SY)(A;;CCDCLCSWRPWPDTLOCRSDRCWDWO;;;BA)(A;;CCLCSWRPLOCRRC;;;IU)(A;;CCLCSWLOCRRC;;;SU)";

fn allow_start() {
    use std::os::windows::process::CommandExt;
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let done = std::process::Command::new(format!("{root}\\System32\\sc.exe"))
        .args(["sdset", &crate::get_app_name(), RIGHTS])
        .creation_flags(winapi::um::winbase::CREATE_NO_WINDOW)
        .output();
    match done {
        Ok(o) if o.status.success() => {}
        Ok(o) => log::error!("The start right was not set: {}", String::from_utf8_lossy(&o.stdout).trim()),
        Err(e) => log::error!("The start right was not set: {e}"),
    }
}

/// Asks the process that talks to the ID server whether it is still alive.
async fn answers() -> bool {
    let Ok(mut c) = crate::ipc::connect(1000, "").await else {
        return false;
    };
    if c.send(&crate::ipc::Data::OnlineStatus(None)).await.is_err() {
        return false;
    }
    matches!(
        c.next_timeout(3000).await,
        Ok(Some(crate::ipc::Data::OnlineStatus(Some(_))))
    )
}

/// The worker process runs but does not answer any more. The caller ends it, and the
/// service's own loop then starts a new one.
pub async fn worker_hangs() -> bool {
    struct Check {
        next: Instant,
        last: Instant,
        misses: u32,
    }
    static CHECK: Mutex<Option<Check>> = Mutex::new(None);
    let now = Instant::now();
    {
        let mut lock = CHECK.lock().unwrap();
        let c = lock.get_or_insert_with(|| Check { next: now + Duration::from_secs(60), last: now, misses: 0 });
        // After a sleep everybody gets time to wake up.
        if now.duration_since(c.last) > Duration::from_secs(20) {
            c.next = now + Duration::from_secs(30);
            c.misses = 0;
        }
        c.last = now;
        if now < c.next {
            return false;
        }
    }
    let fine = answers().await;
    let mut lock = CHECK.lock().unwrap();
    let Some(c) = lock.as_mut() else { return false };
    let now = Instant::now();
    c.last = now;
    c.misses = if fine { 0 } else { c.misses + 1 };
    // Each pipe connection costs Windows some memory, so not more often than needed.
    c.next = now + Duration::from_secs(if fine { 60 } else { 10 });
    if c.misses < 3 {
        return false;
    }
    log::error!("The background process does not answer. It is ended and started again.");
    c.misses = 0;
    c.next = now + Duration::from_secs(60);
    true
}

pub unsafe fn end(process: winapi::um::winnt::HANDLE) {
    if winapi::um::processthreadsapi::TerminateProcess(process, 1) == 0 {
        log::error!("It could not be ended: {}", std::io::Error::last_os_error());
    }
}

// ---- in the app and the icon at the clock -------------------------------------

/// Starts a service that is installed but stopped. "Stop service" in ApnaDesk removes
/// the service, so this never works against the user.
pub fn look_after() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(|| {
            if !crate::platform::is_installed() || !crate::platform::is_cur_exe_the_installed() {
                return;
            }
            let mut down = 0;
            let mut told = false;
            loop {
                std::thread::sleep(Duration::from_secs(4));
                let state = open(ServiceAccess::QUERY_STATUS)
                    .and_then(|s| s.query_status())
                    .map(|s| s.current_state);
                down = if matches!(state, Ok(ServiceState::Stopped)) { down + 1 } else { 0 };
                // Windows itself restarts a service that crashed. Give it a moment, and
                // an installer or "Stop service" too.
                if down < 3 {
                    continue;
                }
                down = 0;
                match open(ServiceAccess::START).and_then(|s| s.start::<&str>(&[])) {
                    Ok(()) => {
                        log::warn!("The ApnaDesk service was stopped and has been started again");
                        told = false;
                    }
                    Err(e) if !told => {
                        log::error!("The ApnaDesk service is stopped and could not be started: {e:?}");
                        told = true;
                    }
                    Err(_) => {}
                }
            }
        });
    });
}

// ---- when a session begins ----------------------------------------------------

/// A screen that Windows switched off comes on when the mouse moves, and only then
/// is there a picture to send.
pub fn wake_screen() {
    use winapi::um::winuser::*;
    std::thread::spawn(|| {
        crate::platform::windows::try_change_desktop();
        for step in [1, -1] {
            unsafe {
                let mut input: INPUT = std::mem::zeroed();
                input.type_ = INPUT_MOUSE;
                let mouse = input.u.mi_mut();
                mouse.dx = step;
                mouse.dy = step;
                mouse.dwFlags = MOUSEEVENTF_MOVE;
                // Marked like other remote input, so it does not count as the client moving the mouse.
                mouse.dwExtraInfo = enigo::ENIGO_INPUT_EXTRA_VALUE;
                if SendInput(1, &mut input, std::mem::size_of::<INPUT>() as i32) != 1 {
                    log::warn!("The screen was not woken: {}", std::io::Error::last_os_error());
                }
            }
            std::thread::sleep(Duration::from_millis(60));
        }
    });
}

/// The app's line to the background process. No answer for some seconds means that
/// the line is dead, and the colour next to "Ready" would stay as it was.
#[derive(Default)]
pub struct Line(u32);

impl Line {
    pub fn heard(&mut self) {
        self.0 = 0;
    }
    /// Once a second, before asking. True: connect again.
    pub fn dead(&mut self) -> bool {
        self.0 += 1;
        self.0 > 10
    }
}

