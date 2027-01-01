// ApnaDesk: the colours of the main window, light and dark.
import 'package:flutter/material.dart';

/// The blue card behind this PC's ID, the same in both themes.
const kApnaHero = Color(0xFF1D55D8);
const kApnaNavy = Color(0xFF0F1A30);

class ApnaColors {
  final Color ground; // behind the panels
  final Color panel;
  final Color line;
  final Color ink;
  final Color quiet;
  final Color tint; // the chosen menu entry
  final Color tintInk;
  final Color ok;
  final Color warn;
  final Color edge; // around fields and buttons

  const ApnaColors({
    required this.ground,
    required this.panel,
    required this.line,
    required this.ink,
    required this.quiet,
    required this.tint,
    required this.tintInk,
    required this.ok,
    required this.warn,
    required this.edge,
  });

  static const light = ApnaColors(
    ground: Color(0xFFEEF2F7),
    panel: Color(0xFFFFFFFF),
    line: Color(0xFFD5DDE8),
    ink: Color(0xFF101C33),
    quiet: Color(0xFF4C5B74),
    tint: Color(0xFFE3EBFC),
    tintInk: Color(0xFF1743AB),
    ok: Color(0xFF11734B),
    warn: Color(0xFF8A5A00),
    edge: Color(0xFF8593A9),
  );

  static const dark = ApnaColors(
    ground: Color(0xFF0E1524),
    panel: Color(0xFF172033),
    line: Color(0xFF2B374E),
    ink: Color(0xFFEEF3FB),
    quiet: Color(0xFFA9B6CC),
    tint: Color(0xFF213357),
    tintInk: Color(0xFFBCD1FF),
    ok: Color(0xFF5CCF9C),
    warn: Color(0xFFF2C46D),
    edge: Color(0xFF6E7E9A),
  );

  static ApnaColors of(BuildContext context) =>
      Theme.of(context).brightness == Brightness.dark ? dark : light;
}

/// A white (or dark) panel with a thin line around it.
BoxDecoration apnaPanel(ApnaColors c) => BoxDecoration(
      color: c.panel,
      borderRadius: BorderRadius.circular(12),
      border: Border.all(color: c.line),
    );

ButtonStyle apnaPlainButton(ApnaColors c) => OutlinedButton.styleFrom(
      backgroundColor: Colors.transparent,
      foregroundColor: c.ink,
      side: BorderSide(color: c.edge),
      padding: const EdgeInsets.symmetric(horizontal: 14),
      textStyle: const TextStyle(
          fontFamily: 'PublicSans', fontSize: 13, fontWeight: FontWeight.w600),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
    );

/// Title and one line of explanation on top of a page.
class ApnaPageTitle extends StatelessWidget {
  final String title;
  final String text;
  const ApnaPageTitle(this.title, this.text, {Key? key}) : super(key: key);

  @override
  Widget build(BuildContext context) {
    final c = ApnaColors.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(title,
            style: TextStyle(
                fontSize: 24, fontWeight: FontWeight.w700, color: c.ink)),
        const SizedBox(height: 4),
        Text(text, style: TextStyle(fontSize: 14, height: 1.4, color: c.quiet)),
      ],
    );
  }
}
