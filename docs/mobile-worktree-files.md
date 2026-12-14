# Workspace Files on a phone

Open **Workspaces → workspace → Files** on iOS or Android. The entry appears next to Changes when a paired macOS or Linux computer resolves that workspace to a supported local Git branch. The phone can reach the computer over its normal direct or relay connection. Older computers, demo sessions, detached heads and unsupported platforms keep their existing navigation. This feature doesn't forward filesystem requests through a terminal.

Files reads the current checkout. Library continues to show chat attachments. Nothing in Files publishes a link or stages a change.

## Find, discuss and edit

- Tap a folder and use the breadcrumbs to go up. Search covers the whole checkout. Choose Name for a fragment of a relative path or Content for a literal, case-insensitive search. The visibility menu controls hidden and Git-ignored files separately. Both start off. Folders are derived from eligible paths, so empty folders are omitted.
- Tap an MP4, M4V, MOV or WebM file to download and play it inside Sheprd. The video must be at most 512 MiB and use a codec the device supports. The paired computer needs a version that supports video downloads.
- Tap an added or context line in a workspace diff and choose **Open line … in Files**. If its text no longer matches, pick a fresh range. Removed lines remain in the diff. Pull request patches retain their existing behavior.
- Tap the first and last source lines, or use **Select lines** to enter numbers. **Ask agent** previews the excerpt and lets you choose a chat in this workspace or start a new agent. Sending checks the revision again. Only the question, branch, path, inclusive line numbers and quoted excerpt go into the prompt. Check excerpts for secrets. Matching filenames alone cannot detect all sensitive data.
- **Edit** opens a native text buffer with Undo, Redo, Tab, cursor movement and keyboard dismissal. Use Save or the hardware keyboard save shortcut. A successful save leaves the change in the worktree. Reopen Changes to inspect it.
- A changed original offers comparison with the saved base and the current computer copy. **Reapply manually** starts from the latest version. Use **View previous draft** to copy the edits you want to keep before saving. There is no automatic merge. Save a separate copy under a new name in the same folder to preserve both versions. A deleted file is never automatically recreated.
- While editing, the phone periodically encrypts dirty drafts in private storage excluded from backups. They belong to that computer, workspace and checkout. Reopen Files on that checkout to resume a draft even when the original is gone. There is room for 12 drafts and 8 MiB of encoded draft data per checkout. Keep the editor open on storage failure. Very recent keystrokes can be lost on abrupt termination. Successful saves, confirmed discards and forgetting the computer remove local recovery data. Keep a separate copy before switching or removing the checkout.
- Disconnection stops remote operations. There is no background upload or automatic retry. If an acknowledgement is lost, check the host file or chat before retrying. Offline browsing of a previously closed checkout isn't supported.

## Paired host contract

The additive JSON endpoint is `POST /api/v2/workspaces/{workspace}/files`. The existing paired-device bearer is required. Queries and source stay out of URLs. The host rejects demo requests and resolves the listed workspace on its own computer. Requests carry an action and branch. A probe returns an opaque checkout identity. All later actions carry that identity. It binds the workspace ID, branch, checkout root and filesystem identity. The host rechecks the listed workspace, daemon boot and branch during the request.

| Action | Additional input | Response |
| --- | --- | --- |
| `probe` | None | `checkout` |
| `list`, `name`, `content` | `path`, `query`, `hidden`, `ignored`, `offset` | `entries` with relative paths, directory flag and optional line and snippet, plus `more` and `partial` |
| `read` | `path` | `document` with normalized editor text, revision, editable flag, CRLF and BOM flags |
| `video` | `path` | On success, an `application/octet-stream` attachment from the checked file descriptor, up to 512 MiB. Errors use the normal JSON reply. |
| `save` | `path`, `revision`, `text`, `crlf`, `bom` | Updated document |
| `copy` | Source path, new leaf `destination`, draft text and format flags | New document, exclusive creation |

Authenticated application failures use the response's `error` field. Possible codes are `moved`, `deleted`, `conflict`, `denied`, `large`, `binary`, `readonly`, `exists`, `busy` and `io`. Unknown endpoints on older hosts do not enable the feature.

The host enumerates Git's tracked and untracked paths. It resolves each component relative to an open directory without following symlinks. It refuses traversal, cross-device paths, nested checkouts, nonregular files, multiple hard links, Git metadata, credential directories, environment files and common key filenames. Enabling ignored or hidden files doesn't lift these restrictions.

Lists return up to 100 rows per page. Git enumeration is capped at 8 MiB. Processing is limited to 100,000 candidates and a two-second scan budget after enumeration. Content search reads up to 16 MiB of candidates, returning at most 50 matches and 160-character snippets. Text preview uses one bounded response up to 1 MiB of source. A prompt excerpt may contain up to 100 lines and 8 KiB. The host limits concurrent reads to four and serializes writes.

Editing requires complete UTF-8 text up to 256 KiB, uniform LF or CRLF, owner write permission and replaceable metadata. The host restores the original BOM and line ending convention, preserves the final newline as edited and retains permission bits. It compares the original identity, mode and byte digest before replacing, stages in the same directory, uses a filesystem exchange and verifies the displaced version. On a conflict it attempts to restore the displaced version while the staged inode is still in place. An interrupted exchange or a second concurrent writer may leave a hidden `.sheprd-file-…` recovery file on the computer. Check the checkout before cleaning up such a file. External tools do not participate in the daemon's write lock.

## Verification

Host coverage lives in `native/files/tests.rs` and `web/tests/worktree_files.rs` in the remote-control crate. The mobile tests are named `WorktreeFilesTests` on both platforms. For native QA use a disposable Git checkout with a linked worktree, hidden and ignored paths, a UTF-8 BOM file, a symlink and an alternate writer. Verify restore after interruption, stale and deleted saves, the header identity, keyboard access and both chat destinations. Check compact and wide layouts, large text, VoiceOver and TalkBack. The new component samples are in Controls in both design catalogs.
