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
    # The logic lives in apnadesk-assets/src/apnadesk_voice.rs.
    ("src/lib.rs", "mod kcp_stream;",
     '#[cfg(not(any(target_os = "android", target_os = "ios", target_os = "linux")))]\n'
     "mod apnadesk_voice;\n"
     "#[cfg(windows)]\nmod live_class;\n"
     "mod kcp_stream;",
     1, "Register the voice and Live Class modules"),
    ("src/server/audio_service.rs",
     """pub fn set_voice_call_input_device(device: Option<String>, set_if_present: bool) {
""",
     """pub fn set_voice_call_input_device(device: Option<String>, set_if_present: bool) {
    #[cfg(windows)]
    if device.is_none() && set_if_present {
        crate::apnadesk_voice::end();
    }
""",
     1, "Voice: clean up when a call ends"),
    ("src/server/audio_service.rs",
     "                    state.stream = Some(play(&sp)?);",
     """                    let opened = play(&sp);
                    #[cfg(windows)]
                    crate::apnadesk_voice::capture_result(
                        opened.as_ref().err().map(|e| format!("{e:#}")),
                    );
                    state.stream = Some(opened?);""",
     1, "Voice: report a microphone that does not start (new listener)"),
    ("src/server/audio_service.rs",
     """            None => {
                state.stream = Some(play(&sp)?);
            }""",
     """            None => {
                let opened = play(&sp);
                #[cfg(windows)]
                crate::apnadesk_voice::capture_result(
                    opened.as_ref().err().map(|e| format!("{e:#}")),
                );
                state.stream = Some(opened?);
            }""",
     1, "Voice: report a microphone that does not start (restart)"),
    ("src/server/audio_service.rs",
     """                    audio_capture::rechannel(packet, config.device_channel, rechannel_buffer);
                sender.submit(packet);""",
     """                    audio_capture::rechannel(packet, config.device_channel, rechannel_buffer);
                #[cfg(windows)]
                if crate::apnadesk_voice::muted() {
                    sender.submit(&vec![0.; packet.len()]);
                    return;
                }
                sender.submit(packet);""",
     1, "Voice: mute"),
    ("src/ipc.rs",
     """                    value = crate::audio_service::get_voice_call_input_device();
                } else if name == "unlock-pin" {""",
     """                    value = crate::audio_service::get_voice_call_input_device();
                } else if name.starts_with("apnadesk-") {
                    #[cfg(windows)]
                    {
                        value = match name.strip_prefix(crate::live_class::SIGN_REQUEST) {
                            Some(nonce) => crate::live_class::sign_request(nonce),
                            None => crate::apnadesk_voice::status(&name),
                        };
                    }
                    #[cfg(not(windows))]
                    {
                        value = None;
                    }
                } else if name == "unlock-pin" {""",
     1, "IPC: voice status and Live Class signature"),
    ("src/ipc.rs",
     """                    crate::audio_service::set_voice_call_input_device(Some(value), true);
                } else if name == "unlock-pin" {""",
     """                    #[cfg(windows)]
                    if crate::apnadesk_voice::command(&value) {
                        return;
                    }
                    crate::audio_service::set_voice_call_input_device(Some(value), true);
                } else if name == "unlock-pin" {""",
     1, "IPC: mute, speaker and saved microphone on the client's PC"),
    ("src/ipc.rs",
     "\nasync fn get_config_async(name: &str, ms_timeout: u64)",
     "\npub(crate) async fn get_config_async(name: &str, ms_timeout: u64)",
     1, "IPC: let Live Class ask for its signature"),
    ("src/flutter_ffi.rs",
     "        crate::audio_service::set_voice_call_input_device(Some(_device), true);",
     """        #[cfg(windows)]
        if crate::apnadesk_voice::command(&_device) {
            return;
        }
        crate::audio_service::set_voice_call_input_device(Some(_device), true);""",
     1, "Voice: mute, speaker and saved microphone on the technician's PC"),
    ("src/flutter_ffi.rs",
     """pub fn main_get_common(key: String) -> String {
""",
     """pub fn main_get_common(key: String) -> String {
    #[cfg(windows)]
    if key.starts_with("apnadesk-") {
        return crate::apnadesk_voice::status(&key).unwrap_or_default();
    }
""",
     1, "Voice status for the UI"),
    ("src/server/connection.rs",
     """                crate::audio_service::set_voice_call_input_device(
                    crate::get_default_sound_input(),
                    false,
                );""",
     """                #[cfg(windows)]
                crate::apnadesk_voice::begin();
                #[cfg(not(windows))]
                crate::audio_service::set_voice_call_input_device(
                    crate::get_default_sound_input(),
                    false,
                );""",
     1, "Voice: client side start"),
    ("src/client/io_loop.rs",
     "            crate::audio_service::set_voice_call_input_device(get_default_sound_input(), false);",
     """            #[cfg(windows)]
            if crate::apnadesk_voice::begin().is_none() {
                // Upstream would silently send this PC's system sound instead.
                crate::audio_service::set_voice_call_input_device(None, true);
                self.handler.msgbox(
                    "custom-nocancel",
                    "Voice call",
                    "No microphone was found, so the other person cannot hear you. Connect one, then start the call again.",
                    "",
                );
                return None;
            }
            #[cfg(not(windows))]
            crate::audio_service::set_voice_call_input_device(get_default_sound_input(), false);""",
     1, "Voice: technician side start, warns if no microphone"),
    ("src/client.rs",
     """        let device = AUDIO_HOST
            .default_output_device()
            .with_context(|| "Failed to get default output device")?;
        log::info!(
            "Using default output device: \\"{}\\"",""",
     """        #[cfg(windows)]
        let device = crate::apnadesk_voice::output_device();
        #[cfg(not(windows))]
        let device = AUDIO_HOST.default_output_device();
        let device = device.with_context(|| "Failed to get default output device")?;
        #[cfg(windows)]
        {
            self.playback_recovery.output_changes = crate::apnadesk_voice::output_changes();
        }
        log::info!(
            "Using output device: \\"{}\\"",""",
     1, "Speaker: use the chosen one"),
    ("src/client.rs",
     """        let mut audio_handler = AudioHandler::default();
        loop {
            #[cfg(target_os = "windows")]""",
     """        let mut audio_handler = AudioHandler::default();
        #[cfg(target_os = "windows")]
        let alive = Arc::new(());
        #[cfg(target_os = "windows")]
        crate::apnadesk_voice::watch_output(Arc::downgrade(&alive));
        loop {
            #[cfg(target_os = "windows")]""",
     1, "Speaker: watch for changes while playing"),
    ("src/client/audio_playback_recovery.rs",
     "    pending_output: Option<Box<AudioHandler>>,\n}",
     "    pending_output: Option<Box<AudioHandler>>,\n    pub(super) output_changes: usize,\n}",
     1, "Speaker: remember which device is open"),
    ("src/client/audio_playback_recovery.rs",
     "            self.playback_recovery.report_pending() || self.playback_start_timed_out(now)",
     """            self.playback_recovery.report_pending()
                || self.playback_start_timed_out(now)
                || (self.audio_stream.is_some()
                    && self.playback_recovery.output_changes
                        != crate::apnadesk_voice::output_changes())""",
     1, "Speaker: move to the new device during a call"),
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
    # ---- remote screen fits the window -----------------------------------------
    (f"{HBB}/config.rs",
     'keys::OPTION_VIEW_STYLE => self.get_string(key, "original", vec!["adaptive"]),',
     'keys::OPTION_VIEW_STYLE => self.get_string(key, "adaptive", vec!["original"]),',
     1, "Fit to window by default"),
    ("src/client.rs",
     """        let config = self.load_config();
        self.remember = !config.password.is_empty();""",
     """        let mut config = self.load_config();
        // ApnaDesk: every session opens fitted to the window, also for PCs
        // saved earlier with another view. It can still be changed in a session.
        config.view_style = "adaptive".to_owned();
        self.remember = !config.password.is_empty();""",
     1, "Fit to window at the start of every session"),
    # ---- session toolbar -------------------------------------------------------
    ("flutter/lib/desktop/widgets/remote_toolbar.dart",
     "    _pin = RxBool(false);",
     "    _pin = RxBool(true); // ApnaDesk: stays in place unless the user unpins it",
     1, "Toolbar: pinned by default"),
    ("flutter/lib/desktop/widgets/remote_toolbar.dart",
     "        _pin = RxBool(m['pin'] ?? false);",
     "        _pin = RxBool(m['pinned'] ?? true);",
     1, "Toolbar: ignore the old saved state"),
    ("flutter/lib/desktop/widgets/remote_toolbar.dart",
     "jsonEncode({'pin': _pin.value})",
     "jsonEncode({'pinned': _pin.value})",
     1, "Toolbar: save the new state"),
    ("flutter/lib/desktop/widgets/remote_toolbar.dart",
     """      collapse.value = results[0] ?? false;
      hide.value = results[1] ?? false;""",
     """      // ApnaDesk: always start open and visible. A state saved as collapsed
      // or hidden is switched off, so the menu items stay in step with it.
      if (results[0] ?? false) {
        bind.sessionToggleOption(
            sessionId: sessionId, value: kOptionCollapseToolbar);
      }
      if (results[1] ?? false) {
        bind.sessionToggleOption(
            sessionId: sessionId, value: kOptionHideToolbar);
      }
      collapse.value = false;
      hide.value = false;""",
     1, "Toolbar: always start open"),
    ("flutter/lib/desktop/widgets/remote_toolbar.dart",
     "  static const double buttonSize = 32;\n  static const double buttonHMargin = 2;",
     "  static const double buttonSize = 38;\n  static const double buttonHMargin = 6;",
     1, "Toolbar: larger and wider"),
    ("flutter/lib/desktop/widgets/remote_toolbar.dart",
     """      return [
        audioInput,
        Divider(),
        MenuButton(
          child: Text(translate('Stop voice call')),""",
     """      final muted =
          bind.mainGetCommonSync(key: 'apnadesk-voice-muted') == 'Y';
      return [
        MenuButton(
          child: Text(muted ? 'Unmute my microphone' : 'Mute my microphone'),
          onPressed: () => voiceCommand(false, muted ? 'unmute' : 'mute'),
          ffi: ffi,
        ),
        MenuButton(
          child: Text('Microphone and speaker...'),
          onPressed: () {
            final ctx = globalKey.currentContext;
            if (ctx != null) showVoiceDevices(ctx, false);
          },
          ffi: ffi,
        ),
        Divider(),
        MenuButton(
          child: Text(translate('Stop voice call')),""",
     1, "Voice menu: mute and devices"),
    ("flutter/lib/desktop/widgets/remote_toolbar.dart",
     "import 'package:flutter/material.dart';\n",
     "import 'package:flutter/material.dart';\nimport 'package:flutter_hbb/desktop/widgets/apnadesk_voice.dart';\n",
     1, "Voice menu: import"),
    ("flutter/lib/models/chat_model.dart",
     "    _voiceCallStatus.value = VoiceCallStatus.connected;\n",
     """    _voiceCallStatus.value = VoiceCallStatus.connected;
    if (isWindows) {
      // Say so when the microphone did not start, instead of a silent call.
      Future.delayed(const Duration(seconds: 4), () {
        final error = bind.mainGetCommonSync(key: 'apnadesk-voice-error');
        if (error.isNotEmpty) {
          showToast(error, timeout: const Duration(seconds: 8));
        }
      });
    }
""",
     1, "Voice: show the technician a microphone problem"),
    # ---- client window: calls and Accept ---------------------------------------
    # Upstream blocks this whole window while the technician's mouse is moving.
    # A popup that opens under their pointer then ignored the client's own click.
    # On Windows apnadesk_guard.rs already stops the technician's clicks here.
    ("flutter/lib/desktop/pages/server_page.dart",
     """bool allowRemoteCMModification() {
""",
     """bool allowRemoteCMModification() {
  if (isWindows) return true;
""",
     1, "Client window: never ignore the client's own click"),
    ("flutter/lib/desktop/pages/server_page.dart",
     "import 'package:flutter/material.dart';\n",
     "import 'package:flutter/material.dart';\nimport 'package:flutter_hbb/desktop/widgets/apnadesk_voice.dart';\n",
     1, "Client window: import"),
    ("flutter/lib/desktop/pages/server_page.dart",
     "          offstage: !showElevation || !showAccept,",
     "          offstage: true, // ApnaDesk: one Accept button only",
     1, "Client window: one Accept button"),
    ("flutter/lib/desktop/pages/server_page.dart",
     "            text: 'Elevate',",
     "            text: 'Allow admin access',",
     1, "Client window: clear admin button"),
    ("flutter/lib/models/server_model.dart",
     """            Future.delayed(Duration.zero, () {
              windowOnTop(null);
            });
          }""",
     """            cmHiddenTimer?.cancel(); // or it would hide the call
            cmHiddenTimer = null;
            Future.delayed(Duration.zero, showIncomingCall);
          }""",
     1, "Client window: always show an incoming call"),
    ("flutter/lib/models/server_model.dart",
     "import 'package:flutter/material.dart';\n",
     "import 'package:flutter/material.dart';\nimport 'package:flutter_hbb/desktop/widgets/apnadesk_voice.dart';\n",
     1, "Client window: import for calls"),
    # ---- Live Class ------------------------------------------------------------
    (f"{HBB}/lib.rs", "pub mod verifier;", "pub mod verifier;\npub mod apnadesk_tunnel;",
     1, "Live Class: secure bridge"),
    ("src/core_main.rs",
     '        } else if args[0] == "--whiteboard" {',
     """        } else if args[0] == "--live-class" {
            #[cfg(windows)]
            crate::live_class::run(&args);
            return None;
        } else if args[0] == "--whiteboard" {""",
     1, "Live Class: start option"),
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
          const LiveClassButton(),
        ]),
      ),""",
     1, "Version, Settings and Live Class buttons"),
    ("flutter/lib/desktop/pages/desktop_home_page.dart",
     "import 'package:flutter/material.dart';\n",
     "import 'package:flutter/material.dart';\nimport 'package:flutter_hbb/desktop/widgets/apnadesk_live_class.dart';\n",
     1, "Live Class button: import"),
]

# (file, first line, first line AFTER the part, new text, label)
REGIONS = [
    ("flutter/lib/desktop/pages/server_page.dart",
     "        Offstage(\n          offstage: !client.inVoiceCall,",
     "        Offstage(\n          offstage: !client.fromSwitch,",
     "        CmVoiceCallBar(client: client),\n",
     "Client window: Answer, Mute, Devices, End call"),
]

COPIES = [
    ("src/apnadesk_guard.rs", "src/server/apnadesk_guard.rs"),
    ("src/apnadesk_voice.rs", "src/apnadesk_voice.rs"),
    ("src/live_class.rs", "src/live_class.rs"),
    ("src/apnadesk_tunnel.rs", f"{HBB}/apnadesk_tunnel.rs"),
    ("dart/apnadesk_voice.dart", "flutter/lib/desktop/widgets/apnadesk_voice.dart"),
    ("dart/apnadesk_live_class.dart", "flutter/lib/desktop/widgets/apnadesk_live_class.dart"),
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
        if text.count(new) >= count and text.count(old) in (0, count) and (
                old not in text or old in new):
            print(f"SKIP (already applied): {label}")
            continue
        found = text.count(old)
        if found != count:
            sys.exit(f"PATCH FAILED {rel}: {label}: expected {count} match(es), found {found}")
        path.write_bytes(text.replace(old, new).encode("utf-8"))
        print(f"PATCHED {rel}: {label}")
    for rel, start, end, new, label in REGIONS:
        path = ROOT / rel
        raw = path.read_bytes().decode("utf-8")
        crlf = "\r\n" in raw
        text = raw.replace("\r\n", "\n")
        if new in text and start not in text:
            print(f"SKIP (already applied): {label}")
            continue
        if text.count(start) != 1 or text.count(end) != 1 or text.index(start) > text.index(end):
            sys.exit(f"PATCH FAILED {rel}: {label}: start or end not found")
        text = text[:text.index(start)] + new + text[text.index(end):]
        path.write_bytes((text.replace("\n", "\r\n") if crlf else text).encode("utf-8"))
        print(f"PATCHED {rel}: {label}")
    for src, dst in COPIES:
        source, target = ASSETS / src, ROOT / dst
        if not source.exists() or not target.parent.exists():
            sys.exit(f"COPY FAILED: {src} -> {dst}")
        shutil.copyfile(source, target)
        print(f"COPIED {src} -> {dst}")
    # Public certificate from class-server/setup.sh. Without it the app builds
    # normally and the Live Class button stays hidden.
    ca = ASSETS / "class-ca.pem"
    pem = ca.read_bytes() if ca.exists() else b""
    if b"PRIVATE KEY" in pem:
        sys.exit("class-ca.pem contains a PRIVATE KEY. Use certs/class-ca.pem.")
    if pem and b"-----BEGIN CERTIFICATE-----" not in pem:
        sys.exit("class-ca.pem is not a certificate")
    (ROOT / HBB / "apnadesk_class_ca.pem").write_bytes(pem)
    print("Live Class: ON" if pem else "Live Class: hidden (no apnadesk-assets/class-ca.pem)")
    print(f"ApnaDesk {VERSION}: all patches applied")


if __name__ == "__main__":
    main()
