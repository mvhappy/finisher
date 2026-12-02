// A file export's placement (8L Task 6, Decision 6). The plugin writes its declared files to the
// job's `out/`; after its process exited the host places them.
//
// Threat model (#939 review rounds 2-3, the reviewer's ruling):
// - Trusted: the host, and anyone with write access to the project's own folder (its owner):
//   they can write `assets/` directly, so a race by them gains nothing and is not defended.
// - The adversary: a sandboxed agent, which may write only `workspace/<its session>/` and
//   `workspace/shared/` (agent §5.6), and may create, swap, rename and edit anything there while
//   an export runs. A plugin has no write access to the project (its process has exited before
//   the placement).
// - The goal (refined in round 3): (a) no export creates, writes, moves or deletes anything
//   outside agent-writable space or outside where its principal may export, nor anything in a
//   protected place (`.finisher/`, `assets/`, the server's data, the project's state files),
//   whatever an agent does; (b) inside agent-writable space an agent racing renames and swaps can
//   only affect files it can already write: the answer and the record are accurate as of the
//   placement on a best-effort basis there, and a race may leave them describing a file the agent
//   then controls. An agent can rename only between folders it can write, so a held folder handle
//   never leaves agent-writable space. Never answered: a success with an identity known to be
//   wrong (a move is a refusal or the file it placed).
// - Races accepted under (b): a folder on the way (`workspace/shared/drop`) moved into the agent's
//   own session before the native write (the file lands where the agent can write anyway); the
//   stage swapped after its handle was checked and before the rename by name (a folder swapped in
//   is moved and refused `changed`; fin-shm checks what the name holds after a rename, and after a
//   copy's rename, and refuses `changed` when it is not the file moved or written: publishing the
//   open handle itself, `linkat` of `/proc/self/fd/N`, is not done); a replay's identity check
//   (`lstat`) and its hash check reading two different files swapped between them; a terminal
//   clean-up's identity check and its unlink by name meeting a file the agent swapped in (it can
//   delete only what the agent put in its own folder). The start-up sweep of commit temporaries
//   never follows a link out of a recorded folder (`sweepExportTemporaries`), and every name it
//   removes has the temporaries' form with this server's dead pid.
// - Not protected places (round 7): a folder named `.finisher` an agent makes inside its own
//   workspace is agent-writable space; the protected places are the project's own `.finisher/`,
//   `assets/`, state files and the server's data, none of which an agent can rename into. The
//   lexical refusal of any `.finisher` name on a destination stays, as a guard on spellings.
//
// 1. The destination (`exportTarget` at the run, before any job; `where` again at the placement):
//    a person's `out` (absolute, or relative to the project folder) or
//    `workspace/shared/exports/<plugin-local>/` (`<plugin-local>` the id's name: `@pub/subs` →
//    `subs`), under `exportDestination`'s rules for a folder (`exportFolder`: not inside
//    `.finisher/`, `assets/` or the server's data, however it is spelled; `EXPORT_DESTINATION
//    {reason: protected | name | notWritable}`). An agent's stays in its own session's folder or
//    `workspace/shared/`, with no link below it (`PATH_NOT_ALLOWED {reason}`). Resolved once, at
//    this check, and never again (#939 review round 6): a person's destination is resolved one
//    component at a time (`canonicalOf`), an owner's link followed, a link lying in agent-writable
//    space (`workspace/<any session>/…`, `workspace/shared/…`) refused, whether it leads in or out
//    of the project (`EXPORT_DESTINATION {reason: linkedFolder}`). The canonical folder travels in
//    the job's host-only state, never its params: inside the project as its names from the
//    project's own folder (`parts`), outside it as its canonical path (`abs`); the placement walks
//    exactly those, so a link appearing on them later is refused. Every name walked is held to
//    the protected names: never a `.finisher` (any case), nor a state file's or folder's name
//    first, nor inside the server's data. On Windows no name requested, nor of a link's target
//    followed, may have the 8.3 short-name form (`EXPORT_DESTINATION {reason: shortName}`, round
//    9): another spelling of a folder, which neither the walk nor the agent-space check matches.
// 2. The outputs (`pluginFileOutputs`, after exit): each declared file in `out/` by fin-shm's
//    rule 1, the declared size and a declared type's extension, nothing else there
//    (`FILE_OUTPUT_INVALID {file, reason}`); nothing is placed unless all pass. `out/` stays whole
//    until the job ends (every first move copies), so a re-run can always place again.
// 3. Confinement: every move is fin-shm's confined, no-replace commit walked from the project's
//    own folder (the owner's: opened without following a link, held to the identity the checks
//    saw), one component at a time with `O_NOFOLLOW | O_DIRECTORY` (a missing folder made with
//    `mkdirat`; on Windows every folder below the root is opened or made relative to its parent's
//    handle with `NtCreateFile`, never by path), the move made relative to the folder walked. A
//    link at any component is refused (`EXPORT_DESTINATION {reason: protected}`), so the folders
//    walked are exactly the destination's names: those are held to the protected names (the first
//    component is never a state file's or folder's name, case-folded) and, for an agent, must pass
//    through `workspace/<its session>/` or `workspace/shared/`. A person's folder outside the
//    project is walked from the file system's root through its canonical path. A folder renamed
//    after the walk while its handle is held moves only within agent-writable space: the file
//    lands there, which the agent could have written anyway.
// 4. Each file is placed in two moves:
//    - `stage`: copied from `out/` (the source kept) to `.<job>-<i>.fin-export.fin-shm-<pid>-<k>.tmp`,
//      a name of this job and process in the destination folder and of the form the start-up sweep
//      of commit temporaries removes (`exports.json`: the stage and the copy's own temporary are
//      registered before the move, and stay until the job's entries are settled). The answer is
//      the stage's identity, from the handle written.
//    - `place`: the stage renamed, never over a file, to `<name>` (taken: `<stem>-<n>.<ext>`, n =
//      1, 2, …; `exists` past 999); no name tried in the project's own folder is a state file's
//      (`protected`). fin-shm opens the stage without following a link at any component and holds
//      it to the recorded identity and size (`changed` otherwise); the placed identity is that
//      handle's (a rename keeps it), or the copy's where the volume has no no-replace rename.
//    An agent may edit the stage in its own folder between the moves: within the model (it could
//    write any file there). A terminal failure removes the stage relative to its folder's handle,
//    only while it is the file of the recorded identity (`pluginFileRemove`), and settles the job's
//    `exports.json` entries; a stopped server leaves it to the sweep.
// 5. The answer (`FileExported`) names each file as placed, relative to the project (a person's
//    folder outside it: its file name only).
// Replay (`FileOutputCtx.rerun`): the job directory's `placed.json` (the host's own, beside `out/`)
// records per file the stage name with the checked size and hash before the first move, the
// stage's identity after it, the name tried before each second move (`attempted`), and the placed
// identity after it. A re-run answers a placed file still of its identity; a tried name holding the
// stage's identity (renamed, not yet recorded); or, the stage gone, a tried name holding the
// checked size and hash (the volume's copy fallback, not yet recorded). A stage is continued only
// while it holds its recorded identity, never adopted by its bytes. Anything else is placed again
// from `out/` (`EXPORT_DESTINATION {reason: changed}` if `out/` lost it).
import { lstat, readFile, readlink, rename, writeFile } from "node:fs/promises";
import { hostname } from "node:os";
import { dirname, isAbsolute, join, parse, relative, resolve, sep } from "node:path";
import { actsForAgent, type FinError, type Principal } from "@finisher/contracts";
import type { ExportFile, FileExported, FileOutput, FilePlaced } from "@finisher/core-types";
import { CommitCancel, pluginFileMatches, pluginFileMove, pluginFileOutputs, pluginFileRemove } from "@finisher/fin-node";
import { Effect } from "effect";
import { pathNotAllowed } from "../../chain/fixes.ts";
import { finError, toFinError } from "../../errors.ts";
import type { FileOutputCtx } from "../../jobs/kinds/plugin.file.ts";
import { EXPORT_DIR, exportFolder, inside, isStateName, recordExport, reportedFile, settleExports } from "../../media/destination.ts";
import { forClient, isBusy, ORIGINAL_FS } from "../../media/original-fs.ts";
import { agentWorkspaceOf, ownSession } from "./input.ts";

