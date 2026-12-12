# Shared-session gateway, draft v0

The owner listens through QUIC. The native peer dials through QUIC and the
browser peer dials through same-origin WSS. Both run the same hybrid tunnel
and v0 admission and read protocol. The Share dialog starts a route on explicit
owner confirmation and supplies observed source snapshots through a bounded watch.

## Ownership and lifecycle

`sharing::worker::Owner::open` starts one serial blocking worker owning the
persistent `Store`. Call it off the UI/async thread. Its command queue has 32
slots and rejects excess submissions; it does not create an unbounded queue of
waiting senders. Owner operations create shares, invite, revoke and stop them.

Each share receives a `watch::Receiver<Option<Snapshot>>`. It holds the latest
host-observed endpoint, cursor and `Arc<Transcript>`, not queued copies. `None`
or a closed watch means unavailable and ends admitted streams. The daemon's
chat adapter still needs to supply these snapshots atomically from its existing
attach worker. Guests cannot publish snapshots or select a source endpoint.

`Owner::access(share)` exposes only that share's internal admission, read and
live-grant queries. The gateway gets this handle, never `Owner` or the paired
phone router. The worker revalidates authorization on reads and checks idle
leases every 100 ms, subject to scheduling and filesystem latency. Revocation
signals leases before acknowledging the owner. A dropped/cancelled transport
releases its lease; failed, timed-out or cancelled reference-peer reads cannot
be retried on the partially consumed stream.

A `Route` has independent ephemeral P-256 listener keys, a random bootstrap seed,
and X25519/ML-KEM tunnel keys. It must not reuse a fleet or phone identity. The
host explicitly supplies a trusted relay connection and, for private relays, its
listen token. No invitation-controlled URL is fetched by the host. The token is
never put in a guest offer. Startup, key updates and admission have deadlines.
Stopping the route cancels its task set and tunnel pumps, including while a relay
control operation waits for an answer.

Route setup:

1. Create the host share and at least one application invitation through `Owner`.
2. Create an `Arc<Route>` and call `listen(connection, listen_token, access)`.
3. Run the returned `Serving` with a stop watch.
4. Await `route.offer(grant)` before constructing a user-facing invitation. It
   waits for that grant's bootstrap key to be acknowledged by the relay.
5. Stop the route when the owning share/service ends. The integration must enforce
   the plan's one route per active share and host/relay quotas; a `Route` alone is
   not a global listener orchestrator. Multi-relay reconnection/status is pending.

The gateway follows the worker's live grants. Each grant gets a distinct
bootstrap P-256 scalar derived by SHA-256 rejection sampling from the route's
random seed, the `sheprd-share-bootstrap/v0\0` domain, its 16 UUID bytes and a
big-endian u64 counter starting at zero. This uses the existing relay's scalar
construction pattern with a separate domain. It is a host implementation detail;
peers receive the resulting scalar and do not reproduce this derivation. Public
keys are compressed SEC1.
Revocation removes both its bootstrap key and its per-viewer keys. App-side
checks stop reads even when a relay delays key removal.

## Anonymous invitation links

