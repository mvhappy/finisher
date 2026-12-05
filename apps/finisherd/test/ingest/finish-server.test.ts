// Remote ingest, Task 7 over a running server (plan 2026-11-28-remote-ingest): a paired device
// uploads a file over the loopback listener's chunk route, the server places it in the
// project's `sources/`, and the device imports it by location as any file: `asset.probe` names
// `location {root: project, path: "sources/<name>"}` with the upload's hash, and `tx.commit`
// `asset.add` passes the device's path check, its record hashed (no `media.hash` job). A
// 3 GiB WAV goes the same way (Owner question 7, #869: no byte cap on an ingested media file).
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { Agent, request } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Effect, Fiber } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { serve, StderrLogger } from "../../src/server.ts";
import { pairDevice } from "../support/device.ts";
import { type Content, GIB, inMemory, MIB, silence, wav } from "../support/ingest-content.ts";
import { tx, type ServerInfo } from "../support/ndjson-client.ts";
import type { WsClient } from "../support/ws-client.ts";

let tmp: string;
let roots: string;
let fiber: Fiber.Fiber<unknown, unknown> | undefined;
let server: { info: ServerInfo; serverData: string };
const clients: Array<{ close(): unknown }> = [];
const agents: Agent[] = [];

beforeEach(async () => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "finisherd-ingest-finish-")));
  roots = join(tmp, "roots");
  mkdirSync(roots);
  const serverData = join(tmp, "sd");
  mkdirSync(serverData, { mode: 0o700 });
  // No headroom (the test must not depend on the machine's free space); the largest chunks.
  writeFileSync(join(serverData, "settings.json"), JSON.stringify({ server: { projectRoots: [roots], ingest: { reserveBytes: 0, reservePercent: 0, chunkBytes: 64 * MIB } } }));
  let ready!: (i: ServerInfo) => void;
  const info = new Promise<ServerInfo>((r) => (ready = r));
  fiber = Effect.runFork(serve({ serverData, onReady: (i) => ready(i as ServerInfo) }).pipe(Effect.provide(StderrLogger)));
  server = { info: await info, serverData };
});

