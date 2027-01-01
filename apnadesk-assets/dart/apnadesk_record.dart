// ApnaDesk: recording timer, "Saved to ...", and the client's own record button.
import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/desktop/widgets/apnadesk_voice.dart';
import 'package:flutter_hbb/models/model.dart';
import 'package:flutter_hbb/models/platform_model.dart';

/// What apnadesk_record_state.rs reports.
class RecordStatus {
  final bool waiting;
  final bool recording;
  final int seconds;
  final int results;
  final String saved;
  final String error;
  final String note;

  const RecordStatus(
      {this.waiting = false,
      this.recording = false,
      this.seconds = 0,
      this.results = 0,
      this.saved = '',
      this.error = '',
      this.note = ''});

  factory RecordStatus.parse(String text) {
    final l = text.split('\n');
    if (l.length < 6) return const RecordStatus();
    return RecordStatus(
        waiting: l[0] == 'waiting',
        recording: l[0] == 'recording',
        seconds: int.tryParse(l[1]) ?? 0,
        results: int.tryParse(l[2]) ?? 0,
        saved: l[3],
        error: l[4],
        note: l[5]);
  }

  String get time =>
      '${(seconds ~/ 60).toString().padLeft(2, '0')}:${(seconds % 60).toString().padLeft(2, '0')}';
}

Future<void> _openFolder(String file) async {
  final folder =
      file.isEmpty ? bind.mainVideoSaveDirectory(root: false) : File(file).parent.path;
  try {
    await Directory(folder).create(recursive: true);
    await Process.start('explorer.exe', [folder],
        mode: ProcessStartMode.detached);
  } catch (e) {
    showToast('The folder could not be opened: $folder');
  }
}

/// Moves recordings made by the Windows service into this user's Videos folder.
/// Returns new paths, and "!" plus a reason for a file that was not moved.
Future<List<String>> collectRecordings() async =>
    (await bind.mainGetCommon(key: 'apnadesk-record-collect'))
        .split('\n')
        .where((s) => s.isNotEmpty)
        .toList();

String _fileName(String path) => path.split(RegExp(r'[\\/]')).last;

/// Where this user finds a recording that the service made.
Future<String> _settle(RecordStatus done) async {
  final mine =
      '${bind.mainVideoSaveDirectory(root: false)}\\${_fileName(done.saved)}';
  // Another ApnaDesk window may be copying it right now.
  for (var i = 0; i < 20; i++) {
    for (final f in await collectRecordings()) {
      // Also when it went to another folder than Videos.
      if (f.startsWith('!') || _fileName(f) == _fileName(done.saved)) return f;
    }
    if (await File(mine).exists()) return mine;
    if (await File(done.saved).exists() && i > 5) return done.saved;
    await Future.delayed(const Duration(milliseconds: 500));
  }
  return '!The recording was made, but its file was not found: ${done.saved}';
}

/// Runs while the main window is open: a session can end, and its window close,
/// before the last recording was collected.
class RecordCollector extends StatefulWidget {
  const RecordCollector({Key? key}) : super(key: key);

  @override
  State<RecordCollector> createState() => _RecordCollectorState();
}

class _RecordCollectorState extends State<RecordCollector> {
  Timer? _timer;
  String _saved = '';
  int _sessions = 0;
  bool _busy = false;

  @override
  void initState() {
    super.initState();
    if (isWindows) {
      _timer = Timer.periodic(const Duration(seconds: 3), (_) => _look());
    }
  }

