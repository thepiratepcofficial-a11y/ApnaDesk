// ApnaDesk: the main window. A menu on the left, one page for each part.
import 'dart:ui' show FontFeature;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/common/formatter/id_formatter.dart';
import 'package:flutter_hbb/consts.dart';
import 'package:flutter_hbb/desktop/pages/connection_page.dart';
import 'package:flutter_hbb/desktop/pages/desktop_setting_page.dart';
import 'package:flutter_hbb/desktop/widgets/apnadesk_access.dart';
import 'package:flutter_hbb/desktop/widgets/apnadesk_live_class.dart';
import 'package:flutter_hbb/desktop/widgets/apnadesk_record.dart';
import 'package:flutter_hbb/desktop/widgets/apnadesk_sidebar.dart';
import 'package:flutter_hbb/desktop/widgets/apnadesk_theme.dart';
import 'package:flutter_hbb/models/peer_model.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:flutter_hbb/models/state_model.dart';

enum ApnaPage { remote, liveClass, access, settings }

final ValueNotifier<ApnaPage> apnaPage =
    ValueNotifier<ApnaPage>(ApnaPage.remote);
SettingsTabKey _settingsTab = SettingsTabKey.general;

/// Every way into Settings comes here.
void openApnaSettings(SettingsTabKey tab) {
  _settingsTab = tab;
  apnaPage.value = ApnaPage.settings;
}

class ApnaShell extends StatelessWidget {
  /// Messages of the app, such as "install" or an error.
  final Widget notice;
  const ApnaShell({Key? key, required this.notice}) : super(key: key);

  @override
  Widget build(BuildContext context) {
    final c = ApnaColors.of(context);
    return Container(
      color: c.ground,
      child: LayoutBuilder(builder: (context, box) {
        final narrow = box.maxWidth < 940;
        return ValueListenableBuilder<ApnaPage>(
          valueListenable: apnaPage,
          builder: (context, page, _) => Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _Rail(page: page, narrow: narrow),
              VerticalDivider(width: 1, thickness: 1, color: c.line),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    notice,
                    Align(
                      alignment: Alignment.centerLeft,
                      child: Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 24),
                        child: ConstrainedBox(
                          constraints: const BoxConstraints(maxWidth: 520),
                          child: const RecordCollector(),
                        ),
                      ),
                    ),
                    Expanded(
                      child: Stack(
                        fit: StackFit.expand,
                        children: [
                          // Stays alive, so the typed ID and the list are kept.
                          Offstage(
                            offstage: page != ApnaPage.remote,
                            child: const ConnectionPage(),
                          ),
                          if (page == ApnaPage.liveClass)
                            const LiveClassPage(),
                          if (page == ApnaPage.access) const SavedAccessPage(),
                          if (page == ApnaPage.settings)
                            DesktopSettingPage(
                              key: const ValueKey(kTabLabelSettingPage),
                              initialTabkey: _settingsTab,
                            ),
                        ],
                      ),
                    ),
                  ],
                ),
              ),
            ],
          ),
        );
      }),
    );
  }
}

class _Rail extends StatelessWidget {
  final ApnaPage page;
  final bool narrow;
  const _Rail({Key? key, required this.page, required this.narrow})
      : super(key: key);

  @override
  Widget build(BuildContext context) {
    final c = ApnaColors.of(context);

    Widget entry(ApnaPage to, IconData icon, String label) {
      final on = page == to;
      final color = on ? c.tintInk : c.ink;
      final button = Material(
        color: on ? c.tint : Colors.transparent,
        borderRadius: BorderRadius.circular(8),
        child: InkWell(
          borderRadius: BorderRadius.circular(8),
          hoverColor: c.tint.withOpacity(0.6),
          onTap: () => to == ApnaPage.settings
              ? openApnaSettings(SettingsTabKey.general)
              : apnaPage.value = to,
          child: SizedBox(
            height: 44,
            child: narrow
                ? Center(child: Icon(icon, size: 20, color: color))
                : Row(children: [
                    const SizedBox(width: 12),
                    Icon(icon, size: 20, color: color),
                    const SizedBox(width: 12),
                    Expanded(
                      child: Text(label,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                              fontSize: 14,
                              color: color,
                              fontWeight:
                                  on ? FontWeight.w700 : FontWeight.w500)),
                    ),
                  ]),
          ),
        ),
      );
      return Padding(
        padding: const EdgeInsets.only(bottom: 4),
        child: Semantics(
          selected: on,
          button: true,
          child: narrow ? Tooltip(message: label, child: button) : button,
        ),
      );
    }

