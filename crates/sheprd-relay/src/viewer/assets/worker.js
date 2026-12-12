import init, { Guest, invitationId, openStatic, richText, staticId } from "./guest.js";

const pause = ms => new Promise(resolve => setTimeout(resolve, ms));
const report = (state, extra) => postMessage(extra ? { state, ...extra } : { state });
const MAX_RESPONSE = 256 * 1024;
const MAX_STATIC = 1024 * 1024;

// TCP chunks arriving as WebSocket messages can split or combine Noise frames.
class Socket {
  constructor(url) {
    this.ws = new WebSocket(url);
    this.ws.binaryType = "arraybuffer";
    this.queue = [];
    this.size = 0;
    this.bytes = new Uint8Array();
    this.ws.onmessage = ({ data }) => {
      const size = typeof data === "string" ? data.length : data.byteLength;
      if (
        !size ||
        (typeof data === "string" && size > 8192) ||
        this.size + size > 2 * MAX_RESPONSE ||
        this.queue.length >= 256
      ) {
        this.close();
        return;
      }
      this.size += size;
      this.queue.push(data);
      this.wake?.();
    };
    this.ws.onclose = this.ws.onerror = () => this.close();
  }

  close() {
    this.closed = true;
    this.queue = [];
    this.ws.close();
    this.wake?.();
  }

  async next(deadline) {
    const remaining = deadline - performance.now();
    if (remaining <= 0) throw Error("timeout");
    if (!this.queue.length && !this.closed) {
      await new Promise(resolve => {
        const timer = setTimeout(resolve, remaining);
        this.wake = () => {
          clearTimeout(timer);
          resolve();
        };
      });
      this.wake = null;
    }
    if (this.closed || !this.queue.length) throw Error("offline");
    const chunk = this.queue.shift();
    this.size -= typeof chunk === "string" ? chunk.length : chunk.byteLength;
    return chunk;
  }

  async record(deadline) {
    while (true) {
      if (this.bytes.length >= 2) {
        const n = new DataView(this.bytes.buffer, this.bytes.byteOffset).getUint16(0);
        if (!n) throw Error("invalid");
        if (this.bytes.length >= n + 2) {
          const record = this.bytes.subarray(2, n + 2);
          this.bytes = this.bytes.subarray(n + 2);
          return record;
        }
      }
      const part = await this.next(deadline);
      if (!(part instanceof ArrayBuffer)) throw Error("invalid");
      const joined = new Uint8Array(this.bytes.length + part.byteLength);
      joined.set(this.bytes);
      joined.set(new Uint8Array(part), this.bytes.length);
      this.bytes = joined;
    }
  }

  async response(guest, deadline, limit) {
    // The u32 prefix itself may span encrypted records.
    const header = new Uint8Array(4);
    let position = 0;
    let body;
    while (!body || position < body.length) {
      let part = guest.open(await this.record(deadline));
      if (!body) {
        const take = Math.min(4 - position, part.length);
        header.set(part.subarray(0, take), position);
        position += take;
        if (position < 4) continue;
        const length = new DataView(header.buffer).getUint32(0);
        if (!length || length > limit) throw Error("invalid");
        body = new Uint8Array(length);
        part = part.subarray(take);
        position = 0;
      }
      body.set(part, position);
      position += part.length;
    }
    return body;
  }

  async admit(guest, enrollment) {
    const deadline = performance.now() + 5000;
    const challenge = await this.next(deadline);
    if (typeof challenge !== "string") throw Error("invalid");
    this.ws.send(guest.hello(challenge, enrollment));
    const status = JSON.parse(await this.next(deadline));
    if (status.t !== "status" || status.status !== "ok") {
      throw Error(status.status === "offline" ? "unavailable" : "offline");
    }
    this.ws.send(guest.begin());
    this.ws.send(guest.admit(await this.record(deadline), enrollment));
    const reply = JSON.parse(
      new TextDecoder().decode(await this.response(guest, deadline, 128))
    );
    if (reply.version !== 0) throw Error("version");
    if (reply.type !== (enrollment ? "registered" : "ready")) throw Error("invalid");
    // Hosts before paging leave `pages` out and refuse `before` requests.
    return reply.pages === true;
  }
}

// A short link's invitation, sealed under the secret in the fragment, is
// held by this relay; only its id is sent. Missing means the share ended.
async function fetchInvitation(landing, id) {
  const base = landing.slice(0, landing.length - "share/".length);
  const response = await fetch(`${base}v1/invitation/${id}`, {
    cache: "no-store",
    credentials: "omit",
    referrerPolicy: "no-referrer"
  });
  if (response.status === 404) throw Error("gone");
  if (!response.ok) throw Error("offline");
  const sealed = new Uint8Array(await response.arrayBuffer());
  if (!sealed.length || sealed.length > 8192) throw Error("invalid");
  return sealed;
}

// A static snapshot, sealed under the secret in the fragment, is held by this
// relay until it expires or is deleted; only its derived id is sent.
async function fetchStatic(landing, id) {
  const base = landing.slice(0, landing.length - "share/".length);
  const response = await fetch(`${base}v1/snapshot/${id}`, {
    cache: "no-store",
    credentials: "omit",
    referrerPolicy: "no-referrer"
  });
  if (response.status === 404) throw Error("gone");
  if (!response.ok) throw Error("offline");
  const sealed = new Uint8Array(await response.arrayBuffer());
  if (!sealed.length || sealed.length > MAX_STATIC) throw Error("invalid");
  return sealed;
}

