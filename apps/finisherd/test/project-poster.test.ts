// The poster recorder and the list's poster URLs (#1148, `project-poster.ts`) without a server:
// a real project registry and index in a temp folder, the clock the test's. The projects here
// have empty timelines, so a run records a duration of "0" and draws nothing: no job engine.
import { mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, ProjectListEntry } from "@finisher/contracts";
import { Effect, Exit, Scope } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { CapTokens, MAX_CAP_TOKENS_PER_PRINCIPAL } from "../src/media/cap-tokens.ts";
import { LOCAL } from "../src/principal.ts";
import { ProjectIndex } from "../src/project-index.ts";
import { projectListHandlers } from "../src/project-list.ts";
import { makePosters, POSTER_QUIET_MS, type Posters } from "../src/project-poster.ts";
import { makeProjectRegistry, type ProjectRegistryShape } from "../src/projects.ts";
import { testClock } from "./support/agent-server.ts";
import { until } from "./support/jobs.ts";
import { closeCaches, openCache } from "./support/media-caches.ts";
import { writeEntry } from "./support/media-entry.ts";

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

/** A registry whose opens start a poster's quiet period, as the server's do; the clock is the test's. */
async function rig() {
  const time = testClock();
  scope = Effect.runSync(Scope.make());
  const registry: ProjectRegistryShape = await Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(join(tmp, "sd"), { onOpened: (id) => posters?.opened(id) })));
  const noFrames = { request: () => Effect.die("an empty timeline draws no frame") };
  posters = makePosters({ registry, previewFrames: noFrames, owner: { kind: "system", id: "media" }, now: time.now });
  const create = async (name: string) => (await run(registry.create(join(tmp, name), name, "30"))).projectId;
  const durationOf = (id: string) => registry.listing()?.index.list().find((r) => r.id === id)?.duration;
  return { time, registry, create, durationOf };
}

describe("the poster's quiet period", () => {
  test("closing_the_project_cancels_a_pending_poster", async () => {
    const { time, create, durationOf } = await rig();
    const a = await create("Alpha");
    const b = await create("Beta");
    // Both are pending; Alpha's is cancelled as the registry's close cancels one.
    posters!.closed(a);
    time.advance(POSTER_QUIET_MS);
    // Runs go one at a time in the order their periods began: Beta's ended, so Alpha's would have.
    await until(() => durationOf(b) === "0");
    expect(durationOf(a)).toBeUndefined();
  });

  test("poster_run_does_not_reopen_a_closed_project", async () => {
    const { time, registry, create, durationOf } = await rig();
    const a = await create("Alpha");
    const b = await create("Beta");
    // Closed with its period still pending (the recorder is not told: a close racing the run).
    expect(await run(registry.close(a))).toEqual({ closed: true });
    time.advance(POSTER_QUIET_MS);
    await until(() => durationOf(b) === "0");
    expect([registry.listing()?.live(a), durationOf(a)]).toEqual([false, undefined]);
  });
});

describe("the list's poster URLs", () => {
  /** An index of `n` projects (the newest first: `p0`), each with a poster in one cache entry, and their list. */
  async function listed(n: number, tokens: CapTokens) {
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
    const handlers = projectListHandlers({ guard: (_tag, self) => self, registry: { listing: () => ({ index: idx, live: () => false }) }, posters: { tokens, cache: () => cache }, principalOf: () => LOCAL });
    const list = async (): Promise<ReadonlyArray<ProjectListEntry>> => (await run(handlers["project.list"]({}, {}))).projects;
    return { key, list };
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

  test("a_list_longer_than_the_poster_pool_hands_out_only_urls_that_work", async () => {
    const tokens = new CapTokens({ maxPosters: 2 });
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
});
