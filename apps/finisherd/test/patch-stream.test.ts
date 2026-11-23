// `patches.subscribe` (#320, `src/patch-stream.ts`): entity-level patches that, applied in
// order to the snapshot a client read, give `snapshot.get` at each rev; the op stream's order
// and endings.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Generation } from "@finisher/contracts";
import type { PatchRecord } from "@finisher/core-types";
import type { Engine } from "@finisher/fin-node";
import { Effect, Exit, Fiber, Scope, Stream } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { PATCH_SOURCE, patchStream } from "../src/patch-stream.ts";
import { makeProjectRegistry, type ProjectRegistryShape } from "../src/projects.ts";
import { addAsset, connectProved, insert, minted, ok, type RunningServer, startServer, tx } from "./support/ndjson-client.ts";

let tmp: string;
let scope: Scope.Closeable | undefined;
let server: RunningServer | undefined;

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-patches-"));
});
afterEach(async () => {
  if (scope) await Effect.runPromise(Scope.close(scope, Exit.void));
  scope = undefined;
  await server?.stop();
  server = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

async function registry(): Promise<ProjectRegistryShape> {
  scope = Effect.runSync(Scope.make());
  return Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(join(tmp, "sd"))));
}
const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);

// ---- A test-only client: the snapshot flattened by id, patches applied in order ----
type Json = Record<string, unknown>;
type Flat = { project: Json; entities: Map<string, Json> };
const key = (kind: string, id: string) => `${kind}:${id}`;

function flatten(p: Json): Flat {
  const entities = new Map<string, Json>();
  const timelines = (p.timelines ?? []) as Json[];
  for (const tl of timelines) {
    const { tracks = [], ...value } = tl as { tracks?: Json[] };
    entities.set(key("timeline", String(tl.id)), { kind: "timeline", id: tl.id, value, tracks: tracks.map((t) => t.id) });
    for (const t of tracks) {
      const { items = [], ...tv } = t as { items?: Json[] };
      entities.set(key("track", String(t.id)), { kind: "track", id: t.id, timeline: tl.id, value: tv, items: items.map((i) => i.id) });
      for (const i of items) entities.set(key("item", String(i.id)), { kind: "item", id: i.id, track: t.id, value: i });
    }
  }
  for (const [kind, field] of [["asset", "assets"], ["bin", "bins"], ["style", "styles"]] as const) {
    for (const [id, value] of Object.entries((p[field] ?? {}) as Json)) entities.set(key(kind, id), { kind, id, value });
  }
  const { timelines: _t, assets: _a, bins: _b, styles: _s, ...rest } = p;
  return { project: { ...rest, timelines: timelines.map((t) => t.id) }, entities };
}

function apply(f: Flat, patch: PatchRecord): void {
  const p = patch as unknown as { removes?: Array<{ kind: string; id: string }>; upserts?: Json[]; project?: Json };
  for (const r of p.removes ?? []) f.entities.delete(key(r.kind, r.id));
  for (const u of p.upserts ?? []) f.entities.set(key(String(u.kind), String(u.id)), u);
  if (p.project !== undefined) f.project = p.project;
}

/** Empty containers and empty font sets are left out on one side and sent on the other. */
function normal(v: unknown): unknown {
  if (Array.isArray(v)) return v.map(normal);
  if (v === null || typeof v !== "object") return v;
  const out: Json = {};
  for (const [k, x] of Object.entries(v)) {
    const n = normal(x);
    if (n !== null && typeof n === "object" && Object.keys(n).length === 0) continue;
    out[k] = n;
  }
  return out;
}
const view = (f: Flat) => normal({ project: f.project, entities: Object.fromEntries([...f.entities].sort(([a], [b]) => a.localeCompare(b))) });

async function take(stream: Stream.Stream<PatchRecord, FinError>, n: number): Promise<PatchRecord[]> {
  return Effect.runPromise(Stream.runCollect(Stream.take(stream, n))).then((c) => [...c]);
}

