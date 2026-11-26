// The media wiring's file work at open (`media/wiring.ts`: legacy conversion, then the hash fill
// of every live branch) and on the store's `rebuilt` event (#762): one run per project at a time,
// so an open-time rebuild, whose `rebuilt` the open queues itself, does not read every file twice
// at once; a `rebuilt` during a run is not swallowed: one more run follows it.
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import type { MediaCacheService } from "../src/media/cache.ts";
import { mediaWiring } from "../src/media/wiring.ts";

/** A wiring started over a registry whose `branches` (one call per file work run) waits for `gate`. */
function started() {
  let release!: () => void;
  const gate = new Promise<void>((r) => (release = r));
  const runs: string[] = [];
  const projects = {
    // Read-only: the legacy conversion stops at its status read; the hash fill reads `branches`.
    status: () => Effect.succeed({ readOnly: { reason: "OLD_LAYOUT", fix: "" }, warnings: [] }),
    branches: (id: string) => {
      runs.push(id);
      return Effect.promise(() => gate.then(() => ({ branches: [] })));
    },
    snapshot: () => Effect.succeed({ rev: 0, project: {} }),
    ensure: () => Effect.void,
    resolveBranch: () => Effect.succeed("main"),
    // #363's matte sweep at open: nothing to sweep here.
    locked: () => Effect.succeed({ removed: [], kept: 0 }),
  };
  const engine = { submit: () => Effect.die(0), wait: () => Effect.die(0), get: () => Effect.die(0), onDone: () => () => {} };
  const media = mediaWiring({ cache: undefined } as unknown as MediaCacheService, { onDrop: () => {} }, () => {});
  media.start(engine as never, { registerStage: () => {}, registry: { list: () => [], onRootsChanged: () => () => undefined } } as never, projects as never);
  return { media, runs, release };
}

const settle = () => new Promise((r) => setTimeout(r, 50));

describe("the file work at open and on rebuilt (#762)", () => {
  test("a rebuilt event during the open's run is one more run after it; a later one runs again", async () => {
    const { media, runs, release } = started();
    media.onOpened("p");
    media.onRebuilt("p");
    media.onRebuilt("p");
    await settle();
    expect(runs).toEqual(["p"]);
    release();
    await settle();
    // The swap may have landed after the run passed its branch: one more run, not two.
    expect(runs).toEqual(["p", "p"]);
    // Another project's run is its own.
    media.onRebuilt("q");
    await settle();
    expect(runs).toEqual(["p", "p", "q"]);
    // A swap after the runs have ended (a live seed rebuild) runs it again.
    media.onRebuilt("p");
    await settle();
    expect(runs).toEqual(["p", "p", "q", "p"]);
  });
});