/** The highest `-<n>` a taken name gains before the placement gives up. */
export const MAX_SUFFIX = 999;
/** The job directory's record of an export's placements (beside `out/`). */
export const PLACED = "placed.json";

/** Where an export's files go: the job's host-only state (`FileSubmit.out`). */
export interface ExportTarget {
  /** The project folder as the registry opened it. */
  readonly projectDir: string;
  /** The person's `out` as given; absent: the default folder. */
  readonly out?: string;
  /** The default folder (absolute): `workspace/shared/exports/<plugin-local>`. */
  readonly fallback: string;
  /** An agent's (`agent`, `mcp`): kept to its own session's folder (`session`) or `workspace/shared/`. */
  readonly agent?: { readonly session?: string };
  /**
   * A destination inside the project: its folder's names from the project's own folder, fixed by
   * the run's check (#939 review round 4). The placement walks exactly these from the project's
   * folder, never resolving the destination again; only one outside the project (the owner's
   * space) is resolved again at the placement.
   */
  readonly parts?: ReadonlyArray<string>;
  /** A person's destination outside the project: its canonical folder, fixed by the run's check and walked as is from the file system's root. */
  readonly abs?: string;
}

export interface ExportTargetRequest {
  readonly principal: Principal;
  readonly projectDir: string;
  /** `@pub/name`. */
  readonly pluginId: string;
  readonly out?: string;
  /** The server's data (never a destination). */
  readonly protect: ReadonlyArray<string>;
  /**
   * The folders the caller may write in (a paired device's allowed roots, canonical: `rootsOf`);
   * absent: no roots (a person on the server). The destination this run pins, the default
   * folder included, must lie inside one (`PATH_NOT_ALLOWED`, before any job): the chain's
   * `outFile` check of the `out` as sent is the early one, this is of what the job will use.
   */
  readonly roots?: ReadonlyArray<string>;
}

