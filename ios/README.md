# Sheprd for iOS

[Git from Changes](../docs/mobile-git.md) covers staged commits, publishing, permissions and recovery.


See [Mobile chat inbox](../docs/mobile-inbox.md) for bulk actions, snoozing and one-time quota recovery.

Sheprd is the display name on iPhone, iPad, Apple Watch, widgets, and the share
sheet. The Xcode targets and Swift modules use `SheprdRemote*`.

**Update compatibility:** production keeps `so.pen.herdr.remote` and its
extension suffixes, `group.so.pen.herdr.remote`, Keychain services and access
groups, APNs topics, `_herdr-remote._tcp`, Bluetooth UUIDs, signed-message labels,
and `herdr-remote://` links. These are deployed identities, not display branding.
Do not rename them when preparing an update to the existing App Store app.
The bundle-ID changes below are for an independently signed fork only.

The native app for Sheprd's remote control (`docs/ios-app-plan.md`).
- Open [GitHub Projects](../docs/mobile-projects.md) from GitHub → Issues
  to browse saved views, discuss an issue and create a linked worktree.
- [Virtual devices](../docs/mobile-devices.md) let you watch an attached simulator or emulator and request control of isolated targets.
- [Live workspace tabs](../docs/mobile-browser.md) let you watch a paired Mac’s page and request control. Phone previews remain separate.
- **What it shows:** the chats and terminal tabs running in Sheprd on every
  paired computer, merged into one list, with what needs you first. Agent and worktree labels appear together on each row. Agents manage them with `sheprd labels` on the host.
- **Labels.** Tap a label to filter Home to agents with that exact label, ignoring case. This includes labels shared across a worktree. Tap the same label again or the filter’s × to clear it. To edit, long-press an agent and choose **Manage labels**. Add searches labels on the same computer and lets you create a new one. Tap a name to rename it, × to remove it, then Done to save both sections. Each accepts up to eight labels of 24 characters each.
- **What you can do:** answer questions in place, open a chat or a terminal,
  and send prompts.
