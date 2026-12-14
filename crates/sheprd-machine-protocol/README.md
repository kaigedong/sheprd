# Sheprd guest agent protocol

This crate implements the host side of the v1 JSON protocol spoken by the
[macOS](../../macos/sheprd-machine-agent) and
[Linux](../../linux/sheprd-machine-agent) guest agents. All operations are
available on every build target. A guest may refuse an unsupported operation.

## Calling a guest

The host supplies a connected blocking stream with its own deadlines.
`exchange` writes a four-byte big-endian length and JSON, flushes, then reads
one reply with a 64 MiB limit. Use `exchange_with_auth` for a TCP listener
that requires a token. The host decides which endpoint to trust, handles
authentication policy and owns reconnects. A failed exchange may already
have executed the request.

```rust
use sheprd_machine_protocol::{Hello, Request, Result, exchange, parse};
use std::io::{Read, Write};

fn probe(stream: impl Read + Write) -> Result<Hello> {
    parse(&exchange(stream, &Request::Hello)?)
}
```

For a gateway that already handles framing, serialize `Request` directly
and pass the reply body to `parse` or its owned JSON value to `parse_value`.
Both check for a JSON object with `ok: true` before decoding the payload.
Apply an equivalent size limit at the gateway before buffering the body.
`parse_value::<Picture>` moves the base64 string out of the value.
`Picture::decode_png` checks the decoded header against the declared size.
`png_size` checks the signature, IHDR length and tag, and dimensions from
1 through 16,384. It does not verify the rest of the image or a checksum.

Use `Hello::effective_capabilities` for guests with explicit capabilities
or legacy macOS permission flags. `Hello::permissions` reports readiness
for input and screen capture. The other typed replies are `Exec`, `Done`,
`FrameReply` and `StreamReply`.

## Ownership and next steps

The crate has no dependency on other Sheprd crates or platform frameworks.
The control protocol re-exports the shared input and capability types.
Sheprd keeps its VM backends, native views, app lifetime, scheduling,
fallback cache, file writes and localized errors. Another supervisor can
own all of those decisions independently.

The JSON stream handshake ends at `StreamReply`. Binary frame headers,
rate limits and JPEG validation are shared with non-VM displays in
[`sheprd_chat_protocol::screen`](../sheprd-chat-protocol/src/screen.rs).
If another viewer needs that stream, extract the shared codec into a
lower-level module first and keep a single implementation for all displays.
A later headless host can share connection and retry policy separately from
the signed host executable and its hypervisor bindings.
