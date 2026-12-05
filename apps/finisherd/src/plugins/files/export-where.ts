// An export's destination (8L Task 6, Decision 6; `export.ts`' module docs, steps 1 and 3): the
// folder a run fixes before any job (`exportTarget`) and the placement checks again (`where`),
// with the folder every move walks from.
import { lstat, readlink } from "node:fs/promises";
import { dirname, isAbsolute, join, parse, posix, relative, resolve, sep, win32 } from "node:path";
import { actsForAgent, type FinError, type Principal } from "@finisher/contracts";
import type { ExportFile } from "@finisher/core-types";
import { Effect } from "effect";
import { pathNotAllowed } from "../../chain/fixes.ts";
import { finError, toFinError } from "../../errors.ts";
import { EXPORT_DIR, exportFolder, inside, isStateName, reportedFile } from "../../media/destination.ts";
import { forClient, isBusy, ORIGINAL_FS } from "../../media/original-fs.ts";
import { destinationRefused } from "./export-record.ts";
import { agentWorkspaceOf, ownSession } from "./input.ts";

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
  /** A paired device's allowed roots (canonical, `rootsOf`; absent for a person on the server): the pinned
   * destination, default folder included, lies inside one or `PATH_NOT_ALLOWED` before any job (the chain's `outFile` checks the `out` as sent). */
  readonly roots?: ReadonlyArray<string>;
}

/** A destination as checked (module docs, steps 1 and 3). */
export interface Where {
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

const pathRefused = (path: string, reason: string): FinError =>
  finError("PATH_NOT_ALLOWED", `${path} is not a folder this caller may export to`, { path, reason }, "name a folder under workspace/<session>/… or workspace/shared/…");

/** A `.finisher` folder's name, case-folded on every OS (no destination is below one, `exportDestination`'s rule). */
const isFinisherName = (p: string): boolean => p.toLowerCase() === ".finisher";

/** What a name holds: its identity (`"<dev>:<ino>"`), and its birth time (nanoseconds since the epoch, decimal) where the file system keeps one. */
export interface NameFacts {
  readonly id: string;
  readonly birth?: string;
}

/** `path` itself (a link's own), or `undefined` when nothing is there. */
export async function factsOf(path: string): Promise<NameFacts | undefined> {
  try {
    const st = await ORIGINAL_FS.call(path, () => lstat(path, { bigint: true }));
    return { id: `${st.dev}:${st.ino}`, ...(st.birthtimeNs > 0n ? { birth: String(st.birthtimeNs) } : {}) };
  } catch (e) {
    if (isBusy(e)) throw forClient(e);
    return undefined;
  }
}

/** `"<dev>:<ino>"` of `path` itself (a link's own), or `undefined` when nothing is there. */
export async function idOf(path: string): Promise<string | undefined> {
  return (await factsOf(path))?.id;
}

/** `factsOf` as a typed failure (`idOfE`'s reason). */
export const factsOfE = (path: string): Effect.Effect<NameFacts | undefined, FinError> => Effect.tryPromise({ try: () => factsOf(path), catch: toFinError });

/** `idOf` as a typed failure (#942 review round 4): a busy or stuck place (`MEDIA_BUSY`) fails the effect, never a defect, so a caller's undo still runs. */
export const idOfE = (path: string): Effect.Effect<string | undefined, FinError> => Effect.tryPromise({ try: () => idOf(path), catch: toFinError });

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
    const w = yield* Effect.tryPromise({ try: () => agentWorkspaceOf(agent.session, t.projectDir, asked, { folder: true }), catch: toFinError });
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
    const rootId = yield* idOfE(root);
    const dir = join(root, ...parts);
    if (rootId === undefined) return yield* Effect.fail(destinationRefused("notWritable", reportedFile(dir, root)));
    // The names walked are the protected names' and, for an agent, its workspace's (the walk follows no link).
    const walked = yield* walkedNames(root, dir, reportedFile(dir, root), t.agent);
    if (walked.length !== parts.length) return yield* Effect.fail(destinationRefused("protected", reportedFile(dir, root)));
    return { root, walkRoot: root, walkRootId: rootId, dir, atRoot: walked.length === 0 };
  });
}

