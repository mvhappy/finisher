// Where a look's frames and an export's file may go (6A plan Task 12 review M1; 6E plan
// Decisions 16 and 17). One set of rules for both, moved here from `jobs/kinds/media.look.ts`:
// nothing is written inside the project's `.finisher/` or `assets/`, or the server's data,
// however the destination is spelled (names compared case-folded, and every ancestor of the
// resolved destination compared by `(dev, ino)` against the protected folders).
//
// - `lookDestination` (unchanged in behaviour): a look's folder, made if need be, or
//   `EXPORT_DESTINATION`.
// - `exportDestination`: an export's file. It answers the problem instead of throwing, so the
//   preflight lists it beside every other refusal; it makes nothing unless asked (`create`, the
//   commit's own call), so a `fin render --check` leaves the project as it was.
// - The commit temporaries' record and the start-up sweep (Decision 16): before each copy the
//   kind records the destination, its host and its own pid in `<server-data>/media/exports.json`;
//   at start every `.<name>.fin-shm-<pid>-<n>.tmp` beside a destination this host recorded, with
//   the recorded pid, whose process is gone is removed (a `finisherd` killed mid-copy leaves one).
//   Nothing else is: on a shared folder another host's temporary has another host's pid.
import { constants } from "node:fs";
import { access, lstat, mkdir, readdir, readFile, readlink, realpath, rename, stat, unlink, writeFile } from "node:fs/promises";
import { hostname } from "node:os";
import { basename, dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { FinError, type Scope } from "@finisher/contracts";
import type { DestinationProblem, ExportFile, RenderPurpose } from "@finisher/core-types";
import { finError } from "../errors.ts";

/** Where a look's frames go when the request names no directory (6A Decision 7). */
export const LOOK_DIR = ["workspace", "shared", "look"] as const;
/** Where an export goes when the request names no file (6E Decision 17). */
export const EXPORT_DIR = ["workspace", "shared", "exports"] as const;
/** Where a QA render goes when the request names no file (6E Decision 1). */
export const QA_DIR = ["workspace", "shared", "qa"] as const;

/** Directories of a project folder that no look or export may write into (spec §17). */
const PROTECTED_DIRS = [".finisher", "assets"] as const;

const FOLD = process.platform === "win32" || process.platform === "darwin";
const fold = (p: string): string => (FOLD ? p.toLowerCase() : p);

/** Whether `path` is `dir` or below it (both absolute, the same spelling of the volume). */
export function inside(path: string, dir: string): boolean {
  const rel = relative(fold(dir), fold(path));
  return rel === "" || (!rel.startsWith("..") && !isAbsolute(rel));
}

const errno = (e: unknown): unknown => (e as { code?: unknown }).code;

/** How many links a destination's path may pass through while it is resolved (Linux's `MAXSYMLINKS`). */
const MAX_LINKS = 40;

const lookRefusal = (dir: string, why: string): FinError =>
  finError("EXPORT_DESTINATION", `cannot write frames to ${dir}: ${why}`, { dir, reason: why }, "name a folder of the project's workspace, outside .finisher/ and assets/");

/**
 * `path` resolved through links: its deepest existing ancestor's real path with the rest
 * appended. A **dangling link** on the way is followed to where it points (resolved from its own
 * folder), so a link to a protected folder that does not exist yet still resolves into it; more
 * than [`MAX_LINKS`] of them, or a loop, is `ELOOP`.
 */
async function resolveThroughLinks(path: string, hops = 0): Promise<string> {
  const rest: string[] = [];
  let cur = path;
  for (;;) {
    try {
      return join(await realpath(cur), ...rest.reverse());
    } catch (e) {
      if (errno(e) !== "ENOENT") throw e;
      const target = await readlink(cur).catch(() => undefined);
      if (target !== undefined) {
        if (hops >= MAX_LINKS) throw Object.assign(new Error(`more than ${MAX_LINKS} links resolving ${path}`), { code: "ELOOP" });
        return resolveThroughLinks(join(resolve(await realpath(dirname(cur)), target), ...rest.reverse()), hops + 1);
      }
      const parent = resolve(cur, "..");
      if (parent === cur) throw e;
      rest.push(basename(cur));
      cur = parent;
    }
  }
}

/** `dev:ino` of `path`, following links (a link answers its target's identity), or `undefined` when it does not exist. */
async function identity(path: string): Promise<string | undefined> {
  try {
    const st = await stat(path, { bigint: true });
    return `${st.dev}:${st.ino}`;
  } catch (e) {
    if ((e as { code?: unknown }).code === "ENOENT" || (e as { code?: unknown }).code === "ENOTDIR") return undefined;
    throw e;
  }
}

/** `dir` and every directory above it, nearest first. */
function ancestors(dir: string): string[] {
  const out: string[] = [];
  for (let cur = dir; ; cur = resolve(cur, "..")) {
    out.push(cur);
    if (resolve(cur, "..") === cur) return out;
  }
}

/**
 * Whether the folder `base` (absolute) is protected: the reason, or the folder resolved through
 * links and the project's own resolved root. Throws what the file system throws (a path that
 * cannot be resolved: not writable).
 */
async function guard(projectDir: string, base: string, protect: ReadonlyArray<string>): Promise<{ readonly why: string } | { readonly real: string; readonly root: string }> {
  const root = await realpath(projectDir);
  const real = await resolveThroughLinks(base);
  for (const name of PROTECTED_DIRS) {
    if (inside(base, join(projectDir, name)) || inside(real, join(root, name))) return { why: `inside ${name}/` };
  }
  const guarded = new Map<string, string>();
  for (const [what, dir] of [...PROTECTED_DIRS.map((n) => [`${n}/`, join(root, n)] as const), ...protect.map((p) => ["the server's data", p] as const)]) {
    const id = await identity(dir);
    if (id !== undefined) guarded.set(id, what);
  }
  for (const a of ancestors(real)) {
    if (basename(a).toLowerCase() === ".finisher") return { why: "inside a .finisher folder" };
    const id = await identity(a);
    const what = id === undefined ? undefined : guarded.get(id);
    if (what !== undefined) return { why: `inside ${what}` };
  }
  return { real, root };
}

/**
 * Where a look's frames go: `outDir` (absolute, or relative to the project folder), else
 * `workspace/shared/look/`; created if need be. Refused (`EXPORT_DESTINATION`) when:
 * - it lies inside `.finisher/` or `assets/` of the project, spelled or resolved through links
 *   (compared by name, and by `(dev, ino)` against the protected folders and **every ancestor** of
 *   the resolved destination, so a case-folded name on a case-insensitive volume, an 8.3 name, a
 *   junction or a bind mount cannot get around the names);
 * - any ancestor of the resolved destination is named `.finisher` (case-folded, whatever the
 *   volume), or is one of `protect` (the server's data);
 * - it cannot be made (review M1).
 */
export async function lookDestination(projectDir: string, outDir: string | null | undefined, protect: ReadonlyArray<string> = []): Promise<string> {
  const base = outDir == null ? join(projectDir, ...LOOK_DIR) : resolve(projectDir, outDir);
  const check = async (): Promise<string> => {
    const g = await guard(projectDir, base, protect);
    if ("why" in g) throw lookRefusal(base, g.why);
    return g.real;
  };
  try {
    await check();
    await mkdir(base, { recursive: true });
    return await check();
  } catch (e) {
    if (e instanceof FinError) throw e;
    const cause = (e as { code?: unknown }).code;
    throw lookRefusal(base, typeof cause === "string" ? cause : "not writable");
  }
}

/** An export's destination as the preflight and the commit see it. */
export interface ExportDestination {
  /** The absolute file, its folder resolved through links (the commit's target). */
  readonly path: string;
  /** How reports, hooks and the journal name it (Decision 17): never a path outside the project. */
  readonly file: ExportFile;
  /** What stands in the way, when anything does (`EXPORT_DESTINATION`'s reason). */
  readonly problem?: DestinationProblem;
}

/** C0 and C1 controls, DEL, and the bidirectional controls (a name that reads other than it is). */
const CONTROL = /[\u0000-\u001f\u007f-\u009f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/u;
const CONTROLS = new RegExp(CONTROL.source, "gu");
/** Characters Windows refuses in a name, refused on every OS (a project folder moves between them); on NTFS `assets:x.mp4` names a stream of `assets`. */
const WINDOWS_CHARS = /[<>:"|?*]/u;
/** Windows' reserved device names, with any extension (`CON.mp4` is `CON`). */
const RESERVED = /^(con|prn|aux|nul|com[0-9\u00b9\u00b2\u00b3]|lpt[0-9\u00b9\u00b2\u00b3]|conin\$|conout\$)\s*(\.|$)/iu;

/**
 * The longest export file name, in bytes: the commit's temporary (`fin_shm::temp_name`,
 * `.<name>.fin-shm-<pid>-<n>.tmp`, with a `u32` pid and a `u64` counter at their longest) must
 * still fit a 255-byte name: 210.
 */
export const EXPORT_NAME_MAX = 255 - Buffer.byteLength(`..fin-shm-${2 ** 32 - 1}-${2n ** 64n - 1n}.tmp`);

/**
 * Whether a file name is one an export may take: no separator, no control character, none of
 * Windows' `<>:"|?*`, not a reserved Windows name, at most [`EXPORT_NAME_MAX`] bytes, ending in
 * `.mp4` (any case), and not hidden (a leading dot is the commit temporaries' form,
 * `.<name>.fin-shm-…`).
 */
export function exportNameOk(file: string): boolean {
  return (
    /\.mp4$/iu.test(file) &&
    file.length > ".mp4".length &&
    !file.startsWith(".") &&
    !/[/\\]/u.test(file) &&
    !CONTROL.test(file) &&
    !WINDOWS_CHARS.test(file) &&
    !RESERVED.test(file) &&
    Buffer.byteLength(file) <= EXPORT_NAME_MAX
  );
}

/**
 * Whether `out`'s folders are spelled so every OS reads them alike: no control character, no
 * trailing separator (`x.mp4/`), and no folder name holding one of `<>:"|?*` or ending in a dot
 * or a space (Windows strips those); `.` and `..` are the path's own. On Windows the drive
 * (`C:`) is the root's, not a name.
 */
function outSpellingOk(out: string): boolean {
  if (CONTROL.test(out) || /[/\\]$/u.test(out)) return false;
  const rest = process.platform === "win32" ? out.replace(/^[A-Za-z]:(?=[/\\])/u, "") : out;
  return rest
    .split(/[/\\]/u)
    .filter((c) => c !== "" && c !== "." && c !== "..")
    .every((c) => !WINDOWS_CHARS.test(c) && !/[. ]$/u.test(c));
}

/** Decision 17's form of `path`: project-relative inside the project, the file name outside it. */
function reported(path: string, root: string): ExportFile {
  const clean = (s: string): string => s.replace(CONTROLS, "\ufffd");
  if (inside(path, root)) return { external: false, path: clean(relative(root, path).split(sep).join("/")) };
  return { external: true, name: clean(basename(path)) };
}

/**
 * Where an export of `purpose` goes and what stands in the way (Decision 17): `out` (absolute, or
 * relative to the project folder), else `workspace/shared/exports/<name>.mp4`
 * (`workspace/shared/qa/` for a QA render); `name` is the default's stem
 * (`<timeline>-<template>`). The problems, the first that applies:
 * - `name`: the file name is not [`exportNameOk`], or `out`'s folders are not spelled alike on
 *   every OS (`outSpellingOk`);
 * - `protected`: the folder is inside `.finisher`, `assets/` or one of `protect` (the server's
 *   data), by `lookDestination`'s rules; or, `confine`d (an agent's or an MCP principal's export,
 *   review B1), its real folder (links followed) is not inside the project's real folder;
 * - `notWritable`: the folder cannot be resolved, its nearest existing ancestor is not a folder
 *   this process may write, or (with `create`) it cannot be made;
 * - `exists`: something is there, unless it is a regular file and `overwrite` is set (a folder or
 *   a link is never replaced).
 * Without `create` nothing is made or changed (the preflight); with it the folder is made and the
 * rules checked again after (the commit, Task 13), so a folder swapped for a link between the
 * preflight and the commit is caught there.
 */
export async function exportDestination(
  projectDir: string,
  out: string | null | undefined,
  purpose: RenderPurpose,
  name: string,
  overwrite: boolean,
  protect: ReadonlyArray<string> = [],
  opts: { readonly create?: boolean; readonly confine?: boolean } = {},
): Promise<ExportDestination> {
  const file = out == null ? `${name}.mp4` : basename(resolve(projectDir, out));
  const asked = out == null ? join(projectDir, ...(purpose === "qaRender" ? QA_DIR : EXPORT_DIR), file) : resolve(projectDir, out);
  const lexical = reported(asked, projectDir);
  const nameOk = exportNameOk(file) && (out == null ? !/[/\\]/u.test(name) : outSpellingOk(out));
  if (!nameOk) return { path: asked, file: lexical, problem: "name" };
  const dir = dirname(asked);
  const check = async (): Promise<ExportDestination | { readonly real: string; readonly root: string }> => {
    const g = await guard(projectDir, dir, protect);
    if ("why" in g || (opts.confine === true && !inside(g.real, g.root))) return { path: asked, file: lexical, problem: "protected" };
    return g;
  };
  let at: { readonly real: string; readonly root: string };
  try {
    const first = await check();
    if (!("real" in first)) return first;
    at = first;
    if (opts.create === true) {
      await mkdir(dir, { recursive: true });
      const again = await check();
      if (!("real" in again)) return again;
      at = again;
    }
  } catch {
    return { path: asked, file: lexical, problem: "notWritable" };
  }
  const path = join(at.real, file);
  const found = { path, file: reported(path, at.root) };
  if (!(await writable(at.real))) return { ...found, problem: "notWritable" };
  try {
    const st = await lstat(path);
    if (!(st.isFile() && overwrite)) return { ...found, problem: "exists" };
  } catch (e) {
    if (errno(e) !== "ENOENT" && errno(e) !== "ENOTDIR") return { ...found, problem: "notWritable" };
  }
  return found;
}

/** Whether the nearest existing ancestor of `dir` (resolved) is a folder this process may write into. */
async function writable(dir: string): Promise<boolean> {
  for (let cur = dir; ; cur = dirname(cur)) {
    try {
      const st = await stat(cur);
      if (!st.isDirectory()) return false;
      await access(cur, constants.W_OK | constants.X_OK);
      return true;
    } catch (e) {
      if (errno(e) !== "ENOENT" || dirname(cur) === cur) return false;
    }
  }
}

/**
 * The scopes a `media.render` call needs (Decision 17): reading the project and submitting a job;
 * naming `out` writes where the caller chooses, and `overwrite` replaces a file, so either takes
 * `project.write` too (as `fin look --out`, 6A-2 review M1; Task 14 review S1). Task 14's row in
 * `packages/contracts/src/scopes.ts` must answer the same (its test compares them).
 */
export function exportScopes(out: string | null | undefined, overwrite = false): ReadonlyArray<Scope> {
  return out == null && !overwrite ? ["project.read", "jobs.submit"] : ["project.read", "jobs.submit", "project.write"];
}

// ---- The commit temporaries (Decision 16) ----

/** `<server-data>/media/exports.json`: the destinations an export commit copied (or will copy) to. */
export const EXPORTS_RECORD = ["media", "exports.json"] as const;

/**
 * One export commit: its job and absolute destination, and the host and process that copy into
 * it (`os.hostname()`, `process.pid`: fin-shm names its temporary after the process, napi runs
 * in finisherd's); `postRender` once its hook fired (Decision 19).
 */
export interface ExportRecordEntry {
  readonly job: string;
  readonly path: string;
  readonly host: string;
  readonly pid: number;
  readonly postRender?: boolean;
}

/** The recorded entries, in the order recorded; none when the record is missing or unusable (an entry without its host and pid is left out). */
export async function readExportRecord(serverData: string): Promise<ExportRecordEntry[]> {
  let raw: unknown;
  try {
    raw = JSON.parse(await readFile(join(serverData, ...EXPORTS_RECORD), "utf8"));
  } catch {
    return [];
  }
  const list = typeof raw === "object" && raw !== null ? (raw as { exports?: unknown }).exports : undefined;
  if (!Array.isArray(list)) return [];
  return list.flatMap((e: unknown) => {
    const { job, path, host, pid, postRender } = (typeof e === "object" && e !== null ? e : {}) as Record<string, unknown>;
    if (typeof job !== "string" || typeof path !== "string" || !isAbsolute(path)) return [];
    if (typeof host !== "string" || typeof pid !== "number" || !Number.isSafeInteger(pid) || pid <= 0) return [];
    return [{ job, path, host, pid, ...(postRender === true ? { postRender: true } : {}) }];
  });
}

/**
 * The most entries the record keeps, newest last (Task 13 prunes the oldest when it records one):
 * an entry matters only while its job may still commit (its `postRender` flag, a rerun after a
 * restart) or its copy may have left a temporary (the start-up sweep), so the oldest go first.
 */
export const MAX_EXPORT_RECORDS = 256;

/** Writes are one at a time per server data (read, change, write a temporary, rename). */
const writing = new Map<string, Promise<unknown>>();

/** Records (or replaces) `entry` for its job, written temp-then-rename; the oldest beyond [`MAX_EXPORT_RECORDS`] are dropped. */
export function recordExport(serverData: string, entry: ExportRecordEntry): Promise<void> {
  const prev = writing.get(serverData) ?? Promise.resolve();
  const next = prev.then(async () => {
    const entries = (await readExportRecord(serverData)).filter((e) => e.job !== entry.job);
    entries.push(entry);
    entries.splice(0, Math.max(0, entries.length - MAX_EXPORT_RECORDS));
    const target = join(serverData, ...EXPORTS_RECORD);
    await mkdir(dirname(target), { recursive: true });
    const tmp = `${target}.${process.pid}.tmp`;
    await writeFile(tmp, `${JSON.stringify({ version: 1, exports: entries })}\n`, { mode: 0o600 });
    await rename(tmp, target);
  });
  const settled = next.catch(() => undefined);
  writing.set(serverData, settled);
  void settled.then(() => {
    if (writing.get(serverData) === settled) writing.delete(serverData);
  });
  return next;
}

/** Whether process `pid` runs (`EPERM`: it does, as someone else). This process never counts: the sweep runs at start, before any commit. */
function pidAlive(pid: number): boolean {
  if (pid === process.pid) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (e) {
    return errno(e) === "EPERM";
  }
}

const escapeRe = (s: string): string => s.replace(/[.*+?^${}()|[\]\\]/gu, "\\$&");

/**
 * Removes the commit temporaries of this host's recorded copies whose process no longer runs:
 * beside each destination this host recorded, the regular files named
 * `.<name>.fin-shm-<recorded pid>-<n>.tmp` (`fin_shm`'s form), and answers the paths removed. A
 * temporary with another pid (another host copying into a shared folder, or another process) is
 * never touched. Run once at start, before any export commits; a folder that is gone is skipped.
 */
export async function sweepExportTemporaries(serverData: string, alive: (pid: number) => boolean = pidAlive): Promise<string[]> {
  const removed: string[] = [];
  const seen = new Set<string>();
  const here = hostname();
  for (const { path, host, pid } of await readExportRecord(serverData)) {
    const key = `${pid}:${path}`;
    if (host !== here || seen.has(key) || alive(pid)) continue;
    seen.add(key);
    const temp = new RegExp(`^\\.${escapeRe(basename(path))}\\.fin-shm-${pid}-\\d+\\.tmp$`, "u");
    const dir = dirname(path);
    let names: string[];
    try {
      names = await readdir(dir);
    } catch {
      continue;
    }
    for (const n of names.sort()) {
      if (!temp.test(n)) continue;
      const p = join(dir, n);
      try {
        if (!(await lstat(p)).isFile()) continue;
        await unlink(p);
        removed.push(p);
      } catch {
        // Gone meanwhile, or not ours to remove: left, and listed by Task 23's residual.
      }
    }
  }
  return removed;
}