afterEach(async () => {
  for (const c of clients.splice(0)) await c.close();
  for (const a of agents.splice(0)) a.destroy();
  if (fiber !== undefined) await Effect.runPromise(Fiber.interrupt(fiber));
  fiber = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

type Exit = { _tag: "Success"; value: Record<string, unknown> } | { _tag: "Failure"; cause: unknown };
const valueOf = <A = Record<string, unknown>>(e: Exit): A => {
  if (e._tag !== "Success") throw new Error(JSON.stringify(e.cause));
  return e.value as A;
};
const call = async <A = Record<string, unknown>>(ws: WsClient, tag: string, payload: unknown): Promise<A> => valueOf<A>((await ws.call(tag, payload)).exit as Exit);

/** One chunk `PUT` on the kept-alive connection: its status. */
function put(agent: Agent, session: string, token: string, offset: number, body: Buffer, hash: string): Promise<number> {
  const port = server.info.wsPort;
  return new Promise((resolve, reject) => {
    const req = request(
      {
        host: "127.0.0.1",
        port,
        method: "PUT",
        path: `/ingest/${session}`,
        agent,
        headers: { host: `127.0.0.1:${port}`, "content-type": "application/octet-stream", "content-length": String(body.length), "ingest-token": token, "ingest-offset": String(offset), "ingest-chunk-hash": hash },
      },
      (res) => {
        res.resume();
        res.on("end", () => resolve(res.statusCode ?? 0));
      },
    );
    req.on("error", reject);
    req.end(body);
  });
}

interface Placed {
  readonly location: { root: { kind: string }; path: string };
  readonly path: string;
  readonly fingerprint: string;
  readonly contentHash: string;
  readonly displayName: string;
}

/** A device with a project under the roots: uploads `c` as `name` and waits for its placement. */
async function setUp() {
  const { device } = await pairDevice(server);
  const ws = await device.ws();
  clients.push(ws);
  const dir = join(roots, "P");
  const { projectId } = await call<{ projectId: string }>(ws, "project.create", { dir, name: "P", rate: "30" });
  const agent = new Agent({ keepAlive: true, maxSockets: 1 });
  agents.push(agent);
  const upload = async (c: Content, name: string): Promise<Placed> => {
    const s = await call<{ kind: string; session: string; token: string; chunkBytes: number }>(ws, "ingest.begin", { projectId, name, bytes: c.size, contentHash: c.hash });
    expect(s.kind).toBe("session");
    for (let off = 0; off < c.size; off += s.chunkBytes) {
      const len = Math.min(s.chunkBytes, c.size - off);
      expect(await put(agent, s.session, s.token, off, c.slice(off, len), c.chunkHash(off, len)), `chunk at ${off}`).toBe(off + len < c.size ? 204 : 202);
    }
    await expect.poll(async () => (await call<{ state: string }>(ws, "ingest.status", { session: s.session })).state, { timeout: 120_000 }).toBe("done");
    return (await call<{ result: Placed }>(ws, "ingest.status", { session: s.session })).result;
  };
  /** `asset.add` of a probe answer at the branch head, by the device. */
  const add = async (probed: Record<string, unknown>) => {
    const snap = await call<{ rev: number; generation: unknown }>(ws, "snapshot.get", { projectId, branch: "main" });
    const { kind, location, fingerprint, contentHash, duration, video, audio, image } = probed;
    const op = { op: "asset.add", id: "$a", kind, location, fingerprint, contentHash, duration, ...(video === undefined ? {} : { video }), ...(audio === undefined ? {} : { audio }), ...(image === undefined ? {} : { image }) };
    return call<{ bindings: Record<string, string> }>(ws, "tx.commit", { projectId, tx: tx(`t-${String(Date.now())}`, snap.rev, [op]), generation: snap.generation });
  };
  const assets = async () => (await call<{ project: { assets: Record<string, Record<string, unknown>> } }>(ws, "snapshot.get", { projectId, branch: "main" })).project.assets;
  const hashJobs = async () => (await call<{ jobs: Array<{ kind: string }> }>(ws, "jobs.list", {})).jobs.filter((j) => j.kind === "media.hash");
  return { ws, dir, projectId, upload, add, assets, hashJobs };
}

describe("import by location after an upload", () => {
  test("probe_after_ingest_names_project_location", { timeout: 60_000 }, async () => {
    const { ws, dir, projectId, upload } = await setUp();
    const c = inMemory(wav(300_000));
    const placed = await upload(c, "clip.wav");
    expect(placed.location).toEqual({ root: { kind: "project" }, path: expect.stringMatching(/^sources\/clip-[0-9a-f]{16}\.wav$/) });
    expect(placed.path).toBe(join(dir, ...placed.location.path.split("/")));
    const probed = await call<Record<string, unknown>>(ws, "asset.probe", { projectId, path: placed.path });
    expect(probed).toMatchObject({ location: placed.location, path: placed.path, fingerprint: placed.fingerprint, contentHash: c.hash });
  });

  test("asset_add_by_device_commits", { timeout: 60_000 }, async () => {
    const { ws, projectId, upload, add, assets } = await setUp();
    const placed = await upload(inMemory(wav(300_000)), "clip.wav");
    const probed = await call<Record<string, unknown>>(ws, "asset.probe", { projectId, path: placed.path });
    const id = (await add(probed)).bindings.$a!;
    expect((await assets())[id]).toMatchObject({ location: placed.location, fingerprint: placed.fingerprint });
  });

  test("asset_hash_missing_gate_passes (every asset hashed after the import)", { timeout: 60_000 }, async () => {
    const { ws, projectId, upload, add, assets } = await setUp();
    const c = inMemory(wav(300_000));
    const placed = await upload(c, "clip.wav");
    await add(await call<Record<string, unknown>>(ws, "asset.probe", { projectId, path: placed.path }));
    // `fin_core::assets_without_hash` is the assets with a `location` and no `contentHash`.
    const all = Object.values(await assets());
    expect(all).toHaveLength(1);
    expect(all.filter((a) => a.location !== undefined && a.contentHash === undefined)).toEqual([]);
    expect(all[0]!.contentHash).toBe(c.hash);
  });

  test("import_over_2gib (a 3 GiB WAV ingested, probed and added; no media.hash job)", { timeout: 600_000 }, async () => {
    const { ws, projectId, upload, add, assets, hashJobs } = await setUp();
    const c = silence(3 * GIB);
    const placed = await upload(c, "long take.wav");
    expect(placed.contentHash).toBe(c.hash);
    const probed = await call<Record<string, unknown>>(ws, "asset.probe", { projectId, path: placed.path });
    expect(probed).toMatchObject({ kind: "media", size: c.size, location: placed.location, contentHash: c.hash });
    const id = (await add(probed)).bindings.$a!;
    expect((await assets())[id]).toMatchObject({ contentHash: c.hash, location: placed.location });
    expect(await hashJobs()).toEqual([]);
  });
});