/** `t` checked (module docs, step 1), with the folder every move walks from (step 3). */
export function where(t: ExportTarget, protect: ReadonlyArray<string>): Effect.Effect<Where, FinError> {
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
    const canonical = yield* Effect.tryPromise({ try: () => canonicalOf(asked, f.root), catch: toFinError });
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
    const fsRootId = yield* idOfE(fsRoot);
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
 * A link target (`readlink`) normalised for `canonicalOf` so `inside` always compares canonical
 * volume spellings: on Windows, junctions and symlinks often return `\\?\X:\…`, `\??\X:\…` or
 * `\\?\UNC\srv\share\…` (stripped to `X:\` / `\\srv\share\`), and a rooted-without-drive target
 * (`\x`) resolves on `curRoot`; any other device/NT prefix (`\\?\Volume{…}`, `\\.\…`, `\??\…`) or
 * drive-relative target (`X:foo`) is refused fail-closed.
 */
export function normalizeLinkTarget(
  target: string,
  curRoot: string,
  platform: NodeJS.Platform = process.platform,
): { readonly root?: string; readonly names: string[] } | { readonly refused: true } {
  if (platform !== "win32") {
    const absolute = posix.isAbsolute(target);
    const names = target
      .slice(absolute ? 1 : 0)
      .split("/")
      .filter((p) => p !== "");
    return absolute ? { root: "/", names } : { names };
  }
  let s = target;
  if (/^(?:\\\\\?|\\\?\?)[\\/]/u.test(s)) {
    const drive = /^(?:\\\\\?|\\\?\?)[\\/]([A-Za-z]:)(?:[\\/]|$)/u.exec(s);
    const unc = /^(?:\\\\\?|\\\?\?)[\\/]UNC[\\/]([^\\/]+[\\/][^\\/]+)(?:[\\/]|$)/iu.exec(s);
    if (drive !== null) s = `${drive[1]}\\${s.slice(drive[0].length)}`;
    else if (unc !== null) s = `\\\\${unc[1]!.replaceAll("/", "\\")}\\${s.slice(unc[0].length)}`;
    else return { refused: true };
  } else if (/^\\\\\.[\\/]/u.test(s)) {
    return { refused: true };
  }
  if (/^[A-Za-z]:(?![\\/])/u.test(s)) return { refused: true };
  if (/^[\\/](?![\\/])/u.test(s)) {
    if (!/^(?:[A-Za-z]:[\\/]|\\\\[^\\/]+[\\/][^\\/]+[\\/]?$)/u.test(curRoot)) return { refused: true };
    const normRoot = curRoot.replaceAll("/", "\\");
    return { root: normRoot.endsWith("\\") ? normRoot : `${normRoot}\\`, names: s.slice(1).split(/[/\\]/u).filter((p) => p !== "") };
  }
  if (win32.isAbsolute(s)) {
    const root = win32.parse(s).root;
    if (!/^(?:[A-Za-z]:[\\/]|\\\\[^\\/]+[\\/][^\\/]+)/u.test(root)) return { refused: true };
    const normRoot = root.replaceAll("/", "\\");
    return { root: normRoot.endsWith("\\") ? normRoot : `${normRoot}\\`, names: s.slice(root.length).split(/[/\\]/u).filter((p) => p !== "") };
  }
  return { names: s.split(/[/\\]/u).filter((p) => p !== "") };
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
    let st: Awaited<ReturnType<typeof lstat>> | undefined;
    try {
      st = await ORIGINAL_FS.lstat(next);
    } catch (e) {
      if (isBusy(e)) throw forClient(e);
      const code = (e as { code?: unknown }).code;
      if (code !== "ENOENT" && code !== "ENOTDIR") throw e;
    }
    if (st === undefined) return { dir: resolve(next, ...rest) };
    if (!st.isSymbolicLink()) {
      cur = next;
      continue;
    }
    if (agents(cur) || ++hops > 40) return { linked: next };
    let target: string;
    try {
      target = await ORIGINAL_FS.call(next, () => readlink(next));
    } catch (e) {
      if (isBusy(e)) throw forClient(e);
      throw e;
    }
    const norm = normalizeLinkTarget(target, parse(cur).root);
    if ("refused" in norm) return { linked: next };
    const short = shortNameIn(norm.names);
    if (short !== undefined) return { short };
    if (norm.root !== undefined) cur = norm.root;
    rest.unshift(...norm.names);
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
