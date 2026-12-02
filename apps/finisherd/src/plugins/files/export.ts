// A file export's placement (8L Task 6, Decision 6). The plugin writes its declared files to the
// job's `out/`; after its process exited the host places them:
// 1. The destination (`exportTarget` at the run, before any job; `where` again at the placement):
//    a person's `out` (absolute, or relative to the project folder) or
//    `workspace/shared/exports/<plugin-local>/` (`<plugin-local>` the id's name: `@pub/subs` →
//    `subs`), under `exportDestination`'s rules for a folder (`exportFolder`): never inside
//    `.finisher/`, `assets/` or the server's data, however it is spelled (`EXPORT_DESTINATION
//    {reason: protected | name | notWritable}`). An agent's (`agent`, `mcp`) stays in its own
//    session's folder or `workspace/shared/`, with no link below it (`PATH_NOT_ALLOWED {reason}`).
//    The destination travels in the job's host-only state, never its params.
// 2. The outputs (`pluginFileOutputs`, after exit): each declared file in `out/` by fin-shm's
//    rule 1, the declared size and a declared type's extension, nothing else there
//    (`FILE_OUTPUT_INVALID {file, reason}`); nothing is placed unless all pass.
// 3. Every move is fin-shm's confined, no-replace commit from a pinned folder (`Where.boundary`:
//    the agent's session folder or `workspace/shared/`, or for a person the nearest existing
//    folder of the checked destination), opened without following a link and held to the identity
//    the checks saw; each folder below it is walked (made when missing) without following a link,
//    and the move is made relative to the folder walked. A folder swapped for a link after the
//    checks is `EXPORT_DESTINATION {reason: protected}`, never followed (review findings 1, 2).
// 4. Each file is placed in two moves: `stage` (out/ → `.<job>-<i>.fin-export`, a name of this job
//    alone in the destination folder: renamed, or copied across volumes, landing `0644 & !umask`),
//    held again to the checked size and hash (`pluginFileMatches`: a changed file is
//    `FILE_OUTPUT_INVALID {reason: changed}`), then `place` (a no-replace rename to `<name>`, when
//    taken `<stem>-<n>.<ext>`, n = 1, 2, …; `exists` past 999). No name is a project state file's
//    in the project's own folder, suffixed or not, in any case (`protected`; finding 3). Before
//    each move its target is recorded for the start-up sweep of commit temporaries (`exports.json`,
//    after that sweep ran: a copy, or a rename's fallback copy, leaves one when the server stops
//    mid-move; finding 5).
// 5. The answer (`FileExported`) names each file as placed, relative to the project (a person's
//    folder outside it: its file name only).
// Idempotence by job (`FileOutputCtx.rerun`; finding 4): the job directory's `placed.json` (the
// host's own, beside `out/`) records, per file, the staged name with the checked size and hash
// before the first move, the staged file's identity after it, the name tried before the second,
// and the placed file's identity after it. A re-run answers only what that evidence proves: a placed
// file still of its recorded identity, a staged file of the checked bytes (the second move then
// made), or the name tried holding the staged file's identity. Without such proof it places the
// file again while `out/` still has it, else refuses (`EXPORT_DESTINATION {reason: changed}`); a
// file already at a name, whatever its bytes, is never taken for this job's.
import { lstat, readFile, rename, stat, unlink, writeFile } from "node:fs/promises";
import { hostname } from "node:os";
import { dirname, join, relative, resolve, sep } from "node:path";
import { actsForAgent, type FinError, type Principal } from "@finisher/contracts";
import type { ExportFile, FileExported, FileOutput, FilePlaced } from "@finisher/core-types";
import { CommitCancel, commitJobOutput, pluginFileMatches, pluginFileOutputs } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import type { FileOutputCtx } from "../../jobs/kinds/plugin.file.ts";
import { EXPORT_DIR, exportFolder, isStateName, recordExport, reportedFile, settleExports } from "../../media/destination.ts";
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
}

export interface ExportTargetRequest {
  readonly principal: Principal;
  readonly projectDir: string;
  /** `@pub/name`. */
  readonly pluginId: string;
  readonly out?: string;
  /** The server's data (never a destination). */
  readonly protect: ReadonlyArray<string>;
}

