// ApnaDesk: left side of the main window. Remote support on top, Live Class in
// its own part below, so nobody mixes the two up.
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_hbb/common.dart';
import 'package:flutter_hbb/desktop/pages/desktop_tab_page.dart';
import 'package:flutter_hbb/desktop/widgets/apnadesk_access.dart';
import 'package:flutter_hbb/desktop/widgets/apnadesk_live_class.dart';
import 'package:flutter_hbb/desktop/widgets/apnadesk_record.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:url_launcher/url_launcher_string.dart';

const kApnaRepo = 'https://github.com/thepiratepcofficial-a11y/ApnaDesk';

String apnaVersion() => bind.mainGetCommonSync(key: 'apnadesk-version');

class ApnaSidebar extends StatelessWidget {
  const ApnaSidebar({Key? key}) : super(key: key);

  @override
  Widget build(BuildContext context) {
    final quiet =
        Theme.of(context).textTheme.bodyMedium?.color?.withOpacity(0.7);
    Widget heading(String text) => Text(text,
        style: const TextStyle(fontSize: 14, fontWeight: FontWeight.w600));
    Widget note(String text) =>
        Text(text, style: TextStyle(fontSize: 12, height: 1.35, color: quiet));

    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 18, 16, 12),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const Text('ApnaDesk',
              style: TextStyle(fontSize: 20, fontWeight: FontWeight.w700)),
          note('Version ${apnaVersion()}'),
          const SizedBox(height: 22),
          heading('Your ID'),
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
                          fontSize: 22,
                          fontWeight: FontWeight.w600,
                          color: MyTheme.accent)),
                ),
              ),
            ),
            IconButton(
              tooltip: 'Copy your ID',
              iconSize: 18,
              icon: const Icon(Icons.copy),
              onPressed: () {
                Clipboard.setData(
                    ClipboardData(text: gFFI.serverModel.serverId.text));
                showToast('ID copied');
              },
            ),
          ]),
          SavedAccessSection(
              quiet: TextStyle(fontSize: 12, height: 1.35, color: quiet)),
          const RecordCollector(),
          const LiveClassSection(),
          const SizedBox(height: 18),
          const Divider(height: 1),
          const SizedBox(height: 6),
          TextButton.icon(
            style: TextButton.styleFrom(alignment: Alignment.centerLeft),
            onPressed: () => DesktopTabPage.onAddSetting(),
            icon: const Icon(Icons.settings, size: 18),
            label: const Text('Settings'),
          ),
        ],
      ),
    );
  }
}

/// Settings > About. RustDesk's name, copyright and licence stay here.
class ApnaCredits extends StatelessWidget {
  const ApnaCredits({Key? key}) : super(key: key);

  @override
  Widget build(BuildContext context) {
    Widget link(String text, String url) => InkWell(
        onTap: () => launchUrlString(url),
        child: Padding(
            padding: const EdgeInsets.symmetric(vertical: 4),
            child: Text(text,
                style:
                    const TextStyle(decoration: TextDecoration.underline))));
    return Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
      link('Privacy', '$kApnaRepo/blob/master/PRIVACY.md'),
      link('Source code of ApnaDesk', kApnaRepo),
      link('Powered by RustDesk', 'https://rustdesk.com'),
      const Padding(
        padding: EdgeInsets.symmetric(vertical: 4),
        child: Text(
            'ApnaDesk is a modified version of RustDesk. It is free software '
            'under the GNU AGPL v3 and comes with no warranty. ApnaDesk is not '
            'made or supported by the RustDesk team. Echo cancellation in calls '
            'uses aec3, a port of WebRTC AEC3 (MIT and BSD 3-Clause).'),
      ),
      link('Read the licence', '$kApnaRepo/blob/master/LICENCE'),
    ]);
  }
}
