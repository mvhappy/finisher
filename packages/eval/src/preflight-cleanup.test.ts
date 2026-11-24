// The preflight's own server (`run.ts` `readProviders`, issue #476): when its start fails and the
// cleanup after it fails too, the start's error is the one reported; the cleanup's failure is
// added to it, never thrown over it. The server's start and cleanup are stubbed here.
import { existsSync, readdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { afterAll, describe, expect, it, vi } from "vitest";
import { main } from "./cli.ts";
import { FORMAT, makeRoot } from "./drive.fixtures.ts";

/** What the stubbed start throws: an Error, or (#587) a value that is not one. */
const start = vi.hoisted(() => ({ throwsString: false }));

vi.mock("./server.ts", async (actual) => {
  const real = await actual<typeof import("./server.ts")>();
  return {
    ...real,
    startServer: vi.fn(async () => {
      if (start.throwsString) throw "the server never wrote finisherd.json";
      throw new Error("the server never wrote finisherd.json");
    }),
    removeServerData: vi.fn(async () => {
      throw new Error("a server (pid 4242) still runs on its data: not removed");
    }),
  };
});

const roots: string[] = [];
afterAll(() => {
  for (const r of roots) rmSync(r, { recursive: true, force: true });
});

describe("a preflight whose server start and cleanup both fail", () => {
  it.each([false, true])("preflight_keeps_start_error: reports the start's error, with the cleanup's failure added (thrown as a string: %s)", async (throwsString) => {
    start.throwsString = throwsString;
    const { root, cache, tasksDir } = makeRoot([FORMAT]);
    roots.push(root);
    const prev = process.env.FIN_MEDIA_FIXTURES;
    process.env.FIN_MEDIA_FIXTURES = cache;
    const errs: string[] = [];
    let code: number;
    try {
      code = await main(["plan", "--cli", "claude", "--claude-path", join(root, "no-claude"), "--root", root, "--tasks", tasksDir], { log: () => {}, error: (l) => errs.push(l) });
    } finally {
      if (prev === undefined) delete process.env.FIN_MEDIA_FIXTURES;
      else process.env.FIN_MEDIA_FIXTURES = prev;
    }
    expect(code).toBe(1);
    const err = errs.join("\n");
    expect(err).toMatch(/finisherd\.json/);
    expect(err).toMatch(/cleanup.*pid 4242/);
    // The preflight's temp folder goes either way.
    const preflight = join(root, "archive", "evals", "preflight");
    expect(existsSync(preflight) ? readdirSync(preflight) : []).toEqual([]);
  }, 60_000);
});
