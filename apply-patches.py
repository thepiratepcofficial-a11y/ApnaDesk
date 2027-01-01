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
import zipfile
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
     '''    // ApnaDesk: no password, ever. The client clicks Accept. The only exception is
    // a technician the client saved, see src/apnadesk_trust.rs.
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
     '#[cfg(not(any(target_os = "android", target_os = "ios", target_os = "linux")))]\n'
     "mod apnadesk_echo;\n"
     '#[cfg(not(any(target_os = "android", target_os = "ios", target_os = "linux")))]\n'
     "mod apnadesk_record;\n"
     '#[cfg(not(any(target_os = "android", target_os = "ios", target_os = "linux")))]\n'
     "mod apnadesk_record_audio;\n"
     "#[cfg(windows)]\n"
     "mod apnadesk_windows;\n"
     "#[cfg(windows)]\n"
     "mod apnadesk_cursor;\n"
     "#[cfg(windows)]\n"
     "mod apnadesk_trust;\n"
     "#[cfg(windows)]\n"
     "mod apnadesk_ring;\n"
     "#[cfg(windows)]\n"
     "mod apnadesk_class_record;\n"
     "#[cfg(windows)]\n"
     "mod apnadesk_webm;\n"
     "#[cfg(windows)]\n"
     "mod apnadesk_trust_store;\n"
     "#[cfg(windows)]\nmod live_class;\n"
     "#[cfg(windows)]\nmod apnadesk_net;\n"
     "#[cfg(windows)]\nmod apnadesk_service;\n"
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
                let packet = if crate::apnadesk_voice::active() {
                    let cleaned = echo
                        .get_or_insert_with(|| {
                            crate::apnadesk_echo::EchoCanceller::new(
                                config.output_rate,
                                config.encode_channel,
                            )
                        })
                        .process(packet);
                    if crate::apnadesk_voice::silent() {
                        sender.submit(&vec![0.; cleaned.len()]);
                        return;
                    }
                    cleaned
                } else {
                    *echo = None;
                    packet
                };
                #[cfg(windows)]
                sent.add(packet.iter().copied());
                sender.submit(packet);""",
     1, "Voice: echo cancellation and mute"),
    ("src/server/audio_service.rs",
     """        sender: audio_capture_queue::CapturePcmSender,
        rechannel_buffer: Vec<f32>,
    }""",
     """        sender: audio_capture_queue::CapturePcmSender,
        rechannel_buffer: Vec<f32>,
        #[cfg(windows)]
        echo: Option<crate::apnadesk_echo::EchoCanceller>,
        #[cfg(windows)]
        sent: crate::apnadesk_record_audio::Tap,
    }""",
     1, "Voice: echo canceller field"),
    ("src/server/audio_service.rs",
     """                rechannel_buffer: Vec::with_capacity(
                    capture_packet_layout(config.output_rate, config.encode_channel)?.1,
                ),
""",
     """                rechannel_buffer: Vec::with_capacity(
                    capture_packet_layout(config.output_rate, config.encode_channel)?.1,
                ),
                #[cfg(windows)]
                echo: None,
                #[cfg(windows)]
                sent: crate::apnadesk_record_audio::Tap::new(
                    config.output_rate,
                    config.encode_channel,
                ),
""",
     1, "Voice: echo canceller start"),
    ("src/server/audio_service.rs",
     """            let rechannel_buffer = &mut self.rechannel_buffer;
""",
     """            let rechannel_buffer = &mut self.rechannel_buffer;
            #[cfg(windows)]
            let echo = &mut self.echo;
            #[cfg(windows)]
            let sent = &self.sent;
""",
     1, "Voice: echo canceller use"),
    ("src/client.rs",
     """        config: &StreamConfig,
        device: &Device,
    ) -> ResultType<()> {
        self.device_channel = config.channels;""",
     """        config: &StreamConfig,
        device: &Device,
    ) -> ResultType<()>
    where
        f32: cpal::FromSample<T>,
    {
        self.device_channel = config.channels;""",
     1, "Voice: speaker sound can be read"),
    ("src/client.rs",
     """        let timeout = None;
        let stream = device.build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                playback_writer.write_output(data);
""",
     """        let timeout = None;
        #[cfg(windows)]
        let far = crate::apnadesk_echo::FarStream::new(config.sample_rate.0, config.channels);
        let stream = device.build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                playback_writer.write_output(data);
                #[cfg(windows)]
                far.played(
                    data.iter()
                        .map(|s| <f32 as cpal::FromSample<T>>::from_sample_(*s)),
                );
""",
     1, "Voice: give the speaker sound to the echo canceller"),
    ("Cargo.toml",
     """[target.'cfg(not(target_os = "linux"))'.dependencies]
""",
     """[target.'cfg(not(target_os = "linux"))'.dependencies]
aec3 = { package = "apnadesk_aec3", path = "libs/apnadesk_aec3" }
""",
     1, "Voice: echo canceller library"),
    ("Cargo.lock",
     """ "android-wakelock",
 "android_logger",
 "arboard",
""",
     """ "android-wakelock",
 "android_logger",
 "apnadesk_aec3",
 "arboard",
""",
     1, "Voice: echo canceller library (lock)"),
    ("Cargo.lock",
     """[[package]]
name = "arboard"
""",
     """[[package]]
name = "apnadesk_aec3"
version = "0.1.5"
dependencies = [
 "crossbeam-channel",
 "log",
 "num-complex",
 "rustfft",
]

[[package]]
name = "arboard"
""",
     1, "Voice: echo canceller library (lock entry)"),
    # ---- recording ---------------------------------------------------------------
    ("libs/scrap/src/common/record.rs",
     "const MIN_SECS: u64 = 1;",
     '#[path = "apnadesk_mkv.rs"]\npub mod apnadesk_mkv;\n'
     '#[path = "apnadesk_record_state.rs"]\npub mod apnadesk_state;\n\nconst MIN_SECS: u64 = 1;',
     1, "Recording: status"),
    ("libs/scrap/src/common/record.rs",
     """    pub fn new(ctx: RecorderContext) -> ResultType<Self> {
        Ok(Self {""",
     """    pub fn new(ctx: RecorderContext) -> ResultType<Self> {
        apnadesk_state::armed();
        Ok(Self {""",
     1, "Recording: waiting for the first picture"),
    ("libs/scrap/src/common/record.rs",
     "            self.send_state(RecordState::NewFile(ctx2.filename.clone()));",
     "            apnadesk_state::started(&ctx2.filename);\n"
     "            self.send_state(RecordState::NewFile(ctx2.filename.clone()));",
     1, "Recording: started"),
    ("libs/scrap/src/common/record.rs",
     """log::error!("check failed: {:?}", res);""",
     """log::error!("check failed: {:?}", res);
            if let Err(e) = res.as_ref() {
                apnadesk_state::failed("", &e.to_string());
            }""",
     2, "Recording: reason when it does not start"),
    ("libs/scrap/src/common/record.rs",
     """        let res = self.check(w, h, format);
        if res.is_err() {
            self.check_failed = true;
""",
     """        // A file is made only when there is a full picture to put in it.
        if self.pts.is_none() && !has_key_frame(frame) {
            bail!("waiting for a key frame");
        }
        let res = self.check(w, h, format);
        if res.is_err() {
            self.check_failed = true;
""",
     1, "Recording: no empty files"),
    ("libs/scrap/src/common/record.rs",
     "struct WebmRecorder {\n",
     """fn has_key_frame(frame: &video_frame::Union) -> bool {
    let list = match frame {
        video_frame::Union::Vp8s(x)
        | video_frame::Union::Vp9s(x)
        | video_frame::Union::Av1s(x)
        | video_frame::Union::H264s(x)
        | video_frame::Union::H265s(x) => x,
        _ => return false,
    };
    list.frames.iter().any(|f| f.key)
}

/// Picture and sound of every codec in one file; see apnadesk_mkv.rs.
struct ApnaRecorder {
    file: std::sync::Arc<std::sync::Mutex<apnadesk_mkv::Mkv>>,
    ctx: RecorderContext,
    ctx2: RecorderContext2,
    written: bool,
    start: Instant,
}

impl RecorderApi for ApnaRecorder {
    fn new(ctx: RecorderContext, ctx2: RecorderContext2) -> ResultType<Self> {
        use apnadesk_mkv::Codec;
        let codec = match ctx2.format {
            CodecFormat::VP8 => Codec::Vp8,
            CodecFormat::VP9 => Codec::Vp9,
            CodecFormat::AV1 => Codec::Av1,
            CodecFormat::H264 => Codec::H264,
            CodecFormat::H265 => Codec::H265,
            _ => bail!("unsupported codec type"),
        };
        let file = apnadesk_mkv::Mkv::new(&ctx2.filename, codec, ctx2.width, ctx2.height)?;
        let file = std::sync::Arc::new(std::sync::Mutex::new(file));
        apnadesk_state::add_file(&file);
        Ok(Self {
            file,
            ctx,
            ctx2,
            written: false,
            start: Instant::now(),
        })
    }

    fn write_video(&mut self, frame: &EncodedVideoFrame) -> bool {
        let ok = self.file.lock().map_or(false, |mut f| {
            f.video(&frame.data, frame.pts, frame.key, Instant::now())
        });
        self.written |= ok;
        ok
    }
}

impl Drop for ApnaRecorder {
    fn drop(&mut self) {
        apnadesk_state::remove_file(&self.file);
        let (saved, heard) = match self.file.lock() {
            Ok(mut f) => {
                let result = f.finish(Instant::now());
                if let Err(e) = &result {
                    log::error!("Recording {}: {e}", self.ctx2.filename);
                }
                (result.is_ok(), f.heard())
            }
            Err(_) => (false, false),
        };
        let long = self.start.elapsed().as_secs() >= MIN_SECS;
        let kept = saved && self.written && long;
        let mut state = RecordState::WriteTail;
        if !self.written || !long {
            std::fs::remove_file(&self.ctx2.filename).ok();
            state = RecordState::RemoveFile;
        }
        apnadesk_state::finished(&self.ctx2.filename, kept, heard);
        self.ctx.tx.as_ref().map(|tx| tx.send(state));
    }
}

struct WebmRecorder {
""",
     1, "Recording: key frame check"),
    ("libs/scrap/src/common/record.rs",
     """            self.inner = match format {
                CodecFormat::VP8 | CodecFormat::VP9 | CodecFormat::AV1 => Some(Box::new(
                    WebmRecorder::new(self.ctx.clone(), (*ctx2).clone())?,
                )),
                #[cfg(feature = "hwcodec")]
                _ => Some(Box::new(HwRecorder::new(
                    self.ctx.clone(),
                    (*ctx2).clone(),
                )?)),
                #[cfg(not(feature = "hwcodec"))]
                _ => bail!("unsupported codec type"),
            };
""",
     """            self.inner = Some(Box::new(ApnaRecorder::new(
                self.ctx.clone(),
                (*ctx2).clone(),
            )?));
""",
     1, "Recording: one file for picture and sound"),
    ("libs/scrap/src/common/record.rs",
     """                ".webm"
            } else {
                ".mp4"
            };""",
     """                ".webm"
            } else {
                ".mkv"
            };""",
     1, "Recording: file type"),
    ("libs/scrap/src/common/record.rs",
     "        if old_pts.clone().unwrap_or_default() > pts {\n",
     "        // ApnaDesk: the file writer handles a clock that starts again, so a\n"
     "        // restarted encoder no longer cuts the recording in two.\n"
     "        if false && old_pts.clone().unwrap_or_default() > pts {\n",
     1, "Recording: stays in one file"),
    ("src/client.rs",
     """        self.record = false;
        if start {
""",
     """        self.record = false;
        if start {
            #[cfg(windows)]
            crate::apnadesk_record_audio::start();
""",
     1, "Recording: sound on the technician's side"),
    ("src/server/video_service.rs",
     """    let recorder = if record_incoming {
        use crate::hbbs_http::record_upload;
""",
     """    let recorder = if record_incoming {
        #[cfg(windows)]
        crate::apnadesk_record_audio::start();
        use crate::hbbs_http::record_upload;
""",
     1, "Recording: sound on the client's side"),
    ("src/client.rs",
     """        } else {
            self.recorder = Default::default();
        }

        self.record = start;""",
     """        } else {
            self.recorder = Default::default();
            scrap::record::apnadesk_state::disarmed();
        }

        self.record = start;""",
     1, "Recording: stopped"),
    ("src/server/video_service.rs",
     """        &Config::get_option("allow-auto-record-incoming"),
    );
    let client_record = video_qos.record();""",
     """        &Config::get_option("allow-auto-record-incoming"),
    );
    #[cfg(windows)]
    let own_record = crate::apnadesk_record::wanted();
    #[cfg(windows)]
    let record_incoming = record_incoming || own_record;
    let client_record = video_qos.record();""",
     1, "Recording: the client's own button"),
    ("src/server/video_service.rs",
     """        #[cfg(windows)]
        if last_portable_service_running != crate::portable_service::client::running() {""",
     """        #[cfg(windows)]
        if own_record != crate::apnadesk_record::wanted() {
            log::info!("switch due to own recording changed");
            bail!("SWITCH");
        }
        #[cfg(windows)]
        if last_portable_service_running != crate::portable_service::client::running() {""",
     1, "Recording: start and stop at once"),
    ("src/server/connection.rs",
     """        self.closed = true;
        #[cfg(windows)]
        self.privacy_preparation.take();
""",
     """        self.closed = true;
        #[cfg(windows)]
        self.privacy_preparation.take();
        #[cfg(windows)]
        crate::apnadesk_trust::closed(self.inner.id());
        // Never carry the client's own recording over into the next session.
        #[cfg(windows)]
        {
            let me = self.inner.id();
            if !AUTHED_CONNS.lock().unwrap().iter().any(|c| c.conn_id != me) {
                crate::apnadesk_record::set(false);
            }
        }
""",
     1, "Recording: ends with the last session"),
    ("flutter/lib/desktop/pages/remote_page.dart",
     """    // Its own listener: turning the flag must not rebuild the page, which
""",
     """    paints.add(
        Positioned(bottom: 10, left: 10, child: RecordBadge(ffi: _ffi)));
    // Its own listener: turning the flag must not rebuild the page, which
""",
     1, "Recording: timer and saved message"),
    ("flutter/lib/desktop/pages/remote_page.dart",
     "import 'package:flutter/material.dart';\n",
     "import 'package:flutter/material.dart';\nimport 'package:flutter_hbb/desktop/widgets/apnadesk_record.dart';\n",
     1, "Recording: import"),
    ("src/server/input_service.rs",
     "    data.id = crate::cursor_content_id(data.width, data.height, data.hotx, data.hoty, &data.colors);\n",
     """    #[cfg(windows)]
    let standard = crate::apnadesk_cursor::standard(data.id);
    #[cfg(not(windows))]
    let standard: Option<u64> = None;
    data.id = standard.unwrap_or_else(|| {
        crate::cursor_content_id(data.width, data.height, data.hotx, data.hoty, &data.colors)
    });
""",
     1, "Pointer: standard shapes have a name"),
    ("flutter/lib/desktop/pages/server_page.dart",
     """                      onClick: () {
                        handleAccept(context);
                        windowManager.minimize();
                      },
                      text: 'Accept',""",
     """                      onClick: () {
                        handleAccept(context);
                        settleSessionWindow();
                      },
                      text: 'Accept',""",
     1, "Client window: stays open after Accept, so Record can be found"),
    ("flutter/lib/native/custom_cursor.dart",
     """    return _shownCursor(cursor);
  } else {
    final key = cursor.nativeKey(cache, scale);
""",
     """    return _shownCursor(cursor);
  } else {
    final standard = isWindows ? _standardCursors[cache.id] : null;
    if (standard != null) return standard;
    final key = cursor.nativeKey(cache, scale);
""",
     1, "Pointer: standard shapes are drawn by Windows"),
    ("flutter/lib/native/custom_cursor.dart",
     "MouseCursor buildCursorOfCache(\n",
     """/// ApnaDesk: the names from apnadesk_cursor.rs. Windows draws these itself, always
/// sharp and in the right size.
const _standardCursors = <String, MouseCursor>{
  kPreDefaultCursorId: SystemMouseCursors.basic,
  kPreForbiddenCursorId: SystemMouseCursors.forbidden,
  '1': SystemMouseCursors.basic,
  '2': SystemMouseCursors.text,
  '3': SystemMouseCursors.click,
  '4': SystemMouseCursors.wait,
  '5': SystemMouseCursors.progress,
  '6': SystemMouseCursors.precise,
  '7': SystemMouseCursors.resizeLeftRight,
  '8': SystemMouseCursors.resizeUpDown,
  '9': SystemMouseCursors.resizeUpLeftDownRight,
  '10': SystemMouseCursors.resizeUpRightDownLeft,
  '11': SystemMouseCursors.allScroll,
  '12': SystemMouseCursors.forbidden,
  '13': SystemMouseCursors.help,
};

MouseCursor buildCursorOfCache(
""",
     1, "Pointer: list of standard shapes"),
    # ---- remote pointer ------------------------------------------------------------
    # Windows draws odd-sized cursor bitmaps with a stray line at the edge.
    ("flutter/lib/native/custom_cursor.dart",
     """      final width = isLinux && cache.rasterWidth < cache.rasterHeight
          ? cache.rasterHeight
          : cache.rasterWidth;
      final height = isLinux ? width : cache.rasterHeight;
""",
     """      // ApnaDesk: Windows gets a standard square size (32, 48, 64...) too.
      final width = isWindows
          ? _windowsCursorSize(cache.rasterWidth, cache.rasterHeight)
          : isLinux && cache.rasterWidth < cache.rasterHeight
              ? cache.rasterHeight
              : cache.rasterWidth;
      final height = isLinux || isWindows ? width : cache.rasterHeight;
""",
     1, "Pointer: standard size"),
    ("flutter/lib/native/custom_cursor.dart",
     "                    : _padCursor(data, width)\n",
     """                    : isWindows
                        ? _padBgra(
                            data, cache.rasterWidth, cache.rasterHeight, width)
                        : _padCursor(data, width)
""",
     1, "Pointer: transparent border"),
    ("flutter/lib/native/custom_cursor.dart",
     "Uint8List _padCursor(Uint8List data, int size) {\n",
     """int _windowsCursorSize(int width, int height) {
  final side = width > height ? width : height;
  for (final size in const [32, 48, 64, 96, 128, 256]) {
    if (side < size) return size;
  }
  return side + 1;
}

/// Puts the picture in the top left corner of a clear square. The hot spot
/// does not move. `data` is raw BGRA, as CursorData makes it on Windows.
Uint8List _padBgra(Uint8List data, int width, int height, int size) {
  final out = Uint8List(size * size * 4);
  for (var y = 0; y < height; y++) {
    for (var x = 0; x < width; x++) {
      final from = (y * width + x) * 4, to = (y * size + x) * 4;
      // A fully clear pixel must be black, or Windows inverts what is below.
      if (data[from + 3] == 0) continue;
      out.setRange(to, to + 4, data, from);
    }
  }
  return out;
}

Uint8List _padCursor(Uint8List data, int size) {
""",
     1, "Pointer: padding"),
    ("flutter/lib/native/custom_cursor.dart",
     "import 'package:flutter_hbb/common.dart' show isLinux;",
     "import 'package:flutter_hbb/common.dart' show isLinux, isWindows;",
     1, "Pointer: import"),
    ("flutter/lib/models/model.dart",
     """      if (isWindows) {
        data = img2
            .copyResize(""",
     """      if (isWindows && scale < 1.0 && !image.hasPalette) {
        // Clear pixels must not leave a dark edge.
        data = _resizeWithAlpha(targetWidth, targetHeight)
            .getBytes(order: img2.ChannelOrder.bgra);
      } else if (isWindows) {
        data = img2
            .copyResize(""",
     1, "Pointer: clean edges when made smaller"),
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
     "import 'package:flutter/material.dart';\nimport 'package:flutter_hbb/desktop/widgets/apnadesk_access.dart';\nimport 'package:flutter_hbb/desktop/widgets/apnadesk_record.dart';\nimport 'package:flutter_hbb/desktop/widgets/apnadesk_voice.dart';\n",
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
          }
        }""",
     """            cmHiddenTimer?.cancel(); // or it would hide the call
            cmHiddenTimer = null;
            jumpTo(client.id);
            Future.delayed(Duration.zero, askInSessionWindow);
          }
        } else if (wasRinging && isWindows) {
          settleSessionWindow();
        }""",
     1, "Client window: always show an incoming call"),
    ("flutter/lib/models/server_model.dart",
     "        _clients[index].inVoiceCall = client.inVoiceCall;\n",
     "        final wasRinging = _clients[index].incomingVoiceCall;\n"
     "        _clients[index].inVoiceCall = client.inVoiceCall;\n",
     1, "Client window: notice the end of ringing"),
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
    # The exe is ours, not a RustDesk release: say so. The copyright line stays.
    ("flutter/windows/runner/Runner.rc",
     'VALUE "CompanyName", "Purslane Tech Pte. Ltd."',
     'VALUE "CompanyName", "ApnaDesk"',
     1, "Exe company"),
    ("flutter/windows/runner/Runner.rc",
     'VALUE "InternalName", "rustdesk"',
     'VALUE "InternalName", "ApnaDesk"',
     1, "Exe internal name"),
    ("flutter/windows/runner/Runner.rc",
     'VALUE "OriginalFilename", "rustdesk.exe"',
     'VALUE "OriginalFilename", "ApnaDesk.exe"',
     1, "Exe original file name"),
    ("flutter/windows/runner/Runner.rc",
     "#define VERSION_AS_STRING FLUTTER_VERSION\n",
     f'#define VERSION_AS_STRING "{VERSION}"\n',
     1, "Exe version text"),
    ("flutter/windows/runner/Runner.rc",
     "#define VERSION_AS_NUMBER FLUTTER_VERSION_MAJOR,FLUTTER_VERSION_MINOR,FLUTTER_VERSION_PATCH,FLUTTER_VERSION_BUILD\n",
     f"#define VERSION_AS_NUMBER {VERSION.replace('.', ',')},0\n",
     1, "Exe version number"),
    # ---- Microsoft Store edition ----------------------------------------------
    # Store apps live in Program Files\\WindowsApps. They must not offer "Install"
    # or "elevate": that would start an unsigned copy, or a service the Store forbids.
    (f"{HBB}/config.rs",
     """pub fn is_disable_installation() -> bool {
    is_some_hard_opton("disable-installation")
}
""",
     """pub fn is_disable_installation() -> bool {
    is_some_hard_opton("disable-installation") || is_store_app()
}

/// ApnaDesk: true when this copy came from Microsoft Store.
pub fn is_store_app() -> bool {
    #[cfg(windows)]
    {
        lazy_static::lazy_static! {
            static ref STORE: bool = std::env::current_exe().map_or(false, |p| {
                p.components()
                    .any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps"))
            });
        }
        *STORE
    }
    #[cfg(not(windows))]
    false
}
""",
     1, "Store edition: no Install button"),
    ("src/ui_cm_interface.rs",
     "    return !crate::platform::is_installed();\n",
     "    return !crate::platform::is_installed() && !hbb_common::config::is_store_app();\n",
     1, "Store edition: no Accept and elevate"),
    ("src/server/connection.rs",
     "            if !crate::platform::is_installed() && !portable_client::running() {\n",
     "            if !crate::platform::is_installed()\n"
     "                && !hbb_common::config::is_store_app()\n"
     "                && !portable_client::running()\n"
     "            {\n",
     1, "Store edition: no elevation from the technician"),
    ("flutter/windows/runner/main.cpp",
     'std::wstring app_name = L"RustDesk";',
     'std::wstring app_name = L"ApnaDesk";',
     1, "Window title"),
    ("flutter/lib/desktop/widgets/tabbar_widget.dart",
     '                              "RustDesk",',
     f'                              "ApnaDesk v{VERSION}",',
     1, "Tab bar title with version"),
    ("src/lang/en.rs",
     '("desk_tip", "Your desktop can be accessed with this ID and password."),',
     '("desk_tip", "Give this ID to your technician. Nobody can connect until you click Accept."),',
     1, "ID text without password"),
    ("flutter/lib/desktop/pages/desktop_home_page.dart",
     "      } else if (bind.mainIsInstalledLowerVersion()) {",
     "      } else if (false && bind.mainIsInstalledLowerVersion()) {",
     1, "No upgrade card"),
    ("flutter/lib/desktop/pages/desktop_home_page.dart",
     """                SingleChildScrollView(
                  controller: _leftPaneScrollController,
                  child: Column(
                    key: _childKey,
                    children: children,
                  ),
                ),
                Expanded(child: Container())
""",
     """                Expanded(
                  child: SingleChildScrollView(
                    controller: _leftPaneScrollController,
                    child: Column(
                      key: _childKey,
                      children: children,
                    ),
                  ),
                ),
""",
     1, "Sidebar: scrolls in a small window"),
    ("flutter/lib/desktop/pages/desktop_home_page.dart",
     "        width: isIncomingOnly ? 280.0 : 200.0,",
     "        width: isIncomingOnly ? 280.0 : 220.0,",
     1, "Sidebar: width"),
    ("flutter/lib/desktop/pages/desktop_home_page.dart",
     "import 'package:flutter/material.dart';\n",
     "import 'package:flutter/material.dart';\nimport 'package:flutter_hbb/desktop/widgets/apnadesk_home.dart';\n",
     1, "Main window: import"),
    ("flutter/lib/consts.dart",
     "const Size kConnectionManagerWindowSizeClosedChat = Size(300, 490);\n"
     "const Size kConnectionManagerWindowSizeOpenChat = Size(700, 490);",
     "const Size kConnectionManagerWindowSizeClosedChat = Size(300, 560);\n"
     "const Size kConnectionManagerWindowSizeOpenChat = Size(700, 560);",
     1, "Client window: room for calls and recording"),
    # ---- About -------------------------------------------------------------------
    ("flutter/lib/desktop/pages/desktop_setting_page.dart",
     "        child: _Card(title: translate('About RustDesk'), children: [",
     "        child: _Card(title: 'About ApnaDesk', children: [",
     1, "About: title"),
    ("flutter/lib/desktop/pages/desktop_setting_page.dart",
     """              SelectionArea(
                  child: Text('${translate('Version')}: $version')
                      .marginSymmetric(vertical: 4.0)),
""",
     """              SelectionArea(
                  child: Text('Version: ${apnaVersion()}')
                      .marginSymmetric(vertical: 4.0)),
              SelectionArea(
                  child: Text('RustDesk engine: $version')
                      .marginSymmetric(vertical: 4.0)),
""",
     1, "About: our version"),
    ("flutter/lib/desktop/pages/desktop_setting_page.dart",
     "import 'package:flutter/material.dart';\n",
     "import 'package:flutter/material.dart';\nimport 'package:flutter_hbb/desktop/widgets/apnadesk_sidebar.dart';\n",
     1, "About: import"),
    # ---- saved access ("Always allow this technician") ------------------------
    # The rules are in apnadesk-assets/src/apnadesk_trust*.rs. Old versions ignore
    # the new fields, so with an old version on either side Accept is needed.
    ("libs/base/protos/message.proto",
     """  string salt = 1;
  string challenge = 2;
}""",
     """  string salt = 1;
  string challenge = 2;
  bytes apnadesk_nonce = 1001;
}""",
     1, "Saved access: a fresh number for each connection"),
    ("libs/base/protos/message.proto",
     "  bool trusted_device_v2_supported = 19;\n",
     "  bool trusted_device_v2_supported = 19;\n"
     "  bytes apnadesk_pk = 1001;\n"
     "  bytes apnadesk_sig = 1002;\n",
     1, "Saved access: the technician's proof"),
    ("src/trusted_devices/client.rs",
     """    requested: bool,
    legacy: bool,
}""",
     """    requested: bool,
    legacy: bool,
    /// Key of the PC at the other end; only set after its identity was checked.
    pub apnadesk_peer_key: Option<Vec<u8>>,
}""",
     1, "Saved access: whom we are connected to"),
    ("src/trusted_devices/client.rs",
     """        Ok(Self {
            credentials: Some(credentials),
            ..Default::default()
        })""",
     """        Ok(Self {
            credentials: Some(credentials),
            apnadesk_peer_key: Some(key.to_vec()),
            ..Default::default()
        })""",
     1, "Saved access: remember the checked key"),
    ("src/client.rs",
     """    let msg_out = trust.login(msg_out).await?;
    peer.send(&msg_out).await
}""",
     """    #[allow(unused_mut)]
    let mut msg_out = trust.login(msg_out).await?;
    #[cfg(windows)]
    {
        let nonce = lc.read().unwrap().hash.apnadesk_nonce.clone();
        crate::apnadesk_trust::add_proof(&mut msg_out, &nonce, trust.apnadesk_peer_key.as_deref())
            .await;
    }
    peer.send(&msg_out).await
}""",
     1, "Saved access: the technician's app proves its key"),
    ("src/server/connection.rs",
     """            challenge: Config::get_auto_password(6),
            ..Default::default()
        };""",
     """            challenge: Config::get_auto_password(6),
            #[cfg(windows)]
            apnadesk_nonce: crate::apnadesk_trust::nonce(),
            ..Default::default()
        };""",
     1, "Saved access: send the fresh number"),
    ("src/server/connection.rs",
     "    start_cm_ipc_para: Option<StartCmIpcPara>,\n",
     """    start_cm_ipc_para: Option<StartCmIpcPara>,
    /// The key that this technician proved, in hex, or empty.
    apnadesk_key: String,
    apnadesk_via_saved: bool,
    /// The session window is running / a saved login waits for it.
    apnadesk_window: bool,
    apnadesk_waits: bool,
""",
     1, "Saved access: connection state"),
    ("src/server/connection.rs",
     "            auto_disconnect_timer: None,\n",
     """            auto_disconnect_timer: None,
            apnadesk_key: String::new(),
            apnadesk_via_saved: false,
            apnadesk_window: false,
            apnadesk_waits: false,
""",
     1, "Saved access: connection state, start"),
    ("src/server/connection.rs",
     """            {
                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                if should_use_terminal_os_login_scope(self.terminal, &lr.os_login.username) {
                    if let Some(keep_alive) = self.prepare_terminal_login_for_authorization().await
                    {
                        return keep_alive;
                    }
                }
                self.try_start_cm(lr.my_id, lr.my_name, false);
                if hbb_common::get_version_number""",
     """            {
                #[cfg(windows)]
                {
                    self.apnadesk_key = crate::apnadesk_trust::proven_key(
                        &self.lr,
                        &self.hash.apnadesk_nonce,
                        self.stream.is_secured(),
                    );
                    let saved = crate::apnadesk_trust::allow(&self.apnadesk_key, &self.lr).is_some();
                    crate::apnadesk_trust::set_quiet(saved);
                    if saved {
                        self.apnadesk_waits = true;
                        return self.apnadesk_saved_login().await;
                    }
                }
                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                if should_use_terminal_os_login_scope(self.terminal, &lr.os_login.username) {
                    if let Some(keep_alive) = self.prepare_terminal_login_for_authorization().await
                    {
                        return keep_alive;
                    }
                }
                self.try_start_cm(lr.my_id, lr.my_name, false);
                if hbb_common::get_version_number""",
     1, "Saved access: skip Accept for a proven, saved key"),
    ("src/server/connection.rs",
     """    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    fn try_start_cm_ipc(&mut self) {""",
     """    /// ApnaDesk: starts a session without Accept, but only once the session window
    /// is running, so the client can always see and end it. At the Windows sign-in
    /// screen no window is possible; there it starts at the sign-in, and until then
    /// Windows' own password or PIN protects the PC. Returns like `on_message`.
    #[cfg(windows)]
    async fn apnadesk_saved_login(&mut self) -> bool {
        if self.authorized || !self.apnadesk_waits {
            return true;
        }
        if !self.apnadesk_window && !crate::platform::is_prelogin() {
            return true;
        }
        self.apnadesk_waits = false;
        let (id, name) = (self.lr.my_id.clone(), self.lr.my_name.clone());
        // Checked again: it may have been removed while the window started.
        let Some(saved) = crate::apnadesk_trust::allow(&self.apnadesk_key, &self.lr) else {
            self.try_start_cm(id, name, false);
            self.send_login_error(crate::client::LOGIN_MSG_NO_PASSWORD_ACCESS)
                .await;
            return true;
        };
        let permissions = [
            (Permission::Keyboard, self.keyboard, saved.keyboard),
            (Permission::Clipboard, self.clipboard, saved.clipboard),
            (Permission::Audio, self.audio, saved.audio),
            (Permission::File, self.file, saved.file),
            (Permission::Restart, self.restart, saved.restart),
            (Permission::Recording, self.recording, saved.recording),
        ];
        self.keyboard = saved.keyboard;
        self.clipboard = saved.clipboard;
        self.audio = saved.audio;
        self.file = saved.file;
        self.restart = saved.restart;
        self.recording = saved.recording;
        for (permission, before, on) in permissions {
            if before != on {
                self.send_permission(permission, on).await;
            }
        }
        self.apnadesk_via_saved = true;
        self.trusted_device = None;
        self.require_2fa.take();
        if !self.send_logon_response_and_keep_alive().await {
            return false;
        }
        self.try_start_cm(id, name, self.authorized);
        true
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    fn try_start_cm_ipc(&mut self) {""",
     1, "Saved access: start the session when the window is there"),
    ("src/server/connection.rs",
     """    let mut stream = stream.ok_or(anyhow!("none stream"))?;
    loop {""",
     """    let mut stream = stream.ok_or(anyhow!("none stream"))?;
    #[cfg(windows)]
    tx_from_cm.send(Data::Config((crate::apnadesk_trust::WINDOW_READY.into(), None)))?;
    loop {""",
     1, "Saved access: the session window is there"),
    ("src/server/connection.rs",
     """                        ipc::Data::ChatMessage{text} => {
                            let mut misc = Misc::new();""",
     """                        #[cfg(windows)]
                        ipc::Data::Config((name, None)) if name == crate::apnadesk_trust::WINDOW_READY => {
                            conn.apnadesk_window = true;
                            if !conn.apnadesk_saved_login().await {
                                break;
                            }
                        }
                        ipc::Data::ChatMessage{text} => {
                            let mut misc = Misc::new();""",
     1, "Saved access: continue a waiting login"),
    ("src/server/connection.rs",
     """                            manual_disconnect = true;
                            conn.send_close_reason_no_retry("").await;""",
     """                            manual_disconnect = true;
                            #[cfg(windows)]
                            crate::apnadesk_trust::ended_by_client(conn.inner.id());
                            conn.send_close_reason_no_retry("").await;""",
     1, "Saved access: ask again after Disconnect"),
    ("src/server/connection.rs",
     """                            log::info!("Change permission {} -> {}", name, enabled);
""",
     """                            log::info!("Change permission {} -> {}", name, enabled);
                            #[cfg(windows)]
                            crate::apnadesk_trust::perm_changed(conn.inner.id(), &name, enabled);
""",
     1, "Saved access: keep the client's permission changes"),
    ("src/server/connection.rs",
     """                Some(data) = rx_from_authed.recv() => {
                    match data {
""",
     """                Some(data) = rx_from_authed.recv() => {
                    match data {
                        #[cfg(windows)]
                        ipc::Data::Config((name, None)) if name == crate::apnadesk_trust::END_SESSION => {
                            conn.send_close_reason_no_retry("").await;
                            manual_disconnect = true;
                            conn.on_close("saved access removed", true).await;
                            break;
                        }
""",
     1, "Saved access: Remove access ends the session"),
    ("src/server/connection.rs",
     """        self.session_last_recv_time = SESSIONS
            .lock()""",
     """        #[cfg(windows)]
        crate::apnadesk_trust::opened(
            self.inner.id(),
            &self.apnadesk_key,
            &self.lr,
            crate::apnadesk_trust_store::Perms {
                keyboard: self.keyboard,
                clipboard: self.clipboard,
                audio: self.audio,
                file: self.file,
                restart: self.restart,
                recording: self.recording,
            },
            self.apnadesk_via_saved,
        );
        self.session_last_recv_time = SESSIONS
            .lock()""",
     1, "Saved access: session list and log"),
    ("flutter/lib/models/server_model.dart",
     """    Future.delayed(Duration.zero, () async {
      if (!hideCm) windowOnTop(null);
    });
    // Only do the hidden task when on Desktop.
    if (client.authorized && isDesktop) {
      cmHiddenTimer = Timer(const Duration(seconds: 3), () {
        if (!hideCm) windowManager.minimize();
        cmHiddenTimer = null;
      });
    }
""",
     """    Future.delayed(Duration.zero, () async {
      if (isWindows) {
        // ApnaDesk: saved access starts minimised, a question opens the window.
        await (client.authorized ? settleSessionWindow() : askInSessionWindow());
      } else if (!hideCm) {
        windowOnTop(null);
      }
    });
    // Only do the hidden task when on Desktop.
    if (client.authorized && isDesktop && !isWindows) {
      cmHiddenTimer = Timer(const Duration(seconds: 3), () {
        if (!hideCm) windowManager.minimize();
        cmHiddenTimer = null;
      });
    }
""",
     1, "Session window: saved access starts minimised"),
    ("flutter/lib/models/server_model.dart",
     "            if (!hideCm) showCmWindow();\n",
     "            if (!hideCm && !settledSessions) showCmWindow();\n",
     1, "Session window: do not open it again"),
    ("flutter/lib/models/server_model.dart",
     """      } else if (!hideCm) {
        showCmWindow();
      }
    }
    if (_clients.length != oldClientLenght) {""",
     """      } else if (!hideCm && !settledSessions) {
        showCmWindow();
      }
    }
    if (_clients.length != oldClientLenght) {""",
     1, "Session window: do not open it again (list)"),
    ("flutter/lib/models/server_model.dart",
     """      if (desktopType == DesktopType.cm && !hideCm) {
        showCmWindow();
      }
      scrollToBottom();""",
     """      if (desktopType == DesktopType.cm && !hideCm && !settledSessions) {
        showCmWindow();
      }
      scrollToBottom();""",
     1, "Session window: do not open it again (new session)"),
    ("flutter/lib/models/server_model.dart",
     "  void _addTab(Client client) {\n",
     """  /// ApnaDesk: nobody waits for an answer, so the window stays out of the way.
  bool get settledSessions =>
      isWindows &&
      _clients.isNotEmpty &&
      _clients.every((c) => c.authorized || c.disconnected);

  /// ApnaDesk: after the last session, close finished tabs that nobody looks at
  /// and bring back the windows that were minimised at its start.
  Future<void> _tidySessions() async {
    if (!isWindows) return;
    if (_clients.any((c) => !c.disconnected)) {
      // Another session goes on, and no question is open any more.
      if (await windowManager.isAlwaysOnTop()) await settleSessionWindow();
      return;
    }
    await bind.mainGetCommon(key: 'apnadesk-windows:show');
    if (_clients.isNotEmpty && await windowManager.isMinimized()) {
      for (final c in _clients.toList()) {
        await bind.cmRemoveDisconnectedConnection(connId: c.id);
      }
    }
  }

  void _addTab(Client client) {
""",
     1, "Session window: helpers"),
    ("flutter/lib/models/server_model.dart",
     """      if (desktopType == DesktopType.cm && _clients.isEmpty) {
        hideCmWindow();
      }
      if (isAndroid) androidUpdatekeepScreenOn();
      notifyListeners();
    } catch (e) {
      debugPrint("onClientRemove failed,error:$e");""",
     """      if (desktopType == DesktopType.cm && _clients.isEmpty) {
        hideCmWindow();
      }
      if (desktopType == DesktopType.cm) _tidySessions();
      if (isAndroid) androidUpdatekeepScreenOn();
      notifyListeners();
    } catch (e) {
      debugPrint("onClientRemove failed,error:$e");""",
     1, "Session window: tidy up after the last session"),
    ("flutter/lib/main.dart",
     """  if (hide) {
    await hideCmWindow(isStartup: true);
  } else {
    await showCmWindow(isStartup: true);
  }
  setResizable(false);""",
     """  final quiet = isWindows &&
      await bind.cmGetConfig(name: 'apnadesk-access-quiet') == 'Y';
  if (hide || quiet) {
    // Saved access: the window opens minimised once the session is known.
    await hideCmWindow(isStartup: true);
  } else {
    await showCmWindow(isStartup: true);
  }
  setResizable(false);""",
     1, "Session window: no flash on the screen with saved access"),
    # ---- ringtone ---------------------------------------------------------------
    ("src/ui_cm_interface.rs",
     """        self.ui_handler.remove_connection(id, close);
    }
""",
     """        self.ui_handler.remove_connection(id, close);
        #[cfg(windows)]
        apnadesk_ring();
    }
""",
     1, "Ringtone: stop when the session ends"),
    ("src/ui_cm_interface.rs",
     """            client.incoming_voice_call = false;
            client.in_voice_call = true;
            self.ui_handler.update_voice_call_state(client);
        }
    }
""",
     """            client.incoming_voice_call = false;
            client.in_voice_call = true;
            self.ui_handler.update_voice_call_state(client);
        }
        #[cfg(windows)]
        apnadesk_ring();
    }
""",
     1, "Ringtone: stop when the call is answered"),
    ("src/ui_cm_interface.rs",
     """            client.incoming_voice_call = true;
            client.in_voice_call = false;
            self.ui_handler.update_voice_call_state(client);
        }
    }
""",
     """            client.incoming_voice_call = true;
            client.in_voice_call = false;
            self.ui_handler.update_voice_call_state(client);
        }
        #[cfg(windows)]
        apnadesk_ring();
    }
""",
     1, "Ringtone: start with the call"),
    ("src/ui_cm_interface.rs",
     """            client.incoming_voice_call = false;
            client.in_voice_call = false;
            self.ui_handler.update_voice_call_state(client);
        }
    }
}
""",
     """            client.incoming_voice_call = false;
            client.in_voice_call = false;
            self.ui_handler.update_voice_call_state(client);
        }
        #[cfg(windows)]
        apnadesk_ring();
    }
}

/// ApnaDesk: rings while any connected person waits for an answer.
#[cfg(windows)]
fn apnadesk_ring() {
    let waits = |c: &Client| c.incoming_voice_call && !c.disconnected;
    let ringing = CLIENTS.read().unwrap().values().any(waits);
    crate::apnadesk_ring::update(ringing);
}
""",
     1, "Ringtone: stop when the call is declined or cancelled"),
    ("Cargo.toml",
     """    "shellapi",
    "devguid",
""",
     """    "shellapi",
    "playsoundapi",
    "devguid",
""",
     1, "Ringtone: Windows sound function"),
    # ---- icon at the clock --------------------------------------------------------
    ("src/ipc.rs",
     "                        crate::Connection::alive_conns().len()\n",
     "                        // ApnaDesk: people who are in, not those who only ask.\n"
     "                        crate::apnadesk_trust::people()\n",
     1, "Tray: count real sessions"),
    ("src/tray.rs",
     """    let icon = tray_icon::Icon::from_rgba(icon_rgba, icon_width, icon_height)
        .context("Failed to open icon")?;
""",
     """    // ApnaDesk: the icon blinks between these two while somebody is connected.
    #[cfg(windows)]
    let alert_icon = tray_icon::Icon::from_rgba(
        apnadesk_alert(&icon_rgba, icon_width, icon_height),
        icon_width,
        icon_height,
    )
    .context("Failed to make the second icon")?;
    let icon = tray_icon::Icon::from_rgba(icon_rgba, icon_width, icon_height)
        .context("Failed to open icon")?;
    #[cfg(windows)]
    let (mut sessions, mut alert, mut last_blink) = (0usize, false, std::time::Instant::now());
""",
     1, "Tray: second icon for blinking"),
    ("src/tray.rs",
     """                            return;
                        }
                        open_func();
                        last_click""",
     """                            return;
                        }
                        // Open, or back to the icon when it is open already. During a
                        // session this is its own window, with Disconnect.
                        if !(sessions > 0 && crate::apnadesk_windows::toggle_session_window())
                            && !crate::apnadesk_windows::close_main_window()
                        {
                            open_func();
                        }
                        last_click""",
     1, "Tray: a click opens and closes the window"),
    ("src/tray.rs",
     """                Data::ControlledSessionCount(count) => {
                    _tray_icon""",
     """                Data::ControlledSessionCount(count) => {
                    sessions = count;
                    _tray_icon""",
     1, "Tray: remember the sessions"),
    ("src/tray.rs",
     """        #[cfg(windows)]
        if let Ok(data) = ipc_receiver.try_recv() {""",
     """        #[cfg(windows)]
        if (sessions > 0 || alert) && last_blink.elapsed() >= Duration::from_millis(600) {
            last_blink = std::time::Instant::now();
            alert = sessions > 0 && !alert;
            let next = if alert { &alert_icon } else { &icon };
            if let Some(t) = _tray_icon.lock().unwrap().as_mut() {
                t.set_icon(Some(next.clone())).ok();
            }
        }

        #[cfg(windows)]
        if let Ok(data) = ipc_receiver.try_recv() {""",
     1, "Tray: blink while somebody is connected"),
    ("src/tray.rs",
     "fn load_icon_from_asset() -> Option<image::DynamicImage> {\n",
     """/// The icon with a large red dot that is still clear at 16 pixels.
#[cfg(windows)]
fn apnadesk_alert(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut out = rgba.to_vec();
    let size = width.min(height) as f32;
    let (r, cx, cy) = (size * 0.34, width as f32 - size * 0.36, height as f32 - size * 0.36);
    for y in 0..height {
        for x in 0..width {
            let d = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
            let i = ((y * width + x) * 4) as usize;
            if d <= r {
                out[i..i + 4].copy_from_slice(&[225, 29, 29, 255]);
            } else if d <= r + size * 0.05 {
                out[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
            }
        }
    }
    out
}

fn load_icon_from_asset() -> Option<image::DynamicImage> {
""",
     1, "Tray: draw the second icon"),
    # ---- opening ApnaDesk again brings minimised windows back -----------------------
    ("flutter/windows/runner/main.cpp",
     "int APIENTRY wWinMain(_In_ HINSTANCE instance, _In_opt_ HINSTANCE prev,\n",
     """// ApnaDesk: remote sessions are other windows of the process that owns the main
// window. Bring back the ones that are minimised, in front of the main window.
static BOOL CALLBACK RestoreMinimized(HWND window, LPARAM owner) {
  DWORD pid = 0;
  ::GetWindowThreadProcessId(window, &pid);
  if (pid == static_cast<DWORD>(owner) && ::IsWindowVisible(window) &&
      ::IsIconic(window)) {
    ::ShowWindow(window, SW_RESTORE);
    ::SetForegroundWindow(window);
  }
  return TRUE;
}

int APIENTRY wWinMain(_In_ HINSTANCE instance, _In_opt_ HINSTANCE prev,
""",
     1, "Windows: helper that restores minimised windows"),
    ("flutter/windows/runner/main.cpp",
     """        ::ShowWindow(hwnd, SW_NORMAL);
        ::SetForegroundWindow(hwnd);
      }
      return EXIT_FAILURE;""",
     """        ::ShowWindow(hwnd, SW_NORMAL);
        ::SetForegroundWindow(hwnd);
        DWORD pid = 0;
        ::GetWindowThreadProcessId(hwnd, &pid);
        ::EnumWindows(RestoreMinimized, static_cast<LPARAM>(pid));
      }
      return EXIT_FAILURE;""",
     1, "Windows: the ApnaDesk icon brings minimised sessions back"),
    # ---- upgrades ------------------------------------------------------------------
    ("src/core_main.rs",
     """    if get_modified_time(&path) > get_modified_time(&Config::file())
        && get_modified_time(&path) < get_exe_time()
    {""",
     """    // ApnaDesk: this runs at every upgrade. The user's copy can hold another device
    // key than the service. Taking it over would make this PC a stranger to every
    // PC that saved it, so it is only used when the service has no identity yet.
    let own: Config = load_path(Config::file());
    if !own.is_empty() {
        log::info!("The service keeps its own ID and device key");
    } else if get_modified_time(&path) > get_modified_time(&Config::file())
        && get_modified_time(&path) < get_exe_time()
    {""",
     1, "Upgrade: keep the device key"),
    # ---- service and network look after themselves -------------------------------
    # apnadesk-assets/src/apnadesk_service.rs and apnadesk_net.rs
    ("src/platform/windows.rs",
     """        log::error!("run_service failed: {}", e);
""",
     """        crate::apnadesk_service::failed(&format!("{e:#}"));
""",
     1, "Service: a failure ends the process, so Windows starts it again"),
    ("src/platform/windows.rs",
     """            _ => ServiceControlHandlerResult::NotImplemented,
        }
    };

    // Register system service event handler""",
     """            // ApnaDesk: only for the log, which already has the event.
            ServiceControl::PowerEvent(_) => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        }
    };

    // Register system service event handler""",
     1, "Service: log sleep and wake"),
    ("src/platform/windows.rs",
     "        controls_accepted: ServiceControlAccept::STOP,",
     "        controls_accepted: ServiceControlAccept::STOP | ServiceControlAccept::POWER_EVENT,",
     1, "Service: hear sleep and wake"),
    ("src/platform/windows.rs",
     """    status_handle.set_service_status(next_status)?;

    let mut session_id = unsafe { get_current_session(share_rdp()) };
""",
     """    status_handle.set_service_status(next_status)?;
    crate::apnadesk_service::prepare();

    let mut session_id = unsafe { get_current_session(share_rdp()) };
""",
     1, "Service: restart rules"),
    ("src/platform/windows.rs",
     """    let mut stored_usid = None;
    loop {
""",
     """    let mut stored_usid = None;
    let mut deaf = 0;
    loop {
        crate::apnadesk_service::round();
""",
     1, "Service: watch its main loop"),
    ("src/platform/windows.rs",
     """                    }
                }
                _ => {}
            },
            Err(_) => {
                // timeout
                unsafe {
""",
     """                    }
                }
                // ApnaDesk: the line for commands is broken. Left alone, this loop would spin
                // here and never look after the background process again.
                _ => {
                    deaf += 1;
                    log::error!("The service does not hear commands ({deaf})");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    if deaf > 5 {
                        bail!("the service does not hear commands");
                    }
                }
            },
            Err(_) => {
                deaf = 0;
                if !h_process.is_null() && crate::apnadesk_service::worker_hangs().await {
                    unsafe { crate::apnadesk_service::end(h_process as _) };
                }
                // timeout
                unsafe {
""",
     1, "Service: replace a background process that hangs"),
    ("src/platform/windows.rs",
     """    run_after_run_cmds(false);
    std::process::exit(0);
}

/// Calculate""",
     """    // ApnaDesk: the installer opens the window after "Finish", if its box is ticked, and
    // starts the icon at the clock as the normal user. Nothing may open before that.
    if !std::env::args().any(|a| a == "--install-service") {
        run_after_run_cmds(false);
    }
    std::process::exit(0);
}

/// Calculate""",
     1, "Installer: no window before Finish"),
    ("src/rendezvous_mediator.rs",
     """impl RendezvousMediator {
    pub fn restart() {
""",
     """impl RendezvousMediator {
    #[cfg(windows)]
    fn apnadesk_watch() {
        crate::apnadesk_net::start(crate::apnadesk_net::Hooks {
            stopped: || config::option2bool("stop-service", &Config::get_option("stop-service")),
            // True from the request until the registration really begins again.
            pending: || MANUAL_RESTARTED.load(Ordering::SeqCst),
            restart: Self::restart,
            replace: || {
                // Only where the service starts a new one, and never during a session.
                if crate::is_server() && crate::server::AUTHED_CONNS.lock().unwrap().is_empty() {
                    log::logger().flush();
                    std::process::exit(1);
                }
            },
        });
    }

    pub fn restart() {
""",
     1, "ID server: restart helpers"),
    ("src/rendezvous_mediator.rs",
     """        *LAST_NOT_DEPLOYED_REGISTER.lock().await = None;
        loop {
""",
     """        *LAST_NOT_DEPLOYED_REGISTER.lock().await = None;
        #[cfg(windows)]
        Self::apnadesk_watch();
        loop {
""",
     1, "ID server: watch sleep, network and silence"),
    ("src/ui_interface.rs",
     """async fn check_connect_status_(reconnect: bool, rx: mpsc::UnboundedReceiver<ipc::Data>) {
""",
     """async fn check_connect_status_(reconnect: bool, rx: mpsc::UnboundedReceiver<ipc::Data>) {
    #[cfg(windows)]
    if !crate::common::is_cm() {
        crate::apnadesk_service::look_after();
    }
""",
     1, "App: start a stopped service"),
    ("src/tray.rs",
     "    allow_err!(make_tray());\n",
     "    #[cfg(windows)]\n    crate::apnadesk_service::look_after();\n    allow_err!(make_tray());\n",
     1, "Tray: start a stopped service"),
    ("src/ui_interface.rs",
     """            let mut timer = crate::rustdesk_interval(time::interval(time::Duration::from_secs(1)));
            loop {
                tokio::select! {
                    res = c.next() => {
                        match res {
""",
     """            let mut timer = crate::rustdesk_interval(time::interval(time::Duration::from_secs(1)));
            #[cfg(windows)]
            let mut line = crate::apnadesk_service::Line::default();
            loop {
                tokio::select! {
                    res = c.next() => {
                        #[cfg(windows)]
                        if matches!(res, Ok(Some(_))) {
                            line.heard();
                        }
                        match res {
""",
     1, "App: hear the background process"),
    ("src/ui_interface.rs",
     """                    _ = timer.tick() => {
                        c.send(&ipc::Data::OnlineStatus(None)).await.ok();
""",
     """                    _ = timer.tick() => {
                        #[cfg(windows)]
                        if line.dead() {
                            log::warn!("No answer from the background process, connecting to it again");
                            break;
                        }
                        c.send(&ipc::Data::OnlineStatus(None)).await.ok();
""",
     1, "App: never show an old state"),
    ("src/lang/en.rs",
     '("connecting_status", "Connecting to the RustDesk network..."),',
     '("connecting_status", "Connecting to the ApnaDesk network..."),',
     1, "Status text: connecting"),
    ("src/lang/en.rs",
     '("not_ready_status", "Not ready. Please check your connection"),',
     '("not_ready_status", "Not connected. ApnaDesk keeps trying by itself."),',
     1, "Status text: not connected"),
    ("src/server/connection.rs",
     "                            wakelock = Some(get_wakelock(display));\n",
     "                            wakelock = Some(get_wakelock(display));\n"
     "                            #[cfg(windows)]\n"
     "                            if display {\n"
     "                                crate::apnadesk_service::wake_screen();\n"
     "                            }\n",
     1, "Session: switch the client's screen on"),
    # ---- new look: colours and font ------------------------------------------------
    # The widgets are in apnadesk-assets/dart/apnadesk_theme.dart and apnadesk_home.dart
    ("flutter/lib/common.dart",
     "  static const Color grayBg = Color(0xFFEFEFF2);\n"
     "  static const Color accent = Color(0xFF0071FF);\n"
     "  static const Color accent50 = Color(0x770071FF);\n"
     "  static const Color accent80 = Color(0xAA0071FF);\n",
     "  static const Color grayBg = Color(0xFFEEF2F7);\n"
     "  static const Color accent = Color(0xFF2F6BEB);\n"
     "  static const Color accent50 = Color(0x772F6BEB);\n"
     "  static const Color accent80 = Color(0xAA2F6BEB);\n",
     1, "Look: blue and grey"),
    ("flutter/lib/common.dart", "Color(0xFF18191E)", "Color(0xFF0E1524)", 2,
     "Look: dark background"),
    ("flutter/lib/common.dart", "Color(0xFF24252B)", "Color(0xFF172033)", 5,
     "Look: dark panels"),
    ("flutter/lib/common.dart",
     "    brightness: Brightness.light,\n    hoverColor: Color.fromARGB(255, 224, 224, 224),",
     "    brightness: Brightness.light,\n    fontFamily: 'PublicSans',\n    hoverColor: Color(0xFFE3EBFC),",
     1, "Look: light theme"),
    ("flutter/lib/common.dart",
     "    brightness: Brightness.dark,\n    hoverColor: Color.fromARGB(255, 45, 46, 53),",
     "    brightness: Brightness.dark,\n    fontFamily: 'PublicSans',\n    hoverColor: Color(0xFF213357),",
     1, "Look: dark theme"),
    ("flutter/lib/common.dart",
     "        primary: Colors.blue, secondary: accent, background: grayBg),",
     "        primary: accent, secondary: accent, background: grayBg),",
     1, "Look: one blue (light)"),
    ("flutter/lib/common.dart",
     "      primary: Colors.blue,\n      secondary: accent,",
     "      primary: accent,\n      secondary: accent,",
     1, "Look: one blue (dark)"),
    ("flutter/pubspec.yaml",
     "  fonts:\n    - family: GestureIcons\n",
     "  fonts:\n"
     "    - family: PublicSans\n"
     "      fonts:\n"
     "        - asset: assets/PublicSans-400.ttf\n"
     "        - asset: assets/PublicSans-500.ttf\n"
     "          weight: 500\n"
     "        - asset: assets/PublicSans-600.ttf\n"
     "          weight: 600\n"
     "        - asset: assets/PublicSans-700.ttf\n"
     "          weight: 700\n"
     "    - family: GestureIcons\n",
     1, "Look: font"),
    ("flutter/windows/runner/main.cpp",
     "  Win32Window::Size size(800u, 600u);",
     "  Win32Window::Size size(1100u, 700u);",
     1, "Main window: size at the first start"),
    # ---- new look: main window -------------------------------------------------------
    ("flutter/lib/desktop/pages/desktop_home_page.dart",
     """        child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        buildLeftPane(context),
        if (!isIncomingOnly) const VerticalDivider(width: 1),
        if (!isIncomingOnly) Expanded(child: buildRightPane(context)),
      ],
    ));""",
     """        child: isIncomingOnly
            ? buildLeftPane(context)
            : ApnaShell(
                notice:
                    Obx(() => buildHelpCards(stateGlobal.updateUrl.value))));""",
     1, "Main window: menu and pages"),
    ("flutter/lib/desktop/pages/desktop_home_page.dart",
     "                  Color.fromARGB(255, 226, 66, 188),\n"
     "                  Color.fromARGB(255, 244, 114, 124),",
     "                  Color(0xFF0F1A30),\n"
     "                  Color(0xFF1D55D8),",
     1, "Main window: colour of messages"),
    ("flutter/lib/desktop/pages/desktop_tab_page.dart",
     "      {SettingsTabKey initialPage = SettingsTabKey.general}) {\n    try {",
     "      {SettingsTabKey initialPage = SettingsTabKey.general}) {\n"
     "    if (!bind.isIncomingOnly()) {\n"
     "      openApnaSettings(initialPage);\n"
     "      return;\n"
     "    }\n"
     "    try {",
     1, "Settings: a page of the main window"),
    ("flutter/lib/desktop/pages/desktop_tab_page.dart",
     "import 'package:flutter/material.dart';\n",
     "import 'package:flutter/material.dart';\nimport 'package:flutter_hbb/desktop/widgets/apnadesk_home.dart';\n",
     1, "Settings: import"),
    ("flutter/lib/desktop/pages/desktop_tab_page.dart",
     "                offstage: bind.isIncomingOnly() || bind.isDisableSettings(),",
     "                offstage: true, // ApnaDesk: Settings is in the menu",
     1, "Title bar: no second way to Settings"),
    ("flutter/lib/desktop/pages/connection_page.dart",
     "import 'package:flutter/material.dart';\n",
     "import 'package:flutter/material.dart';\n"
     "import 'package:flutter_hbb/desktop/widgets/apnadesk_home.dart';\n"
     "import 'package:flutter_hbb/desktop/widgets/apnadesk_theme.dart';\n",
     1, "Remote support page: import"),
    ("flutter/lib/desktop/pages/connection_page.dart",
     """      width: 320 + 20 * 2,
      padding: const EdgeInsets.fromLTRB(20, 24, 20, 22),
      decoration: BoxDecoration(
          borderRadius: const BorderRadius.all(Radius.circular(13)),
          border: Border.all(color: Theme.of(context).colorScheme.background)),
      child: Ink(
        child: Column(
          children: [
            getConnectionPageTitle(context, false).marginOnly(bottom: 15),
""",
     """      padding: const EdgeInsets.fromLTRB(22, 16, 22, 16),
      decoration: apnaPanel(ApnaColors.of(context)),
      child: Ink(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text('Help on another PC',
                    style: TextStyle(
                        fontSize: 15,
                        fontWeight: FontWeight.w600,
                        color: ApnaColors.of(context).ink))
                .marginOnly(bottom: 10),
""",
     1, "Remote support page: box for the other PC's ID"),
    ("flutter/lib/desktop/pages/connection_page.dart",
     "                            fontFamily: 'WorkSans',\n"
     "                            fontSize: 22,\n",
     "                            fontSize: 18,\n",
     1, "Remote support page: ID field"),
    ("flutter/lib/desktop/pages/connection_page.dart",
     """                )),
              ],
            ),
            Padding(
              padding: const EdgeInsets.only(top: 13.0),
              child: Row(mainAxisAlignment: MainAxisAlignment.end, children: [
                SizedBox(
                  height: 28.0,
                  child: ElevatedButton(
                    onPressed: () {
                      onConnect();
                    },
                    child: Text(translate("Connect")),
                  ),
                ),
                const SizedBox(width: 8),
                Container(
                  height: 28.0,
                  width: 28.0,
                  decoration: BoxDecoration(
                    border: Border.all(color: Theme.of(context).dividerColor),
                    borderRadius: BorderRadius.circular(8),
                  ),
""",
     """                )),
                const SizedBox(width: 10),
                SizedBox(
                  height: 46,
                  child: ElevatedButton(
                    onPressed: () {
                      onConnect();
                    },
                    child: Text(translate("Connect")),
                  ),
                ),
              ],
            ),
            Padding(
              padding: const EdgeInsets.only(top: 10.0),
              child: Wrap(spacing: 8, runSpacing: 8, children: [
                SizedBox(
                  height: 34,
                  child: OutlinedButton(
                    style: apnaPlainButton(ApnaColors.of(context)),
                    onPressed: () => onConnect(isFileTransfer: true),
                    child: Text(translate('Transfer file')),
                  ),
                ),
                Container(
                  height: 34,
                  width: 164,
                  decoration: BoxDecoration(
                    border:
                        Border.all(color: ApnaColors.of(context).edge),
                    borderRadius: BorderRadius.circular(8),
                  ),
""",
     1, "Remote support page: Connect beside the ID, other ways below"),
    ("flutter/lib/desktop/pages/connection_page.dart",
     """                              child: _menuOpen.value
                                  ? Transform.rotate(
                                      angle: pi,
                                      child: Icon(IconFont.more, size: 14),
                                    )
                                  : Icon(IconFont.more, size: 14),
""",
     """                              child: Row(
                                mainAxisAlignment: MainAxisAlignment.center,
                                children: [
                                  const Text('More ways to connect',
                                      style: TextStyle(
                                          fontSize: 13,
                                          fontWeight: FontWeight.w600)),
                                  Icon(
                                      _menuOpen.value
                                          ? Icons.arrow_drop_up
                                          : Icons.arrow_drop_down,
                                      size: 18),
                                ],
                              ),
""",
     1, "Remote support page: words instead of dots"),
    ("flutter/lib/desktop/pages/connection_page.dart",
     """    return Container(
        constraints: const BoxConstraints(maxWidth: 600), child: w);
""",
     "    return w;\n",
     1, "Remote support page: full width"),
    # ---- new look: the list of PCs -----------------------------------------------------
    ("flutter/lib/common/widgets/peer_card.dart",
     "final peerCardUiType = PeerUiType.grid.obs;",
     "final peerCardUiType = PeerUiType.list.obs;",
     1, "PC list: rows unless the user chose cards"),
    ("flutter/lib/common/widgets/peer_card.dart",
     "import 'package:flutter/material.dart';\n",
     "import 'package:flutter/material.dart';\nimport 'package:flutter_hbb/desktop/widgets/apnadesk_home.dart';\n",
     1, "PC list: import"),
    ("flutter/lib/common/widgets/peer_card.dart",
     """    final showNote = _showNote(peer);

    return Row(
      mainAxisSize: MainAxisSize.max,
""",
     """    final showNote = _showNote(peer);

    if (isDesktop && !isPortrait && peerCardUiType.value == PeerUiType.list) {
      return ApnaPeerRow(
        peer: peer,
        user: name,
        note: showNote ? peer.note : '',
        more: checkBoxOrActionMoreLandscape(peer, isTile: true),
        onConnect: () => widget.connect(context, peer.id),
      );
    }

    return Row(
      mainAxisSize: MainAxisSize.max,
""",
     1, "PC list: one row for each PC"),
    ("flutter/lib/common/widgets/peers_view.dart",
     "                      ? Container(height: 45, child: visibilityChild)",
     "                      ? Container(height: 60, child: visibilityChild)",
     1, "PC list: height of a row"),
    ("flutter/lib/common/widgets/peers_view.dart",
     """                          return buildOnePeer(peers[index], false).marginOnly(
                              right: space,
                              top: index == 0 ? 0 : space / 2,
                              bottom: space / 2);
""",
     """                          return buildOnePeer(peers[index], false)
                              .marginOnly(right: space);
""",
     1, "PC list: no gaps"),
    ("flutter/lib/common/widgets/peer_tab_page.dart",
     """                        child: Icon(model.tabIcon(t), color: color)
                            .paddingSymmetric(horizontal: 4),
""",
     """                        // ApnaDesk: words, where there is room for them.
                        child: isDesktop && !stateGlobal.isPortrait.value
                            ? Center(
                                child: Text(model.tabTooltip(t),
                                        style: TextStyle(
                                            fontSize: 14,
                                            fontWeight: selected
                                                ? FontWeight.w700
                                                : FontWeight.w500,
                                            color: color))
                                    .paddingSymmetric(horizontal: 8))
                            : Icon(model.tabIcon(t), color: color)
                                .paddingSymmetric(horizontal: 4),
""",
     1, "PC list: names of the tabs"),
    ("flutter/lib/common/widgets/peer_tab_page.dart",
     "              height: 32,\n              child: Container(\n                padding: stateGlobal.isPortrait.isTrue",
     "              height: 36,\n              child: Container(\n                padding: stateGlobal.isPortrait.isTrue",
     1, "PC list: height of the tabs"),
    # ---- new look: session window --------------------------------------------------------
    ("flutter/lib/desktop/pages/server_page.dart",
     "            Color(0xff00bfe1),\n            Color(0xff0071ff),\n",
     "            Color(0xFF0F1A30),\n            Color(0xFF0F1A30),\n",
     1, "Session window: colour of the head"),
    ("flutter/lib/desktop/pages/server_page.dart",
     "          size: 70,\n          borderRadius: 15,\n",
     "          size: 48,\n          borderRadius: 24,\n",
     1, "Session window: picture"),
    ("flutter/lib/desktop/pages/server_page.dart",
     "      width: 70,\n      height: 70,\n      alignment: Alignment.center,\n"
     "      decoration: BoxDecoration(\n        color: str2color(client.name),\n"
     "        borderRadius: BorderRadius.circular(15.0),\n",
     "      width: 48,\n      height: 48,\n      alignment: Alignment.center,\n"
     "      decoration: BoxDecoration(\n        color: const Color(0xFF2F6BEB),\n"
     "        borderRadius: BorderRadius.circular(24.0),\n",
     1, "Session window: first letter"),
    ("flutter/lib/desktop/pages/server_page.dart",
     "          fontSize: 55,\n",
     "          fontSize: 22,\n",
     1, "Session window: size of the letter"),
    ("flutter/lib/desktop/pages/server_page.dart",
     '                    "(${client.peerId})",\n',
     '                    "ID ${client.peerId}",\n',
     1, "Session window: ID"),
    ("flutter/lib/desktop/pages/server_page.dart",
     '''                          : "${translate("Request access to your device")}...",''',
     '''                          : "Wants to connect to this PC",''',
     1, "Session window: clear question"),
    ("flutter/lib/desktop/pages/server_page.dart",
     """      waitDuration: Duration.zero,
      child: Container(
        decoration: BoxDecoration(
          color: enabled
              ? (canModify ? MyTheme.accent : MyTheme.accent.withOpacity(0.6))
              : Colors.grey[700],
          borderRadius: BorderRadius.circular(10.0),
        ),
        padding: EdgeInsets.all(8.0),
        child: InkWell(
""",
     """      waitDuration: const Duration(seconds: 1),
      child: SizedBox(
        height: 34,
        child: InkWell(
""",
     1, "Session window: permissions as a list"),
    ("flutter/lib/desktop/pages/server_page.dart",
     """          child: Column(
            mainAxisAlignment: MainAxisAlignment.spaceAround,
            children: [
              Expanded(
                child: Icon(
                  iconData,
                  color: Colors.white,
                ),
              ),
            ],
          ),
""",
     """          child: Row(
            children: [
              Icon(iconData, size: 18),
              const SizedBox(width: 10),
              Expanded(
                child: Text(apnaPermission(tooltipText),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(fontSize: 13)),
              ),
              Icon(
                enabled ? Icons.check_box : Icons.check_box_outline_blank,
                size: 20,
                color: enabled && canModify ? MyTheme.accent : Colors.grey,
              ),
            ],
          ),
""",
     1, "Session window: one line for each permission"),
    ("flutter/lib/desktop/pages/server_page.dart",
     "      height: 160.0,\n      margin: EdgeInsets.all(5.0),\n      padding: EdgeInsets.all(5.0),\n",
     "      height: 186.0,\n      margin: EdgeInsets.all(5.0),\n      padding: const EdgeInsets.fromLTRB(12, 10, 8, 4),\n",
     1, "Session window: room for the list"),
    ("flutter/lib/desktop/pages/server_page.dart",
     """          Text(
            translate("Permissions"),
            style: TextStyle(fontSize: 16, fontWeight: FontWeight.bold),
            textAlign: TextAlign.center,
          ).marginOnly(left: 4.0, bottom: 8.0),
          Expanded(
            child: GridView.count(
              crossAxisCount: crossAxisCount,
              padding: EdgeInsets.symmetric(horizontal: spacing),
              mainAxisSpacing: spacing,
              crossAxisSpacing: spacing,
""",
     """          SizedBox(
            width: double.infinity,
            child: Text(
              client.authorized
                  ? '${client.name} may'
                  : 'If you accept, ${client.name} may',
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: const TextStyle(fontSize: 14, fontWeight: FontWeight.w700),
            ),
          ).marginOnly(bottom: 4.0),
          Expanded(
            child: ListView(
              padding: const EdgeInsets.only(right: 6),
""",
     1, "Session window: title of the list"),
    ("flutter/lib/desktop/pages/server_page.dart",
     "    final crossAxisCount = 4;\n    final spacing = 10.0;\n",
     "",
     1, "Session window: no grid"),
    ("flutter/lib/desktop/pages/server_page.dart",
     "                  color: Colors.redAccent,\n                  onClick: handleDisconnect,",
     "                  color: const Color(0xFFC42B2B),\n                  onClick: handleDisconnect,",
     1, "Session window: Disconnect"),
    ("flutter/lib/desktop/pages/server_page.dart",
     "    final borderRadius = BorderRadius.circular(10.0);\n    final btn = Container(\n      height: 28,\n",
     "    final borderRadius = BorderRadius.circular(8.0);\n    final btn = Container(\n      height: 38,\n",
     1, "Session window: larger buttons"),
    ("flutter/lib/desktop/pages/server_page.dart",
     """          mainAxisAlignment: MainAxisAlignment.center,
          children: [
            if (showAccept)
              Expanded(
""",
     """          mainAxisAlignment: MainAxisAlignment.center,
          // Decline on the left, Accept on the right.
          textDirection: TextDirection.rtl,
          children: [
            if (showAccept)
              Expanded(
""",
     1, "Session window: order of the buttons"),
    ("flutter/lib/desktop/pages/server_page.dart",
     "                onClick: handleDisconnect,\n                text: 'Cancel',\n",
     "                onClick: handleDisconnect,\n                text: 'Decline',\n",
     1, "Session window: Decline"),
    ("flutter/lib/desktop/pages/server_page.dart",
     """      children: [
        Offstage(
          offstage: true, // ApnaDesk: one Accept button only
""",
     """      children: [
        Container(
          width: double.infinity,
          margin: const EdgeInsets.all(4),
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
          decoration: BoxDecoration(
              color: const Color(0xFFFDF0D8),
              borderRadius: BorderRadius.circular(8)),
          child: const Text('Only accept someone you know and are expecting.',
              style: TextStyle(
                  fontSize: 13, height: 1.35, color: Color(0xFF573600))),
        ),
        Offstage(
          offstage: true, // ApnaDesk: one Accept button only
""",
     1, "Session window: warning before Accept"),
    ("flutter/lib/desktop/pages/server_page.dart",
     "const double buttonBottomMargin = 8;\n",
     """const double buttonBottomMargin = 8;

/// Short words for the list of permissions. Others keep RustDesk's text.
String apnaPermission(String text) {
  const words = {
    'Enable keyboard/mouse': 'Use mouse and keyboard',
    'Enable clipboard': 'Use the clipboard',
    'Enable audio': 'Hear sound',
    'Enable file copy and paste': 'Copy files',
    'Enable remote restart': 'Restart this PC',
    'Enable recording session': 'Record the session',
  };
  return words[text] ?? text;
}
""",
     1, "Session window: short words"),
]

# (file, first line, first line AFTER the part, new text, label)
REGIONS = [
    ("flutter/lib/desktop/pages/server_page.dart",
     "        Offstage(\n          offstage: !client.inVoiceCall,",
     "        Offstage(\n          offstage: !client.fromSwitch,",
     "        Flexible(\n"
     "          child: SingleChildScrollView(\n"
     "            child: Column(children: [\n"
     "              CmVoiceCallBar(client: client),\n"
     "              if (client.type_() == ClientType.remote) const CmRecordBar(),\n"
     "              CmAccessBar(client: client),\n"
     "            ]),\n"
     "          ),\n"
     "        ),\n",
     "Client window: Answer, Mute, Devices, End call, Record"),
    ("flutter/lib/desktop/pages/connection_page.dart",
     "    final isIncomingOnly = bind.isIncomingOnly();\n    startServiceWidget() => Offstage(",
     "  _buildConnStatusMsg() {",
     "    return Obx(() => ApnaStatus(\n"
     "        stopped: _svcStopped.value, status: stateGlobal.svcStatus.value));\n"
     "  }\n\n",
     "Status: short, at the bottom of the menu"),
    ("flutter/lib/desktop/pages/connection_page.dart",
     "    final isOutgoingOnly = bind.isOutgoingOnly();\n    return Column(",
     "  /// Callback for the connect button.",
     "    return ApnaRemoteLayout(\n"
     "        connect: _buildRemoteIDTextField(context),\n"
     "        peers: const PeerTabPage());\n"
     "  }\n\n",
     "Remote support page: layout"),
    # RustDesk's name, copyright and licence stay in About.
    ("flutter/lib/desktop/pages/desktop_setting_page.dart",
     "              InkWell(\n                  onTap: () {\n"
     "                    launchUrlString('https://rustdesk.com/privacy.html');",
     "              Container(\n                decoration: const BoxDecoration(color: Color(0xFF2c8cff)),",
     "              const ApnaCredits(),\n",
     "About: credits, licence and source code"),
]

COPIES = [
    ("src/apnadesk_guard.rs", "src/server/apnadesk_guard.rs"),
    ("src/apnadesk_voice.rs", "src/apnadesk_voice.rs"),
    ("src/apnadesk_echo.rs", "src/apnadesk_echo.rs"),
    ("src/apnadesk_record.rs", "src/apnadesk_record.rs"),
    ("src/apnadesk_record_copy.rs", "src/apnadesk_record_copy.rs"),
    ("src/apnadesk_record_state.rs", "libs/scrap/src/common/apnadesk_record_state.rs"),
    ("src/apnadesk_mkv.rs", "libs/scrap/src/common/apnadesk_mkv.rs"),
    ("src/apnadesk_record_audio.rs", "src/apnadesk_record_audio.rs"),
    ("src/apnadesk_windows.rs", "src/apnadesk_windows.rs"),
    ("src/apnadesk_cursor.rs", "src/apnadesk_cursor.rs"),
    ("src/apnadesk_trust.rs", "src/apnadesk_trust.rs"),
    ("src/apnadesk_ring.rs", "src/apnadesk_ring.rs"),
    ("src/apnadesk_net.rs", "src/apnadesk_net.rs"),
    ("src/apnadesk_service.rs", "src/apnadesk_service.rs"),
    ("src/apnadesk_class_record.rs", "src/apnadesk_class_record.rs"),
    ("src/apnadesk_webm.rs", "src/apnadesk_webm.rs"),
    ("src/apnadesk_trust_store.rs", "src/apnadesk_trust_store.rs"),
    ("aec3", "libs/apnadesk_aec3"),
    ("VERSION", "src/apnadesk_version.txt"),
    ("dart/apnadesk_access.dart", "flutter/lib/desktop/widgets/apnadesk_access.dart"),
    ("dart/apnadesk_record.dart", "flutter/lib/desktop/widgets/apnadesk_record.dart"),
    ("dart/apnadesk_sidebar.dart", "flutter/lib/desktop/widgets/apnadesk_sidebar.dart"),
    ("src/live_class.rs", "src/live_class.rs"),
    ("src/apnadesk_tunnel.rs", f"{HBB}/apnadesk_tunnel.rs"),
    ("dart/apnadesk_voice.dart", "flutter/lib/desktop/widgets/apnadesk_voice.dart"),
    ("dart/apnadesk_live_class.dart", "flutter/lib/desktop/widgets/apnadesk_live_class.dart"),
    ("dart/apnadesk_theme.dart", "flutter/lib/desktop/widgets/apnadesk_theme.dart"),
    ("dart/apnadesk_home.dart", "flutter/lib/desktop/widgets/apnadesk_home.dart"),
    ("fonts/PublicSans-400.ttf", "flutter/assets/PublicSans-400.ttf"),
    ("fonts/PublicSans-500.ttf", "flutter/assets/PublicSans-500.ttf"),
    ("fonts/PublicSans-600.ttf", "flutter/assets/PublicSans-600.ttf"),
    ("fonts/PublicSans-700.ttf", "flutter/assets/PublicSans-700.ttf"),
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
    # aec3 ships as a zip in the repo (109 files); unpack before copying.
    if not (ASSETS / "aec3").exists() and (ASSETS / "aec3.zip").exists():
        with zipfile.ZipFile(ASSETS / "aec3.zip") as z:
            z.extractall(ASSETS)
    for src, dst in COPIES:
        source, target = ASSETS / src, ROOT / dst
        if not source.exists() or not target.parent.exists():
            sys.exit(f"COPY FAILED: {src} -> {dst}")
        if source.is_dir():
            shutil.copytree(source, target, dirs_exist_ok=True)
        else:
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