type Step = "stage" | "place";

/** Test seams of a placement. A hook that throws stands for a stopped server (a defect: nothing is cleaned up). */
export interface ExportHooks {
  /** Run before each native move. */
  moving?(step: Step, to: string): void | Promise<void>;
  /** Run after each native move. */
  moved?(step: Step, to: string): void | Promise<void>;
  /** A refusal the native move would give, in its place (`SHM_REFUSED {reason}`): a full volume, say. */
  refuse?(step: Step, to: string): string | undefined;
  /** The final move takes the volume's link fallback (fin-node test-hooks builds): a final move that copies. */
  linkFallback?: boolean;
}

export interface PlaceDeps {
  readonly serverData: string;
  /** The start-up sweep of commit temporaries (`sweepExportTemporaries`): awaited before the record changes. */
  readonly swept?: PromiseLike<unknown>;
  readonly hooks?: ExportHooks;
}

/** A destination as checked (module docs, steps 1 and 3). */
interface Where {
  /** The project's real root: what placed files are named relative to. */
  readonly root: string;
  /** The folder every move walks from, and its identity (`"<dev>:<ino>"`) when checked. */
  readonly walkRoot: string;
  readonly walkRootId: string;
  /** The destination folder, spelled from `walkRoot`. */
  readonly dir: string;
  /** Whether `dir` is the project's own folder (its state files' names are refused). */
  readonly atRoot: boolean;
}

/** The id's name part (`@pub/name` → `name`). */
export const pluginLocal = (id: string): string => id.slice(id.lastIndexOf("/") + 1);

const destinationRefused = (reason: string, file: ExportFile, more: Record<string, unknown> = {}): FinError =>
  finError("EXPORT_DESTINATION", `the export's files cannot be placed there: ${reason}`, { reason, file, ...more }, "choose another --out (a folder of the project, outside .finisher/ and assets/)");

const pathRefused = (path: string, reason: string): FinError =>
  finError("PATH_NOT_ALLOWED", `${path} is not a folder this caller may export to`, { path, reason }, "name a folder under workspace/<session>/… or workspace/shared/…");

/** A `.finisher` folder's name, case-folded on every OS (no destination is below one, `exportDestination`'s rule). */
const isFinisherName = (p: string): boolean => p.toLowerCase() === ".finisher";

/** `"<dev>:<ino>"` of `path` itself (a link's own), or `undefined` when nothing is there. */
async function idOf(path: string): Promise<string | undefined> {
  try {
    const st = await ORIGINAL_FS.call(path, () => lstat(path, { bigint: true }));
    return `${st.dev}:${st.ino}`;
  } catch (e) {
    if (isBusy(e)) throw forClient(e);
    return undefined;
  }
}

/** `exportFolder`'s rules for `t`'s folder, its problem refused. */
function folderOf(t: ExportTarget, protect: ReadonlyArray<string>) {
  return Effect.gen(function* () {
    const f = yield* Effect.tryPromise({ try: () => exportFolder(t.projectDir, t.out, t.fallback, protect, { confine: t.agent !== undefined }), catch: toFinError });
    if (f.problem !== undefined) return yield* Effect.fail(destinationRefused(f.problem, f.file));
    if (f.root === undefined || f.rootId === undefined || f.boundary === undefined) return yield* Effect.fail(destinationRefused("notWritable", f.file));
    return { ...f, root: f.root, rootId: f.rootId, boundary: f.boundary };
  });
}

