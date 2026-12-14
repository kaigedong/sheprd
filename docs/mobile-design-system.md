# Mobile design system

The iOS app (`ios/`, SwiftUI and UIKit) and the Android app (`android/`,
Jetpack Compose) share one design system: the same tokens, the same
components under the same names, and a Design Catalog in each app that draws
every component in every state. Build a new mobile screen from these parts,
and on both platforms in the same change unless the person asks for one.

Each platform keeps its own chrome: iOS uses Liquid Glass, inset-grouped
lists, the tab bar and system sheets, while Android uses Material 3 with
Sheprd's brand scheme, the navigation bar or rail, and grouped cards. What is
shared is everything a person would recognize as Sheprd: status and tone
colors, agent and repository colors, row anatomy, cards, pills, toasts, and
the vocabulary of icons, motion, and haptics.

## Where it lives

| What | Where |
|---|---|
| Tokens, the one source | `design/mobile-tokens.json` |
| Generator and its tests | `scripts/mobile-tokens.py`, `scripts/test_mobile_tokens.py` |
| Generated tokens | `ios/SheprdRemote/Design/Tokens.swift`, `android/app/src/main/kotlin/org/sheprd/remote/ui/design/Tokens.kt` |
| Components | `ios/SheprdRemote/Design/`, `android/app/src/main/kotlin/org/sheprd/remote/ui/design/` |
| Catalog | `ios/SheprdRemote/Design/Catalog/`, `android/.../ui/design/catalog/` |
| Catalog screenshots | `just mobile-catalog-shots` |

Change a token in the JSON, run `just mobile-tokens`, and commit the JSON with
both generated files. `just check-mobile-tokens` (part of `just ci` and CI's
checks job) fails when they differ. Never edit a generated file by hand.

## Opening the catalog

- iOS: launch with `-catalog YES`, or `-catalog YES -catalogPage ID` for one
  page. Debug builds also list it in Settings.
- Android: start `MainActivity` with the extra `catalog=true`, and
  `catalogPage=ID` for one page. Debug builds also list it in Settings.

The catalog follows the font, text size, and appearance chosen in Settings,
and iOS's Differentiate Without Color or Android's Color Correction, so check
a component there under each of them. Its pages are Foundations, Status and
identity, Lists, Controls, Surfaces, Agent views, and four specimen screens (Home,
Settings, a chat with a needs-you card, a creation sheet) built only from
catalog parts with the demo data.

## Tokens

All values are points on iOS and dp on Android.

- **Status:** blocked (needs you) red, working amber, done teal, idle green,
  unknown gray. A status is never shown by color alone: it comes with the
  rail, a glyph, or the working orbit.
- **Fill, ink, and solid:** every status, tone, and repository color comes in
  three forms. The fill (`Tokens.Status`, `Tokens.Tone`, `repoTint`) draws
  rails, dots, glyphs, and pill backgrounds, at least 3:1 against every
  surface. The ink (`Tokens.StatusInk`, `Tokens.ToneInk`, `repoInk`) is the
  same hue for text, at least 4.5:1, also on its own 15% pill tint. The
  solid (`Tokens.StatusSolid`, `Tokens.ToneSolid`, `repoSolid`) is the fill
  under white text, as on a chosen filter or a `RepositoryAvatar` initial.
  Text in a status or tone color always uses the ink;
  `just check-mobile-tokens` fails when a color drops below these ratios.
- **Tone** (pull requests, checks, diffs): attention red, held orange,
  waiting gold, queued brown, ready green, merged purple, other gray, each
  paired with its glyph.
- **Agent tiles:** one brand color per agent; agents without one draw on a
  neutral fill. **Repository and tag tints:** eight colors picked by the sum
  of the name's Unicode scalars, so a name has the same color on both apps.
- **Surfaces and accent:** iOS keeps system backgrounds and the system tint.
  Android uses its brand scheme; wallpaper colors are an opt-in setting.
