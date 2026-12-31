# ApnaDesk

Free, open-source remote support and live classes for Windows 10 and 11 (64-bit).

- **Remote support by ID.** The person being helped clicks Accept for every session. There is no password.
- **Voice call and chat** during a session, with echo cancellation for people without a headset.
- **Recording.** Both people can record the session with both voices. Files go to `Videos\ApnaDesk` (.webm or .mkv). The person being helped sees when the other side records.
- **Live Class.** Students join with the host's ApnaDesk ID. The host allows each student, shares a screen, and can mute or remove anyone. A class never gives control of a PC.
- No accounts, no usage limits, no router settings.

## Download

Get `ApnaDesk-Setup.exe` from [Releases](https://github.com/thepiratepcofficial-a11y/ApnaDesk/releases). Each release lists its SHA-256. See also the [code signing policy](#code-signing-policy).

## Stay safe

Accept a session only from someone you know and are expecting. Never accept because a stranger phoned you. Press Disconnect at any time to end a session.

## Based on RustDesk

ApnaDesk is a modified version of [RustDesk](https://github.com/rustdesk/rustdesk), copyright Purslane Ltd. and contributors, and is published under the same licence, the [GNU AGPL v3](LICENCE). ApnaDesk is not made or supported by the RustDesk team. Live Class uses [LiveKit](https://github.com/livekit) (Apache 2.0). Echo cancellation uses a copy of the [aec3](https://crates.io/crates/aec3) crate, a port of WebRTC AEC3 (MIT and BSD 3-Clause, licence files in `apnadesk-assets/aec3/`).

All ApnaDesk changes are in this repository: `apply-patches.py` and `apnadesk-assets/` for the app, `class-server/` for Live Class.

## Build

Run the **ApnaDesk Windows** workflow in GitHub Actions. It applies the changes and builds the installer. The version is in `apnadesk-assets/VERSION`.

## Privacy

See [PRIVACY.md](PRIVACY.md).

## Uninstall

Windows Settings > Apps > Installed apps > ApnaDesk > Uninstall. This also removes the ApnaDesk service and its firewall rule.

## Code signing policy

**Status: releases are not signed yet.** Windows 11 Smart App Control may block them. If that happens, please keep Smart App Control on and do not install this release on that PC.

We plan to apply to SignPath Foundation. If the project is accepted, this applies to every signed release: Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

- **Committers and reviewers:** [thepiratepcofficial-a11y](https://github.com/thepiratepcofficial-a11y). Every change from anyone else is reviewed before it is merged.
- **Approver:** [thepiratepcofficial-a11y](https://github.com/thepiratepcofficial-a11y). Every signing request is approved by hand.
- Releases are built only by GitHub Actions from this repository. Files made on a private PC are never signed or published.
- **Privacy:** ApnaDesk contacts the ApnaDesk server to register an ID and connect two PCs. See the [privacy policy](PRIVACY.md).