/** The folders from the project's own folder to `dir` (inside it), held to the walk's rules (module docs, step 3). */
function walkedNames(root: string, dir: string, file: ExportFile, agent?: { readonly session?: string }): Effect.Effect<string[], FinError> {
  const parts = relative(root, dir)
    .split(sep)
    .filter((p) => p !== "");
  if (parts.some((p) => p === "." || p === ".." || isFinisherName(p))) return Effect.fail(destinationRefused("protected", file));
  if (parts[0] !== undefined && isStateName(parts[0])) return Effect.fail(destinationRefused("protected", file));
  if (agent !== undefined && !(parts[0] === "workspace" && parts[1] !== undefined && (parts[1] === "shared" || parts[1] === agent.session))) {
    return Effect.fail(pathRefused(file.path ?? file.name ?? "the folder", "outsideWorkspace"));
  }
  return Effect.succeed(parts);
}

/** An agent's folder: under its own session's folder or `workspace/shared/`, with no link below it, walked from the project's folder. */
function agentWhere(t: ExportTarget, agent: { readonly session?: string }, protect: ReadonlyArray<string>): Effect.Effect<Where, FinError> {
  return Effect.gen(function* () {
    const asked = t.out === undefined ? t.fallback : resolve(t.projectDir, t.out);
    const named = t.out ?? "the default folder";
    const w = yield* Effect.promise(() => agentWorkspaceOf(agent.session, t.projectDir, asked, { folder: true }));
    if ("reason" in w) return yield* Effect.fail(pathRefused(named, w.reason));
    const f = yield* folderOf(t, protect);
    if (!inside(w.path, f.root)) return yield* Effect.fail(pathRefused(named, "outsideWorkspace"));
    const parts = yield* walkedNames(f.root, w.path, reportedFile(w.path, f.root), agent);
    // Each existing folder below the project's is a folder, never a link (the moves' walk refuses one too).
    let at = f.root;
    for (const part of parts) {
      at = join(at, part);
      const st = yield* Effect.promise(() => lstat(at).catch(() => undefined));
      if (st === undefined) break;
      if (st.isSymbolicLink() || !st.isDirectory()) return yield* Effect.fail(pathRefused(named, "linkedFolder"));
    }
    return { root: f.root, walkRoot: f.root, walkRootId: f.rootId, dir: join(f.root, ...parts), atRoot: false };
  });
}

/** A destination the run fixed inside the project (`ExportTarget.parts`): walked from the project's folder through those names only. */
function pinnedWhere(t: ExportTarget, parts: ReadonlyArray<string>): Effect.Effect<Where, FinError> {
  return Effect.gen(function* () {
    const root = yield* Effect.tryPromise({ try: () => ORIGINAL_FS.realpath(t.projectDir), catch: toFinError });
    const rootId = yield* Effect.promise(() => idOf(root));
    const dir = join(root, ...parts);
    if (rootId === undefined) return yield* Effect.fail(destinationRefused("notWritable", reportedFile(dir, root)));
    // The names walked are the protected names' and, for an agent, its workspace's (the walk follows no link).
    const walked = yield* walkedNames(root, dir, reportedFile(dir, root), t.agent);
    if (walked.length !== parts.length) return yield* Effect.fail(destinationRefused("protected", reportedFile(dir, root)));
    return { root, walkRoot: root, walkRootId: rootId, dir, atRoot: walked.length === 0 };
  });
}

/** `t` checked (module docs, step 1), with the folder every move walks from (step 3). */
function where(t: ExportTarget, protect: ReadonlyArray<string>): Effect.Effect<Where, FinError> {
  return Effect.gen(function* () {
    if (t.parts !== undefined) return yield* pinnedWhere(t, t.parts);
    if (t.abs !== undefined) return yield* outsideWhere(t, t.abs, protect);
    const asked = t.out === undefined ? t.fallback : resolve(t.projectDir, t.out.replace(/(?<=.)[/\\]+$/u, ""));
    // Before anything is classified (#939 review round 9): no name of the request is a short name.
    const short = shortNameIn(asked.slice(parse(asked).root.length).split(SEPARATORS));
    if (short !== undefined) return yield* Effect.fail(shortNameRefused(short));
    if (t.agent !== undefined) return yield* agentWhere(t, t.agent, protect);
    const f = yield* folderOf(t, protect);
    // Resolved once, here (#939 review round 6): one component at a time, a link followed only
    // when it does not lie in agent-writable space; then fixed (`parts` or `abs`) and never resolved
    // again.
    const canonical = yield* Effect.promise(() => canonicalOf(asked, f.root));
    if ("short" in canonical) return yield* Effect.fail(shortNameRefused(canonical.short));
    if ("linked" in canonical) return yield* Effect.fail(destinationRefused("linkedFolder", reportedFile(canonical.linked, f.root)));
    if (inside(canonical.dir, f.root)) {
      const parts = yield* walkedNames(f.root, canonical.dir, reportedFile(canonical.dir, f.root));
      return { root: f.root, walkRoot: f.root, walkRootId: f.rootId, dir: join(f.root, ...parts), atRoot: parts.length === 0 };
    }
    return yield* outsideWhere(t, canonical.dir, protect);
  });
}

