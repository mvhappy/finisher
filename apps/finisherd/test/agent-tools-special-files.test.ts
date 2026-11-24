// The workspace tools against an entry swapped after their stat (#676): a FIFO put at the path
// must not hold a read or an append's old-content read open until something writes it, and a
// link put at the last component is refused, never followed. The swap happens inside the
// tool, right after its `stat`/`lstat` of the target (a pass-through mock with a one-shot hook).
import { execFileSync } from "node:child_process";
import { constants, lstatSync, mkdirSync, mkdtempSync, openSync, closeSync, readFileSync, realpathSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { createServer, type Server } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { type WorkspaceLimits, workspaceTool } from "../src/agent/builtin/workspace-tools.ts";
import { type Decided, identity } from "../src/agent/path-identity.ts";

/** Run once right after the tool's next `stat`/`lstat` of `path` (`swapAfterStat`). */
const hook = vi.hoisted(() => ({ path: undefined as string | undefined, swap: undefined as (() => void | Promise<void>) | undefined }));

vi.mock("node:fs/promises", async (original) => {
  const fs = await original<typeof import("node:fs/promises")>();
  const after = <A extends unknown[], R>(f: (...a: A) => Promise<R>) =>
    async (...a: A): Promise<R> => {
      const r = await f(...a);
      if (hook.swap !== undefined && String(a[0]) === hook.path) {
        const swap = hook.swap;
        hook.swap = undefined;
        await swap();
      }
      return r;
    };
  return { ...fs, stat: after(fs.stat as (...a: unknown[]) => Promise<unknown>), lstat: after(fs.lstat as (...a: unknown[]) => Promise<unknown>) };
});

let ws: string;
const fifos: string[] = [];
const servers: Server[] = [];

beforeEach(() => {
  ws = realpathSync(mkdtempSync(join(tmpdir(), "agent-tools-special-")));
  mkdirSync(ws, { recursive: true });
});

afterEach(() => {
  hook.swap = undefined;
  // A reader stuck in open (a regression) is let go by a writer, so no pool thread stays blocked.
  for (const f of fifos.splice(0)) {
    try {
      closeSync(openSync(f, constants.O_WRONLY | constants.O_NONBLOCK));
    } catch {}
  }
  for (const sv of servers.splice(0)) sv.close();
  rmSync(ws, { recursive: true, force: true });
});

const swapAfterStat = (path: string, swap: () => void) => Object.assign(hook, { path, swap });
const fifoAt = (path: string) => () => {
  unlinkSync(path);
  execFileSync("mkfifo", [path]);
  fifos.push(path);
};
const socketAt = (path: string) => async () => {
  unlinkSync(path);
  const sv = createServer();
  servers.push(sv);
  await new Promise<void>((done) => sv.listen(path, done));
};
const goneAt = (path: string) => () => unlinkSync(path);
const linkAt = (path: string, to: string) => () => {
  unlinkSync(path);
  symlinkSync(to, path);
};

/** What the rules would have decided on for `path` (`path-identity.ts`). */
const decided = (path: string): Decided => ({ path, id: identity(lstatSync(path, { bigint: true }))!, anchor: { path: ws, id: identity(lstatSync(ws, { bigint: true }))! } });

/** The call's error, or a timeout error if it hangs (it must not). */
async function refusal(p: Promise<unknown>): Promise<FinError> {
  let t: NodeJS.Timeout | undefined;
  const hung = new Promise<never>((_, reject) => (t = setTimeout(() => reject(new Error("the call hung")), 2000)));
  try {
    return await Promise.race([p.then(() => ({ code: "OK" }) as FinError, (e: FinError) => e), hung]);
  } finally {
    clearTimeout(t);
  }
}

describe.skipIf(process.platform === "win32")("workspace tools and an entry swapped after their stat (#676)", () => {
  const read = (l: WorkspaceLimits = {}) => workspaceTool("workspace_read", { path: "f.txt" }, ws, l);
  const append = (l: WorkspaceLimits = {}) => workspaceTool("workspace_write", { path: "f.txt", content: "+more", mode: "append" }, ws, l);
  const file = () => {
    const f = join(ws, "f.txt");
    writeFileSync(f, "old");
    return f;
  };

  test("a FIFO swapped in: a read refuses at once, targetChanged when bound, not a file otherwise", { timeout: 10_000 }, async () => {
    const f = file();
    const bound = decided(f);
    swapAfterStat(f, fifoAt(f));
    expect(await refusal(read({ opened: bound }))).toMatchObject({ code: "CONFLICT", details: { reason: "targetChanged" } });
    rmSync(f);
    file();
    swapAfterStat(f, fifoAt(f));
    expect(await refusal(read())).toMatchObject({ code: "USAGE", message: expect.stringMatching(/not a file/) });
  });

  test("a FIFO swapped in: an append's old-content read refuses at once and writes nothing", { timeout: 10_000 }, async () => {
    const f = file();
    const bound = decided(f);
    swapAfterStat(f, fifoAt(f));
    expect(await refusal(append({ opened: bound }))).toMatchObject({ code: "CONFLICT", details: { reason: "targetChanged" } });
    expect(lstatSync(f).isFIFO()).toBe(true);
    rmSync(f);
    file();
    swapAfterStat(f, fifoAt(f));
    expect(await refusal(append())).toMatchObject({ code: "USAGE", message: expect.stringMatching(/not a file/) });
    expect(lstatSync(f).isFIFO()).toBe(true);
  });

  test("a link swapped in at the last component is refused targetChanged, never followed", { timeout: 10_000 }, async () => {
    const f = file();
    writeFileSync(join(ws, "g.txt"), "other");
    for (const l of [() => ({ opened: decided(f) }), () => ({})]) {
      const limits = l();
      swapAfterStat(f, linkAt(f, join(ws, "g.txt")));
      expect(await refusal(read(limits))).toMatchObject({ code: "CONFLICT", details: { reason: "targetChanged" } });
      rmSync(f);
      file();
      const again = l();
      swapAfterStat(f, linkAt(f, join(ws, "g.txt")));
      expect(await refusal(append(again))).toMatchObject({ code: "CONFLICT", details: { reason: "targetChanged" } });
      rmSync(f);
      file();
    }
    expect(readFileSync(join(ws, "g.txt"), "utf8")).toBe("other");
  });

  test("a socket or nothing swapped in: targetChanged when bound; an unbound socket is not a file", { timeout: 10_000 }, async () => {
    for (const swap of [socketAt, goneAt]) {
      const f = file();
      const bound = decided(f);
      swapAfterStat(f, swap(f));
      expect(await refusal(read({ opened: bound })), swap.name).toMatchObject({ code: "CONFLICT", details: { reason: "targetChanged" } });
      rmSync(f, { force: true });
      file();
      swapAfterStat(f, swap(f));
      expect(await refusal(append({ opened: decided(f) })), swap.name).toMatchObject({ code: "CONFLICT", details: { reason: "targetChanged" } });
      rmSync(f, { force: true });
    }
    const f = file();
    swapAfterStat(f, socketAt(f));
    expect(await refusal(read())).toMatchObject({ code: "USAGE", message: expect.stringMatching(/not a file/) });
  });

  test("a regular file still reads and appends, bound or not", async () => {
    const f = file();
    expect(await read({ opened: decided(f) })).toMatchObject({ ok: true, output: { content: "old", size: 3 } });
    expect(await read()).toMatchObject({ ok: true, output: { content: "old" } });
    expect(await append({ opened: decided(f) })).toMatchObject({ ok: true, output: { size: 8, mode: "append" } });
    expect(readFileSync(f, "utf8")).toBe("old+more");
    expect(await append()).toMatchObject({ ok: true, output: { size: 13 } });
    expect(readFileSync(f, "utf8")).toBe("old+more+more");
  });
});