- **Spacing:** 2, 4, 6, 8, 12, 16, 20, 24. Screen margins and card padding
  are 16; a row's leading inset is 20, leaving room for the status rail.
- **Radius:** xs 8 (chips, keys), sm 12 (code, grouped lists), md 16 (cards,
  bubbles), lg 22 (the iOS composer, banners, needs-you card), xl 28 (the Android
  composer, empty states, sheets), and capsules for pills and toasts. A tile's radius is its size ×
  0.28.
- **Icons:** no glyph is smaller than 13, except the glyph inside a status
  badge (11). Use 16 next to caption text, 20 in rows and buttons, 24 in
  toolbars and navigation. A glyph on a tile is about 0.62 of the tile.
- **Touch targets:** at least 44 pt on iOS (`Tokens.Size.tapTargetIOS`) and
  48 dp on Android (`Tokens.Size.tapTargetAndroid`), each platform's own
  minimum, even when the visible control is smaller.
- **Motion:** durations in `motion` and curves in `easing`; see
  [Motion](#motion) for which interaction uses which.

## Motion

Motion shows where something came from and where it went. It is never
decoration. Both platform guides say the same: add motion only with a
purpose, keep frequent interactions brief, let people cancel motion, and
make it optional. Apple's guide is
[Motion](https://developer.apple.com/design/human-interface-guidelines/motion).
Material's is
[Motion](https://m3.material.io/styles/motion/overview), with
[predictive back](https://developer.android.com/design/ui/mobile/guides/patterns/predictive-back).

### Tokens

| Token | Value | Use |
|---|---|---|
| `motion.press` | 0.1 s | A control's pressed state |
| `motion.leave` | 0.15 s | Anything dismissed: a toast, menu, or card that goes away |
| `motion.push` | 0.22 s | Android push and pop (shared axis X) |
| `motion.quick` | 0.25 s | Chrome, toggles, section folds, list inserts, moves, and removals, status changes |
| `motion.fadeThrough` | 0.3 s | Android's switch between top-level tabs |
| `motion.arrive` | 0.35 s | Toasts and banners arriving: a spring with no bounce |
| `motion.orbitPeriod` | 0.9 s | One turn of the working orbit, on a shared clock |
| `easing.standard` | (0.2, 0, 0, 1) | Something that moves and stays on screen |
| `easing.enter` | (0.05, 0.7, 0.1, 1) | Something arriving (Material's emphasized decelerate) |
| `easing.exit` | (0.3, 0, 0.8, 0.15) | Something leaving for good (emphasized accelerate) |
| `easing.backProgress` | (0, 0, 0, 1) | Mapping a predictive back gesture's progress (standard decelerate) |

Leaving is faster than arriving. The curves are Material 3's own
(`androidx.compose.material3.tokens.MotionTokens`). iOS uses them through
`Animation.timingCurve(Tokens.Easing.enter, duration:)` wherever it does
not use a system transition. `arrive` is a spring: on iOS
`.spring(duration: Tokens.Motion.arrive)` (no bounce), on Android
`spring(dampingRatio = Spring.DampingRatioNoBouncy, stiffness = Spring.StiffnessMediumLow)`.

### Interactions

| Interaction | iOS | Android |
|---|---|---|
| Open a screen from a row (push) | The system push of `NavigationStack`, with an interactive edge swipe back. Never replace it. | Shared axis X over `motion.push`: the new screen enters from the end edge by about 30 dp while fading in with `easing.enter`; the old one moves about 30 dp toward the start while fading out with `easing.exit`. Back runs it in reverse. |
| Go back by gesture | The edge swipe follows the finger and can be cancelled. Never block it with a full-width horizontal gesture. | Predictive back (Android 14 and later): while the gesture runs, the leaving screen scales from 100% to 90% with 8 dp margins and the screen beneath scales from 110% to 100%. Progress maps through `easing.backProgress`; it fades through at 35%. Cancelling returns everything quickly. Use `PredictiveBackHandler` for in-app stacks, never a plain `BackHandler`, which turns the system animation off. |
| Switch tabs | Instant, as the system tab bar does. | Fade through over `motion.fadeThrough`, as the navigation bar does: the old tab fades out in its first third, the new one fades in after. No sliding. |
| Open a sheet, alert, or menu | System presentation. | System `ModalBottomSheet`, dialog, and menu motion, including their predictive back. |
| Fold or unfold a section | The chevron turns and rows insert over `motion.quick`. | The same: `animateContentSize`, or `AnimatedVisibility` with expand and shrink, over `motion.quick`. |
| Rows change: arrive, move, leave | Diffable data source with animated differences. | `Modifier.animateItem()` on every `LazyColumn` item with a stable key. Rows must never jump. |
| A status changes | The rail and glyph cross-fade over `motion.quick`; working starts the orbit. | The same. |
| Toast or banner | Arrives from the bottom edge with the `arrive` spring and leaves with a fade over `motion.leave`. | The same. |
| Needs-you card answered | The card collapses over `motion.quick` once the answer is acknowledged. A spinner or step shows within 50 ms before that. | The same. |
| Open or close the prompt panel | The ribbon unfolds over `motion.quick` with `easing.enter` and folds over `motion.leave` with `easing.exit`, the scrim fading with it. | The same, under the top bar. |
| Press a control | System button styles. | Material's ripple, plus the pressed state over `motion.press`. |
| Message effects (confetti, slam, …) | Their own timings, outside these tokens. | The same. |

### Reduce Motion

On iOS, `accessibilityReduceMotion` is the signal. On Android, an animator
duration scale of 0 or Remove animations is the signal; Compose's own
animations follow it, and custom loops must check it. Under Reduce Motion:

- Slides, scales, and the shared axis become cross-fades of the same
  duration, and the predictive back preview stays flat.
- Springs lose any bounce.
- The working orbit holds still and shows its static arc.
- Nothing animates into or out of a blur.
- Message effects play as their static end state.


## Type roles

Use a role, never a raw size, so text follows the user's font and text-size
settings.

| Role | iOS | Android |
|---|---|---|
| Screen title | largeTitle bold | headlineMedium |
| Section title | headline semibold | titleMedium |
| Row title (semibold when unread) | body | bodyLarge |
| Row preview | subheadline | bodyMedium |
| Meta (computer · workspace) | caption | labelSmall |
| Time and counts | footnote, monospaced digits | labelMedium, tabular numbers |
| Pill | caption semibold | labelSmall semibold |
| Code | the user's monospace font, 13 | `LocalCodeFontFamily`, 13 |

## Components

The same name on both platforms. A screen uses these and the tokens rather
than one-off styling. When none fits, do not invent one in place: show the
person a mockup of the new component and wait for their confirmation. Once
confirmed, add it on both platforms, to both catalogs, and to this table in
the same change.

| Component | Use |
|---|---|
| `AgentIcon` | An agent's tile, small 20, medium 28 (rows), large 40, with an optional `StatusBadge` for blocked, working, or done. |
| `UnreadDot` (iOS), `InlineUnreadDot` (Android) | In chat and terminal agent rows, the 8-point accent dot replaces the trailing chevron while unread. Center both in the same space so the title and preview keep their width. Keep the semibold title and spoken unread label. |
| `WorkingOrbit`, `StatusRail`, `WorkspaceMark` | Status: the turning arc, the 3.5 rail at a row's leading edge, the 10 mark beside a workspace. |
| `StatusLine`, `StatusGlyph` | A chat row’s status and clock are right-aligned in the caption footer below the preview. With multiple computers, truncate the workspace before the hostname. Keep the PR badge before the status. Move status to its own trailing line if needed. A 13 glyph leads the words for working and for how long, a question, a sign-in, a failure, work left running, finished, or idle. The rules and words are `ChatStatusLine` on iOS and `ChatRowStatus` on Android, kept in step. A row signed out or failed adds a secondary button, Sign in or Restart agent. `StatusRail` is dashed while only background work runs. |
| `Pill` | Tinted (tone at 15%), filled (selected filters), or neutral. Tapping a label on an agent filters Home by that name across agent and shared worktree labels. Tap the same label or the filter’s × to clear it. |
| `EditableLabelPill` | In Manage labels, tap the name to rename it or the × to remove it. Keep both actions accessible separately. Use the same case-insensitive tint as the row and the Add picker. |
| `UncommittedMark`, `RepositoryAvatar` | The gold pencil tile and a repository's white initial on its solid. |
| `SectionHeader` | Muted: fold chevron, optional status glyph, title, count. |
| `EdgeIndexStrip` | A long list's trailing edge, from 12 rows: a letter per section and a dot per row in its status color. A touch or drag jumps there; Android adds a bubble naming the section and row. |
| Settings rows | Navigation, toggle, choice (iOS trailing checkmark, Android leading radio), and info rows, with an icon tile. |
| Buttons | Prominent (one per view), secondary, quiet, destructive, and `IconCircleButton` (36). Labels are verbs. |
| `InboxSelectionBar` | Actions on selected Home chats with eligible counts. Snooze, Settle, Read and More on active chats, Wake or Reopen in deferred lists. |
| `DeviceCount` | Chat toolbar icon with the number of attached simulators and emulators. |
| `BrowserControlBar` | Names who controls the shared browser tab or managed virtual device, with Take control or Hand back and a disabled state during handover. |
| `AnswerCard` | The needs-you card: answers a question or permission in place. |
| `ReviewDestination` | GitHub account, repository, pull number and commit in a write confirmation. |
| `ReviewThreadLabel` | Hosted file and line with the open, resolved and outdated states. |
| `BannerCard` | Offers, notices, and tips: tinted card, icon tile, title, body, up to two actions. |
| `Toast` | A capsule above the navigation: state glyph or spinner, title, detail, at most one action. |
| `TabHeader`, `SearchPill` | Android: the one 48 row heading every tab. The pill (40) holds the search and, inside it, the list's sort, filter, or fold buttons; voice and the account follow. |
| `CompactSwitch` | Android: picks between a screen's lists (PRs, Issues) ahead of its filter chips, at their height (32). |
| `FloatingTabBar` | Android phones: the tabs as icons in a capsule over the list, and New Workspace as a round button under the thumb. iOS keeps the system tab bar, with `AskAccessory` above it. |
| `MorningBulb` | After four hours away, changed actionable workspace pull requests appear behind a bulb beside Ask on iPhone and in a recap row below Needs you on Android. The bulb wiggles once unless motion is reduced. Tapping opens the recap and clears the amber tint. |
| `AskAccessory` | iOS phones: the system bar above the tabs (`tabViewBottomAccessory`). Ask anything across it, led by the last agent's mark, and New Workspace at its end as a stack with a plus, as a bare + attaches things in the `Composer`; scrolling down minimizes the tabs and hides it, and it returns with them at the top of the list or on a tap on the minimized tab. Hidden in the Search tab. Android has no Ask yet and draws New Workspace in `FloatingTabBar`. |
| `MergeMethodPicker` | Show allowed GitHub merge methods with commit diagrams and explanations. Preselect the last successful method for this account and repository when allowed. Confirm with a separate button. |
| `ProjectItemLabel` | GitHub Projects on both phones. A wrapping title above repository, number and issue metadata or a draft explanation. The surrounding native list or card handles navigation. |
| `ChoiceChip` | iOS: a choice under a field, as its mark, its value, and a chevron, opening a menu. The quick question composer (`AskComposer`) sets the project, agent, and computer with them. |
| `AccountAvatar`, `AccountButton` | Phones: the person's GitHub picture (GitHub's mark while it loads, their initial when it fails or on GitHub Enterprise, a portrait with no GitHub) ending each tab's header or bar. Its dot is green when every computer is connected, gray while one connects, and orange when one needs a look (on iOS with an exclamation mark), and is spoken with the button. Opens the account sheet. |
| `QuickTile` | One tap on something done often, two to a row in the account sheet. A toggle fills while on; its value line always says where it stands. |
| `PromptTitle`, `PromptPanel` | The title of a chat named after its latest prompt: one line with a chevron that never grows or repeats the prompt while the chat scrolls. A tap opens a panel with the whole prompt, Go to prompt, the session line, and the favorite star; the scrim closes it, as does Back on Android. Android draws the title in the top bar, iOS in the ribbon under it (`PromptTitleRibbon`), whose panel unfolds from the ribbon. A chat with its own name keeps its title, and its latest prompt pins over the chat. |
| `EmptyState` | Plain, no card: symbol, title, one sentence, up to two actions. |
| `FileBreadcrumb` | Folder ancestors in a horizontal row, starting at the checkout root. |
| `SourceSelection` | Show the selected line range or enter a one-based first and optional last line. |
| `EditorKeys` | Native file editor accessory with Undo, Redo, Tab, cursor arrows and Hide. |
| `LibraryTile`, `LibraryCard`, `LibraryRow` | The Library: a kind with its count, a picture or page with its caption in grids and strips, and any item as a row with its chat, computer, and time. |
| `ChatComponentCard`, `ComponentFenceCard` | A view an agent wrote in Luau, in its chat message (iOS and Android names). A card frames itself in one of four looks: card, quiet, tiles, or instrument. Anything else gets a frame that says Component. **Show code** switches to its source; one that stopped says why, with **Run again**. Its elements are `design/components/kit.luau`'s, never an app's own screens'. |
| `DiagramFenceCard` | An agent's closed `mermaid` or DOT fence, drawn by the desktop's diagram crate through `sheprd-fleet-ffi`, in the light or dark palette. Keeps its proportions at the column's width, at most 480 tall; leads with a **Diagram** \| **Source** switch, and its source copies (iOS: **Copy** in the header; Android: the code block under **Source**); a tap opens it full screen to zoom. A fence still streaming, of a kind not drawn, or past the caps stays a code block. |
| `ReviewFilter` | **Hide test files** in a chat review. Keep the overall totals, show the visible totals when known and offer **Show all**, even if every listed file is hidden. Both catalogs show it under Controls. |
| `TurnCompletion` | The duration and end time under a response. Tap the row to see the full interval, token count and the turn’s steps when available. Both catalogs show examples under Controls. |
| `ReviewChangesCard` | A completed response opens Changes for its own chat. Show the file count and added and removed lines when the agent supplied a diff. Both catalogs show the card under Controls. |
| `NextStepPill` | The suggested next prompt. |
| `CardDesignPicker` | Usage → Share on X shows each design at its original aspect ratio. Cost and Tokens use two columns with a description per design. You uses three columns and describes the selected design below the grid. A checkmark and outline mark the selection, initially the last design shared. Replay animates once on selection unless motion is reduced and offers Copy Cover, Save Video and Share Video. The other designs offer Copy Image, Save Image and Share. |
| `ContextTray` | Draft context above the Composer. A count and Preview message lead up to two rows of removable references, with overflow in a menu. Tap an item to inspect its source or recover from a changed revision. See [Draft context](mobile-draft-context.md). |
| `MessageEditor` | Separate sheet for a saved or queued prompt. Edits text and photos without replacing the composer draft. |
| `QueuedRow` / `QueuedPromptRow` | Computer queue. Show Edit only with a current edit token. Keep Steer now or Send now on this row. |
| `QuestionFileRow` | One explicitly selected document for a supported custom answer, with upload status and Remove. |
| `OutboxRow` | A submitted message still on this phone, above the composer. Ordinal, preview, picture count, Edit and Remove. An in-flight or uncertain row locks editing. Only the host queue offers steering. See [mobile outbox](mobile-outbox.md). |
| `ComposerPalette` | The chat’s **+** sheet. Quick actions sit above Commands, Shortcuts and Skills. Search expands the sheet and filters the selected tab. The sheet and inline `/` results insert into the draft or open session settings. Context actions require a connected workspace. |
| `Composer` | The message field, one row until the draft needs more. Attach leads; one trailing button is the mic while empty, stop while dictating or while the agent answers, and send once there are words or pictures, which show as 56 thumbnails above the draft. It grows upward with the buttons on the last line. Android (`ComposerBar`, with its pictures in `ComposerPictures`): one flat pill with a hairline outline and no shadow, 56 tall, holding 40 buttons (`Tokens.Size.composerButton`) in 48 targets. iOS: one glass capsule holding attach at its start, the field, then mic and talk while empty, or send or stop, at its end as a solid disc (`ComposerCircleStyle`), each with a 44 pt target. Use it wherever someone writes to an agent; `FilledField` and `SearchField` are for forms and search. |

## Reviewing a response

A teal **Finished in** check means the agent completed its response.
It makes no claim about CI or outstanding work. Cancelled and limited
turns use amber, failures and refusals use red, and unknown outcomes
use gray. Each includes a symbol and a readable outcome.

Tap the duration to expand the date and time range and any token total.
**View steps** opens the tools for this response, including work before
a steering prompt. Omit unavailable details and hide the chevron if there
is nothing to show. When a writable response has changed files, show the
review card above the duration. Otherwise keep **Review changes** in the
expanded details of completed responses so Git comparisons remain reachable.

From a completed response in a writable chat, **Review changes** opens
that response. Use the response picker for earlier completed turns.
**Uncommitted** and **Branch** always read the current workspace. Opening
Changes from the workspace still shows its two Git comparisons without
choosing a chat automatically. The CI log action and GitHub review actions
stay separate.

**Latest turn** labels the evidence for that response. **Patch reported by
agent** comes from the provider's cumulative patch. Sheprd cannot verify
which edits came from unrelated merges. An explicitly empty patch means
**No changes in this turn**, even if earlier edits were later undone.
**Reported edits only** uses successful tool edits when the patch is absent,
including on older computers. Edits can repeat, excerpt numbers can restart
and shell changes may be missing. **Turn diff unavailable** means there
are no reviewable rows. Select a Git comparison explicitly to see live
changes. Branch includes uncommitted work.

**Hide test files** starts off and applies to this chat review across the
three scopes. It recognizes common test directories, file suffixes such
as `.test.ts`, `_spec.rb` and `Tests.swift`, and `test_` prefixes. Hidden
files keep their comments in the preview and batch. **Show all** resets
the filter. Files omitted by host limits remain unavailable.

**Quote** previews the selected lines with their path, source and range.
**Append to draft** adds only that quote after the existing text (256 KiB
total in UTF-8). It leaves pictures and saved comments alone and returns
to the chat without sending. The normal iOS draft sync can share those
words with other clients. Android keeps the draft in the app process.

Tap the first and last lines in either order, or drag a range handle.
Choose **Comment** and **Add comment**. The selection captures the visible
code, path, source and original or new line numbers. A range can cover
up to 100 lines in one hunk and 32 KiB of quoted code. The preview lets
you edit and remove comments from multiple files.

Use **Add image** in a comment for up to four pictures across the review.
The phones prepare bounded JPEGs locally, keep them through **Adjust**,
and show numbered thumbnails. Only **Send to this chat** starts uploading
these pictures. The existing chat upload endpoint returns attachment IDs
in the order the phone uploads them. The prompt references each image by
number in comment order. If an upload fails, keep the review for retry and
send no prompt. After a lost acknowledgement, check the chat before retrying.

**Send to this chat**
sends up to 32 comments in one prompt (128 KiB total) to the originating
chat session. Send or remove earlier messages in this chat’s
[phone outbox](mobile-outbox.md) first. The phone checks the outbox again
after uploading pictures and confirms that the computer still has the
original chat. The host checks the same session when dispatching the prompt.
Anyone with access to the chat can see the resulting message,
including guests in a shared chat. The composer keeps its text and pictures. Keep
comments on failure and clear them on acceptance. Pending reviews are
in memory and can be lost on closing the chat or restarting the app.

| Interaction | iOS | Android |
|---|---|---|
| Review changes | System sheet with pushed file detail | Full-screen dialog with Back through the file and preview |
| Select code | Immediate row highlight and endpoint handles | Immediate row highlight and endpoint handles |
| Quote to draft | Confirmation sheet with draft sync notice | Confirmation bottom sheet |
| Add image | System photo picker | Android photo picker |
| Comment and adjust | System sheet, Adjust returns to selection | Material bottom sheet, Adjust returns to selection |

## Rules for new screens

- Navigation has at most four tabs: Home, Workspaces, GitHub, and, in the
  wide split layouts, Settings. A phone shows the first three (Android in a
  `FloatingTabBar`, iOS in the system tab bar) and reaches Settings from the
  `AccountButton` each tab's header or bar ends with: its sheet opens half
  height on the quick section and scrolls up into every setting, and settings
  pages open inside it. An iPhone also has a Search tab, apart at the bottom
  right, in a button of its own (`Tab(role: .search)` with `.searchable` on
  the tab view, which sets it apart on iOS 26 and 27), instead of a search field
  on each tab; it is not one of the four. A full view opens as a pushed
  screen or a sheet, with the push of [Motion](#motion). The tabs are labeled
  the same on iPhone, iPad, and Android.
- A screen's state survives what the platform throws at it: rotation,
  appearance and font changes, and a trip to another screen and back keep
  the open screen, the scroll position, filters, and any typed draft.
- Every new interaction takes its row in the [Motion](#motion) table; a new
  kind of motion is added there, with its tokens, before it ships.
- A list under the `FloatingTabBar` adds `LocalTabChrome.current.bottomInset`
  to its bottom padding, so its last row scrolls clear of the bar.
- Sheets fit short choices to their content and open forms large.
  Destructive confirmations use the system alert, its button naming the act
  ("Forget studio").
- Every row action reachable by swipe or long press is also reachable on
  screen, such as in the opened chat's menu, and is offered to VoiceOver and
  TalkBack as an accessibility action. Gestures are shortcuts, never the
  only way.
- Feedback follows the [UI feedback rules](engineering-guide.md#ui-feedback):
  something visible within 50 ms, and a step with elapsed time for anything
  longer than a second, usually a `Toast`.
- Haptics go through each app's feedback helper, behind the haptics setting:
  tap, select, send, success, and stop.
- A visible change ships with catalog screenshots on both platforms in the
  pull request.

## Platform guidelines

The system follows Apple's
[Human Interface Guidelines](https://developer.apple.com/design/human-interface-guidelines)
on iOS and [Material 3](https://m3.material.io) with Android's
[accessibility guidance](https://developer.android.com/guide/topics/ui/accessibility/apps)
on Android. Where a token or rule above differs from a guide, it says so
here, with the reason. A new screen follows the guides wherever this page is
silent.

### Followed on both

- **Contrast:** text at least 4.5:1, and icons, rails, and other marks that
  carry meaning at least 3:1, in light and dark (WCAG AA, which both guides
  use); see fill, ink, and solid above.
- **Not by color alone:** status and tone always pair color with a shape or
  glyph, and keep it under Differentiate Without Color and Color Correction.
- **Text size:** every role follows Dynamic Type on iOS and font scale on
  Android, up to 200% and the accessibility sizes, wrapping rather than
  truncating where it can. Nothing goes below Apple's 11 pt or Android's
  12 sp for body text. Paddings never scale with the text setting.
- **Spoken names:** every control has a VoiceOver or TalkBack label naming
  its purpose ("Send", not "Send button"), unique within a list, and
  decorative images have none.
- **Motion:** with a purpose only, brief for frequent interactions, and
  cancellable; Reduce Motion and Remove animations stop repeating animations
  (the orbit holds still) and turn slides into fades. See [Motion](#motion).
- **Haptics:** only the system's own patterns, for their meaning, paired
  with something visible, and behind the haptics setting.
- **Buttons:** labels are verbs; a destructive action is never the default
  button, and its confirmation names the act next to Cancel.

### Platform-specific

| Topic | iOS | Android |
|---|---|---|
| Touch target | 44 pt | 48 dp |
| Icons | SF Symbols, weight matching the text beside them | Material Symbols Rounded, 24 dp standard |
| Lists | Inset grouped, disclosure chevron to drill in, checkmark for a choice | Grouped cards, radio for a choice |
| Sheets | System sheet, grabber, Cancel leading and Done trailing | Bottom sheet with a drag handle; full-screen dialog with a close icon for long forms |
| Wide windows | Sidebar at 600 pt | Navigation rail at 600 dp, never a bottom bar on large screens |
| Layout | Safe areas and the system layout margins; lay out by size class, never by device or orientation | Edge to edge, padded for system bars, cutouts, and the keyboard (`imePadding`); window size classes: compact below 600 dp, medium to 840, expanded from 840 |
| Back | The edge swipe, interactive and cancellable; never blocked by a full-width horizontal gesture | System Back always works and goes one level up, then to Home, before it leaves the app; predictive back previews it |
| Haptics | Selection while a value changes, light impact for a tap, success, warning, or error notifications for an outcome | `HapticFeedbackConstants` by meaning: `CONFIRM`, `REJECT`, `CLOCK_TICK`, `CONTEXT_CLICK`, `LONG_PRESS`, `TOGGLE_ON`, `TOGGLE_OFF` |
| Testing | VoiceOver, Voice Control, Full Keyboard Access, the largest accessibility text size, Increase Contrast | TalkBack, Switch Access, the largest font scale, the Accessibility Scanner |

### Deliberate differences

- **Sheprd's own colors** (the tokens) instead of the system palette on iOS
  and wallpaper colors on Android. Apple prefers system colors and Material
  offers dynamic color, but both allow a brand palette, and Sheprd needs the
  same status colors on every device and on the desktop. The contrast rules
  above take the place of the system colors' built-in guarantees. Wallpaper
  colors stay available on Android as an opt-in.
- **An Appearance setting in the app** (System, Light, Dark). Apple
  discourages app-specific appearance settings; Sheprd keeps it because
  people run it beside terminals whose theme they pick separately. System is
  the default.
- **A narrow `EdgeIndexStrip`.** Its touch area is 18 pt on iOS and 24 dp on
  Android, under both minimums, so it does not take taps from the rows beside
  it. It is a shortcut for scrolling, and VoiceOver and TalkBack skip it for
  the section headers.
- **Toasts on iOS.** Apple has no toast: it puts status in the interface,
  near what it describes, and avoids views that dismiss on a timer. Sheprd's
  `Toast` reports work in progress (connecting, creating) and stays until
  that work ends; anything that needs an action or reports a failure stays
  until it is acted on or dismissed, never on a timer. On Android it is the
  counterpart of Material's snackbar: one at a time, at most one action,
  above the navigation.
- **Our type scale on Android** is close to Material's but not equal (row
  titles 16.5 sp against bodyLarge's 16), kept from the shipping app so the
  two platforms read alike; every size still scales with the font setting.
- **Our radius scale** (8, 12, 16, 22, 28) is shared by both apps instead of
  Material's shape scale (4, 8, 12, 16, 28), so a card or pill has the same
  shape on both.

### Open questions

These differ from a guide and wait for a decision:

- iOS large titles: Apple recommends them; the app uses inline titles.
- iOS tab bar on pushed screens: Apple says keep it visible except under a
  modal; the app hides it.
- Android disclosure chevrons in Settings: Material says lists do not use
  them.
- A prominent red button: Apple says a destructive action is never the
  prominent one. "Allow once" on the needs-you card is prominent and red
  because the card is red, not because it is destructive.
