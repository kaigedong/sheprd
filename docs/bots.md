# Bots

A bot belongs to one computer. Create one in **Bots** on the desktop activity
bar, in the iOS Workspaces computer menu, or on a computer's detail page on
either phone. The desktop shows this computer's bots. To open that panel from
the CLI, use `sheprd ui panel bots`. The usual `--window` and `--json` options
apply. Sending, deleting, inviting and revoking stay in the interactive UI.

## Choose how to chat

- **Workspace agent** uses an installed agent and a folder on the computer.
  Save an agent ID and folder as defaults or choose them at launch. On the
  desktop, select a local workspace and pane with a known working folder.
  The launch checks the workspace and folder again after confirmation. After confirmation
  the name, instructions, skill text, memory and task become a normal chat's
  first prompt. This sends the private profile to that agent. Regular chat
  history, permissions, subagent Activity and provider charges apply. Reopen
  these chats in Home or the workspace. A new launch starts a new chat.
  If Android opens a chat whose first prompt was refused, review the unsent
  draft in the composer. If the pane is unavailable or has another draft,
  the task stays in the bot form.
- **Text conversations** use the Ollama model named in the profile. Leave
  this optional field blank for workspace-only use. Have the model installed
  and running on the chosen host before sending. The host calls the loopback
  chat endpoint at `127.0.0.1:11434` without proxy discovery, redirects,
  account credentials or tools. It never starts or downloads a model.
  Use a trusted local deployment. Sheprd cannot attest what a separately
  operated inference server does with the text. Check its data and billing
  policies before enabling sharing. The profile and last six completed
  exchanges go into each turn. Model output is plain text.

Skill instructions are text supplied by the owner. They give no additional
permissions. Workspace agent tool access follows its existing policy.
Local text chats cannot run commands, open files, call connectors, read
repository memory or start subagents. There is no bot scheduler or gateway.
Deleting a saved note changes future context. It cannot remove older messages
or copies already sent to an agent.

## Invite someone to a text-only bot

1. The recipient opens **Shared Bots** in iOS Settings or **Shared bots** in
   Android Settings → Computers. They send their public device key to the
   owner through a trusted channel. Compare the key directly with the person.
2. The owner selects a bot with a local model, opens **People & access**,
   supplies a label, the verified key and the exact instructions to share,
   then confirms. Leave secrets out. The grant fixes the name, model and
   shared instructions at creation. To change these for a recipient, revoke
   the old access and issue a new invitation.
3. Copy or share the invitation. It includes a direct HTTPS address, pinned
   CA fingerprint and grant ID. Use a LAN or private network where the phone
   can reach that address. The recipient should verify the invitation with
   the owner. The pilot has no relay-only recipient route. The invitation
   does not carry a private key, owner session or provider login.
4. The recipient pastes it, reviews the brief and expiry, accepts and starts
   a conversation. The phone remembers its last accepted invitation. Save
   other invitations separately to reopen them. Forgetting the invitation
   on the phone does not revoke the grant.

Every grant has separate chats. The owner UI shows the grant and remaining
requests, never its transcript. The host administrator and model operator
could read messages. The host stores private JSON under
`remote/bots-v1/data.json`, protected by the local OS account. It is not
end-to-end encrypted against the computer's owner. Ordinary owner chats
remain under their usual retention policies.

The pilot allows 16 profiles, 16 active grants, 8 conversations per scope,
24 recent exchanges per conversation, 4 KiB prompts and 8 KiB replies.
Requests reset at midnight UTC, with 4 per grant, 12 per private text profile
and 80 total per computer. An accepted request reserves a slot even if the
model fails. Each scope has one pending reply. The model request asks for
at most 768 output tokens and times out after 55 seconds. These are request
and inference limits, not a monetary guarantee. Workspace agent launches
are outside this allowance.

## Recovery and revocation

Keep the screen open to retain an unsent draft. On disconnect or an ambiguous
failure, refresh and check the conversation before sending again. There is
no background resend. A stale revision is refused. A pending reply can be
discarded from a refreshed view. This prevents the reply from being saved
but cannot force an external model to stop processing.

Revoking removes the grant and conversations on the host, including the
authority to finish a pending reply. Already delivered copies cannot be
recalled. An offline owner must reconnect and confirm the removal. The
recipient view checks access every 15 seconds while open and pauses if it
loses contact. Grants expire seven days after creation. Expired grants are
excluded on read and removed from disk on the next successful mutation.
A new grant always has a fresh ID. A lost device needs revocation.

## Host interface

The existing remote control HTTPS router serves all three POST paths.
Older hosts return 404. A paired owner's bearer session is required for
`/api/v2/bots`, supporting `list`, `read`, `create`, `edit`, `delete`, `invite`,
`revoke` and `chat`. UI actions carry the revision of the relevant scope.
The desktop uses the same locked store on a background worker.

The host limits outstanding challenges to 16 per IPv4 address or IPv6 /64
and 256 overall. Each source can request a burst of 32, regaining one per
second. A nonce can only be spent from the same IP address.
Recipients obtain a single-use nonce from `/api/v2/bots/challenge` and send
a signed envelope to `/api/v2/bots/recipient`. The P-256 key is dedicated to
bot access. The signature covers the domain, grant, nonce and exact UTF-8
inner JSON. The host verifies the current grant, the nonce within 60 seconds
and the signature. Only `read`, `check`, `accept`, `new`, `send`, `stop` and
`forget` are recognized in this scope. The host checks membership of every
chat in the authorized scope and rechecks the grant and lease on completion.
No fleet enrollment, session-sharing grants, guest prompts or ACP attach
commands are involved. See [guest prompts](chat-guests.md) and
[session sharing](session-sharing/implementation.md) for those distinct flows.
