#!/usr/bin/env python3
"""Apply ApnaDesk changes to the RustDesk source tree. Run from the repo root.

Every replacement is an exact match with an expected count. If upstream changes
a target, the build stops here instead of shipping a half-patched app.

NOTE: bridge.yml checks out the source WITHOUT running this script. So do not
add, remove or change the signature of any `pub fn` in src/flutter_ffi.rs here
unless bridge.yml also runs this script.
"""
import pathlib
import shutil
import sys

ROOT = pathlib.Path.cwd()
ASSETS = ROOT / "apnadesk-assets"
VERSION = (ASSETS / "VERSION").read_text(encoding="utf-8").strip()
# Move this to a hostname you own (e.g. "rd.example.com") before wide testing.
SERVER = "32.237.31.95"
PUB_KEY = "qHKrEAZxMVs3ejirhE7wTccjjJNSKIy91M1Bdn4cyPo="

HBB = "libs/hbb_common/src"


def rust_map(pairs):
    items = ", ".join(
        f'("{k}".to_owned(), "{v}".to_owned())' for k, v in pairs.items())
    return f"RwLock::new(HashMap::from([{items}]))"


# Locked: the user (or a connected technician) cannot change these.
LOCKED = {
    "approve-mode": "click",
    "verification-method": "use-temporary-password",
    # "full" would switch every permission on, whatever the lines below say.
    "access-mode": "custom",
    "custom-rendezvous-server": SERVER,
    "key": PUB_KEY,
    "relay-server": "",
    "allow-remote-config-modification": "N",
    "allow-auto-update": "N",
    # These two let the technician freeze the client's mouse/keyboard or blank
    # the client's screen, which defeats "client always has priority".
    "enable-block-input": "N",
    "enable-privacy-mode": "N",
}
# Off by default, but can be switched on in Settings.
DEFAULTS = {
    "enable-terminal": "N",
    "enable-tunnel": "N",
    "enable-camera": "N",
}
LOCAL_DEFAULTS = {"lang": "en"}
BUILTIN = {
    "hide-server-settings": "Y",
    "disable-change-permanent-password": "Y",
}
HARD = {"disable-account": "Y"}

