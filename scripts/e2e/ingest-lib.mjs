// A fake device's half of the "ingest" scenario (plan 2026-11-28-remote-ingest Task 10), written
// apart from the server's own code like `device-lib.mjs`: a generated WAV, its BLAKE3
// (`scripts/blake3.mjs`, the specification's reference algorithm), and the chunk route's client
// (`PUT|HEAD /ingest/<sessionId>` over one kept-alive, pinned TLS connection).
import { randomBytes } from "node:crypto";
import { Agent, request } from "node:https";
import { blake3 } from "../blake3.mjs";
import { newDeviceKey, pinnedSocket, redeem } from "./device-lib.mjs";
import { consoleRpc } from "./lib.mjs";

export const MIB = 1 << 20;

/** A PCM WAV header (48 kHz, stereo, 16-bit) for a file of `size` bytes. */
function wavHeader(size) {
  const h = Buffer.alloc(44);
  h.write("RIFF", 0, "ascii");
  h.writeUInt32LE(size - 8, 4);
  h.write("WAVEfmt ", 8, "ascii");
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20);
  h.writeUInt16LE(2, 22);
  h.writeUInt32LE(48_000, 24);
  h.writeUInt32LE(48_000 * 4, 28);
  h.writeUInt16LE(4, 32);
  h.writeUInt16LE(16, 34);
  h.write("data", 36, "ascii");
  h.writeUInt32LE(size - 44, 40);
  return h;
}

/** A WAV of `size` bytes of noise: a file the server's type sniff and probe read as media. */
export function wavBytes(size) {
  return Buffer.concat([wavHeader(size), randomBytes(size - 44)]);
}

/** `blake3:<64 hex>` of `bytes`: the form the protocol's hashes take. */
export const hashOf = (bytes) => `blake3:${blake3(bytes)}`;

/**
 * Awaits `check()` until it answers a truthy value, polling every `intervalMs`, and fails when
 * `timeoutMs` pass (the scenario's own bound; the runner's deadline sits above it).
 */
export async function pollUntil(what, check, timeoutMs, intervalMs = 100) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    const value = await check();
    if (value) return value;
    if (Date.now() > deadline) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, intervalMs));
  }
}

/** A call's value on a device's WebSocket (`RemoteDevice.ws()`); a failure throws with its exit. */
export async function rpc(ws, tag, payload) {
  const exit = await ws.exit(tag, payload);
  if (exit._tag !== "Success") throw new Error(`${tag} failed: ${JSON.stringify(exit)}`);
  return exit.value;
}

/**
 * Pairs a new device with the server whose remote listener is at `port` (pinned to `pin`): the
 * console's offer, the device's redeem, the console's approval. Answers `{ key, deviceId }`.
 */
export async function pairInProcess(server, port, pin, name) {
  const offer = await consoleRpc(server, "auth.pair.offer", { label: name });
  const key = await newDeviceKey();
  const redeemed = await redeem(port, pin, offer.link, name, key);
  if (redeemed.status !== 200) throw new Error(`redeem: ${redeemed.status} ${JSON.stringify(redeemed.body)}`);
  const approved = await consoleRpc(server, "auth.pair.approve", { pendingId: redeemed.body.pendingId });
  return { key, deviceId: approved.device.id };
}

/**
 * The chunk route's client: one kept-alive TLS connection to `port`, its peer pinned to `pin`
 * before a byte (the token among them) is written to it. Answers are `{ status, headers }`.
 */
export class IngestClient {
  constructor(port, pin) {
    this.port = port;
    this.agent = new Agent({ keepAlive: true, maxSockets: 1 });
    // The pin is checked on the connected socket; the agent writes nothing before it is handed over.
    this.agent.createConnection = (_options, done) => {
      pinnedSocket(port, pin).then(({ socket }) => done(null, socket), done);
    };
  }

  #headers(session, token, extra) {
    return { host: `127.0.0.1:${this.port}`, "ingest-token": token, ...extra };
  }

  /**
   * `PUT /ingest/<session>` of `body` at `offset` with its hash. With `cutAfter` (bytes) the
   * request sends only that much of the body, in `piece`-byte writes, calls `onCut` once they are
   * flushed and then destroys the connection: a device losing its network mid-chunk.
   */
  put(session, token, offset, body, hash, { cutAfter, piece = 1 * MIB, onCut } = {}) {
    return new Promise((resolve, reject) => {
      const req = request(
        {
          agent: this.agent,
          host: "127.0.0.1",
          port: this.port,
          method: "PUT",
          path: `/ingest/${session}`,
          headers: this.#headers(session, token, { "content-type": "application/octet-stream", "content-length": String(body.length), "ingest-offset": String(offset), "ingest-chunk-hash": hash }),
        },
        (res) => {
          res.resume();
          res.on("end", () => resolve({ status: res.statusCode ?? 0, headers: res.headers }));
        },
      );
      req.on("error", reject);
      if (cutAfter === undefined) return void req.end(body);
      const send = async () => {
        for (let at = 0; at < cutAfter; at += piece) {
          const part = body.subarray(at, Math.min(at + piece, cutAfter));
          await new Promise((done) => req.write(part, done));
        }
        await onCut?.();
        req.destroy();
        resolve({ status: 0, headers: {} });
      };
      send().catch(reject);
    });
  }

  /** `HEAD /ingest/<session>`: the offset the server holds. */
  head(session, token) {
    return new Promise((resolve, reject) => {
      const req = request({ agent: this.agent, host: "127.0.0.1", port: this.port, method: "HEAD", path: `/ingest/${session}`, headers: this.#headers(session, token, {}) }, (res) => {
        res.resume();
        res.on("end", () => resolve({ status: res.statusCode ?? 0, headers: res.headers }));
      });
      req.on("error", reject);
      req.end();
    });
  }

  close() {
    this.agent.destroy();
  }
}
