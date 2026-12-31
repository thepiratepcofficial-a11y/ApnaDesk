// ApnaDesk Live Class: opens the class in its own window. It is separate from
// remote control: nobody in a class can see or control this PC.
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/models/platform_model.dart';

class LiveClassSection extends StatelessWidget {
  const LiveClassSection({Key? key}) : super(key: key);

  @override
  Widget build(BuildContext context) {
    // Hidden in builds made without the class server certificate.
    if (bind.mainGetCommonSync(key: 'apnadesk-class-ready') != 'Y') {
      return const Offstage();
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const SizedBox(height: 18),
        const Divider(height: 1),
        const SizedBox(height: 14),
        const Text('Live Class',
            style: TextStyle(fontSize: 14, fontWeight: FontWeight.w600)),
        const SizedBox(height: 2),
        Text('Teach with your screen and voice. It gives no control of any PC.',
            style: TextStyle(
                fontSize: 12,
                height: 1.35,
                color: Theme.of(context)
                    .textTheme
                    .bodyMedium
                    ?.color
                    ?.withOpacity(0.7))),
        const SizedBox(height: 10),
        ElevatedButton(
            onPressed: () => _open(['host']),
            child: const Text('Start a class')),
        const SizedBox(height: 6),
        OutlinedButton(
            onPressed: () => _showJoin(context),
            child: const Text('Join a class')),
      ],
    );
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

Future<void> _showJoin(BuildContext context) async {
  final host = TextEditingController();
  await showDialog<void>(
    context: context,
    builder: (context) {
      void join() {
        final id = host.text.replaceAll(RegExp(r'[^0-9A-Za-z_]'), '');
        if (id.isEmpty) return;
        Navigator.of(context).pop();
        _open(['student', id]);
      }

      return AlertDialog(
        title: const Text('Join a class'),
        content: SizedBox(
          width: 320,
          child: TextField(
            controller: host,
            autofocus: true,
            maxLength: 24,
            onSubmitted: (_) => join(),
            decoration: const InputDecoration(
                labelText: "Teacher's ApnaDesk ID", counterText: ''),
          ),
        ),
        actions: [
          TextButton(
              onPressed: () => Navigator.of(context).pop(),
              child: const Text('Cancel')),
          ElevatedButton(onPressed: join, child: const Text('Join')),
        ],
      );
    },
  );
}