# (file, old, new, expected count, label)
PATCHES = [
    # ---- identity and server -------------------------------------------------
    (f"{HBB}/config.rs",
     'pub static ref APP_NAME: RwLock<String> = RwLock::new("RustDesk".to_owned());',
     'pub static ref APP_NAME: RwLock<String> = RwLock::new("ApnaDesk".to_owned());',
     1, "App name"),
    (f"{HBB}/config.rs",
     'pub const RENDEZVOUS_SERVERS: &[&str] = &["rs-ny.rustdesk.com"];',
     f'pub const RENDEZVOUS_SERVERS: &[&str] = &["{SERVER}"];',
     1, "Built-in server"),
    (f"{HBB}/config.rs",
     'pub const RS_PUB_KEY: &str = "OeVuKk5nlHiXp+APNn0Y3pC1Iwpwn44JGqrQCsWqmBw=";',
     f'pub const RS_PUB_KEY: &str = "{PUB_KEY}";',
     1, "Built-in server key"),
    # ---- locked settings -----------------------------------------------------
    (f"{HBB}/config.rs",
     "pub static ref OVERWRITE_SETTINGS: RwLock<HashMap<String, String>> = Default::default();",
     f"pub static ref OVERWRITE_SETTINGS: RwLock<HashMap<String, String>> = {rust_map(LOCKED)};",
     1, "Locked settings"),
    (f"{HBB}/config.rs",
     "pub static ref DEFAULT_SETTINGS: RwLock<HashMap<String, String>> = Default::default();",
     f"pub static ref DEFAULT_SETTINGS: RwLock<HashMap<String, String>> = {rust_map(DEFAULTS)};",
     1, "Default settings"),
    (f"{HBB}/config.rs",
     "pub static ref DEFAULT_LOCAL_SETTINGS: RwLock<HashMap<String, String>> = Default::default();",
     f"pub static ref DEFAULT_LOCAL_SETTINGS: RwLock<HashMap<String, String>> = {rust_map(LOCAL_DEFAULTS)};",
     1, "English by default"),
    (f"{HBB}/config.rs",
     "pub static ref BUILTIN_SETTINGS: RwLock<HashMap<String, String>> = Default::default();",
     f"pub static ref BUILTIN_SETTINGS: RwLock<HashMap<String, String>> = {rust_map(BUILTIN)};",
     1, "Hide server settings, no permanent password"),
    (f"{HBB}/config.rs",
     "pub static ref HARD_SETTINGS: RwLock<HashMap<String, String>> = Default::default();",
     f"pub static ref HARD_SETTINGS: RwLock<HashMap<String, String>> = {rust_map(HARD)};",
     1, "No account login"),
    # Second lock, in code: Accept is the only way in, whatever a config says.
    (f"{HBB}/password_security.rs",
     '''    let mode = Config::get_option("approve-mode");
    if mode == "password" {
        ApproveMode::Password
    } else if mode == "click" {
        ApproveMode::Click
    } else {
        ApproveMode::Both
    }''',
     '''    // ApnaDesk: attended only. The client clicks Accept for every session.
    ApproveMode::Click''',
     1, "Accept is the only approve mode"),
    # Our server has no web API, so make no API calls at all.
    ("src/common.rs",
     '''pub fn get_api_server(api: String, custom: String) -> String {
    if Config::no_register_device() {''',
     '''pub fn get_api_server(api: String, custom: String) -> String {
    if true || Config::no_register_device() {''',
     1, "No API server"),
    # ---- voice call ----------------------------------------------------------
    ("src/server/audio_service.rs",
     "#[inline]\nfn get_audio_input() -> String {",
     '''pub const OPTION_VOICE_MIC: &str = "apnadesk-voice-mic";

/// The microphone the user picked earlier if it is still plugged in, else the
/// Windows default. `None` means this PC has no usable microphone.
pub fn preferred_voice_input() -> Option<String> {
    #[cfg(windows)]
    {
        use cpal::traits::{DeviceTrait, HostTrait};
        let saved = hbb_common::config::LocalConfig::get_option(OPTION_VOICE_MIC);
        if !saved.is_empty() {
            if let Ok(mut devices) = cpal::default_host().input_devices() {
                if devices.any(|d| d.name().map_or(false, |n| n == saved)) {
                    return Some(saved);
                }
            }
            log::warn!("Saved microphone is not connected, using the default");
        }
    }
    crate::get_default_sound_input()
}

#[inline]
fn get_audio_input() -> String {''',
     1, "Voice: remember the chosen microphone"),
    ("src/ipc.rs",
     '''                    crate::audio_service::set_voice_call_input_device(Some(value), true);
                } else if name == "unlock-pin" {''',
     '''                    hbb_common::config::LocalConfig::set_option(
                        crate::audio_service::OPTION_VOICE_MIC.to_owned(),
                        value.clone(),
                    );
                    crate::audio_service::set_voice_call_input_device(Some(value), true);
                } else if name == "unlock-pin" {''',
     1, "Voice: save the client's microphone"),
    ("src/flutter_ffi.rs",
     "        crate::audio_service::set_voice_call_input_device(Some(_device), true);",
     '''        hbb_common::config::LocalConfig::set_option(
            crate::audio_service::OPTION_VOICE_MIC.to_owned(),
            _device.clone(),
        );
        crate::audio_service::set_voice_call_input_device(Some(_device), true);''',
     1, "Voice: save the technician's microphone"),
    ("src/server/connection.rs",
     '''                crate::audio_service::set_voice_call_input_device(
                    crate::get_default_sound_input(),
                    false,
                );''',
     '''                let mic = crate::audio_service::preferred_voice_input();
                log::info!("Voice call accepted, microphone: {mic:?}");
                crate::audio_service::set_voice_call_input_device(mic, false);''',
     1, "Voice: client side uses the preferred microphone"),
    ("src/client/io_loop.rs",
     "            crate::audio_service::set_voice_call_input_device(get_default_sound_input(), false);",
     '''            let mic = crate::audio_service::preferred_voice_input();
            log::info!("Voice call started, microphone: {mic:?}");
            if mic.is_none() {
                // Upstream would silently send this PC's system sound instead.
                self.handler.msgbox(
                    "custom-nocancel",
                    "Voice call",
                    "No microphone found. Connect one, then start the call again.",
                    "",
                );
                return None;
            }
            crate::audio_service::set_voice_call_input_device(mic, false);''',
     1, "Voice: technician side uses the preferred microphone, warns if none"),
    # "Mute" on the technician's toolbar means "do not play remote sound to me".
    # Upstream also used it to drop the technician's own voice at the client.
    ("src/server/connection.rs",
     "if !self.disable_audio && self.voice_calling {",
     "if self.voice_calling {",
     2, "Voice: technician's Mute must not silence their own voice"),
    # ---- input guard ---------------------------------------------------------
    ("Cargo.toml",
     '    "ioapiset",\n    "winspool",\n]',
     '    "ioapiset",\n    "winspool",\n    "processthreadsapi",\n    "winbase",\n]',
     1, "winapi features for the guard"),
    ("src/server.rs",
     '#[cfg(not(target_os = "android"))]\npub mod input_service;',
     '#[cfg(not(target_os = "android"))]\npub mod input_service;\n'
     '#[cfg(windows)]\npub(crate) mod apnadesk_guard;',
     1, "Register the guard module"),
    ("src/server/input_service.rs",
     '''pub fn handle_mouse_simulation_(evt: &MouseEvent, conn: i32) {
    if !active_mouse_(conn) {
        return;
    }
''',
     '''pub fn handle_mouse_simulation_(evt: &MouseEvent, conn: i32) {
    if !active_mouse_(conn) {
        return;
    }
    #[cfg(windows)]
    {
        let kind = evt.mask & MOUSE_TYPE_MASK;
        let is_move = kind == MOUSE_TYPE_MOVE || kind == MOUSE_TYPE_MOVE_RELATIVE;
        if !super::apnadesk_guard::allow_mouse(kind == MOUSE_TYPE_UP, !is_move) {
            return;
        }
    }
''',
     1, "Guard remote mouse"),
    ("src/server/input_service.rs",
     '''pub fn handle_key_(evt: &KeyEvent) {
    if EXITING.load(Ordering::SeqCst) {
        return;
    }
''',
     '''pub fn handle_key_(evt: &KeyEvent) {
    if EXITING.load(Ordering::SeqCst) {
        return;
    }
    #[cfg(windows)]
    if !super::apnadesk_guard::allow_key(evt.down || evt.press) {
        return;
    }
''',
     1, "Guard remote keyboard"),
    # ---- accept popup --------------------------------------------------------
    ("flutter/lib/main.dart",
     "kConnectionManagerWindowSizeClosedChat, Alignment.topRight);",
     "kConnectionManagerWindowSizeClosedChat, Alignment.topCenter);",
     2, "Accept popup: top center"),
    ("flutter/lib/desktop/widgets/windows_cm_window_position.dart",
     "await windowManager.setSizeAlignment(size, Alignment.topRight);",
     "await windowManager.setSizeAlignment(size, Alignment.topCenter);",
     1, "Accept popup: top center (fallback)"),
    ("flutter/lib/desktop/widgets/windows_cm_window_position.dart",
     "      screen.visibleFrame.right - scaledSize.width,",
     "      screen.visibleFrame.left +\n"
     "          (screen.visibleFrame.width - scaledSize.width) / 2,",
     1, "Accept popup: stay centered when chat opens"),
    ("flutter/windows/runner/flutter_window.cpp",
     "  RegisterPlugins(flutter_controller_->engine());\n\n  flutter::MethodChannel<> channel(",
     '''  RegisterPlugins(flutter_controller_->engine());

  // ApnaDesk: keep the client's session window out of the technician's view.
  // Before Windows 10 2004 this value would show a black box, so skip it there.
  if (wcsstr(::GetCommandLineW(), L"--cm") != nullptr) {
    using RtlGetVersionFn = LONG(WINAPI*)(OSVERSIONINFOW*);
    auto get_version = reinterpret_cast<RtlGetVersionFn>(::GetProcAddress(
        ::GetModuleHandleW(L"ntdll.dll"), "RtlGetVersion"));
    OSVERSIONINFOW version = {sizeof(version)};
    if (get_version && get_version(&version) == 0 &&
        version.dwBuildNumber >= 19041) {
      constexpr DWORD kExcludeFromCapture = 0x00000011;
      ::SetWindowDisplayAffinity(GetHandle(), kExcludeFromCapture);
    }
  }

  flutter::MethodChannel<> channel(''',
     1, "Session window hidden from capture"),
    # ---- branding ------------------------------------------------------------
    ("flutter/windows/runner/Runner.rc",
     'VALUE "FileDescription", "RustDesk Remote Desktop"',
     'VALUE "FileDescription", "ApnaDesk Remote Support"',
     1, "Exe description"),
    ("flutter/windows/runner/Runner.rc",
     'VALUE "ProductName", "RustDesk"',
     'VALUE "ProductName", "ApnaDesk"',
     1, "Exe product name"),
    ("flutter/windows/runner/main.cpp",
     'std::wstring app_name = L"RustDesk";',
     'std::wstring app_name = L"ApnaDesk";',
     1, "Window title"),
    ("flutter/lib/desktop/widgets/tabbar_widget.dart",
     '                              "RustDesk",',
     '                              "ApnaDesk",',
     1, "Tab bar title"),
    ("src/lang/en.rs",
     '("desk_tip", "Your desktop can be accessed with this ID and password."),',
     '("desk_tip", "Give this ID to your technician. Nobody can connect until you click Accept."),',
     1, "ID text without password"),
    ("flutter/lib/desktop/pages/desktop_home_page.dart",
     "      if (!isOutgoingOnly) buildPasswordBoard(context),",
     "      // ApnaDesk: no password, ID + Accept only.",
     1, "No password board"),
    ("flutter/lib/desktop/pages/desktop_home_page.dart",
     "      } else if (bind.mainIsInstalledLowerVersion()) {",
     "      } else if (false && bind.mainIsInstalledLowerVersion()) {",
     1, "No upgrade card"),
    ("flutter/lib/desktop/pages/desktop_home_page.dart",
     "      if (!isOutgoingOnly) buildIDBoard(context),",
     f"""      if (!isOutgoingOnly) buildIDBoard(context),
      Padding(
        padding: EdgeInsets.only(top: 8),
        child: Column(children: [
          Text('ApnaDesk v{VERSION}',
              style: TextStyle(fontSize: 13, fontWeight: FontWeight.bold)),
          SizedBox(height: 8),
          ElevatedButton.icon(
            onPressed: () => DesktopTabPage.onAddSetting(),
            icon: Icon(Icons.settings, size: 18),
            label: Text('Settings'),
          ),
        ]),
      ),""",
     1, "Version and Settings button"),
]