/** Test seams of a placement. */
export interface ExportHooks {
  /** Run before each native move (`stage`: out/ → the staged name; `place`: → the final name). */
  moving?(step: "stage" | "place", to: string): void | Promise<void>;
  /** Run after each native move. */
  moved?(step: "stage" | "place", to: string): void | Promise<void>;
  /** Copy out of `out/` whatever the volumes (a test of the copy path on one volume). */
  forceCopy?: boolean;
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
  /** The pinned folder every move walks from, and its identity (`"<dev>:<ino>"`) when checked. */
  readonly boundary: string;
  readonly boundaryId: string;
  /** The destination folder, spelled from `boundary`. */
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

/** An agent's folder: under its own session's folder or `workspace/shared/`, with no link below it (the folder rules after). */
function agentWhere(t: ExportTarget, session: string | undefined, protect: ReadonlyArray<string>): Effect.Effect<Where, FinError> {
  return Effect.gen(function* () {
    const asked = t.out === undefined ? t.fallback : resolve(t.projectDir, t.out);
    const named = t.out ?? "the default folder";
    const w = yield* Effect.promise(() => agentWorkspaceOf(session, t.projectDir, asked, { folder: true }));
    if ("reason" in w) return yield* Effect.fail(pathRefused(named, w.reason));
    const { root } = yield* folderOf(t, protect);
    // The pinned folder: the session's or `shared/` (canonical, `agentWorkspaceOf`), or, not made
    // yet, the workspace folder above it.
    const boundary = (yield* Effect.promise(() => idOf(w.root))) === undefined ? dirname(w.root) : w.root;
    const boundaryId = yield* Effect.promise(() => idOf(boundary));
    if (boundaryId === undefined) return yield* Effect.fail(pathRefused(named, "outsideWorkspace"));
    // Each existing folder below it is a folder, never a link (the move's walk refuses one too).
    let at = boundary;
    for (const part of relative(boundary, w.path).split(sep).filter((p) => p !== "")) {
      at = join(at, part);
      const st = yield* Effect.promise(() => lstat(at).catch(() => undefined));
      if (st === undefined) break;
      if (st.isSymbolicLink() || !st.isDirectory()) return yield* Effect.fail(pathRefused(named, "linkedFolder"));
    }
    return { root, boundary, boundaryId, dir: w.path, atRoot: false };
  });
}

/** `exportFolder`'s rules for `t`'s folder, its problem refused. */
function folderOf(t: ExportTarget, protect: ReadonlyArray<string>) {
  return Effect.gen(function* () {
    const f = yield* Effect.tryPromise({ try: () => exportFolder(t.projectDir, t.out, t.fallback, protect, { confine: t.agent !== undefined }), catch: toFinError });
    if (f.problem !== undefined) return yield* Effect.fail(destinationRefused(f.problem, f.file));
    if (f.root === undefined || f.boundary === undefined) return yield* Effect.fail(destinationRefused("notWritable", f.file));
    return { ...f, root: f.root, boundary: f.boundary };
  });
}

/** `t` checked (module docs, step 1), with the folder every move walks from (step 3). */
function where(t: ExportTarget, protect: ReadonlyArray<string>): Effect.Effect<Where, FinError> {
  return Effect.gen(function* () {
    if (t.agent !== undefined) return yield* agentWhere(t, t.agent.session, protect);
    const f = yield* folderOf(t, protect);
    return { root: f.root, boundary: f.boundary.root, boundaryId: f.boundary.rootId, dir: f.dir, atRoot: f.atRoot === true };
  });
}

/** `r`'s destination, checked as the placement will check it, nothing made (module docs, step 1). */
export function exportTarget(r: ExportTargetRequest): Effect.Effect<ExportTarget, FinError> {
  return Effect.gen(function* () {
    const fallback = join(r.projectDir, ...EXPORT_DIR, pluginLocal(r.pluginId));
    const session = ownSession(r.principal);
    const agent = actsForAgent(r.principal) ? { agent: session === undefined ? {} : { session } } : {};
    const target: ExportTarget = { projectDir: r.projectDir, ...(r.out === undefined ? {} : { out: r.out }), fallback, ...agent };
    yield* where(target, r.protect);
    return target;
  });
}

/** The export's destination in a job's `host` state (`fileSubmit`), when it holds one. */
export function targetOf(host: unknown): ExportTarget | undefined {
  const t = (host as { out?: unknown } | null | undefined)?.out as Partial<ExportTarget> | undefined;
  if (typeof t?.projectDir !== "string" || typeof t.fallback !== "string") return undefined;
  if (t.out !== undefined && typeof t.out !== "string") return undefined;
  const session = t.agent?.session;
  if (t.agent !== undefined && (typeof t.agent !== "object" || t.agent === null || (session !== undefined && typeof session !== "string"))) return undefined;
  return { projectDir: t.projectDir, fallback: t.fallback, ...(t.out === undefined ? {} : { out: t.out }), ...(t.agent === undefined ? {} : { agent: session === undefined ? {} : { session } }) };
}

/** `name`, or `<stem>-<n>.<ext>` (a name with no extension: `<name>-<n>`). */
export function suffixed(name: string, n: number): string {
  if (n === 0) return name;
  const dot = name.lastIndexOf(".");
  return dot > 0 ? `${name.slice(0, dot)}-${n}${name.slice(dot)}` : `${name}-${n}`;
}

/** A file's evidence in `placed.json` (module docs). */
export interface PlacedEntry {
  /** The staged name (absolute) and the checked size and hash, recorded before the first move. */
  readonly staged: string;
  readonly bytes: number;
  readonly blake3: string;
  /** The staged file's identity after the first move. */
  readonly stagedId?: string;
  /** The name the second move tries. */
  readonly candidate?: string;
  /** The placed file and its identity after the second move. */
  readonly placed?: { readonly path: string; readonly id: string };
}

type Record_ = Record<string, PlacedEntry>;

async function readPlaced(path: string): Promise<Record_> {
  try {
    const raw = JSON.parse(await readFile(path, "utf8")) as { version?: unknown; files?: unknown };
    return raw.version === 2 && typeof raw.files === "object" && raw.files !== null ? (raw.files as Record_) : {};
  } catch {
    return {};
  }
}

async function writePlaced(path: string, files: Record_): Promise<void> {
  const tmp = `${path}.${process.pid}.tmp`;
  await writeFile(tmp, `${JSON.stringify({ version: 2, files })}\n`, { mode: 0o600 });
  await rename(tmp, path);
}

/** The device of `path`, or of its nearest existing ancestor. */
async function devOf(path: string): Promise<bigint> {
  for (let p = path; ; p = dirname(p)) {
    try {
      return (await ORIGINAL_FS.call(p, () => stat(p, { bigint: true }))).dev;
    } catch (e) {
      if (isBusy(e)) throw forClient(e);
      if (dirname(p) === p) throw e;
    }
  }
}

/** A move's refusal as the export's: never a server path (`file` is the target's report). */
function moveError(e: unknown, file: ExportFile): FinError {
  const f = toFinError(e);
  if (f.code !== "SHM_REFUSED") return f;
  const why = (f.details as { reason?: unknown } | undefined)?.reason;
  if (why === "escapes") return destinationRefused("protected", file);
  if (why === "noSpace") return destinationRefused("space", file);
  return destinationRefused("notWritable", file, typeof why === "string" ? { cause: why } : {});
}

const exists = (e: unknown): boolean => {
  const f = toFinError(e);
  return f.code === "SHM_REFUSED" && (f.details as { reason?: unknown } | undefined)?.reason === "exists";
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
    const recordPath = join(dirname(ctx.outDir), PLACED);
    const record = yield* Effect.promise(() => readPlaced(recordPath));
    const save = Effect.tryPromise({ try: () => writePlaced(recordPath, record), catch: toFinError });
    const checked = yield* Effect.tryPromise({ try: () => pluginFileOutputs(ctx.outDir, declared, ctx.command.produces ?? [], Object.keys(record)), catch: toFinError });
    const w = yield* where(target, [d.serverData]);
    const copy = d.hooks?.forceCopy === true || (yield* Effect.tryPromise({ try: async () => (await devOf(ctx.outDir)) !== (await devOf(w.boundary)), catch: toFinError }));
    const cancel = new CommitCancel();
    const hook = (which: "moving" | "moved", step: "stage" | "place", to: string): Effect.Effect<void, FinError> => {
      const h = d.hooks?.[which];
      return h === undefined ? Effect.void : Effect.tryPromise({ try: async () => h.call(d.hooks, step, to), catch: toFinError });
    };
    /** One confined, no-replace move (module docs, step 3), its target recorded first: `false` when the target exists. */
    const move = (step: "stage" | "place", from: string, to: string, bytes: number, file: ExportFile): Effect.Effect<boolean, FinError> =>
      Effect.gen(function* () {
        yield* Effect.tryPromise({ try: () => recordExport(d.serverData, { job: ctx.job.id, path: to, host: hostname(), pid: process.pid }), catch: toFinError });
        yield* hook("moving", step, to);
        const moved = yield* Effect.tryPromise({
          try: () => commitJobOutput(from, to, bytes, step === "stage" && copy, { noReplace: true, publicMode: step === "stage", confineRoot: w.boundary, confineRootId: w.boundaryId }, cancel),
          catch: (e) => e,
        }).pipe(
          Effect.as(true),
          Effect.catch((e) => (exists(e) ? Effect.succeed(false) : Effect.fail(moveError(e, file)))),
          Effect.onInterrupt(() => Effect.sync(() => cancel.cancel())),
        );
        if (moved) yield* hook("moved", step, to);
        return moved;
      });
    const report = (path: string): ExportFile => reportedFile(path, w.root);
    const changed = (name: string): FinError =>
      finError("EXPORT_DESTINATION", "the export's placement cannot be confirmed: its file changed since", { reason: "changed", file: report(join(w.dir, name)) }, "run the file command again");
    const placed: FilePlaced[] = [];
    for (const [i, f] of checked.entries()) {
      const from = join(ctx.outDir, f.name);
      const inOut = f.blake3 !== undefined;
      let e = record[f.name];
      // A re-run: what the evidence proves (module docs).
      if (e?.placed !== undefined) {
        if ((yield* Effect.promise(() => idOf(e!.placed!.path))) === e.placed.id) {
          placed.push({ name: f.name, mediaType: f.mediaType, bytes: f.bytes, placed: report(e.placed.path) });
          continue;
        }
        if (!inOut) return yield* Effect.fail(changed(f.name));
        e = undefined;
      } else if (e?.stagedId !== undefined) {
        const stagedThere = (yield* Effect.promise(() => idOf(e!.staged))) === e.stagedId;
        const atCandidate = e.candidate !== undefined && (yield* Effect.promise(() => idOf(e!.candidate!))) === e.stagedId;
        if (!stagedThere && atCandidate) {
          e = { ...e, placed: { path: e.candidate!, id: e.stagedId } };
          record[f.name] = e;
          yield* save;
          placed.push({ name: f.name, mediaType: f.mediaType, bytes: f.bytes, placed: report(e.candidate!) });
          continue;
        }
        if (!stagedThere) {
          if (!inOut) return yield* Effect.fail(changed(f.name));
          e = undefined;
        }
      } else if (e !== undefined) {
        // Staged before a stop: the copy (or rename) finished when the staged name holds the checked bytes.
        const staged = e.staged;
        const ok = yield* Effect.tryPromise({ try: () => pluginFileMatches(staged, e!.bytes, e!.blake3), catch: toFinError });
        if (ok) {
          const id = yield* Effect.promise(() => idOf(staged));
          e = { ...e, ...(id === undefined ? {} : { stagedId: id }) };
          record[f.name] = e;
          yield* save;
          if (inOut) yield* Effect.promise(() => unlink(from).catch(() => undefined));
        } else if ((yield* Effect.promise(() => idOf(staged))) !== undefined || !inOut) {
          return yield* Effect.fail(changed(f.name));
        } else {
          e = undefined;
        }
      }
      // The first move: out/ → the staged name, then held to the checked bytes.
      if (e === undefined) {
        if (f.blake3 === undefined) return yield* Effect.fail(changed(f.name));
        if (w.atRoot && isStateName(f.name)) return yield* Effect.fail(destinationRefused("protected", report(join(w.dir, f.name))));
        const staged = join(w.dir, `.${ctx.job.id}-${i}.fin-export`);
        e = { staged, bytes: f.bytes, blake3: f.blake3 };
        record[f.name] = e;
        yield* save;
        if (!(yield* move("stage", from, staged, f.bytes, report(join(w.dir, f.name))))) return yield* Effect.fail(changed(f.name));
        if (!(yield* Effect.tryPromise({ try: () => pluginFileMatches(staged, f.bytes, f.blake3!), catch: toFinError }))) {
          yield* Effect.promise(() => unlink(staged).catch(() => undefined));
          return yield* Effect.fail(finError("FILE_OUTPUT_INVALID", "an output of the export changed while it was placed", { file: f.name, reason: "changed" }, "run the file command again"));
        }
        const id = yield* Effect.promise(() => idOf(staged));
        if (id === undefined) return yield* Effect.fail(changed(f.name));
        e = { ...e, stagedId: id };
        record[f.name] = e;
        yield* save;
      }
      // The second move: the staged file renamed to a free name (module docs, step 4).
      const staged = e.staged;
      const stagedId = e.stagedId!;
      for (let n = 0; ; n++) {
        const name = suffixed(f.name, n);
        const to = join(w.dir, name);
        const refuse = (why: string): Effect.Effect<never, FinError> =>
          Effect.promise(() => unlink(staged).catch(() => undefined)).pipe(Effect.flatMap(() => Effect.fail(destinationRefused(why, report(to)))));
        if (w.atRoot && isStateName(name)) return yield* refuse("protected");
        if (n > MAX_SUFFIX) return yield* refuse("exists");
        e = { ...e, candidate: to };
        record[f.name] = e;
        yield* save;
        if (!(yield* move("place", staged, to, f.bytes, report(to)))) continue;
        const id = yield* Effect.promise(() => idOf(to));
        // A rename keeps the staged file's identity; a file system without a no-replace rename
        // copies it (fin-shm), and its new identity is what was placed.
        e = { ...e, placed: { path: to, id: id ?? stagedId } };
        record[f.name] = e;
        yield* save;
        placed.push({ name: f.name, mediaType: f.mediaType, bytes: f.bytes, placed: report(to) });
        break;
      }
    }
    yield* Effect.promise(() => settleExports(d.serverData, (id) => id === ctx.job.id).catch(() => undefined));
    return { files: placed };
  });
}
