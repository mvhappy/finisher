// Where a look's frames and an export's file may go (6A plan Task 12 review M1; 6E plan
// Decisions 16 and 17). One set of rules for both, moved here from `jobs/kinds/media.look.ts`:
// nothing is written inside the project's `.finisher/` or `assets/` (or at a state file's name,
// `project-state.ts`), or the server's data,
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
import { access, lstat, mkdir, readFile, rename, stat, writeFile } from "node:fs/promises";
import { basename, dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { FinError, type JobView, type Scope, TERMINAL_JOB_STATES } from "@finisher/contracts";
import { Effect } from "effect";
import type { DestinationProblem, ExportFile, RenderPurpose } from "@finisher/core-types";
import { testHooks } from "@finisher/fin-node";
import { finError } from "../errors.ts";
import { resolveThroughLinks } from "../fs-links.ts";
import { forClient, isBusy, ORIGINAL_FS } from "./original-fs.ts";
import { PROJECT_STATE } from "../project-state.ts";

/** Where a look's frames go when the request names no directory (6A Decision 7). */
export const LOOK_DIR = ["workspace", "shared", "look"] as const;
/** Where an export goes when the request names no file (6E Decision 17). */
export const EXPORT_DIR = ["workspace", "shared", "exports"] as const;
/** Where a QA render goes when the request names no file (6E Decision 1). */
export const QA_DIR = ["workspace", "shared", "qa"] as const;

/**
 * What of a project folder no look or export may write into or at (spec §17): its state
 * (`project-state.ts`), the folders and the state files alike (#678 review: no folder is made at a
 * state file's name, which would stand where the server reads it).
 */
const PROTECTED_DIRS = PROJECT_STATE;

/**
 * Whether names are compared case-folded (macOS, Windows). Protection errs towards refusing; it
 * never decides confinement, which asks the file system (`guard`'s `within`, by file identity). A test-hooks build
 * can simulate it elsewhere (`FIN_TEST_FOLD_PATHS=1`, read at load).
 */
const FOLD = process.platform === "win32" || process.platform === "darwin" || (testHooks !== undefined && process.env.FIN_TEST_FOLD_PATHS === "1");
const fold = (p: string): string => (FOLD ? p.toLowerCase() : p);

/** Whether `path` is `dir` or below it (both absolute, the same spelling of the volume). */
export function inside(path: string, dir: string): boolean {
  const rel = relative(fold(dir), fold(path));
  // `..drop` is a name below `dir`, not its parent (#939 review round 8).
  return rel === "" || (rel !== ".." && !rel.startsWith(`..${sep}`) && !isAbsolute(rel));
}

const errno = (e: unknown): unknown => (e as { code?: unknown }).code;

const lookRefusal = (dir: string, why: string): FinError =>
  finError("EXPORT_DESTINATION", `cannot write frames to ${dir}: ${why}`, { dir, reason: why }, "name a folder of the project's workspace, outside .finisher/ and assets/");

/** `dev:ino` of `path`, following links (for guarded roots), or `undefined` when it does not exist. */
async function identity(path: string): Promise<string | undefined> {
  try {
    const st = await ORIGINAL_FS.call(path, () => stat(path, { bigint: true }));
    return `${st.dev}:${st.ino}`;
  } catch (e) {
    if ((e as { code?: unknown }).code === "ENOENT" || (e as { code?: unknown }).code === "ENOTDIR") return undefined;
    throw e;
  }
}

/**
 * `lstat` of `path` without following links (`{ id, isDir }` or `"link"`), or `undefined` when it
 * does not exist: used on `realpath`-resolved ancestors so a folder swapped for a link after
 * resolution is refused instead of followed into a protected descendant (#1057).
 */
async function noFollowIdentity(path: string): Promise<"link" | { readonly id: string; readonly isDir: boolean } | undefined> {
  try {
    const st = await ORIGINAL_FS.call(path, () => lstat(path, { bigint: true }));
    if (st.isSymbolicLink()) return "link";
    return { id: `${st.dev}:${st.ino}`, isDir: st.isDirectory() };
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
 * links, the project's own resolved root, the nearest existing ancestor of `real` with its
 * identity, and `within` when `real` lies inside `root` by file identity (Task 14 review; #1057).
 * Every ancestor of `real` is checked with `lstat` (never following links), so a swap between
 * `resolveThroughLinks` and the identity scan is refused instead of capturing a protected
 * descendant's identity. Throws what the file system throws (unresolvable path: not writable).
 */
async function guard(
  projectDir: string,
  base: string,
  protect: ReadonlyArray<string>,
): Promise<
  | { readonly why: string }
  | {
      readonly real: string;
      readonly root: string;
      readonly nearest?: { readonly dir: string; readonly id: string };
      readonly within?: { readonly at: string; readonly id: string };
    }
> {
  const root = await ORIGINAL_FS.realpath(projectDir);
  const real = await resolveThroughLinks(base);
  for (const name of PROTECTED_DIRS) {
    if (inside(base, join(projectDir, name)) || inside(real, join(root, name))) return { why: `inside ${name}/` };
  }
  const rootMeta = await noFollowIdentity(root);
  if (rootMeta === "link" || rootMeta === undefined || !rootMeta.isDir) return { why: "project root changed during checks" };
  const guarded = new Map<string, string>();
  for (const [what, dir] of [...PROTECTED_DIRS.map((n) => [`${n}/`, join(root, n)] as const), ...protect.map((p) => ["the server's data", p] as const)]) {
    const id = await identity(dir);
    if (id !== undefined) guarded.set(id, what);
  }
  let nearest: { readonly dir: string; readonly id: string } | undefined;
  let within: { readonly at: string; readonly id: string } | undefined;
  for (const a of ancestors(real)) {
    if (basename(a).toLowerCase() === ".finisher") return { why: "inside a .finisher folder" };
    const meta = await noFollowIdentity(a);
    if (meta === "link") return { why: "changed to a link during checks" };
    if (meta === undefined) continue;
    const what = guarded.get(meta.id);
    if (what !== undefined) return { why: `inside ${what}` };
    if (nearest === undefined && meta.isDir) nearest = { dir: a, id: meta.id };
    if (within === undefined && meta.id === rootMeta.id) within = { at: a, id: rootMeta.id };
  }
  return { real, root, ...(nearest === undefined ? {} : { nearest }), ...(within === undefined ? {} : { within }) };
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
    await ORIGINAL_FS.call(base, () => mkdir(base, { recursive: true }));
    return await check();
  } catch (e) {
    // A stalled volume (#218): retryable `MEDIA_BUSY`, naming no host path.
    if (isBusy(e)) throw forClient(e);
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
  /**
   * The pinned commit root (an agent's confined export, Task 14 review; or a person's pinned
   * commit, #1057): the real `root` (the project's real root when inside the project, else the
   * nearest existing folder of the checked destination), its identity (`"<dev>:<ino>"`) and the
   * file's `path` below it, rebuilt from the ancestor that has the root's identity (so another
   * spelling of the folder on a case-insensitive volume still walks from the root). fin-shm walks
   * from `root` to it without following links and makes any missing folders relative to it.
   */
  readonly confined?: { readonly root: string; readonly rootId: string; readonly path: string };
  /** A regular file is there and `overwrite` lets the export replace it (no `problem`). */
  readonly replaces?: true;
}

/** Windows, any export with `--overwrite` and a file there: refused, at the preflight and again at the commit, until plan 6E Batch G runs the confined commit's replace on a host (#1057 ruling). */
export const replaceUnsupported = (file: ExportFile): FinError =>
  finError("EXPORT_DESTINATION", "an export does not replace a file on Windows yet", { reason: "exists", file }, "remove the existing file or export under a new name");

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
 * Preflight calls this without `create` or `pin`, making nothing. `media.render` commits pass
 * `{ pin: true }` (with `confine: true` for agents/MCP, and never `create: true`, #1057): nothing
 * is created by path here; `confined` returns the verified root (the project root inside the
 * project, else the nearest existing folder) and its identity so `fin-shm` walks and creates
 * missing folders relative to that handle without following links. `create` stays for direct
 * callers/tests that explicitly ask to pre-create the folder.
 */
export async function exportDestination(
  projectDir: string,
  out: string | null | undefined,
  purpose: RenderPurpose,
  name: string,
  overwrite: boolean,
  protect: ReadonlyArray<string> = [],
  opts: { readonly create?: boolean; readonly confine?: boolean; readonly pin?: boolean } = {},
): Promise<ExportDestination> {
  const file = out == null ? `${name}.mp4` : basename(resolve(projectDir, out));
  const asked = out == null ? join(projectDir, ...(purpose === "qaRender" ? QA_DIR : EXPORT_DIR), file) : resolve(projectDir, out);
  const lexical = reported(asked, projectDir);
  const nameOk = exportNameOk(file) && (out == null ? !/[/\\]/u.test(name) : outSpellingOk(out));
  if (!nameOk) return { path: asked, file: lexical, problem: "name" };
  const dir = dirname(asked);
  type Checked = {
    readonly real: string;
    readonly root: string;
    readonly nearest?: { readonly dir: string; readonly id: string };
    readonly within?: { readonly at: string; readonly id: string };
  };
  const check = async (): Promise<ExportDestination | Checked> => {
    const g = await guard(projectDir, dir, protect);
    if ("why" in g) return { path: asked, file: lexical, problem: "protected" };
    if (opts.confine === true && g.within === undefined) return { path: asked, file: lexical, problem: "protected" };
    return g;
  };
  let at: Checked;
  try {
    const first = await check();
    if (!("real" in first)) return first;
    at = first;
    if (opts.create === true) {
      await ORIGINAL_FS.call(dir, () => mkdir(dir, { recursive: true }));
      const again = await check();
      if (!("real" in again)) return again;
      at = again;
    }
  } catch (e) {
    // A stalled volume (#218) is no folder that cannot be written: retryable `MEDIA_BUSY`, naming no host path.
    if (isBusy(e)) throw forClient(e);
    return { path: asked, file: lexical, problem: "notWritable" };
  }
  const path = join(at.real, file);
  const wantPin = opts.confine === true || opts.pin === true;
  const confined = !wantPin
    ? undefined
    : at.within !== undefined
      ? { root: at.root, rootId: at.within.id, path: join(at.root, relative(at.within.at, at.real), file) }
      : at.nearest !== undefined
        ? { root: at.nearest.dir, rootId: at.nearest.id, path }
        : undefined;
  const found = { path, file: reported(path, at.root), ...(confined === undefined ? {} : { confined }) };
  if (!(await writable(at.real))) return { ...found, problem: "notWritable" };
  try {
    const st = await ORIGINAL_FS.lstat(path);
    if (!(st.isFile() && overwrite)) return { ...found, problem: "exists" };
    return { ...found, replaces: true };
  } catch (e) {
    if (isBusy(e)) throw forClient(e);
    if (errno(e) !== "ENOENT" && errno(e) !== "ENOTDIR") return { ...found, problem: "notWritable" };
  }
  return found;
}

/** A folder of a file command's exports (8L Decision 6) as its run and its placement see it. */
export interface ExportFolder {
  /** The folder, resolved through links. */
  readonly dir: string;
  /** How a refusal names it: project-relative inside the project, its name outside it. */
  readonly file: ExportFile;
  readonly problem?: DestinationProblem;
  /** The project's real root (what placed files are named relative to) and its identity as checked. */
  readonly root?: string;
  readonly rootId?: string;
  /**
   * Where a placement starts (8L Task 6 review): the nearest existing folder of `dir` (itself when
   * it exists) and its identity (`"<dev>:<ino>"`) as these checks saw it. The placement walks from
   * it to `dir` without following a link, making what is missing (fin-shm's confined commit), so
   * nothing swapped in after the checks redirects it.
   */
  readonly boundary?: { readonly root: string; readonly rootId: string };
  /** Whether `dir` is the project's own folder, where its state files' names are protected. */
  readonly atRoot?: boolean;
}

/**
 * Where a file command's export goes (8L Decision 6) under `exportDestination`'s rules for its
 * folder: `out` (absolute, or relative to the project folder; a trailing separator is the
 * folder's own), else `fallback` (absolute). The problems, the first that applies: `name` (`out`'s
 * folders not spelled alike on every OS), `protected` (inside `.finisher`, `assets/` or one of
 * `protect`; `confine`d, not inside the project's real folder), `notWritable`. Nothing is made:
 * the placement makes the folder from `boundary`. The files' names are the caller's (`exists`
 * and the state files' names are the placement's).
 */
export async function exportFolder(
  projectDir: string,
  out: string | null | undefined,
  fallback: string,
  protect: ReadonlyArray<string> = [],
  opts: { readonly confine?: boolean } = {},
): Promise<ExportFolder> {
  const spelled = out == null ? undefined : out.replace(/(?<=.)[/\\]+$/u, "");
  const asked = spelled === undefined ? fallback : resolve(projectDir, spelled);
  const lexical = reported(asked, projectDir);
  if (spelled !== undefined && !outSpellingOk(spelled)) return { dir: asked, file: lexical, problem: "name" };
  try {
    const g = await guard(projectDir, asked, protect);
    if ("why" in g) return { dir: asked, file: lexical, problem: "protected" };
    if (opts.confine === true && g.within === undefined) return { dir: asked, file: lexical, problem: "protected" };
    let boundary: ExportFolder["boundary"];
    for (const a of ancestors(g.real)) {
      const id = await identity(a);
      if (id === undefined) continue;
      boundary = { root: a, rootId: id };
      break;
    }
    if (boundary === undefined) return { dir: asked, file: lexical, problem: "notWritable" };
    const rootId = await identity(g.root);
    if (rootId === undefined) return { dir: asked, file: lexical, problem: "notWritable" };
    const atRoot = boundary.root === g.real && boundary.rootId === rootId;
    const found: ExportFolder = { dir: g.real, file: reported(g.real, g.root), root: g.root, rootId, boundary, atRoot };
    return (await writable(g.real)) ? found : { ...found, problem: "notWritable" };
  } catch (e) {
    // A stalled volume (#218): retryable `MEDIA_BUSY`, naming no host path.
    if (isBusy(e)) throw forClient(e);
    return { dir: asked, file: lexical, problem: "notWritable" };
  }
}

/** Whether `name` is the name of a project state file or folder (`PROJECT_STATE`), compared case-folded on every OS. */
export function isStateName(name: string): boolean {
  return PROTECTED_DIRS.some((n) => n.toLowerCase() === name.toLowerCase());
}

/** Decision 17's name of `path` (an export's placed file): project-relative under `root`, else its file name. */
export const reportedFile = (path: string, root: string): ExportFile => reported(path, root);

/** Whether the nearest existing ancestor of `dir` (resolved) is a folder this process may write into. */
async function writable(dir: string): Promise<boolean> {
  for (let cur = dir; ; cur = dirname(cur)) {
    try {
      const st = await ORIGINAL_FS.stat(cur);
      if (!st.isDirectory()) return false;
      await ORIGINAL_FS.call(cur, () => access(cur, constants.W_OK | constants.X_OK));
      return true;
    } catch (e) {
      if (isBusy(e)) throw forClient(e);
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
 * in finisherd's); `postRender` once its hook fired (Decision 19); `settled` once its job ended
 * (terminal, or gone from the store), so its hook can never run again (Task 13 delayed review).
 */
export interface ExportRecordEntry {
  readonly job: string;
  readonly path: string;
  readonly host: string;
  readonly pid: number;
  readonly root?: string;
  readonly rootId?: string;
  readonly postRender?: boolean;
  readonly settled?: boolean;
  /**
   * A file export's (8L Task 6, #942 review round 3): with `nonce`, the sweep removes exactly the
   * commit temporary of that nonce beside `path`; with `id` (and `bytes`, `blake3`), `path` itself
   * while it is that file with that content, its entry dropped once that is settled (removed,
   * gone, or another file's: left).
   */
  readonly nonce?: string;
  readonly id?: string;
  readonly bytes?: number;
  readonly blake3?: string;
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
    const { job, path, host, pid, root, rootId, postRender, settled, nonce, id, bytes, blake3 } = (typeof e === "object" && e !== null ? e : {}) as Record<string, unknown>;
    if (typeof job !== "string" || typeof path !== "string" || !isAbsolute(path)) return [];
    if (typeof host !== "string" || typeof pid !== "number" || !Number.isSafeInteger(pid) || pid <= 0) return [];
    return [
      {
        job,
        path,
        host,
        pid,
        ...(typeof root === "string" && isAbsolute(root) ? { root } : {}),
        ...(typeof rootId === "string" ? { rootId } : {}),
        ...(postRender === true ? { postRender: true } : {}),
        ...(settled === true ? { settled: true } : {}),
        ...(typeof nonce === "string" && /^[0-9]{1,20}$/u.test(nonce) ? { nonce } : {}),
        ...(typeof id === "string" && /^[0-9]+:[0-9]+$/u.test(id) ? { id } : {}),
        ...(typeof bytes === "number" && Number.isSafeInteger(bytes) && bytes >= 0 && typeof blake3 === "string" && /^[0-9a-f]{64}$/u.test(blake3) ? { bytes, blake3 } : {}),
      },
    ];
  });
}

/**
 * The entries the record keeps once it is pruned, newest last. Only **settled** entries are
 * dropped, the oldest first (Task 13 delayed review): an unsettled one is a job that may still
 * commit or rerun its hook (its `postRender` marker must hold, after a restart too) or a copy whose
 * temporary the start-up sweep may still have to remove, so it stays whatever its age. The record
 * then holds at most this many settled entries beside every unfinished export.
 */
export const MAX_EXPORT_RECORDS = 256;

/** Writes are one at a time per server data (read, change, write a temporary, rename). */
const writing = new Map<string, Promise<unknown>>();

/** Changes the record through `change`, written temp-then-rename, one change at a time per server data. */
function updateRecord(serverData: string, change: (entries: ExportRecordEntry[]) => ExportRecordEntry[]): Promise<void> {
  const prev = writing.get(serverData) ?? Promise.resolve();
  const next = prev.then(async () => {
    const entries = change(await readExportRecord(serverData));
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

/** Records (or replaces) `entry` for its job; settled entries beyond [`MAX_EXPORT_RECORDS`] are dropped, the oldest first. */
export function recordExport(serverData: string, entry: ExportRecordEntry): Promise<void> {
  return updateRecord(serverData, (all) => {
    const entries = [...all.filter((e) => e.job !== entry.job), entry];
    for (let i = 0; entries.length > MAX_EXPORT_RECORDS && i < entries.length - 1; ) {
      if (entries[i]!.settled === true) entries.splice(i, 1);
      else i++;
    }
    return entries;
  });
}

/** Drops the entries `gone` names (a removal the sweep settled). */
export function dropExports(serverData: string, gone: (e: ExportRecordEntry) => boolean): Promise<void> {
  return updateRecord(serverData, (entries) => entries.filter((e) => !gone(e)));
}

/** Marks the entries whose job `ended` says has ended (it can run no hook again): prunable from then on. */
export function settleExports(serverData: string, ended: (job: string) => boolean): Promise<void> {
  return updateRecord(serverData, (entries) => entries.map((e) => (e.settled !== true && ended(e.job) ? { ...e, settled: true } : e)));
}

/**
 * Keeps the record's `settled` marks true to the jobs (`wiring.ts`, once the engine runs): at
 * start, every unsettled entry whose job is terminal or no longer in the store (`JOB_NOT_FOUND`;
 * any other failure leaves it unsettled) is settled; then each `kind` job settles as it ends.
 */
export async function exportRecordSettler(
  serverData: string,
  engine: { readonly onDone: (listener: (job: JobView) => void) => unknown; readonly get: (id: string) => Effect.Effect<JobView, FinError> },
  kind = "media.render",
): Promise<void> {
  engine.onDone((job) => {
    if (job.kind === kind) void settleExports(serverData, (id) => id === job.id).catch(() => undefined);
  });
  const ended = new Set<string>();
  for (const e of await readExportRecord(serverData)) {
    if (e.settled === true) continue;
    const got = await Effect.runPromise(Effect.result(engine.get(e.job)));
    if (got._tag === "Success" ? TERMINAL_JOB_STATES.includes(got.success.state) : got.failure.code === "JOB_NOT_FOUND") ended.add(e.job);
  }
  if (ended.size > 0) await settleExports(serverData, (id) => ended.has(id));
}
