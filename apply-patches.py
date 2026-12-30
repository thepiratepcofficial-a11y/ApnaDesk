#!/usr/bin/env python3
"""Apply ApnaDesk branding patches to the RustDesk fork in ../fork.
Idempotent, reviewable: every replacement is exact-match and reported.
Run from anywhere: python3 apply-patches.py
"""
import pathlib, shutil, sys

ROOT = pathlib.Path.cwd()
ASSETS = pathlib.Path.cwd() / "apnadesk-assets"
SERVER = "32.237.31.95"
PUB_KEY = "qHKrEAZxMVs3ejirhE7wTccjjJNSKIy91M1Bdn4cyPo="

PATCHES = [
    # (file, old, new, label)
    ("libs/hbb_common/src/config.rs",
     'pub static ref APP_NAME: RwLock<String> = RwLock::new("RustDesk".to_owned());',
     'pub static ref APP_NAME: RwLock<String> = RwLock::new("ApnaDesk".to_owned());',
     "APP_NAME default -> ApnaDesk (title, config dir, custom-client detection)"),
    ("libs/hbb_common/src/config.rs",
     'pub const RENDEZVOUS_SERVERS: &[&str] = &["rs-ny.rustdesk.com"];',
     f'pub const RENDEZVOUS_SERVERS: &[&str] = &["{SERVER}"];',
     "Default rendezvous/relay server -> ApnaDesk server (no public fallback)"),
    ("libs/hbb_common/src/config.rs",
     'pub const RS_PUB_KEY: &str = "OeVuKk5nlHiXp+APNn0Y3pC1Iwpwn44JGqrQCsWqmBw=";',
     f'pub const RS_PUB_KEY: &str = "{PUB_KEY}";',
     "Default server public key -> ApnaDesk server key"),
    ("libs/hbb_common/src/password_security.rs",
     '''    if mode == "password" {
        ApproveMode::Password
    } else if mode == "click" {
        ApproveMode::Click
    } else {
        ApproveMode::Both
    }''',
     '''    if mode == "password" {
        ApproveMode::Password
    } else {
        // ApnaDesk: attended-only, Accept click is the default.
        ApproveMode::Click
    }''',
     "Approve mode default Both -> Click (attended ID + Accept)"),
    ("flutter/windows/runner/Runner.rc",
     'VALUE "FileDescription", "RustDesk Remote Desktop"',
     'VALUE "FileDescription", "ApnaDesk Remote Support"',
     "Windows version info FileDescription"),
    ("flutter/windows/runner/Runner.rc",
     'VALUE "ProductName", "RustDesk"',
     'VALUE "ProductName", "ApnaDesk"',
     "Windows version info ProductName"),
    ("flutter/windows/runner/main.cpp",
     'std::wstring app_name = L"RustDesk";',
     'std::wstring app_name = L"ApnaDesk";',
     "Windows runner fallback window title"),
    ("libs/hbb_common/src/config.rs",
     "    pub fn get_rendezvous_server() -> String {",
     "    pub fn get_rendezvous_server() -> String {\n        // ApnaDesk: always use own server, ignore old config.\n        return format!(\"32.237.31.95:{RENDEZVOUS_PORT}\");",
     "Force ApnaDesk server always"),
    ("flutter/lib/desktop/pages/desktop_home_page.dart",
     "      if (!isOutgoingOnly) buildPasswordBoard(context),",
     "      // ApnaDesk: no password shown, ID + Accept only.",
     "Hide one-time password board"),
    ("flutter/lib/desktop/pages/desktop_home_page.dart",
     "      } else if (bind.mainIsInstalledLowerVersion()) {",
     "      } else if (false && bind.mainIsInstalledLowerVersion()) {",
     "Hide lower-version upgrade card"),
    ("flutter/lib/desktop/pages/connection_page.dart",
     "            offstage: !(!_svcStopped.value &&",
     "            offstage: true || !(!_svcStopped.value &&",
     "Hide setup-your-own-server tip (ApnaDesk server baked in)"),
    ("flutter/lib/desktop/pages/desktop_home_page.dart",
     "      if (!isOutgoingOnly) buildIDBoard(context),",
     """      if (!isOutgoingOnly) buildIDBoard(context),
      Padding(
        padding: EdgeInsets.only(top: 8),
        child: Column(children: [
          Text('ApnaDesk v0.1.1',
              style: TextStyle(fontSize: 13, fontWeight: FontWeight.bold)),
          SizedBox(height: 8),
          ElevatedButton.icon(
            onPressed: () => DesktopTabPage.onAddSetting(),
            icon: Icon(Icons.settings, size: 18),
            label: Text('Settings'),
          ),
        ]),
      ),""",
     "Show version and Settings button in sidebar"),
]

ICON_TARGETS = [
    "flutter/windows/runner/resources/app_icon.ico",
    "res/icon.ico",
    "res/tray-icon.ico",
]

def main():
    if not ROOT.exists():
        sys.exit(f"fork not found: {ROOT}")
    for rel, old, new, label in PATCHES:
        p = ROOT / rel
        text = p.read_text()
        if new in text:
            print(f"SKIP (already applied): {label}")
        elif old in text:
            p.write_text(text.replace(old, new, 1))
            print(f"PATCHED {rel}: {label}")
        else:
            sys.exit(f"PATCH FAILED not found in {rel}: {label}")
    src = ASSETS / "apnadesk.ico"
    for rel in ICON_TARGETS:
        dst = ROOT / rel
        if dst.exists() and src.exists():
            shutil.copyfile(src, dst)
            print(f"ICON copied -> {rel}")
        else:
            print(f"WARNING icon target missing: {rel}")

if __name__ == "__main__":
    main()
