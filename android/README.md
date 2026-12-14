# Sheprd for Android

[Git from Changes](../docs/mobile-git.md) covers staged commits, publishing, permissions and recovery.


See [Mobile chat inbox](../docs/mobile-inbox.md) for bulk actions, snoozing and one-time quota recovery.

Native Android client for Sheprd's remote control (`sheprd-remote-control`), built with Jetpack Compose, Material 3 Expressive (Material You dynamic color), and a modular Kotlin/JVM core verified against the repository's Rust test vectors and v2 JSON fixtures.

See [offline messages and delivery recovery](../docs/mobile-outbox.md).

**Settings → Version** opens the changelog. Recent betas share one list
above the production releases, newest first. Tap **View all** for the
full notes. See [publishing mobile changelogs](../website/README.md#mobile-changelogs)
when promoting a build.

## Chat continuity

[Hold a completed response to continue in a new chat](../docs/rich-chat.md#fork-from-this-response-on-a-phone).
Open Agent history from the workspace or session menu, or type `/resume`.
These actions need a connected, updated host. Existing chats and queued sends
remain with the original pane.

## Pull requests

Open the native PR detail from a workspace or GitHub to review a specific
commit, inspect checks, send a log privately, manage reviewers and merge.
See [Pull requests on mobile](../docs/mobile-pull-requests.md) for confirmation,
permissions, protected local drafts, offline patches and revision recovery.

## Workspace Files

Open Files beside Changes in a supported workspace to search the checkout,
select source lines for an agent and edit small text files. See
[Workspace Files](../docs/mobile-worktree-files.md) for access, local drafts,
conflicts and limits.

Use **+** in a chat or type `@` or `#` to collect
[draft context](../docs/mobile-draft-context.md) before sending.

## Highlights (À la Android)

- Open [Automations](../docs/automations.md#on-a-paired-phone) from a computer’s Workspaces menu or inside a workspace. Review runs, control scheduling and prepare scripts for approval on the computer.
- [Virtual devices](../docs/mobile-devices.md) let you watch an attached simulator or emulator and request control of isolated targets.
- [Live workspace tabs](../docs/mobile-browser.md) let you watch a paired Mac’s page and request control.
- **Material 3 Expressive + Dynamic Color:** Adapts to the device wallpaper on Android 12+, supports Light / Dark / System appearance (terminals always stay dark), edge-to-edge drawing, and predictive back gestures.
- **Adaptive Phone, Foldable & Tablet UI:** a floating tab bar with a New Workspace button on compact phones, where Settings opens from the avatar in each tab's header; `NavigationRail` + split List/Detail layout on foldables, tablets, and desktop windows (`>= 600dp`).
- **End-to-End Trust Model:** Pins each computer's self-signed CA certificate by SHA-256 (`PinnedTrustManager`), refuses cleartext HTTP and redirects, and keeps a hardware-backed EC P-256 `DeviceKey` in Android Keystore (StrongBox when available, TEE fallback).
- **Relay & Post-Quantum Tunnel:** `Noise_IKpsk2_25519_ChaChaPoly_SHA256` + `ML-KEM-768` (FIPS 203) over Sheprd WebSocket relays with a local `127.0.0.1` loopback TLS proxy.
- **Pairing:** CameraX + ZXing QR scanner, paste pairing link, LAN mDNS (`_herdr-remote._tcp.`) via `NsdManager`, and Bluetooth LE (`DD750B9A-9568-4FC3-B357-B7515AE46DED`) with SAS commitment verification.
- **Home, Chats & Rich Effects:** Attention-first sorting, inline `AnswerCard` approvals (`BiometricPrompt` for `allow_always`), Document-style turns, Markdown + `:big[...]` text sizes, bubble effects (`slam`, `loud`, `gentle`, `ink`), full-screen Compose `Canvas` effects (`confetti`, `fireworks`, `lasers`, `balloons`, `love`, `spotlight`, `echo`, `celebration`, `wizz`, `zap`), Agent Activity panel, a "Next" pill that sends the agent's suggested next message (`::next`), Session Settings sheet, slash commands, text shortcuts, and photo attachments.
- **Labels.** Tap a label to filter Home to agents with that exact label, ignoring case. This includes labels shared across a worktree. Tap the same label again or the filter’s × to clear it. To edit, long-press an agent and choose **Manage labels**. Add searches labels on the same computer and lets you create a new one. Tap a name to rename it, × to remove it, then Done to save both sections. Each accepts up to eight labels of 24 characters each.
- **Always-Dark Terminal:** High-FPS ANSI cell renderer with pinch-to-zoom, swipe history scroll, customizable 2-row sticky Ctrl/Alt/Esc/Arrow key bar, pane chips, clipboard paste, photo/file upload, and Sheprd actions (Split, Zoom, Move Agent into Chat, Close).
- Open [GitHub Projects](../docs/mobile-projects.md) from GitHub → Issues to browse saved views, discuss an issue and create a linked worktree.
- In **New Workspace → Chat**, pick an agent, then tap the summary below the grid to change **Model**, **Thinking**, or **Mode**. Only settings the agent offers appear. The **Auto-accept** switch stays on the form and is off by default. Turning it on lets the agent run tools without asking. This phone remembers changes immediately for that agent on that computer, including when you close the form. Choose the default in a menu to follow the agent’s own setting again.
- **New Workspace** remembers **Create in background** on this device (off by default). Turn it on to stay on the current screen while the workspace starts. Tap **Open** on the completion notice to visit it. Older computers keep the form open until creation finishes.
- **Usage → Machines** shows CPU and memory history as heatmaps, lines or bars. Hardware advice uses daily peaks even when you change the chart range.
- **Usage → Share on X** draws every design on your phone from the selected usage summary. Tap a thumbnail to copy, save or share it. On You, **Square** exports a PNG and **Replay** exports a six-second portrait MP4. **Copy Cover** copies the final Replay image. Once loaded, the summary stays available in memory if your computers disconnect. Refreshing it requires a connection.
- **Workspaces, Changes & GitHub PRs:** Collapsible computer cards with CPU/MEM gauges and tags, Herdr session groups, repository worktrees, Uncommitted/Branch diff viewer, PR checks with "Send failing log to agent", New Project / New Workspace / New Chat sheets, and direct GitHub GraphQL/REST Pull Requests tab.
- **[Review changes](../docs/mobile-design-system.md#reviewing-a-response):** Compare a completed response with other turns or browse live Git changes. Hide test files, quote lines into a draft, or send comments and up to four images in one prompt to that chat. Sending a review preserves the composer draft.
- **Ratings & Feedback:** The `play` flavor asks Google Play for its rating prompt when a regular user returns to Home from a finished chat (`ReviewPrompt`, `ReviewAsker`); Google Play decides whether it shows. Settings › Feedback links to the store page and to a public GitHub form (`mobile_report.yml`). Never ask for an opinion before the prompt: Google Play forbids it.
- **Dictation:** The chat composer's microphone types what you say, through the phone's own speech service and in its language.
- **Voice Commands & TTS:** Android `SpeechRecognizer` live transcription + real-time rule-based `VoiceParser`, `VoicePlan` confirmation card, and on-device `TextToSpeech` / cloud voice provider settings.
- **Android System Integrations:**
  - **Zero-Knowledge Sealed Push Notifications (FCM HTTP v1 + `sheprd-push-relay`):** Hardware-attested Android Keystore P-256 credentials (`POST /v1/attest/android`), locally sealed FCM handles (`platform: "fcm"`), per-computer P-256 `NotifyKeyStore` (ECDH + HKDF-SHA256 + AES-256-GCM verified byte-for-byte against Rust fixtures), data-only FCM decryption (`SheprdFirebaseMessagingService`), inline Question Answer buttons, Direct Reply, the agent's suggested next message (`↑ <suggestion>`), Open PR actions, Wizz vibration, clear/dedup handling, Self-Test Push, and Computer Test Push.
  - **Ongoing Live Progress Notifications** (all 5 styles: Private, Minimal, Standard, Complete, Geek) with inline permission actions and `RemoteInput` Direct Reply.
  - **Jetpack Glance Widget** ("Needs You") for the home screen.
  - **Quick Settings Tile** ("Talk to Sheprd").
  - **Android Share Target** (`ACTION_SEND` / `ACTION_SEND_MULTIPLE`) for screenshots, text, URLs, and up to 4 images: WhatsApp-style form with screenshot previews, Host/Project/Provider/LLM/Thinking/Mode/Branch pickers to launch a new Git worktree + ACP agent, or send to an existing chat.
  - **App Shortcuts** for Talk to Sheprd and New Workspace.
  - **Biometric App Lock** (`BiometricPrompt` + `FLAG_SECURE` recents privacy).
  - **Demo Mode:** Explore Studio & MacBook Air sample chats, effects, diffs, PRs, and terminals without pairing a computer.

## Continue on another computer

In Session, [review and move an idle chat](../docs/chat-continuation.md) to another authorized fleet computer.

## Local storage

**Settings → Privacy & Storage** shows downloads, previews, and lists. Downloads
from chats and the Library share 64 MiB. Library previews get 12 MiB. The app
trims old copies on launch and after use. An open file can exceed the budget
while being used. Files handed to another app get two minutes to open.
**Clear Cached Data** also removes chat downloads. It leaves pasted draft
images, exported cards, pairings, and originals on your computers alone.

## Network diagnostics

Android records cellular and Wi-Fi totals separately for each installed app.
For a billing-cycle comparison, use Android's app data usage page or
[ADB network statistics](https://developer.android.com/tools/dumpsys#netstats).
Count the release and debug packages separately. Foreground service traffic
can count as foreground even while the display is off.

To identify large transfers, return to Sheprd and run the following over USB.
Use the most recent row per date and network for each process. Rows are
cumulative, in bytes.

```sh
adb -d logcat -d -s SheprdTraffic:I
```

Each build keeps seven local calendar days of paired-computer HTTP body
sizes and incoming live messages by category. Compressed Home frames count
at their compressed size. The log contains no URLs, identifiers or message
content. Counters flush once a minute while active and on return to the app.
The default network at counting time is an estimate, especially during a
handoff. Other services, outgoing socket messages and transport overhead
are outside these counters.

## Modules

| Path | Responsibility |
| --- | --- |
| `core-tunnel/` | Hybrid `Noise_IKpsk2_25519_ChaChaPoly_SHA256` + `ML-KEM-768` tunnel, padded rekeyed transport records, and stream framing. Verified byte-for-byte against `ios/SheprdRemoteCore/Tests/SheprdTunnelTests/Fixtures/tunnel/`. |
| `core-model/` | Complete v2 JSON API & live WebSocket models, `Transcript` + `Change` reducer, `ChatCommand`, `AgentMessage` rich effects & Markdown parser, `PairingLink`, `Fingerprint`, `SessionMessage`, `AgentSort`, `HomeRow`, `DemoData`. Verified against `Fixtures/v2/` & `Fixtures/v2/reducer/`. |
| `core-nearby/` | Nearby pairing SAS commitment protocol (ECDH P-256 + HKDF-SHA256 + AES-256-GCM), BLE chunk framing, and mDNS TXT parsing. Verified against `Fixtures/nearby/`. |
| `core-relay/` | Relay protocol (P-256 dial/listen/pairing proofs, u16 framing) and local loopback `RelayProxy`. Verified against `crates/sheprd-relay/vectors/`. |
| `core-terminal/` | Terminal key encoder (Herdr syntax), customizable 2-row key layout, cell selection, and grid metrics. |
| `core-github/` | Direct GitHub GraphQL/REST client, Device Flow sign-in, leased token support, PR filtering/sorting/search. |
| `core-voice/` | Real-time rule-based `VoiceParser`, `VoicePlan`, and speech provider configuration. |
| `core-fleet-log/` | Kotlin/JNI bridge to `crates/sheprd-fleet-ffi` (`tools/build-fleet-ffi.sh`). |
| `core-luau/` | Runs the Luau components agents show in chats (`docs/rich-chat.md`): Luau's own C++ (`tools/vendor-luau.sh`), its JNI bridge, `design/components/kit.luau`, and their worker thread. No app, Compose, or chat dependencies. `--es sampleChat components` opens one in a debug build, and the catalog's Agent views page shows each look. Needs the NDK and CMake named in `gradle/libs.versions.toml`. |
| `app/` | Jetpack Compose Material 3 Android application, Pinned TLS, Android Keystore, Glance widget, Quick Settings tile, Share target, and Live Progress notifications. |

## Build & Test

Requires JDK 21 and Android SDK 36 (`ANDROID_HOME` or `android/local.properties`).

```sh
# Run all pure-JVM unit tests (verifies against Rust fixtures, no emulator needed)
just android-test

# From android/, run the instrumented tests (Home opens, saved previews load)
# on a connected emulator. Android uses ICU for regular expressions, so a
# pattern can pass JVM tests and crash Home. CI runs these in "Android emulator
# tests", and Play uploads wait for them.
./gradlew :app:connectedPlayDebugAndroidTest

# Reject regex literals with a brace ICU cannot compile (seconds, no emulator)
python3 -I tools/check_icu_regex.py

# Assemble direct (sideload / OTA) debug APK (android/app/build/outputs/apk/direct/debug/app-direct-debug.apk)
just android-build

# Build and share an over-the-air APK with paired Android phones
just android-ota

# Optional: build Rust sheprd-fleet-ffi shared libraries for Android ABIs (needs Android NDK + cargo-ndk)
just android-fleet-ffi
```

## Distribution Flavors (`direct` vs `play`)

The Android app defines a `distribution` flavor dimension so Google Play releases stay strictly policy-compliant while sideloaded builds support in-app OTA updates:

- **`direct` (default for local dev, `just android-ota`, and GitHub Release APKs):** Declares `REQUEST_INSTALL_PACKAGES` in `app/src/direct/AndroidManifest.xml` and compiles the `PackageInstaller.Session` implementation in `app/src/direct/`. Shared `.apk` links download directly over the end-to-end encrypted Sheprd connection and install in-app.
- **`play` (Google Play `.aab`, `:app:bundlePlayRelease`):** Omits `REQUEST_INSTALL_PACKAGES` and all in-app APK installation code (`app/src/play/`). CI verifies that the merged `playRelease` manifest never declares `REQUEST_INSTALL_PACKAGES`. Shared `.apk` links open the temporary relay install page in the browser or share the file instead.

Both flavors keep `applicationId = "org.sheprd.remote"` (`.debug` on debug builds) so Play Store uploads, FCM `google-services.json`, and `sheprd-push-relay` attestation stay compatible.

## Over-the-air builds

`just android-ota` builds the `direct` APK (`debug` by default, or signed `release` when `ANDROID_KEYSTORE_*` env vars are set) with a monotonically increasing `versionCode` (`UTC epoch / 10`, matching CI) and runs `sheprd phone share` on the `.apk`:

- **Inside Sheprd (paired Android phone):** Tap the `sheprd://file/...apk` chat link, then **Download & Install**. On `direct` builds, the APK downloads directly over your paired, end-to-end encrypted connection (LAN, Tailscale, or Noise+ML-KEM relay tunnel) and installs via Android's package installer after a one-time "Allow app installs" toggle.
- **In a browser (unpaired Android phone or Play Store build):** When this computer listens on a relay with `--install-links on`, `sheprd phone share` also prints a 1-hour `https://<relay>/install/...` page that downloads `app.apk` directly in Chrome. Unlike paired sessions, a relay install link carries the APK in the clear while it is open.
- **Signing note:** Android only upgrades an app in place when both `applicationId` and the signing certificate match. Local debug builds (`org.sheprd.remote.debug`) install side-by-side with release / Google Play builds (`org.sheprd.remote`). Debug builds are signed with a private debug key shared across your own computers when `~/.config/sheprd/android-debug.keystore` exists (or `ANDROID_DEBUG_KEYSTORE_PATH` points to one, and the build fails if that file is missing; standard `androiddebugkey`/`android` credentials unless `ANDROID_DEBUG_KEYSTORE_PASSWORD`, `ANDROID_DEBUG_KEY_ALIAS`, and `ANDROID_DEBUG_KEY_PASSWORD` say otherwise), so a debug OTA built on any of them upgrades the installed debug app in place and keeps its pairings and settings. Copy that file to each computer you build OTAs on (`just android-debug-key` restores it from the `pass` entry `sheprd/android-debug-keystore`, stored base64; set `ANDROID_DEBUG_KEY_PASS_ENTRY` for another entry); never commit it, because anyone holding it can build an update that inherits the debug app's pairings. Without it, Gradle signs with that computer's own `~/.android/debug.keystore`.
- **First install from a Google Play build:** Play builds cannot install APKs (no `REQUEST_INSTALL_PACKAGES`), so install the first debug OTA by hand: in the file sheet, tap **Download APK Over Tunnel**, then tap **Share Downloaded APK** once the download finishes, open it in a file manager, and allow installs when asked. Pair the debug app once; from then on, open OTA links in the debug app and use **Download & Install**. A debug app signed with a different key must be uninstalled once before the first shared-key build installs.

## Push Relay Setup (Dual APNs + FCM)

`crates/sheprd-push-relay` supports APNs (iOS), FCM HTTP v1 (Android), or both simultaneously from the same `--secrets DIR`, with one or several apps on each platform (`deploy/push-relay/README.md`):

- `apns/config.json` + `apns/*.p8` (iOS, single app or `{"apps": [...]}`)
- `fcm/config.json` (single app or `{"apps": [...]}`, each with `package_name`, `signature_digests`, `sandbox`, optional `service_account_file` and `allow_software_attestation`), `fcm/service-account.json` (and any other service account `.json` files named), and `fcm/attestation-roots.pem` (Android hardware attestation root CAs from `https://android.googleapis.com/attestation/root`)
- `relay-key.pem`, optional `relay-key-previous.pem`, and `credential-secret`

To enable live FCM delivery in a release APK, place your Firebase `google-services.json` in `android/app/` (debug and CI builds compile cleanly without it).

## Installing & CI Releases

`.github/workflows/android.yml` tests Android, builds the debug APK, and checks the release manifests on pull requests, and builds the release APK and Play bundle and publishes installable GitHub prereleases (`android-v<YYYYMMDD>.<run>`) from `main`:

- **Direct install:** Open the latest `Sheprd Android` prerelease on GitHub Releases from your Android device, tap the `.apk` asset, and install it (or track the repo in Obtainium).
- **Signed release builds & Play Store `.aab`:** Configure these secrets in the repository's `android` GitHub Environment:
  - `ANDROID_KEYSTORE_BASE64` — base64-encoded PKCS12/JKS upload/release keystore (`base64 -i release.keystore | tr -d '\n'`)
  - `ANDROID_KEYSTORE_PASSWORD` — keystore password
  - `ANDROID_KEY_ALIAS` — signing key alias
  - `ANDROID_KEY_PASSWORD` — signing key password
  - `ANDROID_GOOGLE_SERVICES_JSON_BASE64` (optional) — base64-encoded `android/app/google-services.json` for FCM push notifications

Once the keystore secrets are configured, CI signs both `Sheprd-android-<version>.apk` (sideloading) and `Sheprd-android-<version>.aab` (Google Play Console), verifies the APK signature with `apksigner`, prints the signing certificate's SHA-256 digest (for `sheprd-push-relay`'s `fcm/config.json` `signature_digests`), and attaches GitHub build provenance attestations.

## Google Play Internal & Closed Testing

Every `main` push or manual dispatch of `.github/workflows/android.yml` on `main` uploads the signed `play` AAB to the **internal testing** track of `org.sheprd.remote` and then promotes that exact `versionCode` to **Closed testing - Alpha** (`--track alpha`) so both internal and closed-testing phones get new builds through Play auto-update and keep their data. `android/tools/play_upload.py` calls the Google Play Developer API with the standard library (the service-account JWT is signed by `openssl`); `android/tools/test_play_upload.py` tests it offline.

- **versionCode:** The Play bundle uses the workflow run number, the same value the GitHub prerelease's `.aab` carries, so codes only grow and each run's bundle is uploaded once. The internal upload runs in its own `play-internal` job on the exact `.aab` the prerelease published (checked against `SHA256SUMS`), and the closed-testing promotion runs after it in `play-alpha`, so a Play failure or review lock never withholds the GitHub prerelease or the internal track, and **Re-run failed jobs** retries only the failed Play step. A retry reuses a bundle Play already holds, and the uploader never replaces a newer track release with an older one.
- **Production:** Promote a tested release in Play Console (**Closed testing - Alpha → Promote release → Production**), or pick it with **Add from library** in a production release. Uploading the prerelease's `.aab` by hand again fails, because Play already has that versionCode.
- **Skipped runs:** Forks and pull requests never reach the `android` environment's secrets. When `PLAY_SERVICE_ACCOUNT_JSON` or the `ANDROID_KEYSTORE_*` secrets are missing, the step prints a notice and the run still succeeds. The `REQUEST_INSTALL_PACKAGES` policy check also runs on the uploaded bundle's manifest.

One-time setup by hand:

1. In Google Cloud Console, pick or create a project, enable the **Google Play Android Developer API**, create a service account (no project roles needed), and add a JSON key for it.
2. In Play Console, open **Users and permissions → Invite new users**, enter the service account's email, and under **App permissions** add Sheprd (`org.sheprd.remote`) with **Release apps to testing tracks** (add **Release to production** only if CI should ever do more). Send the invite.
3. In the GitHub repository, open **Settings → Environments → android** and add the key file's full contents as the secret `PLAY_SERVICE_ACCOUNT_JSON` (for example `gh secret set PLAY_SERVICE_ACCOUNT_JSON --env android < key.json`), then delete the local key file.
4. In Play Console, open **Testing → Internal testing → Testers**, create or pick an email list that contains your Google account, and save.
5. Open the internal testing **opt-in link** on that page from the phone's Google account, accept, and install Sheprd from Play. A phone that has a sideloaded `direct` build signed with a different key must uninstall it first; afterwards Play updates keep the app's data.

Play accepts API uploads only after the app's first bundle was uploaded by hand in Play Console. CI creates internal releases with status `completed`, which Play rejects while the app is still a draft that has never been rolled out to any track.
