// #396 (review should-fix c): the note's folder is made and its file written by two native calls
// (fin-node's `mkdirBeneath`, then `createBeneath`), both rooted at the project folder as the
// registry opened it and walked one folder handle at a time from it. A session that swaps
// `workspace` for a link (a junction on Windows) to a tree with the same names between the two
// calls gets no file there: the write meets the link on its walk and is refused. The swap is made
// at that boundary, after the real `mkdirBeneath` returns. (The Rust twins, a held-handle test
// and a Windows junction test, are in `fin-probe`'s `create.rs`.)
//
// #620: the project folder itself replaced by another folder with the same names, just before
// either native call (where an `lstat` check before them would have passed), takes no note: each
// call compares the root's recorded identity with the handle it opened.
import { existsSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, renameSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Principal } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { trustRoot } from "../src/project-root.ts";
import { DIR_LINK } from "./support/link-or-skip.ts";

let beforeMkdir: (() => void) | undefined;
let afterMkdir: (() => void) | undefined;
vi.mock("@finisher/fin-node", async (importOriginal) => {
  const real = await importOriginal<typeof import("@finisher/fin-node")>();
  const mkdirBeneath: typeof real.mkdirBeneath = async (root, path, expect) => {
    beforeMkdir?.();
    await real.mkdirBeneath(root, path, expect);
    afterMkdir?.();
  };
  return { ...real, mkdirBeneath };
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
  beforeMkdir = undefined;
  afterMkdir = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

test("workspace_swapped_between_folder_and_file_writes_nothing_outside", async () => {
  const project = join(tmp, "P");
  const outside = join(tmp, "outside");
  const notes = (top: string) => join(top, S, "notes");
  mkdirSync(join(project, "workspace"), { recursive: true });
  mkdirSync(notes(outside), { recursive: true });
  afterMkdir = () => {
    afterMkdir = undefined;
    renameSync(join(project, "workspace"), join(project, "moved"));
    symlinkSync(outside, join(project, "workspace"), DIR_LINK);
  };
  const root = await trustRoot(project);
  const appended: unknown[] = [];
  const deps = {
    store: { get: () => ({ id: S, projectId: P }), activeRun: () => "r1", runs: () => [], notes: { count: () => 0 } },
    rootOf: async () => root,
    append: async (n: unknown) => (appended.push(n), { node: { id: "n1" } }),
  } as unknown as NoteDeps;
  const who = { kind: "agent", id: S } as Principal;
  const exit = await Effect.runPromiseExit(agentNote(deps, who, { projectId: P, text: "note" }));
  expect(afterMkdir, "the swap ran").toBeUndefined();
  expect(Exit.isFailure(exit) ? JSON.stringify(exit.cause) : "succeeded").toContain("PATH_NOT_ALLOWED");
  expect(readdirSync(notes(outside))).toEqual([]);
  expect(readdirSync(notes(join(project, "moved")))).toEqual([]);
  expect(appended).toEqual([]);
});

/** `agentNote`'s deps over the project folder's root as the registry took it. */
async function depsOf(project: string, appended: unknown[]): Promise<NoteDeps> {
  const root = await trustRoot(project);
  return {
    store: { get: () => ({ id: S, projectId: P }), activeRun: () => "r1", runs: () => [], notes: { count: () => 0 } },
    rootOf: async () => root,
    append: async (n: unknown) => (appended.push(n), { node: { id: "n1" } }),
  } as unknown as NoteDeps;
}

test("project_folder_replaced_just_before_either_call_takes_no_note", async () => {
  const project = join(tmp, "P");
  const standIn = join(tmp, "standIn");
  const notes = (top: string) => join(top, "workspace", S, "notes");
  for (const at of ["mkdir", "create"] as const) {
    rmSync(project, { recursive: true, force: true });
    rmSync(join(tmp, "moved"), { recursive: true, force: true });
    mkdirSync(join(project, "workspace"), { recursive: true });
    mkdirSync(notes(standIn), { recursive: true });
    const appended: unknown[] = [];
    const deps = await depsOf(project, appended);
    // Another folder with the same names takes the project folder's place.
    const swap = () => {
      renameSync(project, join(tmp, "moved"));
      renameSync(standIn, project);
    };
    if (at === "mkdir") beforeMkdir = () => ((beforeMkdir = undefined), swap());
    else afterMkdir = () => ((afterMkdir = undefined), swap());
    const exit = await Effect.runPromiseExit(agentNote(deps, { kind: "agent", id: S } as Principal, { projectId: P, text: "note" }));
    expect(beforeMkdir ?? afterMkdir, `${at}: the swap ran`).toBeUndefined();
    const error = Exit.isFailure(exit) ? JSON.stringify(exit.cause) : "succeeded";
    expect(error, at).toContain("PATH_NOT_ALLOWED");
    expect(error, at).toContain("projectReplaced");
    // The details name the project folder the server opened, nothing else.
    expect(error, at).toContain(JSON.stringify(project).slice(1, -1));
    expect(readdirSync(notes(project)), at).toEqual([]);
    expect(existsSync(join(tmp, "moved", "workspace", S, "notes", "0001.md")), at).toBe(false);
    expect(appended, at).toEqual([]);
    // Put back for the next round: the stand-in returns to its place.
    renameSync(project, standIn);
  }
});
