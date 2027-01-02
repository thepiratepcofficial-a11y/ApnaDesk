# ApnaDesk

Free, open-source remote support and live classes for Windows 10 and 11 (64-bit).

- **Remote support by ID.** The person being helped clicks Accept for each session. There is no password.
- **Saved access, only if you want it.** The person being helped can tick "Always allow this technician" for up to 2 people they trust. It ends after 30 days unless they renew it, and they can remove it with one click. See [Stay safe](#stay-safe).
- **Out of your way.** During a session the ApnaDesk windows are minimised. The ApnaDesk icon at the clock blinks for as long as someone is connected; click it to chat, record or disconnect.
- **Voice call and chat** during a session. A call rings until you answer or decline, with echo cancellation for people without a headset.
- **Recording.** Both people can record the session with both voices. Files go to `Videos\ApnaDesk` (.webm or .mkv). The person being helped sees when the other side records.
- **Live Class.** Students join with the host's ApnaDesk ID. The host allows each student, shares a screen, and can mute, remove, or stop the camera of anyone. There is a class chat that students can hide, and a raise-hand button. Only the host sees who is in the class, with student cameras and photos. If the network or the shared picture drops, ApnaDesk connects it again by itself and shows the host which students see the screen. The host can record the shared screen in its full size with their own voice. The recording is made on the host's PC, so a slow internet does not change it, and students are not in it. A class never gives control of a PC.
- **Stays reachable.** After sleep or a lost network, ApnaDesk connects again by itself, and it starts its Windows service again if it stopped. To switch it off, right-click the ApnaDesk icon at the clock and choose **Stop service**.
- No accounts, no usage limits, no router settings.

## Download

From [Releases](https://github.com/thepiratepcofficial-a11y/ApnaDesk/releases), get one of these (the name contains the version):

- `ApnaDesk-Setup-v….exe`: remote support and Live Class
- `ApnaDesk-Setup-v…-NoTeam.exe`: remote support only

Both work with each other. Each release lists the SHA-256 of its files. See also the [code signing policy](#code-signing-policy).

The window: click ApnaDesk on the taskbar to minimise it or bring it back. Click its icon at the clock to open it, and again to close it. Closing the window keeps ApnaDesk running at the clock.

## Stay safe

Accept a session only from someone you know and are expecting. Never accept because a stranger phoned you. Press Disconnect at any time to end a session.

**Saved access** lets a technician open your PC without asking, also when you are away. Never save someone who phoned or messaged you first. How it is limited:

- Only the person at the PC can switch it on, from the session window. The technician's clicks do not reach ApnaDesk's own windows.
- ApnaDesk checks a secret key of the technician's own PC, not the ID, so nobody can use it by copying an ID.
- You get a notice each time, the ApnaDesk icon at the clock blinks while they are connected, and every connection is in the log under **Saved access**.
- After a restart, ApnaDesk starts with Windows as an icon at the clock. Saved access also reaches the Windows sign-in screen, but Windows still asks for its own password or PIN. Set one.
- The PC must be on and online. A screen that is switched off is no problem, but a PC that sleeps or is shut down cannot be reached. To keep it reachable, open Windows Settings > System > Power and set sleep to **Never** while plugged in. Most laptops also sleep when the lid is closed.
- It covers the screen and the permissions you left on. Terminal, camera and port forwarding always ask.
- A person who may use your mouse and keyboard can do what you can do on your PC. No setting changes that, so choose carefully.
- It is not available in the Microsoft Store edition.

## Based on RustDesk

ApnaDesk is a modified version of [RustDesk](https://github.com/rustdesk/rustdesk), copyright Purslane Ltd. and contributors, and is published under the same licence, the [GNU AGPL v3](LICENCE). ApnaDesk is not made or supported by the RustDesk team. Live Class uses [LiveKit](https://github.com/livekit) (Apache 2.0). Echo cancellation uses a copy of the [aec3](https://crates.io/crates/aec3) crate, a port of WebRTC AEC3 (MIT and BSD 3-Clause, licence files in `apnadesk-assets/aec3/`).

All ApnaDesk changes are in this repository: `apply-patches.py` and `apnadesk-assets/` for the app, `class-server/` for Live Class.

## Build

Run the **ApnaDesk Windows** workflow in GitHub Actions. It applies the changes and builds the installer. The version is in `apnadesk-assets/VERSION`.

## Privacy

See [PRIVACY.md](PRIVACY.md).

## Uninstall

Windows Settings > Apps > Installed apps > ApnaDesk > Uninstall. This also removes the ApnaDesk service, its start with Windows and its firewall rule. If this PC has saved technicians, you are asked whether to keep them. To update ApnaDesk, do not uninstall it: run the new installer over the old version.

## Code signing policy

**Status: releases are not signed yet.** Windows 11 Smart App Control may block them. If that happens, please keep Smart App Control on and do not install this release on that PC.

SignPath Foundation declined our first application because the project is still new. We will apply again later. If the project is accepted, this applies to every signed release: Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

- **Committers and reviewers:** [thepiratepcofficial-a11y](https://github.com/thepiratepcofficial-a11y). Every change from anyone else is reviewed before it is merged.
- **Approver:** [thepiratepcofficial-a11y](https://github.com/thepiratepcofficial-a11y). Every signing request is approved by hand.
- Releases are built only by GitHub Actions from this repository. Files made on a private PC are never signed or published.
- **Privacy:** ApnaDesk contacts the ApnaDesk server to register an ID and connect two PCs. See the [privacy policy](PRIVACY.md).
