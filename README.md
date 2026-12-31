# ApnaDesk

Free, open-source remote support and live classes for Windows 10 and 11 (64-bit).

- **Remote support by ID.** The person being helped clicks Accept for every session. There is no password.
- **Voice call and chat** during a session, with echo cancellation for people without a headset.
- **Recording.** Both people can record the session picture. Files go to `Videos\ApnaDesk`.
- **Live Class.** Students join with the host's ApnaDesk ID. The host allows each student, shares a screen, and can mute or remove anyone. A class never gives control of a PC.
- No accounts, no usage limits, no router settings.

## Download

Get `ApnaDesk-Setup.exe` from [Releases](https://github.com/thepiratepcofficial-a11y/ApnaDesk/releases). Each release lists its SHA-256.

## Stay safe

Accept a session only from someone you know and are expecting. Never accept because a stranger phoned you. Press Disconnect at any time to end a session.

## Based on RustDesk

ApnaDesk is a modified version of [RustDesk](https://github.com/rustdesk/rustdesk), copyright Purslane Ltd. and contributors, and is published under the same licence, the [GNU AGPL v3](LICENCE). ApnaDesk is not made or supported by the RustDesk team. Live Class uses [LiveKit](https://github.com/livekit) (Apache 2.0). Echo cancellation uses a copy of the [aec3](https://crates.io/crates/aec3) crate, a port of WebRTC AEC3 (MIT and BSD 3-Clause, licence files in `apnadesk-assets/aec3/`).

All ApnaDesk changes are in this repository: `apply-patches.py` and `apnadesk-assets/` for the app, `class-server/` for Live Class.

## Build

Run the **ApnaDesk Windows** workflow in GitHub Actions. It applies the changes and builds the installer. The version is in `apnadesk-assets/VERSION`.

## Privacy

See [PRIVACY.md](PRIVACY.md).

## Code signing policy

Releases are not code-signed yet. When signing starts, this section will name the certificate provider and the people who review and approve each release. Releases are built only by GitHub Actions from this repository.