  Future<void> _look() async {
    if (_busy) return;
    _busy = true;
    try {
      final sessions =
          int.tryParse(await bind.cmGetConfig(name: 'apnadesk-sessions')) ?? 0;
      // During a session the record button below does this.
      final files = sessions > 0 ? <String>[] : await collectRecordings();
      if (mounted && (sessions != _sessions || files.isNotEmpty)) {
        setState(() {
          _sessions = sessions;
          if (files.isNotEmpty) _saved = files.last;
        });
      }
    } finally {
      _busy = false;
    }
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (_sessions > 0) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: const [
          SizedBox(height: 14),
          Text('Someone is connected to this PC',
              style: TextStyle(fontSize: 13, fontWeight: FontWeight.w600)),
          SizedBox(height: 4),
          CmRecordBar(),
        ],
      );
    }
    if (_saved.isEmpty) return const Offstage();
    return Padding(
      padding: const EdgeInsets.only(top: 12),
      child: _Saved.result(_saved, onClose: () => setState(() => _saved = '')),
    );
  }
}

class _Saved extends StatelessWidget {
  final String path;
  final String error;
  final String note;
  final VoidCallback onClose;
  final Color? color;
  const _Saved(
      {Key? key,
      this.path = '',
      this.error = '',
      this.note = '',
      this.color,
      required this.onClose})
      : super(key: key);

  /// `result` is a path, or "!" and a reason.
  factory _Saved.result(String result,
          {String note = '', required VoidCallback onClose}) =>
      result.startsWith('!')
          ? _Saved(error: result.substring(1), onClose: onClose)
          : _Saved(path: result, note: note, onClose: onClose);

  @override
  Widget build(BuildContext context) => Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
              path.isEmpty
                  ? error
                  : 'Recording saved to $path${note.isEmpty ? '' : '\n$note'}',
              maxLines: 7,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(fontSize: 12, color: color)),
          Row(mainAxisSize: MainAxisSize.min, children: [
            if (path.isNotEmpty)
              TextButton(
                  onPressed: () => _openFolder(path),
                  child: const Text('Open folder')),
            TextButton(onPressed: onClose, child: const Text('Close')),
          ]),
        ],
      );
}

/// Technician: red timer over the remote screen, also while the toolbar is hidden.
class RecordBadge extends StatefulWidget {
  final FFI ffi;
  const RecordBadge({Key? key, required this.ffi}) : super(key: key);

  @override
  State<RecordBadge> createState() => _RecordBadgeState();
}

class _RecordBadgeState extends State<RecordBadge> {
  Timer? _timer;
  RecordStatus _now = const RecordStatus();
  int _seen = 0;
  bool _mine = false;
  bool _showResult = false;

  RecordStatus _read() =>
      RecordStatus.parse(bind.mainGetCommonSync(key: 'apnadesk-recording'));

  @override
  void initState() {
    super.initState();
    if (!isWindows) return;
    _seen = _read().results;
    _timer = Timer.periodic(const Duration(seconds: 1), (_) => _tick());
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  void _tick() {
    final next = _read();
    final on = widget.ffi.recordingModel.start;
    if (on) _mine = true;
    if (!on && !_mine) {
      // Another session's recording is not shown here.
      _seen = next.results;
      if (!_showResult) return;
    }
    // No picture yet: ask the other PC for a full one again.
    if (on && next.waiting && next.seconds > 1 && next.seconds % 3 == 0) {
      sessionRefreshVideo(widget.ffi.sessionId, widget.ffi.ffiModel.pi);
    }
    if (!mounted) return;
    setState(() {
      _now = next;
      if (_mine && next.results != _seen && !on) {
        _showResult = true;
        _mine = false;
      }
      _seen = next.results;
    });
  }

  @override
  Widget build(BuildContext context) {
    final on = widget.ffi.recordingModel.start;
    if (!on && !_showResult) return const Offstage();
    return Material(
      color: const Color(0xEE1B232A),
      borderRadius: BorderRadius.circular(6),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 420),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
          child: on
              ? Row(mainAxisSize: MainAxisSize.min, children: [
                  const Icon(Icons.fiber_manual_record,
                      color: Colors.redAccent, size: 16),
                  const SizedBox(width: 6),
                  Text(
                      _now.recording
                          ? 'Recording ${_now.time}'
                          : _now.error.isNotEmpty
                              ? _now.error
                              : _now.seconds > 4
                                  ? 'No picture to record yet (${_now.seconds} s)'
                                  : 'Recording is starting...',
                      style: const TextStyle(color: Colors.white, fontSize: 13)),
                ])
              : _Saved(
                  path: _now.saved,
                  error: _now.error,
                  note: _now.note,
                  color: Colors.white,
                  onClose: () => setState(() => _showResult = false)),
        ),
      ),
    );
  }
}

