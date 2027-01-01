// ApnaDesk saved access: "Always allow this technician" in the session window,
// and the list in the main window. The rules are in src/apnadesk_trust.rs.
import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/desktop/widgets/apnadesk_theme.dart';
import 'package:flutter_hbb/desktop/widgets/apnadesk_voice.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_hbb/models/server_model.dart';
import 'package:window_manager/window_manager.dart';

class SavedTechnician {
  final String key;
  final String id;
  final String name;
  final String may;
  final int until;
  final bool connected;

  SavedTechnician(Map<String, dynamic> j)
      : key = j['key'] ?? '',
        id = j['id'] ?? '',
        name = j['name'] ?? '',
        may = j['may'] ?? '',
        until = j['until'] ?? 0,
        connected = j['on'] == true;

  String get untilDay {
    const months = [
      'Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', //
      'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'
    ];
    final d = DateTime.fromMillisecondsSinceEpoch(until * 1000);
    return '${d.day} ${months[d.month - 1]} ${d.year}';
  }

  /// The start of the key, for comparing by eye.
  String get shortKey => key.length < 16
      ? key
      : [for (var i = 0; i < 16; i += 4) key.substring(i, i + 4)].join(' ');
}

/// What the ApnaDesk service reports.
class AccessStatus {
  final bool answered;

  /// Why saved access cannot be used on this PC, or empty.
  final String why;
  final int max;
  final int days;
  final List<SavedTechnician> saved;
  final Map<String, dynamic> _sessions;
  final bool localInput;
  final String message;
  final int messageNo;

  AccessStatus._(this.answered, this.why, this.max, this.days, this.saved,
      this._sessions, this.localInput, this.message, this.messageNo);

  factory AccessStatus.none() => AccessStatus._(false,
      'The ApnaDesk service does not answer.', 0, 0, [], {}, true, '', 0);

  static Future<AccessStatus> read() async {
    try {
      final j = jsonDecode(await bind.cmGetConfig(name: 'apnadesk-access'));
      return AccessStatus._(
          true,
          j['why'],
          j['max'],
          j['days'],
          [for (final s in j['saved']) SavedTechnician(s)],
          Map<String, dynamic>.from(j['sessions']),
          j['local'] == true,
          j['message'],
          j['message_no']);
    } catch (_) {
      return AccessStatus.none();
    }
  }

  dynamic _session(int conn) => _sessions['$conn'];
  String keyOf(int conn) => _session(conn)?['key'] ?? '';
  bool viaSaved(int conn) => _session(conn)?['via'] == true;
  bool knows(int conn) => _session(conn) != null;

  SavedTechnician? find(String key) {
    for (final s in saved) {
      if (key.isNotEmpty && s.key == key) return s;
    }
    return null;
  }

  /// Saved technicians who are connected now without a new Accept.
  List<SavedTechnician> get connectedNow {
    final keys = [
      for (final s in _sessions.values)
        if (s['via'] == true) s['key']
    ];
    return saved.where((s) => keys.contains(s.key)).toList();
  }
}

/// Sends a command and returns the message that it caused, or ''.
Future<String> _do(String command, int seen) async {
  await voiceCommand(true, command);
  for (var i = 0; i < 10; i++) {
    await Future.delayed(const Duration(milliseconds: 200));
    final now = await AccessStatus.read();
    if (now.answered && now.messageNo != seen) return now.message;
  }
  return 'The ApnaDesk service does not answer. Restart this PC and try again.';
}