The v0 writer uses `https://HOST[:PORT][/PREFIX]/share/#FRAGMENT`. The complete
URL fits in 8 KiB. The credential envelope stays in the fragment, which clients
separate before fetching the landing page ([RFC 3986 §3.5](https://www.rfc-editor.org/rfc/rfc3986#section-3.5)).
The fragment is unpadded base64url of a UTF-8 JSON object, broken by a `.` after
every 200 characters. Link detectors, including the one Messages uses on macOS
and iOS, end a link at a run of about 300 unbroken characters, which would cut
the identity off. Readers remove the dots, so links written without them still
open. Base64url has no `.`, so removal cannot change the encoded bytes. The host
adds dots only for a relay whose `/v1/info` says `invitations`, whose viewer
reads them; an older relay's viewer gets the fragment without dots.

| Field | Encoding |
| --- | --- |
| `version` | Integer 0 |
| `relay` | Canonical HTTPS relay base including any configured port and prefix, without the trailing slash |
| `share`, `grant` | Non-nil UUID strings |
| `expires_ms` | Unix epoch milliseconds, exclusive |
| `route` | Relay route ID, unpadded base64url |
| `identity` | Unpadded base64url of the host tunnel identity (X25519 followed by ML-KEM-768) |
| `bootstrap`, `capability` | Unpadded base64url of each independent 32-byte credential |

### Short links

A relay whose `/v1/info` says `invitations` holds the envelope for the host, so
the link is short enough for chat apps with message limits (Discord's 2,000
characters) and link detectors: `https://HOST/share/#SECRET`, where `SECRET` is
32 random bytes in unpadded base64url (43 characters).

- The host seals the envelope's JSON with `sheprd_tunnel::sealed`: HKDF-SHA-256
  of the secret gives a 16-byte id and a ChaCha20-Poly1305 key; the id is the
  associated data. A secret seals one envelope, so its zero nonce never repeats.
- On its share route's listen stream, the host sends the relay wire message
  `Invitation` (`0x22`): the id, a lifetime of at most 12 hours (the share's), and
  the sealed bytes (at most 4 KiB). The relay holds it only while that listener
  listens, at most 16 per listener and 16 MiB in all, and never under another
  listener's id.
- The browser guest derives the id from the fragment and fetches
  `GET /v1/invitation/{id}` from its own origin. Browsers never send the
  fragment, so the relay sees the id but never the secret; it cannot open the
  envelope, and an envelope it changes or swaps does not open.
- When the relay does not advertise `invitations`, or refuses or cannot hold
  the envelope, the host makes the long link above instead. A missing invitation
  tells the guest that the share ended or its host disconnected.

### Link-preview cards

An owner may pick a card in the share dialog: **Activity** (the first shared
prompt, a strip of the session's activity, and its totals) or **Transcript**
(the newest shared messages). None is the default. A card is public by design:
anyone with the link, and every site that previews it (X, Discord, Messages),
can see it, and those sites keep their copy after the share ends.

- The host draws the card (`sharing::card`, SVG rasterized by resvg with the
  system's fonts) from everything a guest of the share could see or page back
  to (`projection::shared`): the same filter and boundary, so tool text stays
  out unless shared, and a "From this point" share shows no earlier messages.
  The dialog shows the exact PNG before anything is shared. A host without
  fonts, or an older host, draws none.
- With a short link on a relay whose `/v1/info` says `cards`, the host sends the
  PNG (at most 384 KiB) as wire message `Card` (`0x23`) under a fresh random
  16-byte id, and the link becomes `https://HOST/share/{id}#SECRET`. The id says
  nothing about the secret.
- `GET /share/{id}` serves the viewer page with `summary_large_image` tags naming
  `https://HOST/v1/card/{id}` while the card is held; the viewer works from
  either path. `GET /v1/card/{id}` serves the PNG. Both follow the
  invitation's terms: only while the route listens, for at most 12 hours, 16 per
  listener and 64 MiB per relay. A relay reads a listener message larger than
  4 KiB only within 16 MiB shared by all listeners, so many listeners cannot
  make it buffer more.
- If the relay cannot hold the card, the link has none; `ShareSummary.card` says
  what the link shows, and the dialog tells the owner.

### Static session snapshots

An owner who wants a shared link to stay readable after their computer sleeps or
shuts down may choose **Snapshot** mode in the share dialog.

- The host builds a read-only `StaticSnapshot` (`sheprd_chat_protocol::sharing::snapshot`)
  through the same strict allowlist projection (`User`, `Agent`, and opt-in `Tool`
  text only; no thoughts, paths, diffs, images, terminal handles, or internal
  metadata), bounded to 1,024 entries and 1 MiB.
- The host seals the snapshot JSON with `sheprd_tunnel::sealed` using a fresh
  random 32-byte secret, derives the 16-byte snapshot id from that secret, and
  uploads the ciphertext (plus an optional PNG preview card) to the selected
  relay over QUIC (`0x03` `PublishStatic`) along with the SHA-256 hash of an
  independent 32-byte `delete_token`.
- The link uses the `#s.` fragment prefix (`https://HOST/share/[CARD_ID]#s.SECRET`).
  The browser viewer strips the fragment immediately, derives the snapshot id in
  WASM, fetches `GET /v1/snapshot/{id}` from its own origin, decrypts and
  validates the snapshot against the landing origin and expiry, and clears the
  DOM when the snapshot expires.
- The relay enforces `--max-static-share-duration` (default `1h` on public
  relays without a listen token, `24h` on private relays with a listen token,
  `off` to disable, ceiling `7d`), per-IP/block quotas, and a bounded in-memory
  store (`--max-static-share-bytes`, default 64 MiB), sweeping expired entries
  every 60 seconds and keeping nothing on disk.
- The host persists only non-secret metadata and `delete_token` in a `0600`
  `static-shares.json` file (never the link secret or transcript) so the owner
  can delete a snapshot early via QUIC (`0x04` `DeleteStatic`) even across
  daemon restarts.

`sharing::link::decode` takes a relay from the recipient's trusted configuration
and checks the landing URL and embedded relay against it before returning
credentials. Parsing performs no network access. An anonymous link is a bearer
credential. The host checks the grant and its stored expiry throughout access.
The outer fields carry no signature or independent claim of host ownership.
The bundled viewer removes the fragment with `history.replaceState` before
revealing the page. A GET fetches only generic static assets.

## Admission frames

Every application message is UTF-8 JSON preceded by a big-endian u32 byte length,
inside the existing hybrid session tunnel. An HTTP request, ACP command or paired
phone request on this connection is invalid. Unknown fields, invalid lengths,
versions, signatures and grant checks close it without transcript or private
error details. No pairing slot is used and relay-wide origin/limit policy is
unchanged.

A link carries two different credentials: one grant's relay bootstrap scalar and
its 32-byte application capability. A relay credential alone cannot read a chat.
The invite also pins the dedicated share's full tunnel identity and route.

A client creates fresh tunnel keys and a new per-viewer P-256 relay key:

1. Dial the bootstrap key and complete the existing Noise/ML-KEM session handshake
   against the pinned host identity and route. No transcript is available yet.
2. Send `{"version":0,"share":UUID,"grant":UUID,"capability":[32 bytes],
   "key":[33 bytes],"proof":[64 bytes]}`. UUIDs are strings in serde's UUID format.
   The proof is raw P-256 ECDSA `r || s` over this exact concatenation:

   ```text
   "sheprd-shared-session/join/v0\0" || share UUID bytes || grant UUID bytes || Noise handshake hash
   ```

3. The host checks the bootstrap key's grant, proof and application capability.
   It binds admission to the tunnel's authenticated initiator key, installs the
   new viewer relay key and waits for the relay acknowledgement. It replies only
   `{"type":"registered","version":0}`. The client closes the bootstrap tunnel.
4. Dial with the viewer relay key. Use the same client tunnel identity and a fresh
   handshake. Send `{"version":0,"proof":[64 bytes]}`, signing:

   ```text
   "sheprd-shared-session/resume/v0\0" || share UUID bytes || grant UUID bytes || new Noise handshake hash
   ```

5. The host verifies both possession of that relay key and the enrolled tunnel
   identity. The grant comes from the host's registration, not a recipient claim.
   The admission can be claimed once and expires after five seconds if unused.
   A valid claim receives `{"type":"ready","version":0,"pages":true}`. Hosts
   from before paging leave `pages` out.
6. Only then send `sheprd_chat_protocol::sharing::Read`, with version 0 and an
   optional public cursor. The reply is a filtered snapshot, changes, or unchanged.
   No caller-supplied session path, artifact path or owner operation is accepted.

The live view holds only the newest entries that fit one response: at most 256
entries and half of the 256 KiB response budget. A `Read` with `before`, a public
entry ID, and the guest's current cursor asks for older entries instead. The
reply is `{"type":"page","cursor":...,"entries":[...],"more":bool}`: up to the
same budget of entries before that ID, oldest first, through the same filter and
share boundary, with `more` saying whether older shared entries remain. Live
window IDs start at 2^32 and count up; paged entries get IDs counting down below
every ID already shared, so one ID space orders both. Entries that leave the live
window keep their IDs, so a guest can keep showing them and page on from the
oldest. A cursor that is not the host's current one gets the ordinary snapshot
or changes instead, and the guest asks again. An unknown ID closes the
connection. The browser viewer keeps at most 4,000 earlier entries.

The relay's incoming-key header is a routing hint, not authorization. Replaying
an enrollment/resume proof on another handshake fails. A different client tunnel
identity cannot use an enrolled relay key. On a later reconnect, enroll a new
viewer key; a stale projection cursor obtains a fresh filtered snapshot. There is
no automatic command replay or reusable admission token beyond the original
explicit grant capability and newly proved keys.

## Resource bounds

- Four concurrent admissions per route, including header/Noise/resume work, with
  one five-second deadline. At most 16 admitted viewers and 20 session tasks.
- At most eight incoming dials per second per route. The relay retains its own
  per-key, per-route, per-IP and bandwidth limits. Excess attempts are closed;
  clients must not retry in an unbounded loop.
- At most 16 bootstrap keys plus 16 viewer keys, below the relay's 64-key limit.
- Invitations: 4 KiB sealed each, 16 per listener and 16 MiB per relay, for at
  most 12 hours and only while their listener listens. Fetches count against the
  relay's per-address dial rate.
- Read and admission frames: 1 KiB. Encoded responses: 256 KiB. Allocate bodies
  only after checking lengths. One response in flight per viewer, no broadcasts
  queued behind slow readers; tunnel pipes additionally have their existing
  fixed 64 KiB per-direction buffers.
- Four responses per second per viewer, and an 8 MiB logical-response budget per
  second for the worker as a whole. Exceeding a budget ends that reader.
- Thirty-second complete-read timeout and five-second write timeout. Revocation
  interrupts either, so a peer cannot retain access by withholding a frame tail.

These are enforcement bounds, not release performance measurements. Already
transmitted bytes cannot be recalled. An independent security review, non-Chromium browser checks
and representative relay load testing remain release gates.

## Browser transport and deployment

The worker starts after Join. It compares the canonical HTTPS invitation base
(including prefix and port) to the origin and path serving the landing page.
Each WSS dial uses the relay's existing `Hello` and `socket::dial_signed`,
then carries u16-prefixed Noise messages over the WebSocket byte stream.
Inside the tunnel, the application uses the u32 framing above. A cursor is
scoped to one admitted viewer. Reconnection creates fresh keys and reads a
new filtered snapshot. At most three connection attempts run per Join.
The browser removes visible transcript content when the live connection ends.

The worker understands projected exited/failed status and local link expiry.
A v0 relay deliberately returns the same offline status for an absent route
and an unrecognized dial key. After a previously live session loses access,
the UI names both revocation and host disconnection as possible reasons.
A guest trusts the relay origin to deliver the viewer code. No transcript or
credential is written to browser storage. The renderer creates text and
formatting nodes only, including for links, raw HTML and image syntax. The
same holds for the rich elements of an agent's reply: an action button copies
its link instead of following it.

The relay binary embeds all seven static assets. After changing the Rust guest,
use the repository toolchain with the `wasm32-unknown-unknown` target and
the wasm-bindgen CLI version in Cargo.lock, then regenerate the two checked-in
generated assets with `scripts/build-share-viewer.sh`. The normal binary and
Docker image builds consume those assets directly.

Deploy the relay image built from this revision to a QUIC-enabled relay
behind HTTPS. Enable `RELAY_SHARE_VIEWER=on` in its environment. Set `RELAY_PUBLIC_HOST` to its public host, including any
non-default port and stripped path prefix. Forward both `/share/` and WSS
`/v1/dial/` at that base to the same relay. The supplied Caddy and Compose
configuration already forwards both paths. A WebSocket-only relay cannot
accept the current owner's QUIC listener. Check `/v1/info` for
`share_viewer: true`, `websocket: true` and a QUIC endpoint. Then fetch the
generic `/share/` page without an invitation. Replacing a running relay
disconnects active routes; create the screencast invitation after the update.
See the [signed image deployment instructions](../../deploy/relay/README.md#what-a-droplet-runs).
