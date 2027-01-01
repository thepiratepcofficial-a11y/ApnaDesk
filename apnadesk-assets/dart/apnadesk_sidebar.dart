// ApnaDesk: version, and the credits in Settings > About.
import 'package:flutter/material.dart';
import 'package:flutter_hbb/models/platform_model.dart';
import 'package:url_launcher/url_launcher_string.dart';

const kApnaRepo = 'https://github.com/thepiratepcofficial-a11y/ApnaDesk';

String apnaVersion() => bind.mainGetCommonSync(key: 'apnadesk-version');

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
            'uses aec3, a port of WebRTC AEC3 (MIT and BSD 3-Clause). The font is '
            'Public Sans (SIL Open Font License 1.1).'),
      ),
      link('Read the licence', '$kApnaRepo/blob/master/LICENCE'),
    ]);
  }
}