Future<bool> _warn(BuildContext context, String name, int days) async {
  Widget line(String text, {Color? color, bool bold = false}) => Padding(
      padding: const EdgeInsets.only(bottom: 8),
      child: Text(text,
          style: TextStyle(
              fontSize: 13,
              height: 1.35,
              color: color,
              fontWeight: bold ? FontWeight.w600 : null)));
  final yes = await showDialog<bool>(
    context: context,
    barrierDismissible: false,
    builder: (context) => AlertDialog(
      insetPadding: const EdgeInsets.all(12),
      titlePadding: const EdgeInsets.fromLTRB(16, 14, 16, 8),
      contentPadding: const EdgeInsets.symmetric(horizontal: 16),
      actionsPadding: const EdgeInsets.all(10),
      title: Text('Always allow $name?', style: const TextStyle(fontSize: 16)),
      content: SingleChildScrollView(
        child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              line('Did a stranger phone or message you, or say they are from '
                  'your bank, Microsoft or the police? Then it is a scam. '
                  'Press Cancel and Disconnect.',
                  color: Colors.redAccent, bold: true),
              line('For $days days this person can open this PC at any time '
                  'without asking you, also when you are away. They get the '
                  'permissions that are on now.'),
              line('Say yes only to someone you know and trust. Each time you '
                  'get a notice, and the ApnaDesk icon at the clock blinks. '
                  'Click it to remove access with one click.'),
            ]),
      ),
      actions: [
        OutlinedButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: const Text('Always allow')),
        ElevatedButton(
            autofocus: true,
            onPressed: () => Navigator.of(context).pop(false),
            child: const Text('Cancel')),
      ],
    ),
  );
  return yes == true;
}

/// In the client's session window.
class CmAccessBar extends StatefulWidget {
  final Client client;
  const CmAccessBar({Key? key, required this.client}) : super(key: key);

  @override
  State<CmAccessBar> createState() => _CmAccessBarState();
}

class _CmAccessBarState extends State<CmAccessBar> {
  Timer? _timer;
  AccessStatus _now = AccessStatus.none();
  bool _busy = false;
  bool _noticed = false;
  bool _wasMinimized = true;
  String _problem = '';

  int get _conn => widget.client.id;

  @override
  void initState() {
    super.initState();
    if (!isWindows) return;
    _refresh();
    _timer = Timer.periodic(const Duration(seconds: 1), (_) => _refresh());
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  Future<void> _refresh() async {
    if (_busy) return;
    _busy = true;
    try {
      final next = await AccessStatus.read();
      if (next.knows(_conn)) await _watchWindow(next);
      if (mounted) setState(() => _now = next);
    } finally {
      _busy = false;
    }
  }

  /// Tells the client once that the session runs, because its window is minimised.
  /// If the technician opened the window, it goes back: they cannot click in it, so
  /// it would only cover the screen. A chat message or a question keeps it open.
  Future<void> _watchWindow(AccessStatus next) async {
    if (!_noticed) {
      _noticed = true;
      final kind = next.viaSaved(_conn) ? 'access' : 'session';
      await bind.mainGetCommon(
          key: 'apnadesk-$kind-notice:${widget.client.name}');
    }
    final minimized = await windowManager.isMinimized();
    if (!minimized &&
        _wasMinimized &&
        !next.localInput &&
        !gFFI.chatModel.isShowCMSidePage) {
      await settleSessionWindow();
    }
    _wasMinimized = minimized;
  }

  Future<void> _run(String command) async {
    final problem = await _do(command, _now.messageNo);
    if (mounted) setState(() => _problem = problem);
    await _refresh();
  }

  Future<void> _save() async {
    if (_now.saved.length >= _now.max) {
      setState(() => _problem = 'You already have ${_now.max} saved '
          'technicians. Remove one in the main ApnaDesk window first.');
      return;
    }
    final seen = _now;
    if (await _warn(context, widget.client.name, seen.days)) {
      await _run('access-save=$_conn');
    }
  }

  @override
  Widget build(BuildContext context) {
    if (!isWindows || !_now.answered || !_now.knows(_conn)) {
      return const Offstage();
    }
    const small = TextStyle(fontSize: 12, height: 1.3);
    final key = _now.keyOf(_conn);
    final saved = _now.find(key);
    final via = _now.viaSaved(_conn);
    final remote = widget.client.type_() == ClientType.remote;
    final children = <Widget>[];
    if (via || saved != null) {
      children.add(Container(
        width: double.infinity,
        margin: const EdgeInsets.all(3),
        padding: const EdgeInsets.fromLTRB(10, 8, 10, 4),
        decoration: BoxDecoration(
            border: Border.all(color: Colors.orange),
            borderRadius: BorderRadius.circular(6)),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Text(
              via
                  ? 'Connected with saved access, without asking you.'
                  : 'This technician is saved.',
              style: small.copyWith(fontWeight: FontWeight.w600)),
          if (saved != null)
            Text('Can connect without asking until ${saved.untilDay}. '
                'Permission changes here are kept.', style: small),
          TextButton.icon(
            style: TextButton.styleFrom(
                foregroundColor: Colors.redAccent, padding: EdgeInsets.zero),
            onPressed: () => _run('access-remove=$key'),
            icon: const Icon(Icons.person_remove, size: 16),
            label: const Text('Remove access and disconnect', style: small),
          ),
        ]),
      ));
    } else if (remote && _now.why.isEmpty) {
      children.add(key.isEmpty
          ? const Padding(
              padding: EdgeInsets.symmetric(horizontal: 6, vertical: 4),
              child: Text(
                  'To save this technician, they need ApnaDesk 0.1.7 or newer.',
                  style: small))
          : InkWell(
              onTap: _save,
              child: Row(children: [
                Checkbox(value: false, onChanged: (_) => _save()),
                const Expanded(
                    child: Text('Always allow this technician', style: small)),
              ]),
            ));
    }
    if (_problem.isNotEmpty) {
      children.add(Padding(
        padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
        child: Text(_problem, style: small.copyWith(color: Colors.redAccent)),
      ));
    }
    return Column(mainAxisSize: MainAxisSize.min, children: children);
  }
}

