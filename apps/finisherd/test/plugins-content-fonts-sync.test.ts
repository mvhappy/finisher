// The plugin packs' font catalogs reach the font manager one sync at a time (8I Task 11c review):
// a sync that read an allowed set never lands after a newer one that read a forbidden set, and a
// replacement the manager refuses fails the fonts read that asked for it (`media.rpc` `fonts.*`).
import type { FinError } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import { describe, expect, test } from "vitest";
import { finError } from "../src/errors.ts";
import { rpcHandlers as mediaHandlers } from "../src/media/rpc.ts";
import { type FontPack, type FontSink, makeContent } from "../src/plugins/content.ts";

const PACK = "@acme/fonts";
const row = { id: PACK, version: "1.0.0", dir: "/store/acme", kind: "content", enabled: true, state: "active", source: "registry" };
const tables = { installed: () => [row], installedFull: (id: string) => (id === PACK ? row : undefined) } as never;
const native = { packContent: async () => JSON.stringify({ fontCatalogs: ["{}"], captionStyles: [], formatTemplates: [] }) } as never;

/** A font manager whose state is what the last replacement to finish set; `hold` keeps the next call waiting. */
function manager() {
  let state: ReadonlyArray<FontPack> | undefined;
  let held: Promise<void> | undefined;
  let fail: FinError | undefined;
  let entered = () => {};
  const sink: FontSink = (packs) =>
    Effect.promise(async () => {
      entered();
      const wait = held;
      held = undefined;
      await wait;
      return packs;
    }).pipe(
      Effect.flatMap((packs) => {
        if (fail !== undefined) return Effect.fail(fail);
        state = packs;
        return Effect.succeed([]);
      }),
    );
  return {
    sink,
    state: () => state?.map((p) => p.id),
    /** Holds the next replacement; `inside` settles once a sync is waiting in it. */
    hold: () => {
      let release = () => {};
      held = new Promise<void>((r) => {
        release = r;
      });
      const inside = new Promise<void>((r) => {
        entered = r;
      });
      return { release, inside };
    },
    failWith: (e: FinError | undefined) => {
      fail = e;
    },
  };
}

describe("font catalogs sync", () => {
  test("a stale allowed sync never lands after a newer forbidding one", async () => {
    const m = manager();
    const content = makeContent({ native, tables, fonts: m.sink });
    let forbidden = false;
    content.useForbidden((kind, id) => forbidden && kind === "fontCatalogs" && id === PACK);
    // The first sync reads the pack allowed and waits in the manager; `managed` forbids it; a second sync runs.
    const { release, inside } = m.hold();
    const first = Effect.runPromise(content.sync());
    await inside;
    forbidden = true;
    const second = Effect.runPromise(content.sync());
    // wall-clock: the point is that the newer sync, unordered, would land in this window first.
    await new Promise((r) => setTimeout(r, 10));
    release();
    await Promise.all([first, second]);
    expect(m.state()).toEqual([]);
  });

  test("a replacement the manager refuses fails the fonts read, and is tried again", async () => {
    const m = manager();
    const content = makeContent({ native, tables, fonts: m.sink });
    m.failWith(finError("CACHE_IO", "the manager refused", { reason: "io" } as never));
    // A trigger with no caller logs it; the RPC fails with it.
    await Effect.runPromise(content.sync());
    const fonts = { catalog: () => Effect.succeed({ entries: [] }), status: () => Effect.succeed({}) };
    const h = mediaHandlers({ fonts, plugins: { content }, admin: { control: {} }, guard: (_t: string, e: unknown) => e } as never);
    const exit = await Effect.runPromiseExit(h["fonts.catalog"]() as Effect.Effect<unknown, FinError>);
    expect(Exit.isFailure(exit) && (exit.cause.reasons.find((r) => r._tag === "Fail") as unknown as { error: FinError }).error.code).toBe("CACHE_IO");
    // Accepted now: the next read applies the set (it was not marked applied) and serves.
    m.failWith(undefined);
    expect(Exit.isSuccess(await Effect.runPromiseExit(h["fonts.catalog"]() as Effect.Effect<unknown, FinError>))).toBe(true);
    expect(m.state()).toEqual([PACK]);
  });
});