/** A person's destination outside the project (the owner's space), canonical: walked from the file system's root. */
function outsideWhere(t: ExportTarget, abs: string, protect: ReadonlyArray<string>): Effect.Effect<Where, FinError> {
  return Effect.gen(function* () {
    const root = yield* Effect.tryPromise({ try: () => ORIGINAL_FS.realpath(t.projectDir), catch: toFinError });
    const file = reportedFile(abs, root);
    const fsRoot = parse(abs).root;
    if (!isAbsolute(abs) || inside(abs, root) || relative(fsRoot, abs).split(sep).some((p) => p === ".." || isFinisherName(p))) {
      return yield* Effect.fail(destinationRefused("protected", file));
    }
    for (const p of protect) {
      const real = yield* Effect.promise(() => ORIGINAL_FS.realpath(p).catch(() => p));
      if (inside(abs, real)) return yield* Effect.fail(destinationRefused("protected", file));
    }
    const fsRootId = yield* Effect.promise(() => idOf(fsRoot));
    if (fsRootId === undefined) return yield* Effect.fail(destinationRefused("notWritable", file));
    return { root, walkRoot: fsRoot, walkRootId: fsRootId, dir: abs, atRoot: false };
  });
}

/**
 * Whether `name` has the form of a Windows 8.3 short name (`PROGRA~1`, `EXPORT~2.TXT`; case
 * ignored): a short name is another spelling of a folder whose full name the native walk compares,
 * so neither the walk nor the agent-space check could match it (#939 review round 9).
 */
export const isShortName = (name: string): boolean => /^[^.~ ]{1,6}~[0-9]+(\.[^.]{0,3})?$/iu.test(name);

/** The first of `names` in the 8.3 short-name form, on Windows only (`platform`): elsewhere `~1` is an ordinary name. */
export function shortNameIn(names: ReadonlyArray<string>, platform: NodeJS.Platform = process.platform): string | undefined {
  return platform === "win32" ? names.find(isShortName) : undefined;
}

const shortNameRefused = (name: string): FinError =>
  finError("EXPORT_DESTINATION", `the export's folder names a short (8.3) name: ${name}`, { reason: "shortName", dir: name }, "name the folder by its full name, not its short (8.3) name");

/** A path's separators: `/` on POSIX (a backslash is part of a name there), `/` and `\\` on Windows. */
const SEPARATORS = process.platform === "win32" ? /[/\\]/u : /\//u;

/**
 * The project's workspace (agent §5.6), as spelled (`<root>/workspace`) and as resolved (the owner
 * may keep it elsewhere through a link, as the sandbox allows): the whole subtree below either is
 * agent space (#939 review round 8: nothing is listed, so a folder that may only be searched is no
 * blind spot).
 */
async function workspaceRoots(root: string): Promise<string[]> {
  const lexical = join(root, "workspace");
  const real = await ORIGINAL_FS.realpath(lexical).catch(() => undefined);
  return real === undefined || real === lexical ? [lexical] : [lexical, real];
}

/**
 * `asked` (absolute) resolved one component at a time with `lstat`: a link is followed (its target
 * walked the same way) unless the folder holding it is in the workspace (`workspaceRoots`, either
 * form): then `{linked}` (an agent can rewrite it at any time). What does not exist yet is taken as
 * spelled; names keep the requested case (the Windows walk compares them case-insensitively).
 */
