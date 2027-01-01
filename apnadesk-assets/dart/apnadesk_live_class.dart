// ApnaDesk Live Class: opens the class in its own window. It is separate from
// remote control: nobody in a class can see or control this PC.
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/desktop/widgets/apnadesk_theme.dart';
import 'package:flutter_hbb/models/platform_model.dart';

bool liveClassReady() =>
    bind.mainGetCommonSync(key: 'apnadesk-class-ready') == 'Y';

class LiveClassPage extends StatefulWidget {
  const LiveClassPage({Key? key}) : super(key: key);

  @override
  State<LiveClassPage> createState() => _LiveClassPageState();
}

class _LiveClassPageState extends State<LiveClassPage> {
  final _host = TextEditingController();
  String _problem = '';

  @override
  void dispose() {
    _host.dispose();
    super.dispose();
  }

  void _join() {
    final id = _host.text.replaceAll(RegExp(r'[^0-9A-Za-z_]'), '');
    setState(() => _problem = id.isEmpty ? "Enter the teacher's ID." : '');
    if (id.isNotEmpty) _open(['student', id]);
  }

  @override
  Widget build(BuildContext context) {
    final c = ApnaColors.of(context);
    const title = TextStyle(fontSize: 18, fontWeight: FontWeight.w700);

    final start = Container(
      padding: const EdgeInsets.all(24),
      decoration: BoxDecoration(
          color: kApnaHero, borderRadius: BorderRadius.circular(12)),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text('Start a class', style: title.copyWith(color: Colors.white)),
          const SizedBox(height: 10),
          const Text('Students join with your ID. You allow each one, up to 15.',
              style:
                  TextStyle(fontSize: 14, height: 1.4, color: Colors.white)),
          const SizedBox(height: 14),
          ValueListenableBuilder<TextEditingValue>(
            valueListenable: gFFI.serverModel.serverId,
            builder: (_, id, __) => FittedBox(
              fit: BoxFit.scaleDown,
              alignment: Alignment.centerLeft,
              child: SelectableText(id.text.isEmpty ? '...' : id.text,
                  maxLines: 1,
                  style: const TextStyle(
                      fontSize: 32,
                      fontWeight: FontWeight.w700,
                      color: Colors.white)),
            ),
          ),
          const SizedBox(height: 20),
          SizedBox(
            height: 46,
            child: ElevatedButton(
              style: ElevatedButton.styleFrom(
                elevation: 0,
                backgroundColor: Colors.white,
                foregroundColor: const Color(0xFF1743AB),
              ),
              onPressed: () => _open(['host']),
              child: const Text('Start a class'),
            ),
          ),
        ],
      ),
    );

    final join = Container(
      padding: const EdgeInsets.all(24),
      decoration: apnaPanel(c),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text('Join a class', style: title.copyWith(color: c.ink)),
          const SizedBox(height: 14),
          TextField(
            controller: _host,
            maxLength: 24,
            style: const TextStyle(fontSize: 18),
            onSubmitted: (_) => _join(),
            decoration: InputDecoration(
              labelText: "Teacher's ApnaDesk ID",
              counterText: '',
              errorText: _problem.isEmpty ? null : _problem,
            ),
          ),
          const SizedBox(height: 12),
          Text(
              'The teacher has to let you in. Only the teacher can see your '
              'camera.',
              style: TextStyle(fontSize: 14, height: 1.4, color: c.quiet)),
          const SizedBox(height: 20),
          SizedBox(
            height: 46,
            child: ElevatedButton(onPressed: _join, child: const Text('Join')),
          ),
        ],
      ),
    );

    return LayoutBuilder(builder: (context, box) {
      final wide = box.maxWidth >= 700;
      return SingleChildScrollView(
        padding: wide
            ? const EdgeInsets.fromLTRB(28, 24, 28, 24)
            : const EdgeInsets.all(14),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            const ApnaPageTitle('Live Class',
                'Teach with your screen and voice. It gives no control of any PC.'),
            const SizedBox(height: 20),
            if (wide)
              Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Expanded(child: start),
                  const SizedBox(width: 20),
                  Expanded(child: join),
                ],
              )
            else ...[start, const SizedBox(height: 14), join],
          ],
        ),
      );
    });
  }
}

Future<void> _open(List<String> args) async {
  showToast('Opening Live Class...');
  try {
    await Process.start(Platform.resolvedExecutable, ['--live-class', ...args],
        mode: ProcessStartMode.detached);
  } catch (e) {
    showToast('Live Class could not start: $e');
  }
}
