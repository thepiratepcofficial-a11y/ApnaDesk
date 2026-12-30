// ApnaDesk Live Class: opens the class in its own window. It is separate from
// remote control: nobody in a class can see or control this PC.
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/common/formatter/id_formatter.dart';
import 'package:flutter_hbb/models/platform_model.dart';

class LiveClassButton extends StatelessWidget {
  const LiveClassButton({Key? key}) : super(key: key);

  @override
  Widget build(BuildContext context) {
    // Hidden in builds made without the class server certificate.
    if (bind.mainGetCommonSync(key: 'apnadesk-class-ready') != 'Y') {
      return const Offstage();
    }
    return Padding(
      padding: const EdgeInsets.only(top: 8),
      child: ElevatedButton.icon(
        onPressed: () => _showLiveClass(context),
        icon: const Icon(Icons.school, size: 18),
        label: const Text('Live Class'),
      ),
    );
  }
}

Future<void> _open(List<String> args) async {
  try {
    await Process.start(Platform.resolvedExecutable, ['--live-class', ...args],
        mode: ProcessStartMode.detached);
  } catch (e) {
    showToast('Live Class could not start: $e');
  }
}

Future<void> _showLiveClass(BuildContext context) async {
  final host = TextEditingController();
  final myId = formatID(gFFI.serverModel.serverId.text.replaceAll(' ', ''));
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
        title: const Text('Live Class'),
        content: SizedBox(
          width: 360,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const Text('Join a class',
                  style: TextStyle(fontWeight: FontWeight.bold)),
              const SizedBox(height: 8),
              TextField(
                controller: host,
                autofocus: true,
                maxLength: 24,
                onSubmitted: (_) => join(),
                decoration: const InputDecoration(
                    labelText: "Host's ApnaDesk ID", counterText: ''),
              ),
              const SizedBox(height: 10),
              ElevatedButton(onPressed: join, child: const Text('Join')),
              const Divider(height: 36),
              const Text('Start a class',
                  style: TextStyle(fontWeight: FontWeight.bold)),
              const SizedBox(height: 8),
              Text('Students join with your ID: $myId'),
              const SizedBox(height: 10),
              ElevatedButton(
                onPressed: () {
                  Navigator.of(context).pop();
                  _open(['host']);
                },
                child: const Text('Start as host'),
              ),
            ],
          ),
        ),
        actions: [
          TextButton(
              onPressed: () => Navigator.of(context).pop(),
              child: const Text('Close')),
        ],
      );
    },
  );
}