async function canonicalOf(asked: string, root: string): Promise<{ readonly dir: string } | { readonly linked: string } | { readonly short: string }> {
  const workspaces = await workspaceRoots(root);
  const agents = (folder: string): boolean => workspaces.some((ws) => inside(folder, ws));
  let cur = parse(asked).root;
  const rest = asked.slice(cur.length).split(SEPARATORS).filter((p) => p !== "");
  for (let hops = 0; rest.length > 0; ) {
    const c = rest.shift()!;
    if (c === ".") continue;
    if (c === "..") {
      cur = dirname(cur);
      continue;
    }
    const next = join(cur, c);
    const st = await ORIGINAL_FS.lstat(next).catch(() => undefined);
    if (st === undefined) return { dir: resolve(next, ...rest) };
    if (!st.isSymbolicLink()) {
      cur = next;
      continue;
    }
    if (agents(cur) || ++hops > 40) return { linked: next };
    const target = await readlink(next);
    const absolute = isAbsolute(target);
    const names = target.slice(absolute ? parse(target).root.length : 0).split(SEPARATORS).filter((p) => p !== "");
    const short = shortNameIn(names);
    if (short !== undefined) return { short };
    if (absolute) cur = parse(target).root;
    rest.unshift(...names);
  }
  return { dir: cur };
}

/** `r`'s destination, checked as the placement will check it, nothing made (module docs, step 1). */
export function exportTarget(r: ExportTargetRequest): Effect.Effect<ExportTarget, FinError> {
  return Effect.gen(function* () {
    const fallback = join(r.projectDir, ...EXPORT_DIR, pluginLocal(r.pluginId));
    const session = ownSession(r.principal);
    const agent = actsForAgent(r.principal) ? { agent: session === undefined ? {} : { session } } : {};
    const target: ExportTarget = { projectDir: r.projectDir, ...(r.out === undefined ? {} : { out: r.out }), fallback, ...agent };
    const w = yield* where(target, r.protect);
    if (r.roots !== undefined && !r.roots.some((root) => inside(w.dir, root))) return yield* Effect.fail(pathNotAllowed("plugin.file.run", w.dir));
    // Fixed now, walked as they are at the placement: inside the project its names, outside its canonical folder.
    if (w.walkRoot !== w.root) return { ...target, abs: w.dir };
    return { ...target, parts: relative(w.root, w.dir).split(sep).filter((p) => p !== "") };
  });
}

/** A folder name `parts` may hold: not empty, `.` or `..`, no NUL, no separator (`/`; on Windows `\\` too). */
const nameOk = (p: unknown): boolean => typeof p === "string" && p !== "" && p !== "." && p !== ".." && !p.includes("\0") && !SEPARATORS.test(p);

/** The export's destination in a job's `host` state (`fileSubmit`), when it holds one. */
export function targetOf(host: unknown): ExportTarget | undefined {
  const t = (host as { out?: unknown } | null | undefined)?.out as Partial<ExportTarget> | undefined;
  if (typeof t?.projectDir !== "string" || typeof t.fallback !== "string") return undefined;
  if (t.out !== undefined && typeof t.out !== "string") return undefined;
  const session = t.agent?.session;
  if (t.agent !== undefined && (typeof t.agent !== "object" || t.agent === null || (session !== undefined && typeof session !== "string"))) return undefined;
  const parts = t.parts as unknown;
  if (t.abs !== undefined && (typeof t.abs !== "string" || !isAbsolute(t.abs))) return undefined;
  if (parts !== undefined && !(Array.isArray(parts) && parts.every(nameOk))) return undefined;
  return {
    projectDir: t.projectDir,
    fallback: t.fallback,
    ...(t.out === undefined ? {} : { out: t.out }),
    ...(t.agent === undefined ? {} : { agent: session === undefined ? {} : { session } }),
    ...(parts === undefined ? {} : { parts: parts as string[] }),
    ...(t.abs === undefined ? {} : { abs: t.abs }),
  };
}

/** `name`, or `<stem>-<n>.<ext>` (a name with no extension: `<name>-<n>`). */
export function suffixed(name: string, n: number): string {
  if (n === 0) return name;
  const dot = name.lastIndexOf(".");
  return dot > 0 ? `${name.slice(0, dot)}-${n}${name.slice(dot)}` : `${name}-${n}`;
}

/** A file's evidence in `placed.json` (module docs, replay). */
export interface PlacedEntry {
  /** The stage (absolute) and its attempt `k`, with the checked size and hash: before the first move. */
  readonly stage: string;
  readonly k: number;
  readonly bytes: number;
  readonly blake3: string;
  /** The stage's identity, from the handle written: after the first move. */
  readonly stagedId?: string;
  /** The name the last second move tried (`attempted`: recorded before it). */
  readonly candidate?: string;
  readonly attempted?: boolean;
  /** The placed file and its identity, from the handle moved: after the second move. */
  readonly placed?: { readonly path: string; readonly id: string };
}

type Record_ = Record<string, PlacedEntry>;

async function readPlaced(path: string): Promise<Record_> {
  try {
    const raw = JSON.parse(await readFile(path, "utf8")) as { version?: unknown; files?: unknown };
    return raw.version === 3 && typeof raw.files === "object" && raw.files !== null ? (raw.files as Record_) : {};
  } catch {
    return {};
  }
}

