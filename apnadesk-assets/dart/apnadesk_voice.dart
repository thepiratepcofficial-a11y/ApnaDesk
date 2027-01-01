// ApnaDesk: voice call buttons for the client's session window, and the device
// dialog used on both sides.
import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_hbb/models/server_model.dart';
import 'package:window_manager/window_manager.dart';

const _kSpeaker = 'apnadesk-voice-speaker';
const _kError = 'apnadesk-voice-error';

/// On the client's PC the audio runs in the service, so ask it; on the
/// technician's PC it runs in this process.
Future<String> _status(bool isCm, String key) =>
    isCm ? bind.cmGetConfig(name: key) : bind.mainGetCommon(key: key);

Future<void> voiceCommand(bool isCm, String command) =>
    bind.setVoiceCallInputDevice(isCm: isCm, device: 'apnadesk:$command');

bool _asks(Client c) =>
    !c.disconnected && (!c.authorized || c.incomingVoiceCall);

/// Accept or a call needs an answer: the session window comes to the front, also
/// from the taskbar. Windows may refuse the focus, so it stays above all others.
Future<void> askInSessionWindow() async {
  if (!isWindows) return windowOnTop(null);
  for (var i = 0; i < 6; i++) {
    if (!gFFI.serverModel.clients.any(_asks)) return;
    final minimized = await windowManager.isMinimized();
    if (minimized) await windowManager.restore();
    if (i == 0 || minimized) {
      await windowManager.setAlwaysOnTop(true);
      await windowOnTop(null);
    }
    // The window may still be starting, or minimising from a moment ago.
    await Future.delayed(const Duration(milliseconds: 300));
  }
}

/// Nobody waits for an answer: this window and the other ApnaDesk windows go to
/// the taskbar. The icon at the clock blinks for as long as somebody is connected.
Future<void> settleSessionWindow() async {
  if (!isWindows) return windowManager.minimize();
  if (gFFI.serverModel.clients.any(_asks)) return;
  await windowManager.setAlwaysOnTop(false);
  if (await windowManager.getOpacity() != 1) await windowManager.setOpacity(1);
  await bind.mainGetCommon(key: 'apnadesk-windows:tuck');
  await bind.mainGetCommon(key: 'apnadesk-windows:hide-app');
}

class CmVoiceCallBar extends StatefulWidget {
  final Client client;
  const CmVoiceCallBar({Key? key, required this.client}) : super(key: key);

  @override
  State<CmVoiceCallBar> createState() => _CmVoiceCallBarState();
}

class _CmVoiceCallBarState extends State<CmVoiceCallBar> {
  Timer? _timer;
  bool _muted = false;
  String _error = '';

  int get _id => widget.client.id;

  @override
  void initState() {
    super.initState();
    _timer = Timer.periodic(const Duration(seconds: 2), (_) => _refresh());
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  Future<void> _refresh() async {
    if (!widget.client.inVoiceCall) {
      if (_muted || _error.isNotEmpty) {
        setState(() {
          _muted = false;
          _error = '';
        });
      }
      return;
    }
    final error = await _status(true, _kError);
    final muted = await _status(true, 'apnadesk-voice-muted') == 'Y';
    if (mounted && (error != _error || muted != _muted)) {
      setState(() {
        _error = error;
        _muted = muted;
      });
    }
  }

  Widget _button(String text, IconData icon, Color color, VoidCallback onTap) =>
      Expanded(
        child: Padding(
          padding: const EdgeInsets.all(3),
          child: ElevatedButton.icon(
            onPressed: onTap,
            icon: Icon(icon, size: 15, color: Colors.white),
            label: Text(text,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: const TextStyle(color: Colors.white, fontSize: 12)),
            style: ElevatedButton.styleFrom(
              backgroundColor: color,
              minimumSize: const Size(0, 34),
              padding: const EdgeInsets.symmetric(horizontal: 6),
            ),
          ),
        ),
      );

  Widget _note(String text) => Padding(
        padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 3),
        child: Text(text,
            maxLines: 5,
            overflow: TextOverflow.ellipsis,
            style: const TextStyle(fontSize: 12)),
      );