/// Client: "Record this session" in the session window.
class CmRecordBar extends StatefulWidget {
  const CmRecordBar({Key? key}) : super(key: key);

  @override
  State<CmRecordBar> createState() => _CmRecordBarState();
}

class _CmRecordBarState extends State<CmRecordBar> {
  Timer? _timer;
  RecordStatus _now = const RecordStatus();
  bool _on = false;
  bool _busy = false;
  int _seen = -1;
  int _noAnswer = 0;
  bool _peerRecords = false;
  String _result = ''; // a path, or "!" and a reason
  String _note = '';

  @override
  void initState() {
    super.initState();
    if (isWindows) {
      _timer = Timer.periodic(const Duration(seconds: 1), (_) => _tick());
    }
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  Future<void> _tick() async {
    if (_busy) return;
    _busy = true;
    try {
      final text = await bind.cmGetConfig(name: 'apnadesk-recording');
      if (text.isEmpty) {
        // The ApnaDesk service gave no answer.
        if (_on && ++_noAnswer > 5 && mounted) {
          setState(() {
            _on = false;
            _result = '!Recording did not start, because the ApnaDesk service '
                'does not answer. Restart this PC and try again.';
          });
        }
        return;
      }
      _noAnswer = 0;
      final peer =
          await bind.cmGetConfig(name: 'apnadesk-peer-records') == 'Y';
      final next = RecordStatus.parse(text);
      final done = _seen >= 0 && next.results != _seen;
      _seen = next.results;
      var result = _result;
      if (done && !next.recording && !next.waiting) {
        result =
            next.error.isNotEmpty ? '!${next.error}' : await _settle(next);
      }
      if (mounted) {
        setState(() {
          _now = next;
          _peerRecords = peer;
          _on = next.recording || next.waiting;
          _result = result;
          _note = next.note;
        });
      }
    } finally {
      _busy = false;
    }
  }

  @override
  Widget build(BuildContext context) {
    if (!isWindows) return const Offstage();
    return Column(mainAxisSize: MainAxisSize.min, children: [
      if (_peerRecords)
        const Padding(
          padding: EdgeInsets.symmetric(horizontal: 6, vertical: 3),
          child: Text(
              'The other person is recording this session (picture and voice).',
              style: TextStyle(fontSize: 12, color: Colors.redAccent)),
        ),
      if (!_on && _result.isNotEmpty)
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6),
          child: _Saved.result(_result,
              note: _note, onClose: () => setState(() => _result = '')),
        ),
      Padding(
        padding: const EdgeInsets.all(3),
        child: SizedBox(
          width: double.infinity,
          child: OutlinedButton.icon(
            onPressed: () async {
              final next = !_on;
              setState(() {
                _on = next;
                _result = '';
                _noAnswer = 0;
              });
              await voiceCommand(true, next ? 'record=on' : 'record=off');
            },
            icon: Icon(_on ? Icons.stop_circle : Icons.fiber_manual_record,
                size: 16, color: Colors.redAccent),
            label: Text(
                _on
                    ? (_now.recording
                        ? 'Stop recording ${_now.time}'
                        : _now.seconds > 4
                            ? 'Stop (no picture yet)'
                            : 'Stop recording (starting...)')
                    : 'Record my screen',
                style: const TextStyle(fontSize: 12)),
          ),
        ),
      ),
    ]);
  }
}