describe("patches.subscribe", () => {
  test("patches_applied_in_order_give_the_snapshot_at_each_rev", async () => {
    const r = await registry();
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    const start = await run(r.snapshot(projectId, "main"));
    const client = flatten(start.project as Json);
    // The asset as minted (ids carry the device tag), read back from the first write.
    let asset = "";
    const writes: Array<() => Promise<unknown>> = [
      async () => {
        asset = (await run(r.commit(projectId, tx("tx-1", 0, [addAsset()])))).bindings["$a"]!;
      },
      () => run(r.commit(projectId, tx("tx-2", 1, [insert(0, 2, asset)]))),
      // A second clip at 0 moves the first one (a ripple: items the diff does not name).
      () => run(r.commit(projectId, tx("tx-3", 2, [insert(0, 1, asset)]))),
      () => run(r.history(projectId, "undo", { projectId, txId: "u-1", author: "test", branch: "main" })),
    ];
    const fiber = Effect.runFork(Stream.runCollect(Stream.take(r.subscribe(projectId, "main", start.rev, start.generation, PATCH_SOURCE), writes.length)));
    const states: unknown[] = [];
    for (const w of writes) {
      await w();
      states.push(flatten((await run(r.snapshot(projectId, "main"))).project as Json));
    }
    const patches = [...(await Effect.runPromise(Fiber.join(fiber)))];
    expect(patches.map((p) => p.rev)).toEqual([1, 2, 3, 4]);
    expect(patches.map((p) => p.txId)).toEqual(["tx-1", "tx-2", "tx-3", "u-1"]);
    for (const [i, p] of patches.entries()) {
      apply(client, p);
      expect(view(client), `after rev ${p.rev}`).toEqual(view(states[i] as Flat));
    }
    // A patch carries no op record.
    expect(patches[0]).not.toHaveProperty("tx");
    expect(patches[0]).not.toHaveProperty("diff");
  }, 60_000);

  test("backlog_then_live_and_a_stale_generation_ends_it", async () => {
    const r = await registry();
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    const g0 = (await run(r.snapshot(projectId, "main"))).generation;
    await run(r.commit(projectId, tx("tx-1", 0, [addAsset()])));
    const fiber = Effect.runFork(Stream.runCollect(Stream.take(patchStream(r.subscribe, projectId, "main", 0, g0), 2)));
    await run(r.commit(projectId, tx("tx-2", 1, [addAsset("$b")])));
    expect([...(await Effect.runPromise(Fiber.join(fiber)))].map((p) => p.rev)).toEqual([1, 2]);
    const stale: Generation = { incarnation: "an-older-database", n: 0 };
    const ended = await Effect.runPromiseExit(Stream.runCollect(patchStream(r.subscribe, projectId, "main", 0, stale)));
    expect(Exit.isFailure(ended) && JSON.stringify(ended.cause)).toMatch(/HISTORY_REWOUND/);
  }, 60_000);

  test("subscribers_in_step_share_a_page_read_and_get_the_same_patches", async () => {
    const r = await registry();
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    const g = (await run(r.snapshot(projectId, "main"))).generation;
    for (let i = 0; i < 3; i++) await run(r.commit(projectId, tx(`tx-${i}`, i, [addAsset(`$a${i}`)])));
    const engine = r.engineOf(projectId)! as Engine & { patchesPageAt: Engine["patchesPageAt"] };
    const real = engine.patchesPageAt.bind(engine);
    let reads = 0;
    engine.patchesPageAt = (...args: Parameters<Engine["patchesPageAt"]>) => ((reads += 1), real(...args));
    // Both read the backlog (a first read is each subscriber's own), then follow live commits in step.
    const both = Promise.all([take(patchStream(r.subscribe, projectId, "main", 0, g), 5), take(patchStream(r.subscribe, projectId, "main", 0, g), 5)]);
    await new Promise((res) => setTimeout(res, 200));
    const backlog = reads;
    for (let i = 3; i < 5; i++) {
      await run(r.commit(projectId, tx(`tx-${i}`, i, [addAsset(`$a${i}`)])));
      await new Promise((res) => setTimeout(res, 150));
    }
    const [x, y] = await both;
    expect(x.map((p) => p.rev)).toEqual([1, 2, 3, 4, 5]);
    expect(y).toEqual(x);
    expect(backlog).toBe(2);
    // One live read per commit for both (#346): the second joined the first's, at its generation.
    expect(reads - backlog).toBe(2);
  }, 60_000);
});

describe("patches.subscribe on a real server", () => {
  test("patches_subscribe_rpc", async () => {
    server = await startServer(join(tmp, "sd"), 60_000);
    const c = await connectProved(server);
    const { projectId } = ok<{ projectId: string }>(await c.call("project.create", { dir: join(tmp, "p"), name: "Demo", rate: "30" }));
    const snap = ok<{ rev: number; generation: Generation }>(await c.call("snapshot.get", { projectId, branch: "main" }));
    const got: PatchRecord[] = [];
    const live = c.stream("patches.subscribe", { projectId, branch: "main", fromRev: snap.rev, generation: snap.generation }, (v) => got.push(v as PatchRecord));
    const asset = minted(await c.call("tx.commit", { projectId, tx: tx("tx-1", 0, [addAsset()]), generation: snap.generation }));
    for (let i = 0; i < 200 && got.length === 0; i++) await new Promise((res) => setTimeout(res, 50));
    expect(got).toHaveLength(1);
    expect(asset).toMatch(/^a1_[0-9a-hjkmnp-tv-z]{4}$/);
    expect(got[0]).toMatchObject({ rev: 1, txId: "tx-1", author: "test", branch: "main", upserts: [{ kind: "asset", id: asset }] });
    c.interrupt(live.id);
    await live.done;
    await c.close();
  }, 60_000);
});
