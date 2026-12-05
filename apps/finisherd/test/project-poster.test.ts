// The poster recorder and the list's poster URLs (#1148, `project-poster.ts`) without a server:
// a real project registry and index in a temp folder, the clock the test's. The recorder's two
// boundaries are doubles: the capability answer (a host with or without a GPU adapter) and the
// frames service (the real one needs the job engine and a GPU), which here answers a frame per
// project, fails, or waits for the test. `project-list.test.ts` draws real frames on a server.
import { mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Principal, ProjectListEntry } from "@finisher/contracts";
import { Effect, Exit, Scope } from "effect";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { finError } from "../src/errors.ts";
import { CAP_TTL_MS, CapTokens, MAX_CAP_TOKENS_PER_PRINCIPAL } from "../src/media/cap-tokens.ts";
import type { PreviewFramesAnswer, PreviewFramesRequest } from "../src/media/preview-frames.ts";
import { LOCAL } from "../src/principal.ts";
import { ProjectIndex } from "../src/project-index.ts";
import { projectListHandlers } from "../src/project-list.ts";
import { makePosters, POSTER_QUIET_MS, type Posters } from "../src/project-poster.ts";
import { systemTimers } from "../src/project-poster-wiring.ts";
import { makeProjectRegistry, type ProjectRegistryShape, type RegistryOptions } from "../src/projects.ts";
import { testClock } from "./support/agent-server.ts";
import { until } from "./support/jobs.ts";
import { closeCaches, openCache } from "./support/media-caches.ts";
import { writeEntry } from "./support/media-entry.ts";
import { addAsset, insert, tx } from "./support/ndjson-client.ts";

let tmp: string;
let scope: Scope.Closeable | undefined;
let posters: Posters | undefined;
let index: ProjectIndex | undefined;

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-poster-")));
});
afterEach(async () => {
  posters?.stop();
  posters = undefined;
  index?.close();
  index = undefined;
  if (scope) await Effect.runPromise(Scope.close(scope, Exit.void));
  scope = undefined;
  await closeCaches();
  rmSync(tmp, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 });
});

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const txId = (n: number) => `01T${String(n).padStart(23, "0")}`;

/** A latch a test opens. */
function latch() {
  let open!: () => void;
  const opened = new Promise<void>((r) => (open = r));
  return { open, opened };
}

/**
 * A registry whose opens and records reach the recorder, as the server's do; the clock is the
 * test's. `gpu`: whether the host's capability answer names a GPU adapter. `frames.draw` is what
 * the frames service does for a project before it answers its frame (a test holds or fails it).
 */
async function rig({ gpu = true }: { gpu?: boolean } = {}) {
  const time = testClock();
  scope = Effect.runSync(Scope.make());
  const hooks: RegistryOptions = { onOpened: (id) => posters?.opened(id), onCommitted: (id, committed) => posters?.committed(id, committed) };
  const registry: ProjectRegistryShape = await Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(join(tmp, "sd"), hooks)));
  const asked: string[] = [];
  const logged: string[] = [];
  const frames = { draw: async (_projectId: string): Promise<void> => undefined };
  const request = (_owner: unknown, req: PreviewFramesRequest): Effect.Effect<PreviewFramesAnswer, FinError> =>
    Effect.tryPromise({
      try: async () => {
        asked.push(req.projectId);
        await frames.draw(req.projectId);
        const frame = { at: "0", key: `key-${asked.length}`, file: "0.webp", width: 640, height: 360, plan: "p", cached: false };
        return { timeline: req.timeline, rev: 0, frames: [frame] };
      },
      catch: (e) => e as FinError,
    });
  posters = makePosters({
    registry,
    previewFrames: { request },
    capabilities: () => Effect.succeed(gpu ? { gpu: { name: "a GPU" } } : {}),
    owner: { kind: "system", id: "media" },
    timers: time,
    log: (message) => logged.push(message),
  });
  /** A project with an empty timeline, its quiet period begun. */
  const create = async (name: string) => (await run(registry.create(join(tmp, name), name, "30"))).projectId;
  const assets = new Map<string, string>();
  /** A record on `branch`: a clip of a made-up asset put at `at` (the project's first record adds the asset). */
  const cut = async (projectId: string, n: number, at: number, duration: number, branch = "main") => {
    const { rev } = await run(registry.snapshot(projectId, branch));
    const asset = assets.get(projectId);
    const ops = asset === undefined ? [addAsset(), insert(at, duration, "$a")] : [insert(at, duration, asset)];
    const answer = (await run(registry.commit(projectId, { ...tx(txId(n), rev, ops), branch }))) as { bindings?: Record<string, string> };
    if (asset === undefined) assets.set(projectId, answer.bindings!["$a"]!);
  };
  const rowOf = (id: string) => registry.listing()?.index.list().find((r) => r.id === id);
  const durationOf = (id: string) => rowOf(id)?.duration;
  const posterOf = (id: string) => rowOf(id)?.poster?.key;
  /**
   * Resolves once every period that has ended by then has been run: runs go one at a time in the
   * order their periods end, and this project's (empty, opened last) ends after them.
   */
  const settled = async (name: string) => {
    const last = await create(name);
    time.advance(POSTER_QUIET_MS);
    await until(() => durationOf(last) === "0");
  };
  return { time, registry, create, cut, durationOf, posterOf, settled, asked, logged, frames };
}

