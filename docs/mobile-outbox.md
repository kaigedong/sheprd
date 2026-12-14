# Sending from a phone without a connection

The conversation stays readable while the phone reconnects. After 1.5 seconds,
**Reconnecting** appears above the message field. **Retry** asks the phone to
try that computer again now. It does not resend a message or restart the agent.

In a writable chat with a known session, use Send as usual. **On this phone**
holds messages in order for this pairing and pane. Open the group to edit or
remove one without disturbing the current draft. A picture belongs to its
message. If copying or storing a picture fails, the draft stays put. The
computer's own queued messages continue to offer **Steer now**, or **Send
now** for a held message.

If the same chat stays open in the foreground through a brief interruption,
one new typed text prompt can resume automatically. A five-second countdown
offers **Hold**. The interruption must still be under 30 seconds at dispatch.
The chat must be idle, unchanged, with no pending questions, sign-in, queued
turns or auto-accept. The session checks the exact cursor again. Pictures,
batches, edits, retries and restored messages require review. This applies to
new user prompts only. The app does not interpret natural language as a
safety policy. Use Hold or Remove for an instruction you no longer want run.

For review, inspect the computer, agent and model, then send the waiting
batch. A changed epoch (chat restart or replacement) cannot be overridden.
A new model, agent or auto-accept setting is shown before sending. Resolve
sign-in or permission requests in the live chat. The outbox never stores
answers, settings changes, terminal input, slash commands or action buttons.

Check the computer's detail screen for local copies if the original chat
is unavailable. Forgetting a computer or receiving revocation removes its
messages. Re-pairing does not retarget the old copies.

## Editing a message

- **On this phone** → **Edit** opens a private copy. Change the text, add,
  replace or remove photos, then save. Cancel keeps the original. Saving
  replaces the encrypted record in its slot with a fresh delivery ID and
  requires review. The composer keeps its own text and attachments.
- During photo upload, **Stop send** lets the current transfer finish but
  stops the prompt and remaining batch before dispatch. The message stays
  on the phone. After dispatch, check delivery before acting on that copy.
- **Queued** and **Held** belong to the computer. On supported rows, **Edit**
  updates the text and photos in place. Remove an existing photo and add
  another to replace it. Saving keeps the order and held state. The original
  can start while you edit. A conflict or lost reply lets you keep the
  unsent edit for review in this chat until you leave. Check the queue before
  trying again. Editing never starts, steers or duplicates the prompt.
- Older sessions, guest messages and prompts already sent for steering
  have no edit control. Steering is still a separate action on a queued row.

## Attaching a file to a custom answer

On a supported question, **Attach file** opens the system document picker.
Choosing one nonempty file up to 16 MiB immediately uploads it to the
paired computer. Wait for **Ready on computer**, optionally type your own
answer and explicitly send. Choosing a fixed option clears the file.
A failed upload blocks sending that answer until you retry, replace or
remove the file. After an unconfirmed send, check the chat.

The agent gets the file's path on the computer with the custom answer.
The phone keeps no outbox entry for it. These files use the computer's
existing private upload directory, separate from worktree Files, the
attachment Library and terminal input. Removing a selection does not
erase bytes already transferred. The shared upload pool holds at most
64 items. Handles expire after a day, on eviction or on daemon restart.
Reattach an expired file. Question answers, approvals, authentication
and secrets never participate in offline delivery or automatic replay.

## Recovery

- Manual sends and retries can restart a restartable agent or wait while
  it starts. Automatic resume still requires the original idle session.
- On iOS, the encrypted outbox holds messages and photos for all paired
  computers in one file. If it cannot be read, unlock your phone and use
  **Retry reading** in chat or on the computer page. Temporary file and
  Keychain access errors only offer retry. **Discard…** requires confirmation
  and rechecks the same unreadable file. It removes all local outbox copies
  across computers. Check your chats first because delivery may be unknown
  and discarding cannot cancel messages already received.
- On Android, a damaged record stays on this phone while readable messages
  remain available. Automatic delivery pauses because the unreadable record
  could belong to any chat. Use **Retry reading** after unlocking the phone.
  Check your chats before using **Discard…**. The phone rechecks the
  selected records and removes only those it still cannot read. Removing
  a local copy cannot cancel a message that reached the computer.
- A refusal permits Retry. A lost reply leaves the head locked. **Check
  delivery** reads the receipt without dispatching. Later messages wait.
- If the outcome stays unknown, compare the chat before forgetting the
  local copy or preparing another copy. The original might still run.
- New dispatches stop while backgrounded. On restart saved items require
  review. An interrupted write remains uncertain, including across a crash.
- Outbox storage is private to this installation, encrypted with AES-GCM
  using a Keychain or Android Keystore key, outside backup and shared draft
  storage. Text already shared by the online composer may be visible on
  another client. Outbox edits are never shared as drafts.
- Limits are 10 messages per chat, 50 total, 256 KiB of UTF-8 per message,
  four pictures up to 3,500,000 bytes each and 32 MiB of payload in total.
  After 24 hours messages are marked stale. After seven days they are
  excluded and cleared on the next outbox load or mutation.

## Protocol

A transcript advertising `prompt_delivery_v1` accepts guarded prompts.
Older computers and unsupported sessions retain normal live commands.
Offline messages never fall back to an unguarded command.

Authenticated `POST /api/chat/{pane}/deliveries/{id}` takes a client UUID,
a `target` (epoch, agent, model, auto_accept and optional seq), an optional
`draft_editor` and an ordinary `prompt` command including opaque uploaded
picture IDs. `GET` at the same path queries the receipt. The daemon reserves
the UUID under the authenticated pairing and pane before forwarding.
The body digest and one ACP command ID are bound to that reservation.
The session checks the target at command processing time. Only a matching
draft editor and exact text allow a shared draft to be cleared on acceptance.

The result is `accepted` with the command ID, `rejected` with a reason,
`gone`, `unsupported`, `full`, `conflict` or `unknown`. Acceptance means
the chat took the prompt, including into its queue. It does not guarantee
completion. A changed payload under a reserved UUID conflicts. A confirmed
refusal or an explicit replacement starts a new attempt. An interrupted
reservation stays unknown. The daemon retains up to 4,096 receipts for eight
days and refuses new reservations at capacity. The receipt file contains
digests, IDs, times and outcomes, never prompt text or picture data.

### Live commands

Both actions use authenticated POST to `/api/chat/{pane}/command`.
Neither goes through the delivery ledger.

- `edit_queued` takes the queued `id`, its advertised UUID `edit_token`,
  `text`, strictly increasing original attachment indices in `keep`
  (zero-based), and new photo upload IDs in `attachments[].path`. The
  session checks the current row, token, limits and files together before
  publishing the replacement with a new token. A stale edit is rejected.
- Only a question carrying a session-issued UUID `file_token` accepts a file.
  The built-in Claude bridge opts in with `herdr.questionFiles`. Other
  adapters must explicitly opt in and support a file path in a custom
  answer. T3 retains its existing text and choice controls. POST file bytes
  to `/api/chat/{pane}/questions/{permission}/{file_token}/file?name=…`.
  Pass the returned opaque ID in `attachment.path` with `answer_with_file`,
  `permission`, `file_token` and `text`. The upload is scoped to that
  pairing, pane and question. Raw device paths are rejected.