    return Container(
      width: narrow ? 64 : 208,
      color: c.panel,
      padding: EdgeInsets.symmetric(vertical: 16, horizontal: narrow ? 8 : 12),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          entry(ApnaPage.remote, Icons.desktop_windows_outlined,
              'Remote support'),
          // Hidden in builds without the class server certificate.
          if (liveClassReady())
            entry(ApnaPage.liveClass, Icons.school_outlined, 'Live Class'),
          entry(ApnaPage.access, Icons.vpn_key_outlined, 'Saved access'),
          entry(ApnaPage.settings, Icons.tune, 'Settings'),
          const Spacer(),
          Divider(height: 1, thickness: 1, color: c.line),
          const SizedBox(height: 12),
          const OnlineStatusWidget(),
          if (!narrow)
            Padding(
              padding: const EdgeInsets.fromLTRB(12, 4, 0, 0),
              child: Text('Version ${apnaVersion()}',
                  style: TextStyle(fontSize: 12, color: c.quiet)),
            ),
        ],
      ),
    );
  }
}

/// At the bottom of the menu: is this PC reachable?
class ApnaStatus extends StatelessWidget {
  final bool stopped;
  final SvcStatus status;
  const ApnaStatus({Key? key, required this.stopped, required this.status})
      : super(key: key);

  @override
  Widget build(BuildContext context) {
    final c = ApnaColors.of(context);
    final ready = !stopped && status == SvcStatus.ready;
    final color = ready ? c.ok : c.warn;
    final text = stopped
        ? translate('Service is not running')
        : status == SvcStatus.connecting
            ? translate('connecting_status')
            : status == SvcStatus.notReady
                ? translate('not_ready_status')
                : translate('Ready');
    final dot = Container(
      width: 9,
      height: 9,
      decoration: BoxDecoration(color: color, shape: BoxShape.circle),
    );
    return LayoutBuilder(builder: (context, box) {
      if (box.maxWidth < 100) {
        return Tooltip(
          message: text,
          child: InkWell(
            onTap: stopped ? () => start_service(true) : null,
            child: SizedBox(height: 32, child: Center(child: dot)),
          ),
        );
      }
      return Padding(
        padding: const EdgeInsets.symmetric(horizontal: 12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Padding(padding: const EdgeInsets.only(top: 5), child: dot),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(text,
                      style: TextStyle(
                          fontSize: ready ? 14 : 12,
                          height: 1.3,
                          fontWeight: FontWeight.w600,
                          color: color)),
                ),
              ],
            ),
            if (stopped)
              TextButton(
                onPressed: () => start_service(true),
                child: Text(translate('Start service')),
              ),
          ],
        ),
      );
    });
  }
}

/// The remote support page: this PC's ID, the other PC's ID, and the list.
class ApnaRemoteLayout extends StatelessWidget {
  final Widget connect;
  final Widget peers;
  const ApnaRemoteLayout({Key? key, required this.connect, required this.peers})
      : super(key: key);

  @override
  Widget build(BuildContext context) {
    final c = ApnaColors.of(context);
    return LayoutBuilder(builder: (context, box) {
      final wide = box.maxWidth >= 780;
      final gap = wide ? 20.0 : 12.0;
      return Padding(
        padding: wide
            ? const EdgeInsets.fromLTRB(28, 24, 28, 24)
            : const EdgeInsets.all(14),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (wide)
              SizedBox(
                height: 176,
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    const Expanded(child: _IdCard()),
                    SizedBox(width: gap),
                    Expanded(child: connect),
                  ],
                ),
              )
            else ...[
              const SizedBox(height: 142, child: _IdCard()),
              SizedBox(height: gap),
              connect,
            ],
            SizedBox(height: gap),
            Expanded(
              child: Container(
                clipBehavior: Clip.antiAlias,
                decoration: apnaPanel(c),
                padding: const EdgeInsets.fromLTRB(10, 10, 0, 0),
                child: peers,
              ),
            ),
          ],
        ),
      );
    });
  }
}