describe("the poster recorder", () => {
  test("poster_run_does_not_reopen_a_closed_project", async () => {
    const { registry, create, cut, durationOf, settled, asked, logged } = await rig();
    const a = await create("Alpha");
    await cut(a, 1, 1, 1);
    // Closed with a frame to draw and its quiet period still pending.
    expect(await run(registry.close(a))).toEqual({ closed: true });
    await settled("Beta");
    // Nothing was opened, recorded or asked for, and a closed project is not worth a log line.
    expect([registry.listing()?.live(a), durationOf(a), asked, logged]).toEqual([false, undefined, [], []]);
  });

  test("a_commit_on_another_branch_does_not_restart_mains_quiet_period", async () => {
    const { time, registry, create, cut, durationOf, asked, frames } = await rig();
    const a = await create("Alpha");
    await cut(a, 1, 1, 1);
    const branch = { projectId: a, txId: txId(9), author: "test", name: "side", from: "main" };
    const side = (await run(registry.history(a, "branchCreate", branch))).branchInfo.id;
    await cut(a, 2, 1, 1);
    // 1.5 s into Alpha's quiet period Beta's begins, and then Alpha's other branch grows to 7 s.
    time.advance(1500);
    const b = await create("Beta");
    await cut(b, 1, 1, 1);
    await cut(a, 3, 0, 5, side);
    const beta = latch();
    const drawing = latch();
    frames.draw = async (projectId) => {
      if (projectId !== b) return;
      drawing.open();
      await beta.opened;
    };
    // Alpha's period ends, then Beta's. Runs go in the order the periods end, so Alpha's card is
    // recorded by the time Beta's frame is asked for: a period begun again by the other branch's
    // commit would have ended after Beta's. The card shows `main`.
    time.advance(500);
    time.advance(1500);
    await drawing.opened;
    expect([asked, durationOf(a)]).toEqual([[a, b], "3"]);
    beta.open();
  });

  test("a_host_without_a_gpu_adapter_records_the_duration_and_asks_for_no_frame", async () => {
    const { create, cut, durationOf, posterOf, settled, asked, logged } = await rig({ gpu: false });
    const a = await create("Alpha");
    await cut(a, 1, 1, 1);
    await settled("Beta");
    expect([durationOf(a), posterOf(a), asked, logged]).toEqual(["2", undefined, [], []]);
  });

  test("a_failed_draw_is_logged_and_keeps_the_poster_recorded_before", async () => {
    const { create, cut, durationOf, posterOf, settled, logged, frames } = await rig();
    const a = await create("Alpha");
    await cut(a, 1, 1, 1);
    await settled("Beta");
    expect([durationOf(a), posterOf(a)]).toEqual(["2", "key-1"]);
    frames.draw = () => Promise.reject(finError("JOB_FAILED", "the worker died", {}));
    await cut(a, 2, 0, 1);
    await settled("Gamma");
    expect([durationOf(a), posterOf(a)]).toEqual(["3", "key-1"]);
    expect(logged).toEqual([`project.list: the poster of project ${a} was not drawn (JOB_FAILED: the worker died)`]);
  });

  test("a_slow_draw_holds_up_the_other_projects", async () => {
    const { time, registry, create, cut, durationOf, posterOf, frames } = await rig();
    const a = await create("Alpha");
    await cut(a, 1, 1, 1);
    const b = await create("Beta");
    const alpha = latch();
    const drawing = latch();
    frames.draw = async () => {
      drawing.open();
      await alpha.opened;
    };
    time.advance(POSTER_QUIET_MS);
    await drawing.opened;
    // Both periods have ended. Beta's run reads one snapshot; this read of the same engine is
    // asked for after it would have been, and Beta is still not recorded: it waits for Alpha's draw.
    await run(registry.whileOpen.snapshot(b, "main"));
    expect(durationOf(b)).toBeUndefined();
    alpha.open();
    await until(() => durationOf(b) === "0");
    expect(posterOf(a)).toBe("key-1");
  });

  test("stop_ends_every_pending_period_and_lets_none_begin", async () => {
    const { time, create } = await rig();
    await create("Alpha");
    expect(time.pending()).toBe(1);
    posters!.stop();
    expect(time.pending()).toBe(0);
    // A project opened while the server stops.
    await create("Beta");
    expect(time.pending()).toBe(0);
  });

  test("a_pending_system_timer_does_not_keep_the_process_alive", () => {
    const set = vi.spyOn(globalThis, "setTimeout");
    const cancel = systemTimers.after(POSTER_QUIET_MS, () => undefined);
    const timer = set.mock.results[0]?.value as NodeJS.Timeout;
    set.mockRestore();
    cancel();
    expect(timer.hasRef()).toBe(false);
  });
});