- Open [Automations](../docs/automations.md#on-a-paired-phone) from a computer’s Workspaces menu or inside a workspace. Review runs, control scheduling and prepare scripts for approval on the computer.
- **Tabs and Settings on iPhone:** Home, Workspaces, and GitHub, and Search
  apart at the bottom right: one search across your computers' workspaces,
  chats, messages, and terminals, then pull requests and issues. The avatar at
  the top right of each opens the account sheet: at half height it shows your
  computers, Mark All Read, Reconnect, Speak Results, Appearance, and each
  account's plan limit, tightest first; scrolling up raises it into every setting.
  The avatar is your GitHub picture, and its dot is green when every computer
  is connected, gray while one connects, and orange when one needs a look. New
  Workspace sits in the bar above the tabs and folds into a + beside them as
  you scroll down. iPad keeps Settings as a sidebar tab and searches in its
  sidebar.
- In **Settings → Relays**, choose **Browse public relays** and tap **Add** beside a relay your paired computer listens on. **Add by address** accepts a custom relay.
- **Share This Session:** Choose **Relay** under **Share type** for a live link or snapshot. Saved HTTPS relays appear in Settings order, followed by any others the chat computer offers. If the computer doesn’t know a saved relay, **Add Relay** lets just that computer listen there until you remove it in Settings. Each link uses one relay, which determines snapshot support and expiry choices. Older computers need an update to honor the selection.
- In **New Workspace → Chat**, tap the summary below the agent grid to choose the model, thinking level and mode the computer offers. **Auto-accept** lets tools run without asking. New workspaces follow the existing chat defaults until you edit them here. Changes save immediately for this agent on this computer, including when you cancel the form. Other chat launches keep their own defaults.
- **New Workspace** remembers **Create in background** on this device (off by default). Turn it on to stay on the current screen while the workspace starts. Tap **Open** on the completion notice to visit it. Older computers keep the form open until creation finishes.
- **Usage → Machines** shows CPU and memory history as heatmaps, lines or bars. Hardware advice uses daily peaks even when you change the chart range.
- **Usage → Share on X** draws every design on your phone from the selected usage summary. Tap a thumbnail to copy, save or share it. On You, **Square** exports a PNG and **Replay** exports a six-second portrait MP4. **Copy Cover** copies the final Replay image. Once loaded, the summary stays available in memory if your computers disconnect. Refreshing it requires a connection.
- **New project:** In Workspaces, open the computer’s ⋯ menu and choose **New Project**. Create an empty Git repository or clone one, select a parent folder on that computer, and open the first workspace there.
- **Chat outside a project:** In Workspaces, open the computer’s ⋯ menu and choose **New Chat**. Pick an agent and an optional first prompt; the chat opens in a workspace of its own in that computer’s home folder, named for its title or the prompt’s first line. A computer must run a Sheprd that offers its home folder.
- **[Review changes](../docs/mobile-design-system.md#reviewing-a-response):** Compare a completed response with other turns or browse live Git changes. Hide test files, quote lines into a draft, or send comments and up to four images in one prompt to that chat. Sending a review preserves the composer draft.
- **Chat text:** an agent's replies are Markdown with the desktop's text sizes
  (`:big[…]` and the other steps) and message effects (`:::slam` bubbles,
  invisible ink revealed by a tap, and `::confetti` and the other screen
  effects), which play once as a reply arrives and show at rest with a Replay
  link afterwards (`docs/rich-chat.md`, Text size and effects). Reduce Motion
  draws them at rest.
- **Live Activities:** they put running chats on the lock screen and in the
  Dynamic Island.
- **Launch:** it draws the last state from its cache at once, then catches up
  over one live socket per computer.
- **Settings → Privacy & Storage** shows chat snapshots, Library previews, and
  other local data including the search index. Across all paired computers, the
  app keeps up to 32 MiB of chat snapshots and 12 MiB of previews. Automatic
  cleanup leaves drafts alone. **Clear Cache and Drafts** also removes unsent
  drafts. In the Library picture viewer, only the current picture and its
  neighbors need full-size temporary copies.

| Path | What |
| --- | --- |
| `project.yml` | XcodeGen spec for the `SheprdRemote` app and the `SheprdRemoteWidgets` extension: iOS 26.4, Swift 6 with complete concurrency checking, iPhone and iPad |
| `SheprdRemoteCore/` | Swift package with no UIKit: the transcript model and its reducer, the v2 API's messages, `ComputerLink` (address racing, resubscription, backoff), pairing links, fingerprints, session signatures, sealed notifications |
| `SheprdRemoteCore/Sources/SheprdFleetLog/` | The phone's own copy of the fleet log: replayed and checked by the Rust `sheprd-fleet-ffi` crate, linked as `SheprdFleetFFI` (`tools/build-fleet-ffi.sh` builds it, `just ios-test` and `just ios-build` run it first), drafts checked before Face ID, and sync with any computer of the fleet. Linked by the app alone |
| `SheprdRemoteCore/Sources/SheprdGitHub/` | The phone's GitHub client, its own target over `SheprdRemoteCore` (never the reverse) and linked by the app alone: hosts, leased and signed-in tokens, the GraphQL and REST reads, pull requests, checks, and their logs |
| `SheprdRemoteCore/Sources/SheprdNearby/` | Nearby pairing over Bluetooth: the offer exchange, framing, the short code, and the sightings the scan keeps; the radio is in `SheprdRemote/Nearby/`. Over `SheprdRemoteCore`, linked by the app alone |
| `SheprdRemoteCore/Sources/SheprdRelay/` | Reaching a computer through Sheprd relays: dial proofs, sessions, the local proxy, racing, nearness, and the saved list. Over `SheprdRemoteCore` and `SheprdTunnel`, linked by the app alone; the saved `RelayRecord` itself stays in Core |
| `SheprdRemoteCore/Sources/SheprdTerminal/` | A terminal tab's input and selection: keys, echo, composition, dictation, handles, cells, and waiting. Over `SheprdRemoteCore`, linked by the app alone |
| `SheprdRemoteCore/Sources/SheprdTunnel/` | The end-to-end tunnel inside a relay stream, checked against the Rust `sheprd-tunnel` vectors. It depends on nothing, and Core uses it to check the identity a relay record pins |
| `SheprdRemoteCore/Sources/SheprdVoice/` | Voice commands: the parser, names, the on-device model's schema, drafts, plans, and follow-ups. Over `SheprdRemoteCore`, linked by the app alone |
| `SheprdRemote/` | The app: `Fleet` (one link per computer), `Cache`, the pinned HTTPS and WebSocket client, pairing, Keychain, and `Views/` |
| `SheprdRemoteWidgets/` | The lock screen and Dynamic Island layouts |
| `Shared/` | The Live Activity's attributes, compiled into both targets |
| `Mockups/` | The SwiftUI mockups the screens were picked from (`just ios-mockups`); the `effects` round draws text sizes and message effects with the app's own `Views/Effects` |
| `SheprdRemote/Luau/`, `Luau/` | Screens moving to Luau, drawn by [MoonKit](https://github.com/moonframehq/moonswift) (pinned in `project.yml`): the Swift seam and providers, and the bundled Luau. See [Screens in Luau](#screens-in-luau) |
| `Spikes/` | Phase 0 spikes (`docs/ios-spikes.md`) |
| `tools/` | The simulator loop's control client and the TestFlight upload scripts |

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

## Continue on another computer

In Session, [review and move an idle chat](../docs/chat-continuation.md) to another authorized fleet computer.

## Build and test

Requires Xcode 27 or later (App Store uploads need the iOS 27 SDK) and [XcodeGen](https://github.com/yonaskolb/XcodeGen).

Building the app or the package needs the fleet log library from Rust
first, with the pinned toolchain (`rust-toolchain.toml`); `just ios-test` and
`just ios-build` build it.

```sh
just ios-fleet-ffi # the fleet log library (ios/tools/build-fleet-ffi.sh)
just ios-test      # Swift package tests on the Mac, no simulator
just ios-build     # unsigned simulator build of the app and its extensions
just ios-generate  # then open ios/SheprdRemote.xcodeproj
python3 ios/tools/test_branding.py  # generated names and stable deployed identities
python3 ios/tools/test_privacy.py   # every bundle's privacy manifest
python3 ios/tools/test_app_store.py # the App Store listing's limits
```

- **Fixtures:** the package tests decode the JSON fixtures that the
  daemon's Rust tests write from its own types
  (`SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/v2`). The reducer is
  checked against the same change sequences on both sides, so the two
  cannot drift apart.
- **Generated files:** the `.xcodeproj`, Info.plists, and entitlements are
  not committed. Edit `project.yml` and run `xcodegen` again.

## Pairing with Sheprd's demo

For screenshots and demos with made-up projects and agents, pair the
simulator with a desktop demo instead of a sandbox daemon on your own
sessions (`docs/demo-mode-plan.md`):

```sh
cargo build -p sheprd-gpui -p sheprd-remote-control --locked
target/debug/sheprd demo start --preset team --phone   # starter|team|warrior
target/debug/sheprd demo pair --simulator              # prints the link, then approves the claim
xcrun simctl launch DEVICE so.pen.herdr.remote -provisionalAlerts YES -pairLink LINK
```

The demo's daemon reads only the demo and names the computer
`demo-studio`. `--lan` with `--phone`, and `demo pair --device`, pair a
phone on the local network.

## The simulator loop

Test against a sandbox daemon in a headless simulator. No taps are needed,
and nothing goes through your phone.

1. **Start the daemon.** Use a short state directory, since Unix socket
   paths are limited:

   ```sh
   cargo build -p sheprd-remote-control --locked
   state=$(mktemp -d /tmp/hrc.XXXXXX)
   ./target/debug/sheprd-remote-control serve --state-dir "$state" --port 7543 2> "$state/daemon.log" &
   ```

    - It reads the local Herdr daemon's workspaces.
   - The macOS firewall blocks an unsigned debug daemon on LAN and
     Tailscale addresses, so the simulator uses `127.0.0.1`.
2. **Pair without the camera.** Build signed to run locally, so the app
   has its entitlements and the simulator's keychain keeps the pairing
   across launches (`just ios-build` is unsigned, and its keychain calls
   fail with "A required entitlement isn't present"):

   ```sh
   cd ios && xcodebuild -project SheprdRemote.xcodeproj -scheme SheprdRemote \
     -destination 'platform=iOS Simulator,id=DEVICE' -derivedDataPath build \
     CODE_SIGN_IDENTITY=- CODE_SIGN_STYLE=Manual DEVELOPMENT_TEAM= build
   ```

   Then pair. The tool approves as the desktop dialog would:

   ```sh
   link=$(ios/tools/remote_control.py "$state" pair | sed -E 's#https://[^/]+/pair#https://127.0.0.1:7543/pair#')
   xcrun simctl launch DEVICE so.pen.herdr.remote -pairLink "$link"
   ios/tools/remote_control.py "$state" approve
   ```

3. **Drive it with debug launch arguments.**
   - `-openLink 'herdr-remote://chat?id=FINGERPRINT&computer=NAME&pane=PANE'`
     opens a chat, as tapping a Live Activity does.
   - `-openTerm PANE` opens a terminal; `-type TEXT` then types into it
     (a newline presses Enter).
   - `-tab search -search TEXT` types into the Search tab, and `-pullRequestSearch TEXT`
     into the Pull Requests tab's. With `-gitHubDemo signedIn`,
     `-gitHubDemoLoading N` holds the Pull Requests tab loading N seconds.
   - `-openLibrary all|media|mockup|file|link` opens the Library on that
     kind; with `-demo YES` it lists the demo's. `-tab search` shows the
     Library's kinds before anything is typed.
   - `-homeJump N` scrolls Home to the bottom, then jumps to section N as
     its edge index does; `-homeJumpRow YES` jumps to that section's first
     row, as its first dot does, and `-homeJumpSweep YES` first crosses every
     entry from the bottom up, as a drag along the index does.
   - `-newChat YES` opens the New Chat form, for a chat outside any
     project, of the first computer to connect.
   - `-tab workspaces|pullRequests|settings` opens that tab, and `-openWorkspace ID`
     opens that workspace's screen in it.
   - `-otherAgents YES` unfolds a workspace's other agents.
   - With `-openWorkspace`, `-openChanges YES` opens its changes; then
     `-openDiff PATH` opens a file's diff, and `-sendLog YES` opens the
     confirmation for the first failing check's log.
   - `-renameWorkspace YES` opens a workspace's rename alert. It lists the
     local Herdr daemon's real workspaces, so pressing Rename changes one.
     `-renamePending NAME` shows a rename to NAME on its way, sending nothing.
     `-askAgentName YES` uses the latest active chat’s agent in a fresh
     session to name the workspace, as the alert’s Ask button does.
   - `-summarizeFirst YES` asks for the row summary of a workspace's first
     chat with a reply, as its row's swipe does. It runs Claude Code once
     on the computer, which costs a model call.
   - A workspace's screen ends with Close Workspace and, for a linked
     worktree, Delete Worktree. Both act on the paired computer's real
     workspaces, so try them on one made for the purpose.
   - `-newWorkspace YES` opens the new workspace form.
   - `-signingDemo checked|files|doubtful|merge|tag` shows a commit waiting for a
     signature, which cannot be signed there. `-tab settings -openSigning YES`
     opens Settings > Commit Signing, and `-signingDemo key` gives it a key.
   - `-computerTags work,lab` tags the first computer, `-computerTagFilter work`
     filters Workspaces by a tag, and `-openComputer YES` opens the first
     computer's page from that tab.
   - `-syncBar waiting|failed` shows the sync bar as if a change were on
     its way or had failed.
   - `-voiceSay TEXT` runs a spoken command as if it were heard, since the
     simulator has no microphone, and `-voiceConfirm YES` then presses Start
     which creates what the card shows. Run it
     against a sandboxed Herdr, not your own.
   - `-sampleChat YES` opens a made-up chat that needs no daemon, for
     screenshots of the chat screen without real prompts. `-sampleChat effects`
     opens one with text sizes and message effects at rest; `-samplePlay NAME`
     then asks for the screen effect NAME (`confetti`, `zap`, …) in its last
     reply and plays it and every bubble a second after it opens.
   - `-sampleChat activity` opens a made-up running chat with sub-agents,
     shells, a monitor, a plan, and changed files. In any chat,
     `-agentPanel YES` opens its activity panel (`-agentPanel large` at full
     height), and `-agentPanelScroll plan|changed` scrolls it to a section.
   - With `-openLink`, `-session YES` opens the chat's session sheet and
     `-draft TEXT` types into its composer (`-draft /` lists the slash
     commands).
4. **Read the results.** `xcrun simctl io DEVICE screenshot FILE` captures
   the screen, and `daemon.log` lists every request.
   - The cache sits in the App Group container
     (`xcrun simctl get_app_container DEVICE so.pen.herdr.remote group.so.pen.herdr.remote`).
   - Avoid `simctl openurl`: its confirmation alert needs a tap, and it
     keeps the app inactive until the simulator restarts.

## Screens in Luau

The Pull Requests tab also exists in Luau (`Luau/pull-requests`), drawn by
MoonKit from the same model: `PullRequestsProvider` publishes the lists,
searched and sorted by the same Swift, as `app.pulls`, and opens what a
row asks for. Luau has no network and opens nothing itself. Settings ›
Developer › PRs Tab switches between SwiftUI (the default) and Luau at once.
Everything Luau is behind `PullRequestsTab`, `SheprdRemote/Luau/`, and
`Luau/`, so dropping it is one revert.

- **Live from the computer:** in a debug build, `sheprd phone luau
  ios/Luau/pull-requests --watch` lays the folder's files over the bundled
  ones on each save (`LuauLive`, kept in Application Support/LuauLive) and
  prints what loading them found; `sheprd phone snapshot --out shot.jpg`
  brings back a picture of the app, so an agent sees its change land.
  `--reset` goes back to the bundle. In the simulator loop,
  `tools/remote_control.py STATE phone '{"command":"snapshot"}'` asks the
  sandbox daemon directly.
- **Store builds:** the app links MoonKit and MoonUI, never MoonLive, so the
  app's own screens are only the bundled Luau. `tools/luau_store_audit.sh`
  (in CI) builds Release and fails on any trace of live editing. Agents'
  components, below, do run in store builds.
- **Agents' components:** a `sheprd-luau` fence in a chat runs as a view
  (`docs/rich-chat.md`): `ChatComponent.swift` runs it in a sandboxed MoonKit
  `Workspace`, on MoonKit's background thread, through a dialect of two bundled chunks,
  `design/components/kit.luau`, shared with Android and tested against the
  desktop, and `Luau/chat/moonui.luau`, which draws its tree with MoonUI. It
  can draw in its message, keep one timer, open an `https` page from a tap,
  and put a result in the message box from a tap, and nothing else. Timers
  wait while the chat is off screen and stop once they ran it for 5 seconds
  since the last tap; a component goes when its message does.
  `-sampleChat components` opens one, and the Design Catalog's Agent Views
  page shows each look.
- **Measuring:** `tools/prs_bench.sh SIMULATOR_UDID [RUNS]` builds optimized,
  then launches with `-gitHubDemo bench` (50 pull requests in each section)
  and `-prsBench YES`, once per engine and run. Each run opens the tab, times
  its first frame with rows, scrolls it end to end at a steady speed, and
  times every frame and the memory (`PullRequestsBench.swift`). On a device,
  pass the same arguments and read `Documents/prs-bench.json` or the
  `PRS_BENCH` log line.
- **Scroll benchmarks:** `tools/home_bench.sh SIMULATOR_UDID [RUNS] [SCALE]`
  builds optimized, repeats the demo SCALE times (`-demoScale`, 20 lists
  about 180 agents) with its computers reporting every 0.3 s
  (`-demoChurn`; `CHURN=NO` turns that off), then scrolls end to end
  timing every frame (`HomeBench.swift`, `Documents/home-bench.json`).
  Set `SCREEN=home|workspaces|prs|issues|chat` (default `home`) to measure
  any of those screens (`SKIP_BUILD=1` reuses the installed build).

## Files shared in chat

Tap a shared screencast to download it from the chat’s paired computer and
play it in the native video player. Supported documents open in Quick Look.
Use Share to keep a copy in Files. Closing the viewer releases its temporary
copy. Only the link is stored in the chat. Desktop agents create these links
with [`sheprd phone share FILE`](../docs/cli.md#phone).

A shared iOS app (`.ipa`) is installed rather than previewed: the viewer
asks the computer to open its install link (`GET /api/v2/files/{key}/install`)
and Install hands the `itms-services` link to iOS.

## Over-the-air builds

`just ios-ota` builds the app signed for the team's registered devices
(Development signing) and runs `sheprd phone share` on the `.ipa`.
Tap the link in the chat, then Install: iOS fetches the app through a relay
this computer listens on and installs it over the current copy, from any
network. The relay must serve install links (`--install-links on`); the
command prints why when none does, and the link's page, which also installs
it from Safari, when one does. A link works for an hour after it is opened.

- **Interactive Mac session:** with no headless signing files present,
  `ios/tools/ota.sh` uses the Mac's login keychain and Xcode's signed-in
  account (no App Store Connect key or YubiKey).
- **Headless / SSH / agent sessions:** when the login keychain is locked,
  `codesign` fails with `errSecInternalComponent`. Run `just ios-ota-key`
  once on the Mac (tapping your YubiKey if `pass` asks) to restore the
  Apple Development `.p12`, its passphrase, and the App Store Connect API
  key into `~/.config/sheprd/ios-ota` (mode `700`/`600`; override with
  `IOS_OTA_SIGNING_DIR` or `--force` to replace). Subsequent `just ios-ota`
  runs import the `.p12` into a temporary unlocked keychain
  (`ios/tools/signing.sh`), authenticate provisioning updates with the API
  key, and clean up the temporary keychain on exit. Environment variables
  (`IOS_SIGNING_P12_BASE64` / `IOS_SIGNING_P12_PATH`,
  `IOS_SIGNING_P12_PASSWORD`, `ASC_KEY_P8` / `ASC_KEY_PATH`, `ASC_KEY_ID`,
  `ASC_ISSUER_ID`) override the files on disk.

Unlike every other relay session, the app crosses the relay readable: the
relay, and anyone holding the link, can fetch it while it is open. iOS does
not let a development OTA overwrite a TestFlight copy directly: open the
install page in Safari, delete Sheprd (paired computers stay in Keychain),
then install; subsequent OTA builds replace each other in place. A
development build gets push alerts through the sandbox and needs Developer
Mode on the phone; delete it and reinstall from TestFlight to go back.

### Checking an installed IPA

Share any signed IPA with `sheprd phone share path/to/App.ipa` and open its
`sheprd://file/…` link in the paired chat. **Install requested** means iOS
opened the link. Confirm in the system alert, then watch the Home Screen.
iOS gives Sheprd no download progress, cancellation or completion signal.
**Retry Install** requests a fresh link. Safari and Share Install Page still
work without verification. Only share that page with trusted recipients.

The daemon adds optional `ios` details to its existing install response.
The app name, bundle ID, marketing version and build come from the main
`Payload/*.app/Info.plist`, independent of the IPA filename. A small loose
app icon PNG can accompany them (up to 96 KiB and 512 pixels square).
Catalog-only icons and unreadable images use a generic tile. Older daemons
supply the bundle ID through the relay page and omit the build. If either
version field is missing, or the app doesn't participate, open it manually
and compare its About screen. For a Sheprd update, reopen the original
link after relaunch to compare with the running copy.

#### Opting another app into verification

1. Add the top-level **string** `SheprdInstallVerification` with value `1`
   to Info.plist. Register the app's own bundle ID as a custom URL scheme
   under `CFBundleURLTypes` → `CFBundleURLSchemes`. Use a dotted ASCII ID
   starting with a letter, with only letters, digits and hyphens in each
   component. Sheprd never launches a URL supplied in the plist.
2. After the user taps **Open App**, accept only the exact URL
   `org.example.Reader://verify-install/UUID` for your scheme. Parse a
   single UUID, reject extra fields, paths, queries and fragments. No
   expected version, relay credentials or return URL travel with it.
3. Offer **Verify in Sheprd**. On approval read your running
   `Bundle.main.bundleIdentifier`, `CFBundleShortVersionString` and
   `CFBundleVersion`. Open the fixed callback
   `sheprd://install-check/UUID/org.example.Reader/1.2/42` with the original
   uppercase UUID and those three values. Use one to three dotted decimal
   components (32 bytes maximum per version or build). A build may end in
   `d`, `a`, `b` or `fc` followed by digits. Preserve case and leading zeros.

Only the latest request survives relaunch. A new check or install request
supersedes the previous one. The first well-formed reply with the expected
UUID and bundle within five minutes consumes the check, even for a mismatch.
Reopen the link to see the result for up to an hour. Existing unmarked
`so.pen.tempo` builds use their original `sheprd://tempo-install/UUID/version/build`
reply exclusively. Custom schemes can be claimed by another app. A match
reports the running app's claim, cannot authenticate its binary or signer,
and cannot prove that a particular download completed.

## Speaking voices and dictation

In Settings > Voice, tap Change to open the provider sheet. The active provider is marked In use. Choose Apple on-device speech or connect a personal ElevenLabs, OpenAI, Gemini, Deepgram or OpenRouter account. Preview uses a sample sentence and the provider bills your account. Cloud voices stream: playback starts with the first audio to arrive. Each provider uses its quickest model, and OpenAI, Deepgram and Gemini send bare 16-bit samples, which start sooner than MP3. Stop preview cancels the download and clears queued audio. OpenRouter sign-in opens the browser, then asks for the authorization code using PKCE. ElevenLabs can load the first 100 account voices, or accept a voice ID. Gemini offers its 30 prebuilt voices, with a key from Google AI Studio. Use This Voice saves the active account.

Direct pairing exchanges accounts over pinned TLS after approval and proof of the device key. If one side has a cloud voice, the other imports it. Two configured devices keep their own accounts. Disconnect forgets the key on that device. Revoke it at the provider to invalidate paired copies.

For Wispr Flow, select Use Keyboard for Voice Commands, switch to the installed Flow keyboard, dictate, and tap Review Command. The ordinary chat composer accepts keyboard dictation too.

## Voice commands

The waveform button on Home, the Talk to Sheprd Control (for the Action
button), and Siri open a sheet that listens for a command, such as "new
worktree on studio about the login bug, and ask Claude to fix it". Commands
are read as English unless Settings > Voice > Use Phone Language is on, which
is experimental: only the model reads those, and it cannot stop or answer a
chat. They can refer back ("stop it", "same thing on the mini"), name several
computers ("on every host"), and reach agents in terminal tabs, which take
pasted text and Escape but show no structured questions. How long the app
waits for more words depends on what was said (`VoiceEndpoint`). Confirm by
Voice reads the plan aloud and takes a plain yes, for a new worktree only.

| Step | Where | What |
| --- | --- | --- |
| Hear | `SheprdRemote/Voice/VoiceListener.swift` | `DictationTranscriber` on the phone, primed with the fleet's names |
| Read | `SheprdRemoteCore/Sources/SheprdVoice/VoiceParser.swift` | Rules, on every word, so the card fills in during the sentence |
| Read what is left | `VoiceModel.swift` | The on-device model, only for sentences the rules cannot place; its schema lists only what exists |
| Check | `VoiceDraft.adopting` | A name counts only if it was heard, and a task only if the words are the speaker's own. The model cannot stop a chat or answer a question |
| Plan | `VoicePlan.swift` | Fills in what was not said and labels it. Something named that does not exist becomes a question, never a substitute |
| Confirm | `SheprdRemote/Views/Voice/VoiceSheet.swift` | The card is the request. Starting an agent, sending, stopping, and answering take a tap on Start |

`SHEPRD_AUDIO_TEST=1 swift test --filter StreamingSpeechTests` exercises progressive playback and cancellation using a held response and muted audio output on macOS. The same test runs on the iOS simulator.

`VOICE_EVAL=1 swift test --filter VoiceEvalTests` scores every sentence in
`Fixtures/voice` against the real model, which needs Apple Intelligence on the
Mac. Add new phrasing to `heldout2.json` only after checking it fails or
passes untouched: a set the rules were tuned on stops measuring anything.

## Sign with your own team

Running the app on a device needs a paid Apple Developer account. Pushes
are another matter: computers send them only through the Sheprd push relay,
which holds the APNs key for the published app (`so.pen.herdr.remote`), so a
copy signed by another team gets no pushes. The app has no Web Push
subscription of its own: Web Push reaches only the browser app, installed
and subscribed separately.

1. Set `DEVELOPMENT_TEAM` in `project.yml` (or in Xcode, Signing &
   Capabilities, for both targets).
2. Rename the bundle identifiers if `so.pen.herdr.remote` is taken for your
   team.
   - Change both `so.pen.herdr.remote` and `so.pen.herdr.remote.widgets`;
     the extension's must start with the app's.
   - Change the App Group `group.so.pen.herdr.remote` too.
3. Run on a device. Live Activities and the Secure Enclave do not work fully
   in the simulator; there the app uses a software device key.

## TestFlight

`.github/workflows/ios.yml` uploads every change to `main` that touches the
app, once the repository's `testflight` environment holds these secrets:

| Secret | What |
| --- | --- |
| `APPLE_TEAM_ID` | Your ten-character team |
| `ASC_KEY_ID`, `ASC_ISSUER_ID` | An App Store Connect API key with the App Manager role (Users and Access > Integrations) |
| `ASC_KEY_P8` | The key's `.p8` file, its whole text |
| `IOS_SIGNING_P12_BASE64`, `IOS_SIGNING_P12_PASSWORD` | One Apple Development certificate with its private key, as base64 of a `.p12`, and that file's passphrase |

- **How it signs:** Xcode signs automatically with that key and makes the
  profiles it needs. The archive signs with the stored development
  certificate, imported into a keychain of its own (`ios/tools/signing.sh`,
  which puts the keychain search list back afterwards): a runner starts with
  none, and Xcode would otherwise create a certificate on every upload until
  the team hits Apple's limit ("Your account has reached the maximum number
  of certificates"). The upload refuses to run in CI without it. The export
  signs with the team's cloud-managed distribution certificate.
- **What it uploads:** the export re-signs for distribution and uploads to
  App Store Connect.
- **Build number:** the UTC timestamp `YYYYMMDDHHMM`, or one more than the
  highest build App Store Connect already has when that is at or ahead of the
  clock (`ios/tools/next-build.py`), so CI and local uploads stay strictly
  increasing. Set `BUILD_NUMBER` to choose one.
- **What to Test:** the commits that touched the app since the last build,
  grouped as the release notes are (`ios/tools/testflight_notes.py`). The
  text ends in a `Source:` line naming the commit, which is how the next
  upload finds where to start, so leave that line in if you edit the notes
  in App Store Connect. A build whose notes lack it is skipped for the one
  before it; with none to go on, the notes list the latest 20 commits. The
  upload fails if the notes cannot be set within 30 minutes, though the
  build stays uploaded; the next build's notes then cover both.
- **External groups:** after App Store Connect finishes processing a build,
  the upload automatically adds it to every existing external beta group for
  the app and submits it for Beta App Review, which external testers need
  before they can install it (`ios/tools/testflight_distribution.py`).
  Internal-only groups are left alone; create groups and invite testers in
  App Store Connect as usual. A build already in review or approved is left
  as it is.
- **Running it locally:** `just ios-testflight` does the same with the same
  variables. Any it does not find set come from `pass`: the issuer ID from
  `apple/app-store-connect-issuer-id` and the key from
  `herdr-gpui/apple-api-key-KEYID`.

## App Store

`AppStore/` holds what App Store Connect asks for, entered there by hand:
the listing (`metadata.toml`, checked by `tools/test_app_store.py`), the notes
for App Review, the App Privacy answers, and the export compliance inventory.
The privacy policy and support pages are `website/site/privacy/` and
`website/site/support/`. `tools/store_screenshots.sh` takes the screenshots
from the demo.

### The demo

With no computer paired, Home offers Explore the Demo (`SheprdRemote/Demo/`):
two made-up computers from `DemoData` in the package, with chats, a waiting
question, and a terminal. `Fleet` starts no link for them and refuses every
call with `FleetError.demo`, so nothing is sent; widgets, the badge, and
Spotlight ignore them, and pairing a computer ends it. App Review uses it, as
the app shows nothing without a computer. In the simulator, `-demo YES`
starts it and `-demoChat PANE` opens one of its chats.

### Ratings

The app asks the App Store for its rating prompt when a regular user comes
back to Home from a finished chat (`ReviewPrompt`, `ReviewAsker`). iOS decides
whether it shows, at most three times a year, and never shows it in TestFlight,
so the app does not ask there. Never put a question or a custom screen before
it: App Review disallows them (guideline 5.6.1). Settings links to the review
page and to a public GitHub form (`mobile_report.yml`).

## Pair

1. In Sheprd, open Remote control > Pair device.
2. In the app, tap +, and scan the QR (or paste its link).
3. Compare the 6-digit code with the computer's dialog and choose Allow
   there.

The app keeps the computer's addresses and its CA fingerprint in the
Keychain, with a device key in the Secure Enclave. It trusts the computer
through the fingerprint alone, so it needs no certificate profile.

### Nearby, without the camera

While the pairing dialog is open, the computer can also be found nearby:

- **Same network:** `_herdr-remote._tcp` with `pairing=1` in its TXT
  record.
  - On macOS, the `sheprd-nearby` helper advertises it through the system.
  - Elsewhere, the daemon advertises it.
- **Bluetooth:** the `sheprd-nearby` helper beside Sheprd advertises the
  nearby service. On macOS it is the Swift helper; on Linux (BlueZ) and
  Windows (WinRT) it is the Rust crate `crates/sheprd-nearby`.

A phone with no computers yet shows a card for it. After that, a banner
at the top of Home and Workspaces offers it, and tapping it opens the card
(the pair sheet in Settings lists it too). Tap Pair, compare the six digits with the computer's dialog, and choose Allow
there. The code comes from a commitment-based exchange
(`docs/ios-app-plan.md`, "Nearby pairing, exactly"), so it also vouches
for the CA fingerprint the claim then pins.

## Push relay

The app has one publisher, so Apple takes pushes for it only with Sheprd's
APNs key, and only the Sheprd push relay (`crates/sheprd-push-relay`,
`docs/apns-relay-plan.md`) holds that key. It forwards pushes, sealed so it
reads none of them. A computer's remote control daemon
(`sheprd-remote-control`) never holds an APNs key and never contacts Apple:
it pushes only through the push relay. The app turns the push relay on at
launch, after a new install or a reinstall, unless the user turned it off in
Settings > Push Relay, which also shows what the push relay sees. Computers
are ready by default too (`push_relay` in `[remote]`, which a user may turn
off per computer), so every paired computer pushes through it.

How a computer delivers this phone's pushes:

| Mode | Computer | Phone sends | What travels |
| --- | --- | --- | --- |
| Off | `push_relay = false`, or the push relay off here | No tokens; with `push_relay` off the registration is answered 503 | Nothing through APNs: no alerts or Live Activities |
| Push relay | `push_relay` on (the default) | Handles, with the push relay on here | Through push.sheprd.org. Alerts and Live Activities sealed |

Web Push is separate: only the browser app, installed and subscribed on its
own, receives it. A computer still accepts and keeps the plain tokens an app
from before the push relay sends, so that app keeps registering without
errors, but nothing is sent to them.

Settings shows each computer's mode, as it answered the last
registration (older computers do not say, or say `own_key`, a mode they no
longer have, which shows as not reported).

- **Attesting.** On first use the app asks the push relay for a challenge,
  attests a new App Attest key over the challenge's SHA-256, and gets a
  credential for 30 days and the push relay's key (`PushRelayAccess`). The
  credential is kept in the app's own keychain item, which the extensions
  cannot read, and the app attests again a week before it runs out, the
  next time it syncs. Renewal by assertion is not built yet.
- **Handles.** Each token becomes a handle made on the phone: the token,
  its kind, the credential, and a random id, sealed to the push relay's key
  (`PushRelayCredential.handle`). Computers hold handles and never see a
  token. While the push relay is on, no token is sent, and the notify key
  goes to every computer, since Live Activity content is sealed to it.
- **Live Activities.** The computer seals `attributes` and `content-state`.
  The widget extension cannot read the keychain on a locked phone, so while
  the push relay is on the app also keeps the notify keys in an App Group
  file protected until first unlock, which the widget opens them with
  (`docs/ios-spikes.md`). Attributes count only when opened by the key of
  the computer they name. Anything that does not open, and any plain
  content while the push relay is on, shows a fixed "Sheprd" activity with
  no buttons (`SealedCover`). The debug sample activity is plain, so it
  shows that cover while the push relay is on.
- **Turning it off** revokes every handle the phone made, forgets the
  credential, and removes the App Group key file. Each computer then gets
  `APNsRegistration.pushRelayOff`: an explicit `null` push-to-start and
  alert and no activities, which makes it drop the handles it held, so it
  stops pushing even when the revocation failed or was refused (a computer
  that is away drops them when the phone next reaches it). No token goes
  out instead: native notifications stop until it is on again. Web Push is
  separate and reaches only the browser app, installed and subscribed on
  its own.
- **Environments.** Xcode builds attest in App Attest's development
  environment and use `push-sandbox.sheprd.org`; TestFlight and App Store
  builds attest in production and use `push.sheprd.org`. The app tells them
  apart by `aps-environment` in its embedded provisioning profile, which
  distribution builds do not carry. Each push relay refuses the other's
  builds. The simulator has no App Attest, so the push relay cannot be used
  there.

## Live Activity styles

In Settings > Notifications > Live Activities, **Default grouping** applies to
current and future hosts. **One per host** is the default and combines all
worktrees on each computer. **One for all hosts** lets the push relay keep one
card for overlapping work on computers using **Use default**, even while the
phone is locked. A waiting question takes focus. Tap to open its pane or use
the available answer buttons. **One per agent** gives each independent chat or
terminal agent its own activity. Delegated workers contribute to their
coordinator’s progress. To override the default for a host, select its name
and choose a grouping. Choose **Use default** to make it follow the default
again. Choices apply to new activities and sync when an offline host reconnects.
Older computers continue using the grouping they support.

Settings > Notifications > Live Activities > Style picks how an activity
looks on this phone (`LiveActivityStyle`, kept in the App Group so the widget
draws with it), each previewed working, waiting, and finished:

- **Private**: the agent and working, waiting, or done. Computers send it
  generic, as below.
- **Minimal**: the chat, its computer, and its status.
- **Standard**, the default: the step in words (`activity`, with an `icon`
  kind) and the answer buttons.
- **Complete**: Standard with the steps before it in words, the plan, and the
  turn's counts (`steps`, `files`).
- **Geek**: the commands themselves, without their shell wrapper.

The daemon says each step in words from the tool call's kind and, for a
command, its first words (`apns/activity.rs`), and sends it beside the step,
so every style is drawn from the same push; an older computer sends only the
step, which the words fall back to. Changing the style redraws the activities
showing. Start Test Activity, on the same page, plays a test in the chosen
style.

## Live Activity detail

Detailed, the default, shows the chat and its current step. Generic shows the
agent and what it is doing in general. A computer chooses in Sheprd's Settings >
Remote control (`live_activities` in `[remote]`), and a phone chooses with the
Private style. The stricter choice wins. Turning on Private ends
the activities showing, since a title set when one starts cannot change, and the
app ends any naming a chat that a computer starts before it hears. A computer that is away
hears at the next sync, and while the app is closed such an activity can show
until the app next runs. Choosing
Generic on the computer applies from the next activity, so one already showing
keeps its title until it ends.

Questions, their answer buttons, and failure messages also need `notifications =
"excerpt"`, the default. With `"generic"` a question shows Open, which answers in
the app.

A daemon older than this refuses a phone that keeps its activities generic, so
update Sheprd first. Phones on the default are unaffected.

## Sealed alerts

With the push relay on, questions, finished turns, and errors reach the
phone as APNs alerts. With it off the app gets none; Web Push reaches only
the browser app, installed and subscribed on its own. These alerts are
sealed to
the phone: Apple sees only "Sheprd", "New activity", and ciphertext.

1. **Registration.** The app asks to show alerts after the first pairing.
   It then registers its APNs token with each computer, along with the
   public half of that computer's own key-agreement key: a Secure Enclave
   key in the App Group's keychain group, or a software key in the
   simulator.
   - An alert counts as from the computer whose key opens it, and is
     dropped if its text names another computer.
   - So one paired computer cannot send an alert whose actions reach
     another.
2. **Opening.** The Notification Service Extension
   (`SheprdRemoteNotifications`) opens each alert. It shows the chat's
   title and text, groups the alert with the chat's other notifications,
   and adds the actions.
3. **Actions.**
   - **Questions:** up to four answers. "Always" answers ask for Face ID
     first.
   - **Finished turns:** Reply, whose text becomes the next prompt. Reply
     asks for Face ID or the passcode on a locked phone.
   - **Ready to Merge** in Settings > Notifications is off by default.
     Turn it on to hear when an open workspace pull request on a paired
     computer becomes ready. A tap opens the pull request. Each computer
     needs a version that supports these alerts and refreshes PR badges.
     The setting syncs when the phone reaches each computer.
   - **Where they run:** an action runs in the app without opening it,
     and signs in with the device key.
4. **Clears and badges.** An answer given elsewhere sends a background
   push that removes the chat's notifications. Badges show the questions
   waiting.

5. **Test push.** Settings > Notifications > Send Test Push from a computer
   asks it (`POST /api/apns/test`) for one sealed alert carrying a random
   id. The extension records the id in the App Group as it opens the alert
   (`PushTestReceipts`), and Settings shows "Arrived in N s", or where it
   stopped: the push relay off on the computer, no alert registration from
   this phone yet, what the push relay refused, or nothing within 30
   seconds. A tap on it only opens
   the app.
6. **Test push from this iPhone.** With the push relay on, Settings >
   Notifications > Send Test Push from This iPhone needs no computer online.
   The phone makes (or reuses) a push relay handle for its own alert token,
   separate from the ones it gives each computer, and posts a test alert to `POST /v1/push` on this build's push relay
   (`push-sandbox.sheprd.org` for Xcode builds, `push.sheprd.org`
   otherwise), shaped like a computer's test push: the same cover,
   `mutable-content`, and `sealed` field under the same seal.
   - Its thread is always `test` and its collapse id `test-ID`. A
     computer's carry the pairing's scope (`scope/test`), from the notify
     key the phone gave that computer, so two computers' pushes never
     group or replace each other. A self test has no computer and so no
     scope, and a fixed thread is all it needs. Once the extension opens an
     alert it sets the thread itself: a computer's test goes in that
     computer's thread, and a self test in `test`. The Swift tests compare
     the self test with the daemon's test push on everything except these
     two ids.
   - It is sealed to a key of the phone's own (`NotifyKey.own`), kept in
     its own keychain item and never given to a computer, and names
     `this-phone` as its computer, which is no fingerprint.
   - The extension tries the computers' keys first. Only an alert none of
     them opens is tried with the phone's own key, and it shows only if it
     is exactly a self test (`SelfTestPush.open`): a test id, no badge,
     permission, wizz, or clear. It records the id and shows the text with
     no computer, chat, or actions.
   - Settings then waits for the receipt as above. A push relay answer
     other than `delivered` says where it stopped: an expired credential or
     a refused handle (the next try attests again), a stale token (`gone`),
     `limited`, or `unavailable`.
   - With the push relay off, the row says the phone cannot push itself
     without it, as no computer can either.
   - A phone that never paired was never asked to show alerts, so it has
     no alert token: the test asks then, as pairing does, and waits up to
     10 seconds for iOS to hand the token over.
7. **Test Live Activity.** With the push relay on, Settings >
   Notifications > Live Activities > Start Test Activity starts a Live
   Activity on this phone the way a computer does, with no computer
   online. The phone makes a push relay handle for its push-to-start
   token (kind `push_to_start`) and posts a `liveactivity` start
   (`SelfTestActivity`) shaped like the daemon's relayed start: the cover
   alert ActivityKit requires, and `attributes` and `content-state` each
   one `sealed` field under `SealedChatActivity.info`.
   - Both are sealed to the phone's own key and name `this-phone` as the
     computer, with pane `test-ID`. The widget tries the computers' keys
     first; only content none of them opens is tried with the own key,
     and it shows only as a test (`SelfTestActivity.open`): no question or
     answer buttons. Its token goes to no computer and its link opens no
     chat. While the push relay is on, the own key is also kept in its own
     App Group file (`notify-own-key`), as the widget cannot read the
     keychain on a device.
   - Settings waits up to 30 seconds for ActivityKit to start an activity
     with that pane, then says "Started in N s". It runs for 20 seconds,
     so it can be seen on the Lock Screen and in the Dynamic Island, and
     ends showing that it worked. A test left running, such as when iOS
     gave the app no background time, ends when the next test starts.
   - It says where it stopped otherwise: Live Activities off for Sheprd,
     no push-to-start token from iOS yet, a push relay answer other than
     `delivered`, or no activity within 30 seconds, which is also what
     iOS's limit on push-started activities looks like.

A Live Activity in the question phase also offers up to three answers
(never the "always" ones) as buttons that answer from the lock screen.
Any computer can start an activity that names another computer's chat.
So a button answers only after the app reads that chat and finds the
same question still waiting, with the same answer offered.

The simulator delivers `simctl push` payloads but does not run the
extension. For the simulator loop:
- `-provisionalAlerts YES` grants quiet permission without the prompt.
- `-exportNotifyKey FINGERPRINT` writes that computer's alert key to the
  App Group, where a script can seal a payload to it.
- `-dumpNotifications YES` writes what was delivered, and opens each
  alert in the app as the extension would.

### Notification filtering

Each sealed alert carries the daemon's `event` id for the decision it
copies. The extension keeps the ids it showed (`SeenAlerts`, App Group) and
orders copies it handles at once (`AlertGate`), so a copy that arrives
again, from a retry, a failover, or a second sender, shows once:

- Without Apple's notification filtering entitlement, which is the case
  today, a copy is silent. While the first still shows, the copy takes its
  place: they share the APNs collapse id, which iOS uses as the
  notification's identifier. When the person already dismissed or opened
  the first, the copy is noted (`RetractedAlerts`) and taken back
  (`AlertSweep`): by the extension a moment after showing it, or at its
  next run, and by the app at launch, whenever it becomes active (any
  window), and on a background push. The list is a file in the App Group,
  changed only under `NSFileCoordinator`, so the app and the extension
  never overwrite each other. A sweep reads what is shown, checks, and
  removes while holding it, and the extension forgets a delivered copy's
  identifier under the same hold before showing another alert there, so a
  newer alert for the same chat, under the same identifier, is never taken
  back. A copy counts as replaced only once the extension marked it
  delivered: until then another event under its identifier proves nothing,
  as the copy may still land on top of it.
- With the entitlement, the copy is dropped. The account holder requests
  `com.apple.developer.usernotifications.filtering` for
  `so.pen.herdr.remote.notifications` at
  https://developer.apple.com/contact/request/notification-service . Once
  Apple grants it, add the entitlement to the extension in `project.yml`
  and set `SHEPRD_FILTERS_REPEATS` to `YES` there, in one change: a
  provisioning profile without it fails signing, and the flag without it
  would drop nothing.

## Around the system

- **Widgets:**
  - Needs You: small, medium (the chats as links), and the lock screen
    sizes. It is drawn from `summary.json` in the App Group, which the app
    rewrites as homes change.
  - The file is readable after the first unlock, so lock screen widgets
    draw. The full cache stays readable only while unlocked.
- **Controls:** Sheprd Chats and New Sheprd Workspace, for Control Center,
  the Lock Screen, and the Action button.
- **Siri and Shortcuts:**
  - What needs me, Ask a chat, Stop a chat, and Open the chats.
  - Asking and stopping need an unlocked phone.
  - Chats are `ChatEntity`s that Spotlight indexes. Tapping one opens the
    chat.
- **Share sheet:** "Sheprd" sends text, a link, or up to four pictures to
  a chat as a prompt. It signs in like the app does, because the paired
  computers' keychain item lives in the App Group's keychain group. An
  item from before moves there on first launch.
- **Face ID:**
  - Optional: Settings > Privacy locks the app and hides it in the app
    switcher.
  - "Always" answers ask either way.

## iPad and Apple Watch

- **iPad:**
  - The attention list sits beside the chat, with the workspace's terminal
    in an inspector (⌘⌥I).
  - A chat or terminal opens in its own window from its context menu.
  - Keyboard: ⌘N, ⌘⇧B, ⌘, and ⌘⌥↑ / ⌘⌥↓.
- **Apple Watch:**
  - Shows what needs you and what is running, and answers with a tap or a
    dictated reply.
  - It holds no keys. Every request goes to the phone over
    WatchConnectivity, and the phone checks it against the chats it last
    saw before sending it with its device key.
  - "Always" answers stay on the phone.
  - With the Face ID lock on, the phone refuses Watch requests, as it
    refuses Siri's.
  - For the simulator: `-sample YES` shows made-up chats, and
    `-openFirst YES` opens the first.

## What the daemon sends

Live Activity payloads follow `ChatActivityState` (`SheprdRemoteCore`) and
`crates/sheprd-remote-control/src/apns/payload.rs`; both sides test the
fixtures under `SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures`.

- **Start:** a turn starting sends `start` through the push-to-start token.
- **Update:** tool calls, plan steps, and questions send `update`. Questions
  go at priority 10, with an alert.
- **End:** the turn's end sends `end`, which stays on the lock screen for
  fifteen minutes. A cancelled turn leaves at once.
