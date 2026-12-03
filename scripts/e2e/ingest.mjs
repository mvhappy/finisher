// The "ingest" scenario (plan 2026-11-28-remote-ingest Task 10): a fake device, paired in process
// over the remote listener on loopback, uploads a generated 40 MiB WAV into a project's
// `sources/` and imports it by its server-side location.
//   1. the device pairs, works out the file's BLAKE3 and begins an upload (`ingest.begin`);
//   2. it sends the first 16 MiB chunk over the chunk route, then half of the second and is cut
//      off mid-chunk (the connection destroyed; the server drops the partial chunk);
//   3. the server restarts: the old token is gone (404), `ingest.resume` answers the offset the
//      server kept and a fresh token; the closed project pauses the session (409) until the
//      device opens it, then `HEAD` agrees;
//   4. the rest goes up; the last chunk answers 202 `placing`; `ingest.status` is polled to `done`;
//   5. `uploaded_bytes_match`: the placed file's size and BLAKE3 are the device's;
//      `second_upload_of_same_bytes_is_existing`: a second begin of the same bytes answers `existing`;
//   6. `asset.probe` of the placed path and `tx.commit` `asset.add` as for any file, then
//      `fin asset ls` reads the asset back (`asset_location_is_project_sources`) and `fin asset hash`
//      finds its hash already recorded, with no job (`content_hash_set`).
import { mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { SCHEMA_VERSION } from "../../packages/core-types/src/index.ts";
import { RemoteDevice } from "./device-lib.mjs";
import { assertEqual, fin, live, log, removeTmp, scenarioTmp, consoleRpc, startServer, stopServer, waitFor } from "./lib.mjs";
import { hashOf, IngestClient, MIB, pairInProcess, pollUntil, rpc, wavBytes } from "./ingest-lib.mjs";
import { withAgentsOff } from "./cli-guard.mjs";

const step = (n, text) => log(`step ${n}: ${text}`);
const REMOTE_ENV = { FIN_LISTEN: "127.0.0.1:0" };
const SIZE = 40 * MIB;
const CHUNK = 16 * MIB;
/** How long the scenario waits for an upload to be placed or for the server to settle a cut chunk. */
const SETTLE_MS = 60_000;

/** The `wss` listener's port and pin, from `server.status`. */
async function remoteOf(server) {
  const { listeners } = await consoleRpc(server, "server.status", {}, { confirm: false });
  const wss = listeners.find((l) => l.transport === "wss");
  if (wss === undefined) throw new Error(`no wss listener: ${JSON.stringify(listeners)}`);
  return { port: Number(new URL(wss.endpoint.replace(/^wss:/, "https:")).port), pin: wss.spki };
}

const fileSize = (path) => {
  try {
    return statSync(path).size;
  } catch {
    return -1;
  }
};

// The "ingest" scenario (scripts/e2e/ingest.mjs, ingest-lib.mjs): resumable, integrity-checked
// upload of a 40 MiB file by a paired device, cut off mid-chunk and resumed after a server
// restart, placed in the project's `sources/`, imported by location (plan remote-ingest Task 10).
export const SCENARIO = { order: 260 };

export async function run() {
  const started = Date.now();
  const tmp = scenarioTmp("finisher-e2e-ingest-");
  live.tmp = tmp;
  const sd = join(tmp, "s");
  const roots = join(tmp, "roots");
  const project = join(roots, "ingest project");
  mkdirSync(sd, { recursive: true, mode: 0o700 });
  mkdirSync(roots);
  // No disk headroom: the run must not depend on the free space of the machine it runs on.
  writeFileSync(join(sd, "settings.json"), JSON.stringify(withAgentsOff({ server: { projectRoots: [roots], ingest: { reserveBytes: 0, reservePercent: 0 } } })));
  const clients = [];
  let server;
  try {
    step(1, "pair a device, hash a 40 MiB WAV, begin the upload");
    server = await startServer(sd, REMOTE_ENV);
    let { port, pin } = await remoteOf(server);
    const { key } = await pairInProcess(server, port, pin, "E2E phone");
    const projectId = fin(sd, tmp, ["project", "create", project, "--name", "Ingest"]).project.projectId;
    const bytes = wavBytes(SIZE);
    const contentHash = hashOf(bytes);
    let ws = await new RemoteDevice(port, pin, key).ws();
    const begun = await rpc(ws, "ingest.begin", { projectId, name: "holiday clip.wav", bytes: SIZE, contentHash, mtimeMs: Date.now() });
    assertEqual([begun.kind, begun.offset, begun.chunkBytes], ["session", 0, CHUNK], "ingest.begin");
    const { session } = begun;
    const staged = join(sd, "ingest", session, "data");

    step(2, "chunk 1 in full, chunk 2 cut off half way");
    let client = new IngestClient(port, pin);
    clients.push(client);
    const first = await client.put(session, begun.token, 0, bytes.subarray(0, CHUNK), hashOf(bytes.subarray(0, CHUNK)));
    assertEqual([first.status, first.headers["ingest-offset"]], [204, String(CHUNK)], "the first chunk");
    const second = bytes.subarray(CHUNK, 2 * CHUNK);
    // The cut comes once the server has written part of the chunk, and is settled once it has dropped it.
    await client.put(session, begun.token, CHUNK, second, hashOf(second), {
      cutAfter: CHUNK / 2,
      onCut: () => waitFor("the server to write part of chunk 2", () => fileSize(staged) > CHUNK, SETTLE_MS, () => ` (staged ${fileSize(staged)} bytes)`),
    });
    await waitFor("the server to drop the cut chunk", () => fileSize(staged) === CHUNK, SETTLE_MS, () => ` (staged ${fileSize(staged)} bytes)`);
    ws.close();
    client.close();

    step(3, "restart the server: the old token is gone; resume answers the kept offset and a new token");
    await stopServer(server);
    server = await startServer(sd, REMOTE_ENV);
    ({ port, pin } = await remoteOf(server));
    ws = await new RemoteDevice(port, pin, key).ws();
    client = new IngestClient(port, pin);
    clients.push(client);
    assertEqual((await client.head(session, begun.token)).status, 404, "HEAD with the token of before the restart");
    const resumed = await rpc(ws, "ingest.resume", { session });
    assertEqual([resumed.offset, resumed.chunkBytes], [CHUNK, CHUNK], "ingest.resume");
    // The restart closed the project, which pauses its sessions (owner question 8) until it is opened.
    assertEqual((await client.head(session, resumed.token)).status, 409, "HEAD while the project is closed (INGEST_PAUSED)");
    await rpc(ws, "project.open", { projectId });
    const head = await client.head(session, resumed.token);
    assertEqual([head.status, head.headers["ingest-offset"]], [204, String(CHUNK)], "resume_after_server_restart: HEAD with the new token");
    assertEqual((await rpc(ws, "ingest.status", { session })).offset, CHUNK, "resume_after_server_restart: status offset");

    step(4, "send the rest; the last chunk is placed in the background");
    let last;
    for (let offset = resumed.offset; offset < SIZE; offset += CHUNK) {
      const body = bytes.subarray(offset, Math.min(offset + CHUNK, SIZE));
      last = await client.put(session, resumed.token, offset, body, hashOf(body));
      const done = offset + body.length;
      assertEqual([last.status, last.headers["ingest-offset"], last.headers["ingest-state"]], [done < SIZE ? 204 : 202, String(done), done < SIZE ? undefined : "placing"], `the chunk at ${offset}`);
    }
    const result = await pollUntil("the upload to be placed", async () => {
      const s = await rpc(ws, "ingest.status", { session });
      if (s.state === "failed") throw new Error(`the upload failed: ${JSON.stringify(s.error)}`);
      return s.state === "done" ? s.result : undefined;
    }, SETTLE_MS);

    step(5, "the placed bytes are the device's; the same bytes again are already placed");
    assertEqual(result.location.root, { kind: "project" }, "the result's root");
    assertEqual(/^sources\/[A-Za-z0-9._-]+\.wav$/.test(result.location.path), true, `the result's path (${result.location.path})`);
    assertEqual(result.path, join(project, ...result.location.path.split("/")), "the result's absolute path");
    const placed = readFileSync(result.path);
    assertEqual([placed.length, result.bytes, hashOf(placed), result.contentHash], [SIZE, SIZE, contentHash, contentHash], "uploaded_bytes_match");
    const again = await rpc(ws, "ingest.begin", { projectId, name: "copy of the clip.wav", bytes: SIZE, contentHash });
    assertEqual([again.kind, again.placed?.location, again.placed?.contentHash], ["existing", result.location, contentHash], "second_upload_of_same_bytes_is_existing");

    step(6, "import by location: asset.probe, tx.commit asset.add, fin asset ls and hash");
    const probed = await rpc(ws, "asset.probe", { projectId, path: result.path });
    assertEqual([probed.kind, probed.location, probed.contentHash, probed.fingerprint], ["media", result.location, contentHash, result.fingerprint], "asset.probe of the placed file");
    const snap = await rpc(ws, "snapshot.get", { projectId, branch: "main" });
    const { kind, location, fingerprint, duration, video, audio, image } = probed;
    const op = { op: "asset.add", id: "$a", kind, location, fingerprint, contentHash: probed.contentHash, duration, ...(video === undefined ? {} : { video }), ...(audio === undefined ? {} : { audio }), ...(image === undefined ? {} : { image }) };
    const committed = await rpc(ws, "tx.commit", { projectId, tx: { txId: `ingest-${Date.now()}`, author: "e2e", branch: "main", baseRev: snap.rev, schemaVersion: SCHEMA_VERSION, ops: [op] }, generation: snap.generation });
    const assetId = committed.bindings.$a;
    const listed = fin(sd, project, ["asset", "ls"]).assets.find((a) => a.id === assetId);
    assertEqual(listed?.location, { root: { kind: "project" }, path: result.location.path }, "asset_location_is_project_sources");
    // `fin asset ls` does not list hashes; `fin asset hash` answers `unchanged` (no job) only when the record holds it.
    const hashed = fin(sd, project, ["asset", "hash", assetId]);
    assertEqual([hashed.contentHash, hashed.unchanged, hashed.job], [contentHash, true, undefined], "content_hash_set");
    log(`PASS in ${((Date.now() - started) / 1000).toFixed(1)}s`);
  } finally {
    for (const c of clients) c.close();
    if (server !== undefined) await stopServer(server);
    removeTmp(tmp);
  }
}
