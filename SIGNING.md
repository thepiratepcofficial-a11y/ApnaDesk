# Signing ApnaDesk (for maintainers)

Two free ways to get an ApnaDesk that Smart App Control accepts. They do not exclude each other.

| | A. Microsoft Store | B. SignPath Foundation |
|---|---|---|
| Who signs | Microsoft | SignPath Foundation |
| What people get | ApnaDesk from the Store page | `ApnaDesk-Setup-v….exe` |
| Status on 31 Dec 2026 | Private submission in certification (product 9NM0VB8PNBBL) | Declined: new project, too little reputation |
| ApnaDesk service | Not included | Included |

## A. Microsoft Store

1. Go to https://storedeveloper.microsoft.com, press **Get started for free**, choose **Individual developer**. Only the owner can do this: Microsoft checks a government ID and a selfie. If a page asks for a fee, stop: that is the old route.
2. In Partner Center: **Apps & Games > New product > MSIX or PWA app**. Reserve the name **ApnaDesk**.
3. Open **Product identity** and copy three values to GitHub: **Settings > Secrets and variables > Actions > Variables**.
   - `STORE_IDENTITY_NAME`: Package/Identity/Name
   - `STORE_PUBLISHER`: Package/Identity/Publisher (starts with `CN=`)
   - `STORE_PUBLISHER_NAME`: Package/Properties/PublisherDisplayName
4. Run **ApnaDesk Windows**. Download the artifact **ApnaDesk-Store-Package-v…** (without NoTeam) and upload `ApnaDesk.msix` in the submission.
5. Fill in the submission:
   - **Visibility: Private audience**, with the owner's Microsoft account, for the first test. Choose this in the first submission; it is not offered after a public one.
   - **Price:** Free. **Category:** Utilities & tools.
   - **Privacy policy URL:** `https://github.com/thepiratepcofficial-a11y/ApnaDesk/blob/master/PRIVACY.md`
   - **Why runFullTrust:** "ApnaDesk is a Win32 desktop app packaged as MSIX. It shares the screen and, after the user clicks Accept, passes mouse and keyboard input from the helper."
   - **Notes for certification:** "No account is needed. To test, open ApnaDesk on two PCs. Enter the ID of PC 1 on PC 2 and press Connect, then press Accept on PC 1. Modified open-source version of RustDesk (AGPL-3.0). Source: https://github.com/thepiratepcofficial-a11y/ApnaDesk"
   - **Logo:** `store/Assets/Listing300x300.png`. Take screenshots from the real app.
   - **Description:** see the end of this file.
6. Test from the Store on a PC with Smart App Control on. Then make a public submission.
7. Set the variable `STORE_URL` to the public page (`https://apps.microsoft.com/detail/...`). From then on, `ApnaDesk-Setup.exe` names that page when Windows blocks it.

For the Store, version 0.3.1 becomes 1.3.1.0, because the Store does not accept a version that starts with 0.

**Limits of the Store edition.** It has no Windows service: the technician cannot see or click Windows permission (UAC) prompts or the lock screen, and ApnaDesk does not start with Windows. The client clicks those prompts. Saved access is not available either: without the service there is no safe place for the list. The app says so. Do not install both editions on one PC.

## B. SignPath Foundation

Declined on 31 December 2026. Apply again when strangers can see that people use ApnaDesk: downloads, issues, articles or videos by others. The text below is ready for that.

### Before applying

- [ ] A public release of the installer, tested by the owner. SignPath signs only what is already released in that form.
- [ ] Two-factor login on the GitHub account of every committer.
- [ ] README with description, download, uninstall and code signing policy (done), and `PRIVACY.md` (done).
- [ ] **Reputation that a stranger can check:** stars, downloads, issues from real users, articles, videos or forum posts by other people. In 2026 SignPath rejected several new projects for lacking this. Never buy or fake it.
- [ ] RustDesk's own Windows files are signed (right-click > Properties > Digital Signatures). SignPath accepts forks only if the original project publishes signed builds.

### The form: https://signpath.org/apply

- **Project name:** ApnaDesk
- **Repository URL and homepage URL:** https://github.com/thepiratepcofficial-a11y/ApnaDesk
- **Download URL:** https://github.com/thepiratepcofficial-a11y/ApnaDesk/releases
- **Privacy policy URL:** https://github.com/thepiratepcofficial-a11y/ApnaDesk/blob/master/PRIVACY.md
- **Licence:** AGPL-3.0
- **Tagline:** Free remote support by ID and live classes for Windows
- **Description:** "ApnaDesk is a free remote support app for Windows 10 and 11. The person being helped clicks Accept for each session; there is no password. They can choose to save up to 2 technicians, who then connect without a new Accept for 30 days. Only the person at the PC can switch this on, it is checked with the technician's key, each session is shown and logged, and one click removes it. It also has Live Class, where a teacher shares a screen with students without any control of their PCs. ApnaDesk is a modified version of RustDesk. All changes are public: apply-patches.py and apnadesk-assets/ are applied to the RustDesk source by GitHub Actions, which also builds the installer."
- **Reputation:** real links and numbers only.
- **Build system:** GitHub Actions, GitHub-hosted runners
- **Name and email:** the owner's own.

Ask in the same message: "May we sign `flutter_windows.dll`? It is an unsigned build of the open-source Flutter engine from github.com/rustdesk/engine. Without a signature, Smart App Control may block it."

### After approval

1. In SignPath: add the trusted build system **GitHub.com** to the project, and install the SignPath GitHub App for this repository.
2. Create two artifact configurations, slugs `app` and `installer`, from `.signpath/artifact-configurations/`.
3. In GitHub, add the secret `SIGNPATH_API_TOKEN` and the variables `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG`, `SIGNPATH_POLICY_SLUG`. The token belongs only in GitHub secrets, never in a chat or a file.
4. Run **ApnaDesk Windows** with **sign** ticked. Approve two requests on app.signpath.io, each within 2 hours: first the app files, then the installer.
5. In the step "List program files without a signature", only files that SignPath did not allow should remain. Test on a PC with Smart App Control on before publishing.
6. Remove "Status: releases are not signed yet" from the README.

Signing order (the workflow does this): app, DLLs and uninstaller, then build the installer, then sign the installer.

## What does not help

- A self-signed certificate: Smart App Control does not trust it.
- Asking people to turn Smart App Control off: it removes their protection.
- Renaming, packing or hiding files to avoid the check: this makes the app look like malware.
- Moving the first start out of the installer: the file is still blocked when it is opened.

## Store description

> ApnaDesk helps you get computer help from someone you trust, and take part in live classes.
>
> Remote support: give your ApnaDesk ID to the person who helps you. Nobody can connect until you click Accept, and you click it for every session. There is no password. Calls ring like a phone. You can talk, chat, record and stop the session at any time.
>
> Live Class: a teacher shares the screen and voice with up to 15 students. Students can chat, raise a hand and show their camera to the teacher only. The teacher can record the lesson. A class never gives control of a PC.
>
> Accept a session only from someone you know and are expecting.
>
> ApnaDesk is free, open-source software (AGPL-3.0), a modified version of RustDesk. It is not made or supported by the RustDesk team.
