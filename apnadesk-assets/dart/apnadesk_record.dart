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

  const RecordStatus(
      {this.waiting = false,
      this.recording = false,
      this.seconds = 0,
      this.results = 0,
      this.saved = '',
      this.error = ''});

  factory RecordStatus.parse(String text) {
    final l = text.split('\n');
    if (l.length < 5) return const RecordStatus();
    return RecordStatus(
        waiting: l[0] == 'waiting',
        recording: l[0] == 'recording',
        seconds: int.tryParse(l[1]) ?? 0,
        results: int.tryParse(l[2]) ?? 0,
        saved: l[3],
        error: l[4]);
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
Future<List<String>> collectRecordings() async =>
    (await bind.mainGetCommon(key: 'apnadesk-record-collect'))
        .split('\n')
        .where((s) => s.isNotEmpty)
        .toList();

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

  @override
  void initState() {
    super.initState();
    if (isWindows) {
      _timer = Timer.periodic(const Duration(seconds: 10), (_) async {
        final files = await collectRecordings();
        if (mounted && files.isNotEmpty) setState(() => _saved = files.last);
      });
    }
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => _saved.isEmpty
      ? const Offstage()
      : Padding(
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 0),
          child: _Saved(
              path: _saved, onClose: () => setState(() => _saved = '')));
}

class _Saved extends StatelessWidget {
  final String path;
  final String error;
  final VoidCallback onClose;
  final Color? color;
  const _Saved(
      {Key? key,
      this.path = '',
      this.error = '',
      this.color,
      required this.onClose})
      : super(key: key);

  @override
  Widget build(BuildContext context) => Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(path.isEmpty ? error : 'Recording saved to $path',
              maxLines: 4,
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
                              : 'Recording is starting...',
                      style: const TextStyle(color: Colors.white, fontSize: 13)),
                ])
              : _Saved(
                  path: _now.saved,
                  error: _now.error,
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
  String _saved = '';
  String _error = '';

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
      final next =
          RecordStatus.parse(await bind.cmGetConfig(name: 'apnadesk-recording'));
      final done = _seen >= 0 && next.results != _seen;
      _seen = next.results;
      var saved = _saved, error = _error;
      if (done && !next.recording) {
        error = next.error;
        saved = next.saved;
        final files = await collectRecordings(); // none in the portable version
        if (files.isNotEmpty) saved = files.last;
      }
      if (mounted) {
        setState(() {
          _now = next;
          _on = next.recording || next.waiting;
          _saved = saved;
          _error = error;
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
      if (!_on && (_saved.isNotEmpty || _error.isNotEmpty))
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6),
          child: _Saved(
              path: _error.isEmpty ? _saved : '',
              error: _error,
              onClose: () => setState(() => _saved = _error = '')),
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
                _saved = _error = '';
              });
              await voiceCommand(true, next ? 'record=on' : 'record=off');
            },
            icon: Icon(_on ? Icons.stop_circle : Icons.fiber_manual_record,
                size: 16, color: Colors.redAccent),
            label: Text(
                _on
                    ? (_now.recording
                        ? 'Stop recording ${_now.time}'
                        : 'Stop recording (starting...)')
                    : 'Record my screen',
                style: const TextStyle(fontSize: 12)),
          ),
        ),
      ),
    ]);
  }
}