/// On the card with this PC's ID: who can connect.
class WhoMayConnect extends StatefulWidget {
  final TextStyle style;
  const WhoMayConnect({Key? key, required this.style}) : super(key: key);

  @override
  State<WhoMayConnect> createState() => _WhoMayConnectState();
}

class _WhoMayConnectState extends State<WhoMayConnect> {
  Timer? _timer;
  AccessStatus _now = AccessStatus.none();
  bool _busy = false;

  @override
  void initState() {
    super.initState();
    if (!isWindows) return;
    _look();
    _timer = Timer.periodic(const Duration(seconds: 3), (_) => _look());
  }

  Future<void> _look() async {
    if (_busy) return;
    _busy = true;
    try {
      final next = await AccessStatus.read();
      if (mounted) setState(() => _now = next);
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
    final names = _now.saved.map((s) => s.name).join(' and ');
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        for (final s in _now.connectedNow)
          Text('${s.name} is connected with saved access.',
              style: widget.style.copyWith(fontWeight: FontWeight.w700)),
        Text(
            names.isEmpty
                ? 'Give this ID to your technician. Nobody can connect until '
                    'you click Accept.'
                : 'Give this ID to your technician. $names can connect without '
                    'asking. Everyone else needs your Accept.',
            style: widget.style),
      ],
    );
  }
}

/// The list of saved technicians.
class SavedAccessPage extends StatefulWidget {
  const SavedAccessPage({Key? key}) : super(key: key);

  @override
  State<SavedAccessPage> createState() => _SavedAccessPageState();
}

class _SavedAccessPageState extends State<SavedAccessPage> {
  Timer? _timer;
  AccessStatus? _now;
  String _problem = '';
  String? _log;

