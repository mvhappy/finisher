// The bytes a command hook runs (7F plan Task 3; owner decision 2026-11-14; spec §9.3, §9.4):
// copies in the call's private temp `<temp>/.hook/<n>/<name>` (0700, a read root, so Linux
// executes them though the temp is no execute root).
//
// - **A project hook** runs its bound files (`bound`: its program in the project, its `file`),
//   each read once and checked against the hash its trust binds (`verifiedCopies`); a file
//   missing or changed is `HookNotRun {changed}`.
// - **A managed, user or local hook** runs a copy of its own file when that is in server data
//   (`ownFile`: its `file`, else its program), read once after the re-check (`ownCopy`), so no
//   OS grants a hook a file in server data (the Windows ACL broker never grants that protected
//   root) and it runs the same everywhere. Nothing is hashed: a person writes these layers. Such
//   a hook is one file (`moreThanOneFile`): a program in server data besides its `file`, or an
//   argument (but the one equal to `file`, which names the copy) with a `..` segment or an
//   absolute path into server data, is `unavailable` with a fix. A file outside server data
//   runs in place, granted read-only as before. Details name base names only (the notice
//   reaches the session).
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { basename, isAbsolute, join, resolve } from "node:path";
import { hashOf } from "../agent/file-cache.ts";
import { within } from "../agent/sandbox-input.ts";
import type { HookFailure, HookNotRun, ResolvedHook } from "./process.ts";

const unavailable = (detail: string): HookFailure => ({ kind: "unavailable", detail });
const changed = (detail: string): HookNotRun => ({ notRun: "changed", detail });

/** The same file by name: resolved, and case-folded on Windows. */
function same(a: string, b: string): boolean {
  const f = (p: string) => (process.platform === "win32" ? resolve(p).toLowerCase() : resolve(p));
  return f(a) === f(b);
}

const inData = (p: string, serverData: string) => within(resolve(p), resolve(serverData));

/** A program given by a path, not `node`. */
const programPath = (h: ResolvedHook): string | undefined => ("path" in h.program && h.program.node !== true ? h.program.path : undefined);

/**
 * A project hook's bound files, each read once, checked against its bound hash and written to
 * `<tmp>/.hook/<n>/<name>` (0700): resolved path → the copy. A file missing or changed is
 * `HookNotRun`.
 */
export async function verifiedCopies(h: ResolvedHook, tmp: string): Promise<Map<string, string> | HookNotRun> {
  const copies = new Map<string, string>();
  let n = 0;
  for (const [path, hash] of Object.entries(h.bound ?? {})) {
    let bytes: Buffer;
    try {
      bytes = await readFile(path);
    } catch {
      return changed(`${basename(path)} cannot be read since it was trusted`);
    }
    if (hashOf(bytes) !== hash) return changed(`${basename(path)} changed since it was trusted`);
    const dir = join(tmp, ".hook", String(n++));
    await mkdir(dir, { recursive: true, mode: 0o700 });
    const copy = join(dir, basename(path));
    await writeFile(copy, bytes, { mode: 0o700, flag: "wx" });
    copies.set(path, copy);
  }
  return copies;
}

/** The file in server data a managed, user or local hook runs a copy of: its `file`, else its program; none when neither is there. */
export function ownFile(h: ResolvedHook, serverData: string): string | undefined {
  const program = programPath(h);
  if (h.file !== undefined) return inData(h.file, serverData) ? h.file : undefined;
  return program !== undefined && inData(program, serverData) ? program : undefined;
}

/**
 * A managed, user or local hook's own file in server data (`ownFile`), read once and written to
 * `<tmp>/.hook/0/<name>` (0700): its path (and the program's, when that is the same file) → the
 * copy. A file that cannot be read is `unavailable`, named by its base name.
 */
export async function ownCopy(h: ResolvedHook, serverData: string, tmp: string): Promise<Map<string, string> | HookFailure> {
  const path = ownFile(h, serverData);
  if (path === undefined) return new Map();
  let bytes: Buffer;
  try {
    bytes = await readFile(path);
  } catch (e) {
    const code = (e as NodeJS.ErrnoException | null)?.code;
    return unavailable(`the hook's file ${basename(path)} cannot be read${typeof code === "string" ? ` (${code})` : ""}`);
  }
  const dir = join(tmp, ".hook", "0");
  await mkdir(dir, { recursive: true, mode: 0o700 });
  const copy = join(dir, basename(path));
  await writeFile(copy, bytes, { mode: 0o700, flag: "wx" });
  const program = programPath(h);
  return new Map([[path, copy], ...(program !== undefined && program !== path && same(program, path) ? [[program, copy] as [string, string]] : [])]);
}

/** Why a managed, user or local hook is not one file (see the module docs), or `undefined`. */
export function moreThanOneFile(h: ResolvedHook, serverData: string): HookFailure | undefined {
  const spec = h.spec;
  if (spec === undefined) return undefined;
  const one = "a managed, user or local hook is one file, run as a copy from its private temp";
  const program = programPath(h);
  if (program !== undefined && h.file !== undefined && !same(program, h.file) && inData(program, serverData)) {
    return unavailable(`hook "${h.id}" is two files, its program ${basename(program)} and its file ${basename(h.file)}: ${one} (fix: drop file so the program is the hook's file, or run the file with node)`);
  }
  for (const [i, a] of spec.run.slice(1).entries()) {
    // The argument equal to `file` is replaced by the copy that runs.
    if (spec.file !== undefined && a === spec.file) continue;
    const up = a.split(/[\\/]/).includes("..");
    if (up || (isAbsolute(a) && inData(a, serverData))) {
      return unavailable(`hook "${h.id}": its argument ${i + 1} ${up ? "has a .. segment" : "names a file in server data"}: ${one} (fix: put what it reads into the hook's file, or keep it outside server data)`);
    }
  }
  return undefined;
}