class _IdCard extends StatelessWidget {
  const _IdCard({Key? key}) : super(key: key);

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.fromLTRB(22, 16, 18, 10),
      decoration: BoxDecoration(
          color: kApnaHero, borderRadius: BorderRadius.circular(12)),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          const Text('Get help on this PC',
              style: TextStyle(
                  fontSize: 15,
                  fontWeight: FontWeight.w600,
                  color: Colors.white)),
          const SizedBox(height: 4),
          Row(children: [
            Expanded(
              child: ValueListenableBuilder<TextEditingValue>(
                valueListenable: gFFI.serverModel.serverId,
                builder: (_, id, __) => FittedBox(
                  fit: BoxFit.scaleDown,
                  alignment: Alignment.centerLeft,
                  child: SelectableText(id.text.isEmpty ? '...' : id.text,
                      maxLines: 1,
                      style: const TextStyle(
                          fontSize: 36,
                          height: 1.2,
                          fontWeight: FontWeight.w700,
                          fontFeatures: [FontFeature.tabularFigures()],
                          color: Colors.white)),
                ),
              ),
            ),
            const SizedBox(width: 12),
            SizedBox(
              height: 42,
              child: ElevatedButton(
                style: ElevatedButton.styleFrom(
                  elevation: 0,
                  backgroundColor: Colors.white,
                  foregroundColor: const Color(0xFF1743AB),
                ),
                onPressed: () {
                  Clipboard.setData(
                      ClipboardData(text: gFFI.serverModel.serverId.text));
                  showToast('ID copied');
                },
                child: const Text('Copy ID'),
              ),
            ),
          ]),
          const SizedBox(height: 4),
          const Expanded(
            child: SingleChildScrollView(
              child: WhoMayConnect(
                  style:
                      TextStyle(fontSize: 13, height: 1.4, color: Colors.white)),
            ),
          ),
        ],
      ),
    );
  }
}

/// One PC in the list.
class ApnaPeerRow extends StatelessWidget {
  final Peer peer;
  final String user;
  final String note;
  final Widget more;
  final VoidCallback onConnect;
  const ApnaPeerRow(
      {Key? key,
      required this.peer,
      required this.user,
      required this.note,
      required this.more,
      required this.onConnect})
      : super(key: key);

  @override
  Widget build(BuildContext context) {
    final c = ApnaColors.of(context);
    final id = formatID(peer.id);
    final name = peer.alias.isNotEmpty
        ? peer.alias
        : peer.hostname.isNotEmpty
            ? peer.hostname
            : id;
    final small = TextStyle(fontSize: 12, color: c.quiet);
    Widget line(String text, TextStyle style) => Text(text,
        maxLines: 1, overflow: TextOverflow.ellipsis, style: style);
    // The list gives the height.
    return SizedBox.expand(
        child: Container(
      padding: const EdgeInsets.symmetric(horizontal: 10),
      decoration:
          BoxDecoration(border: Border(bottom: BorderSide(color: c.line))),
      child: LayoutBuilder(builder: (context, box) {
        final wide = box.maxWidth >= 620;
        final color = peer.online ? c.ok : c.quiet;
        return Row(children: [
          Icon(Icons.desktop_windows_outlined, size: 24, color: c.quiet),
          const SizedBox(width: 14),
          Expanded(
            flex: 3,
            child: Column(
              mainAxisAlignment: MainAxisAlignment.center,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                line(
                    name,
                    TextStyle(
                        fontSize: 14,
                        fontWeight: FontWeight.w600,
                        color: c.ink)),
                if (!wide)
                  line(id, small)
                else if (note.isNotEmpty)
                  line(note, small)
                else if (user.isNotEmpty && user != name)
                  line(user, small),
              ],
            ),
          ),
          if (wide)
            Expanded(
              flex: 2,
              child: line(
                  id,
                  TextStyle(
                      fontSize: 14,
                      fontFeatures: const [FontFeature.tabularFigures()],
                      color: c.quiet)),
            ),
          Container(
            width: 9,
            height: 9,
            decoration: BoxDecoration(
              shape: BoxShape.circle,
              color: peer.online ? color : Colors.transparent,
              border: Border.all(color: color, width: 2),
            ),
          ),
          const SizedBox(width: 8),
          SizedBox(
            width: 62,
            child: line(translate(peer.online ? 'Online' : 'Offline'),
                TextStyle(fontSize: 13, color: color)),
          ),
          const SizedBox(width: 8),
          SizedBox(
            height: 34,
            child: OutlinedButton(
              style: apnaPlainButton(c),
              onPressed: onConnect,
              child: Text(translate('Connect')),
            ),
          ),
          const SizedBox(width: 4),
          more,
        ]);
      }),
    ));
  }
}