// Agent replies carry how the page draws Sheprd's chat markup (effects,
// buttons, suggested next messages), read by the rules Sheprd's own chat
// uses. Reuse unchanged replies, retaining only the current transcript's
// texts. One-off history pages get their own temporary map.
function annotate(entries, previous) {
  const current = new Map();
  for (const entry of entries || []) {
    const kind = entry && entry.kind;
    if (!kind || kind.type !== "agent" || typeof kind.text !== "string") continue;
    let rich = current.get(kind.text);
    if (rich === undefined) rich = previous?.get(kind.text);
    if (rich === undefined) {
      try {
        rich = JSON.parse(richText(kind.text));
      } catch {
        rich = null;
      }
    }
    current.set(kind.text, rich);
    kind.rich = rich;
  }
  return current;
}

// The main thread acknowledges each transcript and asks for older pages.
let rendered = null;
let richRead;
let wantOlder = false;
function listen({ data }) {
  if (data === "rendered") rendered?.();
  else if (data === "older") wantOlder = true;
}

// Wait for the main thread before sending another transcript to a busy page.
function present(transcript, state, epoch) {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      rendered = null;
      reject(Error("timeout"));
    }, 5000);
    rendered = () => {
      clearTimeout(timer);
      rendered = null;
      resolve();
    };
    richRead = annotate(transcript?.entries, richRead);
    postMessage({ state, transcript, epoch, ts: Date.now() });
  });
}

self.onmessage = async ({ data: { landing, fragment } }) => {
  self.onmessage = listen;
  let previouslyLive = false;
  let failures = 0;
  let sealed;
  try {
    await init();
    const sid = staticId(fragment);
    if (sid) {
      while (failures < 3) {
        try {
          const blob = await fetchStatic(landing, sid);
          const snapshot = JSON.parse(openStatic(landing, fragment, blob));
          const expiry = Number(snapshot.expires_ms);
          if (Date.now() >= expiry) {
            report("expired");
            return;
          }
          postMessage({
            expiry,
            created: Number(snapshot.created_ms),
            staticSnapshot: true
          });
          await present(snapshot.transcript, "snapshot", "static");
          return;
        } catch (err) {
          if (err.message === "invalid" || err.message === "version") throw err;
          if (err.message === "gone" || ++failures >= 3) {
            report("snapshot_gone");
            return;
          }
          await pause(500 * failures);
        }
      }
      return;
    }
    const id = invitationId(fragment);
    while (failures < 3) {
      if (id && !sealed) {
        try {
          sealed = await fetchInvitation(landing, id);
        } catch (err) {
          if (err.message === "invalid") throw err;
          if (err.message === "gone" || ++failures >= 3) {
            report("offline");
            return;
          }
          report("reconnecting");
          await pause(500 * failures);
          continue;
        }
      }
      const guest = new Guest(landing, fragment, sealed);
      const expiry = Number(guest.expiry());
      let socket;
      try {
        if (Date.now() >= expiry) {
          report("expired");
          return;
        }
        postMessage({ expiry });
        if (failures > 0) {
          report("reconnecting");
          await pause(500 * failures);
        }
        let pages = false;
        for (const enrollment of [true, false]) {
          socket = new Socket(guest.url());
          pages = await socket.admit(guest, enrollment);
          if (enrollment) socket.close();
        }
        // A new connection numbers entries afresh; a pending request is moot.
        wantOlder = false;
        postMessage({ pages });
        let activeState = "idle";
        let pageTries = 0;
        while (Date.now() < expiry) {
          const older = pages && wantOlder ? guest.older() : undefined;
          if (pages && wantOlder && !older) {
            // Nothing shown yet to page back from.
            wantOlder = false;
            postMessage({ page: { entries: [], more: false } });
          }
          socket.ws.send(older || guest.read());
          const update = guest.update(
            await socket.response(guest, performance.now() + 5000, MAX_RESPONSE)
          );
          failures = 0;
          const page = guest.take_page();
          if (page) {
            wantOlder = false;
            pageTries = 0;
            const shown = JSON.parse(page);
            annotate(shown.entries);
            postMessage({ page: shown, epoch: guest.epoch() });
          } else if (older && ++pageTries >= 3) {
            // The view kept changing under the request; let the reader retry.
            wantOlder = false;
            pageTries = 0;
            postMessage({ page: null });
          }
          if (update) {
            const transcript = JSON.parse(update);
            activeState = transcript.status?.state || "idle";
            previouslyLive = true;
            const viewState =
              activeState === "exited" || activeState === "failed" ? "ended" : "live";
            await present(transcript, viewState, guest.epoch());
          } else if (previouslyLive && !page) {
            postMessage({ heartbeat: Date.now() });
          }
          // Keep polling even after the agent exits so revocation and expiry
          // still purge ended messages promptly. Stay above the host's 250ms gate.
          const cadence =
            activeState === "working" || activeState === "starting"
              ? 300
              : activeState === "exited" || activeState === "failed"
                ? 1000
                : 500;
          await pause(cadence);
        }
        report("expired");
        return;
      } catch (err) {
        if (err.message === "invalid" || err.message === "version") throw err;
        failures += 1;
        if (failures >= 3) {
          report(previouslyLive && err.message === "unavailable" ? "withdrawn" : "offline");
        } else {
          report("reconnecting");
        }
      } finally {
        socket?.close();
        guest.free();
      }
    }
  } catch (err) {
    report(err.message === "version" ? "version" : "invalid");
  }
};