async function writePlaced(path: string, files: Record_): Promise<void> {
  const tmp = `${path}.${process.pid}.tmp`;
  await writeFile(tmp, `${JSON.stringify({ version: 3, files })}\n`, { mode: 0o600 });
  await rename(tmp, path);
}

/** A move's refusal as the export's: never a server path (`file` is the target's report). */
function moveError(e: unknown, file: ExportFile, name: string): FinError {
  const f = toFinError(e);
  if (f.code !== "SHM_REFUSED") return f;
  const why = (f.details as { reason?: unknown } | undefined)?.reason;
  if (why === "escapes") return destinationRefused("protected", file);
  if (why === "noSpace") return destinationRefused("space", file);
  if (why === "changed") return finError("FILE_OUTPUT_INVALID", "an output of the export changed while it was placed", { file: name, reason: "changed" }, "run the file command again");
  return destinationRefused("notWritable", file, typeof why === "string" ? { cause: why } : {});
}

const reasonOf = (e: unknown): unknown => {
  const f = toFinError(e);
  return f.code === "SHM_REFUSED" ? (f.details as { reason?: unknown } | undefined)?.reason : undefined;
};

/** The kind's export handler (module docs, steps 2-5). */
export function placeExport(d: PlaceDeps, ctx: FileOutputCtx): Effect.Effect<FileExported, FinError> {
  return Effect.gen(function* () {
    if (ctx.result.direction !== "export") return yield* Effect.fail(finError("INTERNAL", "an export handler got another direction's answer", { direction: ctx.result.direction }));
    const declared: ReadonlyArray<FileOutput> = ctx.result.files;
    const target = targetOf(ctx.host);
    if (target === undefined) return yield* Effect.fail(finError("JOB_PARAMS_INVALID", "the export has no destination the host resolved (run the file command again)", { field: "out" }, "file commands are started by the host; report it if it repeats"));
    // The record of commit temporaries changes only once the start-up sweep read it.
    if (d.swept !== undefined) yield* Effect.promise(() => Promise.resolve(d.swept));
    const job = ctx.job.id;
    const recordPath = join(dirname(ctx.outDir), PLACED);
    const record = yield* Effect.promise(() => readPlaced(recordPath));
    const save = Effect.tryPromise({ try: () => writePlaced(recordPath, record), catch: toFinError });
    const checked = yield* Effect.tryPromise({ try: () => pluginFileOutputs(ctx.outDir, declared, ctx.command.produces ?? [], Object.keys(record)), catch: toFinError });
    const w = yield* where(target, [d.serverData]);
    const report = (path: string): ExportFile => reportedFile(path, w.root);
    const cancel = new CommitCancel();
    const hook = (which: "moving" | "moved", step: Step, to: string): Effect.Effect<void> => {
      const h = d.hooks?.[which];
      return h === undefined ? Effect.void : Effect.promise(async () => h.call(d.hooks, step, to));
    };
    const register = (role: string, path: string) =>
      Effect.tryPromise({ try: () => recordExport(d.serverData, { job: `${job}:${role}`, path, host: hostname(), pid: process.pid }), catch: toFinError });
    /** One confined, no-replace move (module docs, steps 3-4): the identity now at `to`, or `undefined` when `to` exists. */
    const move = (step: Step, from: string, to: string, f: FileOutput, expectId?: string): Effect.Effect<string | undefined, FinError> =>
      Effect.gen(function* () {
        yield* hook("moving", step, to);
        const refused = d.hooks?.refuse?.(step, to);
        if (refused !== undefined) return yield* Effect.fail(moveError(finError("SHM_REFUSED", "refused", { file: to, reason: refused }), report(to), f.name));
        const options = {
          copy: step === "stage",
          keepSource: step === "stage",
          publicMode: step === "stage",
          root: w.walkRoot,
          rootId: w.walkRootId,
          ...(expectId === undefined ? {} : { expectId, expectSize: f.bytes }),
          ...(step === "place" && d.hooks?.linkFallback === true ? { linkFallback: true } : {}),
        };
        const id = yield* Effect.tryPromise({ try: () => pluginFileMove(from, to, f.bytes, options, cancel), catch: (e) => e }).pipe(
          Effect.catch((e) => (reasonOf(e) === "exists" ? Effect.succeed(undefined) : Effect.fail(moveError(e, report(to), f.name)))),
          Effect.onInterrupt(() => Effect.sync(() => cancel.cancel())),
        );
        if (id !== undefined) yield* hook("moved", step, to);
        return id;
      });
    /** A terminal failure: every stage of this run still of its recorded identity removed, the job's entries settled. */
    const cleanUp = Effect.gen(function* () {
      for (const e of Object.values(record)) {
        if (e.stagedId === undefined || e.placed !== undefined) continue;
        const stagedId = e.stagedId;
        yield* Effect.promise(() => pluginFileRemove(w.walkRoot, w.walkRootId, e.stage, stagedId).catch(() => false));
      }
      yield* Effect.promise(() => settleExports(d.serverData, (id) => id === job || id.startsWith(`${job}:`)).catch(() => undefined));
    });
    const placeAll = Effect.gen(function* () {
      const placed: FilePlaced[] = [];
      for (const [i, f] of checked.entries()) {
        const from = join(ctx.outDir, f.name);
        const answer = (path: string) => placed.push({ name: f.name, mediaType: f.mediaType, bytes: f.bytes, placed: report(path) });
        const old = record[f.name];
        let e: PlacedEntry | undefined = old;
        // Replay: what the evidence proves (module docs).
        if (e?.placed !== undefined) {
          if ((yield* Effect.promise(() => idOf(e!.placed!.path))) === e.placed.id) {
            answer(e.placed.path);
            continue;
          }
          e = undefined;
        } else if (e !== undefined && e.stagedId !== undefined) {
          const stageHeld = (yield* Effect.promise(() => idOf(e!.stage))) === e.stagedId;
          if (e.attempted === true && e.candidate !== undefined) {
            const candidate = e.candidate;
            const at = yield* Effect.promise(() => idOf(candidate));
            const copied = !stageHeld && at !== undefined && (yield* Effect.tryPromise({ try: () => pluginFileMatches(candidate, e!.bytes, e!.blake3), catch: toFinError }));
            if (at !== undefined && (at === e.stagedId || copied)) {
              record[f.name] = { ...e, placed: { path: candidate, id: at } };
              yield* save;
              answer(candidate);
              continue;
            }
          }
          if (!stageHeld) e = undefined;
        } else {
          // Nothing proven staged: a file at the stage's name is never adopted.
          e = undefined;
        }
        // The first move: out/ copied (kept) to a stage of this job and process.
        if (e === undefined) {
          if (f.blake3 === undefined) return yield* Effect.fail(destinationRefused("changed", report(join(w.dir, f.name)), {}));
          if (w.atRoot && isStateName(f.name)) return yield* Effect.fail(destinationRefused("protected", report(join(w.dir, f.name))));
          for (let k = (old?.k ?? -1) + 1; e === undefined; k++) {
            if (k > (old?.k ?? -1) + 8) return yield* Effect.fail(destinationRefused("notWritable", report(join(w.dir, f.name)), { cause: "exists" }));
            const base = `${job}-${i}.fin-export`;
            const stage = join(w.dir, `.${base}.fin-shm-${process.pid}-${k}.tmp`);
            record[f.name] = { stage, k, bytes: f.bytes, blake3: f.blake3 };
            yield* save;
            // The sweep's form: the stage itself (beside `base`), and the copy's own temporary beside it.
            yield* register("stage", join(w.dir, base));
            yield* register("copy", stage);
            const id = yield* move("stage", from, stage, f);
            if (id !== undefined) {
              e = { ...record[f.name]!, stagedId: id };
              record[f.name] = e;
              yield* save;
            }
          }
        }
        // The second move: the stage renamed to a free name, held to its recorded identity and size.
        for (let n = 0; ; n++) {
          const name = suffixed(f.name, n);
          const to = join(w.dir, name);
          if (w.atRoot && isStateName(name)) return yield* Effect.fail(destinationRefused("protected", report(to)));
          if (n > MAX_SUFFIX) return yield* Effect.fail(destinationRefused("exists", report(to)));
          e = { ...e, candidate: to, attempted: true };
          record[f.name] = e;
          yield* save;
          yield* register("place", to);
          const id = yield* move("place", e.stage, to, f, e.stagedId);
          if (id === undefined) continue;
          record[f.name] = { ...e, placed: { path: to, id } };
          yield* save;
          answer(to);
          break;
        }
      }
      return placed;
    });
    const placed = yield* placeAll.pipe(Effect.catch((err: FinError) => cleanUp.pipe(Effect.andThen(Effect.fail(err)))));
    yield* Effect.promise(() => settleExports(d.serverData, (id) => id === job || id.startsWith(`${job}:`)).catch(() => undefined));
    return { files: placed };
  });
}
