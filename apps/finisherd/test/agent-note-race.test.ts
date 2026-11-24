// #396 (2): the notes folder is made beneath the project folder on open handles, never by full
// path. A session that swaps its own folder for a link out of the workspace after the server
// looked at it gets no empty `notes` folder where the link leads. The swap is made at the window
// a path-checked mkdir would leave open: right after the session folder's `lstat`.
import { mkdirSync, mkdtempSync, readdirSync, realpathSync, renameSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Principal } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

let onLstat: ((path: string) => void) | undefined;
vi.mock("node:fs/promises", async (importOriginal) => {
  const real = await importOriginal<typeof import("node:fs/promises")>();
  const lstat = (async (path: string, ...rest: unknown[]) => {
    const st = await (real.lstat as (p: string, ...r: unknown[]) => Promise<unknown>)(path, ...rest);
    onLstat?.(String(path));
    return st;
  }) as typeof real.lstat;
  return { ...real, lstat, default: { ...real, lstat } };
});

const { agentNote } = await import("../src/agent/notes.ts");
type NoteDeps = Parameters<typeof agentNote>[0];

const S = "01sess000000000000000000aa";
const P = "01proj000000000000000000aa";
let tmp: string;

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-note-race-")));
});
afterEach(() => {
  onLstat = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

test("a_session_folder_swapped_for_a_link_makes_no_folder_outside", async () => {
  const project = join(tmp, "P");
  const outside = join(tmp, "outside");
  const own = join(project, "workspace", S);
  mkdirSync(own, { recursive: true });
  mkdirSync(outside);
  onLstat = (path) => {
    if (path !== own) return;
    onLstat = undefined;
    renameSync(own, `${own}.moved`);
    symlinkSync(outside, own, "dir");
  };
  const deps = {
    store: { get: () => ({ id: S, projectId: P }), activeRun: () => "r1", runs: () => [], notes: { count: () => 0 } },
    dirOf: () => project,
    append: async () => ({ node: { id: "n1" } }),
  } as unknown as NoteDeps;
  const who = { kind: "agent", id: S } as Principal;
  const exit = await Effect.runPromiseExit(agentNote(deps, who, { projectId: P, text: "note" }));
  expect(readdirSync(outside)).toEqual([]);
  // Either refused (the link is met on the way) or written in the folder the handle holds.
  if (Exit.isFailure(exit)) expect(JSON.stringify(exit.cause)).toContain("PATH_NOT_ALLOWED");
});