describe("the list's poster URLs", () => {
  /** An index of `n` projects (the newest first: `p0`), each with a poster in one cache entry, and their list for `principal`. */
  async function listed(n: number, tokens: CapTokens, principal: Principal = LOCAL) {
    const sd = join(tmp, "sd");
    const files = Object.fromEntries(Array.from({ length: n }, (_, i) => [`f${i}.webp`, "x"]));
    const cache = await openCache(sd);
    const out = join(tmp, "out");
    const key = writeEntry(out, "fp", { ...files, "clip.mp4": "x" }, "preview");
    await cache.commit(out, key, []);
    index = new ProjectIndex(sd);
    const idx = index;
    for (let i = n - 1; i >= 0; i--) {
      idx.touch(`p${i}`, join(tmp, `p${i}`), `P${i}`);
      idx.setPoster(`p${i}`, { key, file: `f${i}.webp` });
    }
    const registry = { listing: () => ({ index: idx, live: () => false }) };
    const posterDeps = { tokens, cache: () => cache };
    const handlers = projectListHandlers({ guard: (_tag, self) => self, registry, posters: posterDeps, principalOf: () => principal });
    const list = async (): Promise<ReadonlyArray<ProjectListEntry>> => (await run(handlers["project.list"]({}, {}))).projects;
    return { key, list, idx };
  }
  const tokenOf = (url: string | undefined) => url?.split("/")[3] ?? "";

  test("listing_more_posters_than_the_media_budget_keeps_older_media_urls", async () => {
    const tokens = new CapTokens();
    const { key, list } = await listed(MAX_CAP_TOKENS_PER_PRINCIPAL + 1, tokens);
    const media = tokens.urlFor(LOCAL, { kind: "entry", key, file: "clip.mp4" });
    const kinds = (await list()).map((p) => tokens.resolve(tokenOf(p.poster))?.kind);
    expect(kinds).toEqual(Array.from({ length: MAX_CAP_TOKENS_PER_PRINCIPAL + 1 }, () => "entry"));
    expect(tokens.resolve(media.token)).toMatchObject({ key, file: "clip.mp4" });
  });

  test("listing_again_hands_back_the_live_poster_url", async () => {
    const { list } = await listed(2, new CapTokens());
    const first = (await list()).map((p) => p.poster);
    expect(first.every((url) => url !== undefined)).toBe(true);
    expect((await list()).map((p) => p.poster)).toEqual(first);
  });

  test("a_list_longer_than_its_share_of_the_poster_pool_hands_out_only_urls_that_work", async () => {
    // A list's share is half the pool: two of four.
    const tokens = new CapTokens({ maxPosters: 4 });
    const { list } = await listed(3, tokens);
    const entries = await list();
    // The newest two have a poster, both live; the third has none rather than a dead URL.
    expect(entries.map((p) => [p.projectId, tokens.resolve(tokenOf(p.poster)) !== undefined])).toEqual([
      ["p0", true],
      ["p1", true],
      ["p2", false],
    ]);
    expect(entries[2]?.poster).toBeUndefined();
  });

  test("listing_again_after_half_a_urls_life_keeps_the_urls_handed_out_before", async () => {
    const time = testClock();
    const tokens = new CapTokens({ maxPosters: 4, now: time.now });
    const { list } = await listed(3, tokens);
    const first = (await list()).map((p) => p.poster).filter((url) => url !== undefined);
    // Half its life on, a URL is renewed: the list mints its share again.
    time.advance(CAP_TTL_MS / 2);
    const second = (await list()).map((p) => p.poster).filter((url) => url !== undefined);
    expect([first.length, second.length, second.some((url) => first.includes(url))]).toEqual([2, 2, false]);
    // A window that listed before (the same principal on loopback) still loads its posters.
    expect([...first, ...second].map((url) => tokens.resolve(tokenOf(url))?.kind)).toEqual(["entry", "entry", "entry", "entry"]);
  });

  test("a_poster_whose_frame_the_cache_dropped_is_left_out", async () => {
    const { list, idx } = await listed(2, new CapTokens());
    // An entry that was never committed stands for one the cache evicted since.
    const gone = writeEntry(join(tmp, "gone"), "fp-gone", { "f.webp": "x" }, "preview");
    idx.setPoster("p1", { key: gone, file: "f.webp" });
    expect((await list()).map((p) => [p.projectId, p.poster !== undefined])).toEqual([
      ["p0", true],
      ["p1", false],
    ]);
  });

  test("the_list_shows_the_projects_in_reach_of_the_principal_its_urls_are_minted_for", async () => {
    const tokens = new CapTokens();
    const limited: Principal = { ...LOCAL, kind: "agent", id: "a1", projects: ["p1"] };
    const { list } = await listed(2, tokens, limited);
    const entries = await list();
    expect(entries.map((p) => p.projectId)).toEqual(["p1"]);
    expect(tokens.resolve(tokenOf(entries[0]?.poster))?.principal).toMatchObject({ kind: "agent", id: "a1" });
  });
});