COPIES = [
    ("src/apnadesk_guard.rs", "src/server/apnadesk_guard.rs"),
    ("apnadesk.ico", "flutter/windows/runner/resources/app_icon.ico"),
    ("apnadesk.ico", "res/icon.ico"),
    ("apnadesk.ico", "res/tray-icon.ico"),
]


def main():
    for rel, old, new, count, label in PATCHES:
        path = ROOT / rel
        if not path.exists():
            sys.exit(f"PATCH FAILED, file missing: {rel}: {label}")
        # Bytes in and out, so line endings are never rewritten on Windows.
        text = path.read_bytes().decode("utf-8")
        if "\r\n" in text:
            old, new = old.replace("\n", "\r\n"), new.replace("\n", "\r\n")
        if text.count(new) == count and text.count(old) in (0, count) and (
                old not in text or old in new):
            print(f"SKIP (already applied): {label}")
            continue
        found = text.count(old)
        if found != count:
            sys.exit(f"PATCH FAILED {rel}: {label}: expected {count} match(es), found {found}")
        path.write_bytes(text.replace(old, new).encode("utf-8"))
        print(f"PATCHED {rel}: {label}")
    for src, dst in COPIES:
        source, target = ASSETS / src, ROOT / dst
        if not source.exists() or not target.parent.exists():
            sys.exit(f"COPY FAILED: {src} -> {dst}")
        shutil.copyfile(source, target)
        print(f"COPIED {src} -> {dst}")
    print(f"ApnaDesk {VERSION}: all patches applied")


if __name__ == "__main__":
    main()