  @override
  void initState() {
    super.initState();
    _look();
    _timer = Timer.periodic(const Duration(seconds: 2), (_) => _look());
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  Future<void> _look() async {
    final next = await AccessStatus.read();
    final log = _log == null
        ? null
        : await bind.cmGetConfig(name: 'apnadesk-access-log');
    if (mounted) {
      setState(() {
        _now = next;
        if (_log != null) _log = log;
      });
    }
  }

  Future<void> _run(String command) async {
    final problem = await _do(command, _now?.messageNo ?? 0);
    if (mounted) setState(() => _problem = problem);
    await _look();
  }

  Widget _card(ApnaColors c, SavedTechnician s) {
    final days = _now?.days ?? 30;
    final left = DateTime.fromMillisecondsSinceEpoch(s.until * 1000)
        .difference(DateTime.now())
        .inDays;
    final part = days <= 0 ? 0.0 : (left / days).clamp(0.0, 1.0).toDouble();
    final quiet = TextStyle(fontSize: 14, height: 1.4, color: c.quiet);
    return Container(
      margin: const EdgeInsets.only(bottom: 14),
      padding: const EdgeInsets.fromLTRB(24, 20, 24, 20),
      decoration: apnaPanel(c),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
          Expanded(
            child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(s.name,
                      style: TextStyle(
                          fontSize: 18,
                          fontWeight: FontWeight.w700,
                          color: c.ink)),
                  Text('ID ${s.id}', style: quiet),
                  if (s.connected)
                    Text('Connected now',
                        style: quiet.copyWith(
                            color: c.ok, fontWeight: FontWeight.w600)),
                ]),
          ),
          const SizedBox(width: 16),
          Column(crossAxisAlignment: CrossAxisAlignment.end, children: [
            Text(
                left < 1
                    ? 'Ends today'
                    : '$left ${left == 1 ? 'day' : 'days'} left',
                style: TextStyle(
                    fontSize: 14, fontWeight: FontWeight.w600, color: c.ink)),
            Text('Until ${s.untilDay}', style: quiet),
          ]),
        ]),
        const SizedBox(height: 14),
        ClipRRect(
          borderRadius: BorderRadius.circular(4),
          child: LinearProgressIndicator(
              value: part,
              minHeight: 8,
              backgroundColor: c.tint,
              valueColor: const AlwaysStoppedAnimation<Color>(MyTheme.accent)),
        ),
        const SizedBox(height: 14),
        Text('May ${s.may}.',
            style: TextStyle(fontSize: 14, height: 1.4, color: c.ink)),
        Text('Key ${s.shortKey}', style: quiet),
        const SizedBox(height: 14),
        Wrap(spacing: 10, runSpacing: 10, children: [
          SizedBox(
            height: 42,
            child: ElevatedButton(
                onPressed: () => _run('access-renew=${s.key}'),
                child: Text('Renew for $days days')),
          ),
          SizedBox(
            height: 42,
            child: OutlinedButton(
                style: apnaPlainButton(c),
                onPressed: () => _run('access-remove=${s.key}'),
                child: const Text('Remove access')),
          ),
        ]),
      ]),
    );
  }

  @override
  Widget build(BuildContext context) {
    final c = ApnaColors.of(context);
    final now = _now;
    final log = _log;
    final text = TextStyle(fontSize: 14, height: 1.4, color: c.ink);
    Widget box(Widget child) => Container(
        width: double.infinity,
        margin: const EdgeInsets.only(bottom: 14),
        padding: const EdgeInsets.all(24),
        decoration: apnaPanel(c),
        child: child);
    return LayoutBuilder(
      builder: (context, size) => SingleChildScrollView(
        padding: size.maxWidth >= 700
            ? const EdgeInsets.fromLTRB(28, 24, 28, 24)
            : const EdgeInsets.all(14),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            ApnaPageTitle(
                'Saved access',
                'These people can connect to this PC without asking.'
                    '${(now?.max ?? 0) > 0 ? ' You can save up to ${now!.max}.' : ''}'),
            const SizedBox(height: 20),
            if (now == null)
              Text('...', style: text)
            else if (now.why.isNotEmpty)
              box(Text(now.why, style: text))
            else if (now.saved.isEmpty)
              box(Text('Nobody is saved. Each session needs your Accept.',
                  style: text))
            else
              ...now.saved.map((s) => _card(c, s)),
            if (_problem.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(bottom: 14),
                child: Text(_problem,
                    style: text.copyWith(color: Colors.redAccent)),
              ),
            Text(
                'To save someone you know and trust, tick "Always allow this '
                'technician" in the session window while they are connected. '
                'Never save a person who phoned or messaged you first.',
                style: text.copyWith(color: c.quiet)),
            const SizedBox(height: 14),
            if (now != null && now.why.isEmpty && log == null)
              Align(
                alignment: Alignment.centerLeft,
                child: OutlinedButton(
                    style: apnaPlainButton(c),
                    onPressed: () {
                      _log = '';
                      _look();
                    },
                    child: const Text('Show log')),
              ),
            if (log != null)
              box(SelectableText(
                  log.isEmpty
                      ? 'The log is empty.'
                      : log.split('\n').reversed.join('\n'),
                  style: TextStyle(fontSize: 12, height: 1.5, color: c.ink))),
          ],
        ),
      ),
    );
  }
}