  @override
  Widget build(BuildContext context) {
    if (widget.client.incomingVoiceCall) {
      return Column(mainAxisSize: MainAxisSize.min, children: [
        _note('${widget.client.name} is calling you'),
        Row(children: [
          _button('Answer call', Icons.call_rounded, Colors.green.shade700,
              () => bind.cmHandleIncomingVoiceCall(id: _id, accept: true)),
          _button('Decline', Icons.phone_disabled_rounded, Colors.redAccent,
              () => bind.cmHandleIncomingVoiceCall(id: _id, accept: false)),
        ]),
      ]);
    }
    if (!widget.client.inVoiceCall) return const Offstage();
    return Column(mainAxisSize: MainAxisSize.min, children: [
      if (_error.isNotEmpty) _note(_error),
      Row(children: [
        _button(_muted ? 'Unmute' : 'Mute',
            _muted ? Icons.mic_off_rounded : Icons.mic_rounded, MyTheme.accent,
            () async {
          final next = !_muted;
          setState(() => _muted = next);
          await voiceCommand(true, next ? 'mute' : 'unmute');
        }),
        _button('Devices', Icons.headset_mic_rounded, MyTheme.accent,
            () => showVoiceDevices(context, true)),
        _button('End call', Icons.call_end_rounded, Colors.redAccent,
            () => bind.cmCloseVoiceCall(id: _id)),
      ]),
    ]);
  }
}

/// Microphone and speaker choice. Windows gives the real device names, so any
/// brand, USB or Bluetooth device appears here.
Future<void> showVoiceDevices(BuildContext context, bool isCm) async {
  final mics = (await bind.mainGetSoundInputs()).toSet().toList();
  final speakers = bind
      .mainGetCommonSync(key: 'apnadesk-sound-outputs')
      .split('\n')
      .where((s) => s.isNotEmpty)
      .toSet()
      .toList();
  var mic = await bind.getVoiceCallInputDevice(isCm: isCm);
  var speaker = await _status(isCm, _kSpeaker);
  if (!context.mounted) return;

  Widget list(String title, List<String> items, String value, bool allowDefault,
      String empty, ValueChanged<String> onChanged) {
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      Text(title, style: const TextStyle(fontSize: 13)),
      if (items.isEmpty)
        Text(empty, style: const TextStyle(fontSize: 12, color: Colors.red))
      else
        DropdownButton<String>(
          isExpanded: true,
          value: items.contains(value) ? value : (allowDefault ? '' : null),
          items: [
            if (allowDefault)
              const DropdownMenuItem(value: '', child: Text('Windows default')),
            ...items.map((d) => DropdownMenuItem(
                value: d, child: Text(d, overflow: TextOverflow.ellipsis))),
          ],
          onChanged: (v) => v == null ? null : onChanged(v),
        ),
      const SizedBox(height: 10),
    ]);
  }

  await showDialog<void>(
    context: context,
    builder: (context) => StatefulBuilder(
      builder: (context, setState) => AlertDialog(
        title: const Text('Call devices', style: TextStyle(fontSize: 16)),
        insetPadding: const EdgeInsets.all(10),
        content: SizedBox(
          width: 320,
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            list('Microphone', mics, mic, false,
                'No microphone found. Connect one and open this again.', (v) {
              setState(() => mic = v);
              bind.setVoiceCallInputDevice(isCm: isCm, device: v);
            }),
            list('Speaker', speakers, speaker, true,
                'No speaker found. Connect one and open this again.', (v) {
              setState(() => speaker = v);
              voiceCommand(isCm, 'speaker=$v');
            }),
          ]),
        ),
        actions: [
          TextButton(
              onPressed: () => Navigator.of(context).pop(),
              child: const Text('Done')),
        ],
      ),
    ),
  );
}
