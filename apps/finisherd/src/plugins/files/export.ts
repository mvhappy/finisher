// A file export's placement (8L Task 6, Decision 6). The plugin writes its declared files to the
// job's `out/`; after its process exited the host places them:
// 1. The destination (`exportTarget`, at the run, before any job): a person's `out` (absolute,
//    or relative to the project folder) or `workspace/shared/exports/<plugin-local>/`
//    (`<plugin-local>` the id's name: `@pub/subs` → `subs`), under `exportDestination`'s rules
//    for a folder (`exportFolder`): never inside `.finisher/`, `assets/` or the server's data,
//    however it is spelled (`EXPORT_DESTINATION {reason: protected | name | notWritable}`). An
//    agent's (`agent`, `mcp`) stays in its workspace: its own session's folder or
//    `workspace/shared/` (`PATH_NOT_ALLOWED {reason}`, as an import's source), and its
//    placement is confined to the project's real folder, walked from it without following a
//    link. The destination travels in the job's host-only state, never its params.
// 2. The outputs (`pluginFileOutputs`, after exit): each declared file in `out/` by fin-shm's
//    rule 1, the declared size and a declared type's extension, nothing else there
//    (`FILE_OUTPUT_INVALID {file, reason}`); nothing is placed unless all pass.
// 3. Each is moved by fin-shm's no-replace commit (`commitJobOutput`: renamed, or copied across
//    volumes, landing `0644 & !umask`) into the folder as `<name>`, and when that is taken as
//    `<stem>-<n>.<ext>` (n = 1, 2, …; `EXPORT_DESTINATION {reason: exists}` past 999). A copy's
//    destination is first recorded for the start-up sweep of commit temporaries
//    (`exports.json`, `recordExport`).
// 4. The answer (`FileExported`) names each file as placed, relative to the project (a person's
//    folder outside it: its file name only).
// Idempotence by job (`FileOutputCtx.rerun`): before each move the destination it tries is
// recorded in the job directory (`placed.json`, the host's own beside `out/`). A re-run (a restart
// in the hook) answers a recorded file that is gone from `out/` (moved), or that is at its
// destination with the same bytes and hash (a copy whose source was not removed yet), as placed;
// it is never placed again under another name.
import { readFile, rename, stat, unlink, writeFile } from "node:fs/promises";
import { hostname } from "node:os";
import { dirname, join, resolve } from "node:path";
import { actsForAgent, type FinError, type Principal } from "@finisher/contracts";
import type { ExportFile, FileExported, FileOutput, FilePlaced } from "@finisher/core-types";
import { CommitCancel, commitJobOutput, exportFileMatches, pluginFileOutputs } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import type { FileOutputCtx } from "../../jobs/kinds/plugin.file.ts";
import { EXPORT_DIR, exportFolder, type ExportFolder, recordExport, reportedFile, settleExports } from "../../media/destination.ts";
import { forClient, isBusy, ORIGINAL_FS } from "../../media/original-fs.ts";
import { agentWorkspaceOf } from "./input.ts";

/** The most bytes an export's files hold together (`fin_plugin_api::protocol::MAX_EXPORT_BYTES`). */
const MAX_EXPORT_BYTES = 2 ** 30;
/** The highest `-<n>` a taken name gains before the placement gives up. */
export const MAX_SUFFIX = 999;
/** The job directory's record of an export's placements (beside `out/`). */
const PLACED = "placed.json";

/** Where an export's files go: the job's host-only state (`FileSubmit.out`). */
export interface ExportTarget {
  /** The project folder as the registry opened it. */
  readonly projectDir: string;
  /** The person's `out` as given; absent: the default folder. */
  readonly out?: string;
  /** The default folder (absolute): `workspace/shared/exports/<plugin-local>`. */
  readonly fallback: string;
  /** An agent's: the placement is confined to the project's real folder. */
  readonly confine: boolean;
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

/** The id's name part (`@pub/name` → `name`). */
export const pluginLocal = (id: string): string => id.slice(id.lastIndexOf("/") + 1);

const destinationRefused = (reason: string, file: ExportFile, more: Record<string, unknown> = {}): FinError =>
  finError("EXPORT_DESTINATION", `the export's files cannot be placed there: ${reason}`, { reason, file, ...more }, "choose another --out (a folder of the project, outside .finisher/ and assets/)");

const folderOf = (t: ExportTarget, protect: ReadonlyArray<string>, create: boolean): Effect.Effect<ExportFolder, FinError> =>
  Effect.tryPromise({ try: () => exportFolder(t.projectDir, t.out, t.fallback, protect, { create, confine: t.confine }), catch: toFinError }).pipe(
    Effect.flatMap((f) => (f.problem === undefined ? Effect.succeed(f) : Effect.fail(destinationRefused(f.problem, f.file)))),
  );

/** `r`'s destination, checked as the placement will check it, nothing made (module docs, step 1). */
export function exportTarget(r: ExportTargetRequest): Effect.Effect<ExportTarget, FinError> {
  return Effect.gen(function* () {
    const fallback = join(r.projectDir, ...EXPORT_DIR, pluginLocal(r.pluginId));
    const confine = actsForAgent(r.principal);
    if (confine) {
      const asked = r.out === undefined ? fallback : resolve(r.projectDir, r.out);
      const w = yield* Effect.promise(() => agentWorkspaceOf(r.principal, r.projectDir, asked, { folder: true }));
      if ("reason" in w) {
        const path = r.out ?? "the default folder";
        return yield* Effect.fail(finError("PATH_NOT_ALLOWED", `${path} is not a folder this caller may export to`, { path, reason: w.reason }, "name a folder under workspace/<session>/… or workspace/shared/…"));
      }
    }
    const target: ExportTarget = { projectDir: r.projectDir, ...(r.out === undefined ? {} : { out: r.out }), fallback, confine };
    yield* folderOf(target, r.protect, false);
    return target;
  });
}

/** The export's destination in a job's `host` state (`fileSubmit`), when it holds one. */
export function targetOf(host: unknown): ExportTarget | undefined {
  const t = (host as { out?: unknown } | null | undefined)?.out as Partial<ExportTarget> | undefined;
  if (typeof t?.projectDir !== "string" || typeof t.fallback !== "string" || typeof t.confine !== "boolean") return undefined;
  if (t.out !== undefined && typeof t.out !== "string") return undefined;
  return { projectDir: t.projectDir, fallback: t.fallback, confine: t.confine, ...(t.out === undefined ? {} : { out: t.out }) };
}

/** `name`, or `<stem>-<n>.<ext>` (a name with no extension: `<name>-<n>`). */
export function suffixed(name: string, n: number): string {
  if (n === 0) return name;
  const dot = name.lastIndexOf(".");
  return dot > 0 ? `${name.slice(0, dot)}-${n}${name.slice(dot)}` : `${name}-${n}`;
}

interface Placement {
  readonly path: string;
  readonly bytes: number;
  readonly blake3: string;
}

type Record_ = Record<string, Placement>;

async function readPlaced(path: string): Promise<Record_> {
  try {
    const raw = JSON.parse(await readFile(path, "utf8")) as { files?: unknown };
    return typeof raw.files === "object" && raw.files !== null ? (raw.files as Record_) : {};
  } catch {
    return {};
  }
}

async function writePlaced(path: string, files: Record_): Promise<void> {
  const tmp = `${path}.${process.pid}.tmp`;
  await writeFile(tmp, `${JSON.stringify({ version: 1, files })}\n`, { mode: 0o600 });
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

/** A move's refusal as the export's: never a server path (`file` is the placed name's report). */
function moveError(e: unknown, file: ExportFile): FinError {
  const f = toFinError(e);
  if (f.code !== "SHM_REFUSED") return f;
  const why = (f.details as { reason?: unknown } | undefined)?.reason;
  if (why === "escapes") return destinationRefused("protected", file);
  if (why === "noSpace") return destinationRefused("space", file);
  return destinationRefused("notWritable", file, typeof why === "string" ? { cause: why } : {});
}

/** The kind's export handler (module docs, steps 2-4). */
export function placeExport(d: { readonly serverData: string }, ctx: FileOutputCtx): Effect.Effect<FileExported, FinError> {
  return Effect.gen(function* () {
    if (ctx.result.direction !== "export") return yield* Effect.fail(finError("INTERNAL", "an export handler got another direction's answer", { direction: ctx.result.direction }));
    const declared: ReadonlyArray<FileOutput> = ctx.result.files;
    const target = targetOf(ctx.host);
    if (target === undefined) return yield* Effect.fail(finError("JOB_PARAMS_INVALID", "the export has no destination the host resolved (run the file command again)", { field: "out" }, "file commands are started by the host; report it if it repeats"));
    const recordPath = join(dirname(ctx.outDir), PLACED);
    const record = yield* Effect.promise(() => readPlaced(recordPath));
    const checked = yield* Effect.tryPromise({ try: () => pluginFileOutputs(ctx.outDir, declared, ctx.command.produces ?? [], Object.keys(record)), catch: toFinError });
    const folder = yield* folderOf(target, [d.serverData], true);
    const root = folder.root ?? target.projectDir;
    const copy = yield* Effect.tryPromise({ try: async () => (await devOf(ctx.outDir)) !== (await devOf(folder.dir)), catch: toFinError });
    const cancel = new CommitCancel();
    const placed: FilePlaced[] = [];
    for (const f of checked) {
      const from = join(ctx.outDir, f.name);
      const prior = record[f.name];
      // Placed by an earlier run of this hook: gone from `out/`, or there as well as at its place.
      if (prior !== undefined) {
        const done = f.blake3 === undefined || (yield* Effect.tryPromise({ try: () => exportFileMatches(prior.path, f.bytes, f.blake3!, cancel), catch: toFinError }));
        if (done) {
          if (f.blake3 !== undefined) yield* Effect.promise(() => unlink(from).catch(() => undefined));
          placed.push({ name: f.name, mediaType: f.mediaType, bytes: f.bytes, placed: reportedFile(prior.path, root) });
          continue;
        }
      }
      if (f.blake3 === undefined) return yield* Effect.fail(finError("INTERNAL", "a placed export file is not in the record", { file: f.name }));
      for (let n = 0; ; n++) {
        const name = suffixed(f.name, n);
        const to = join(folder.confined?.dir ?? folder.dir, name);
        if (n > MAX_SUFFIX) return yield* Effect.fail(destinationRefused("exists", reportedFile(join(folder.dir, f.name), root)));
        record[f.name] = { path: to, bytes: f.bytes, blake3: f.blake3 };
        yield* Effect.tryPromise({ try: () => writePlaced(recordPath, record), catch: toFinError });
        if (copy) yield* Effect.tryPromise({ try: () => recordExport(d.serverData, { job: ctx.job.id, path: to, host: hostname(), pid: process.pid }), catch: toFinError });
        const c = folder.confined;
        const moved = yield* Effect.tryPromise({
          try: () => commitJobOutput(from, to, MAX_EXPORT_BYTES, copy, { noReplace: true, publicMode: true, ...(c === undefined ? {} : { confineRoot: c.root, confineRootId: c.rootId }) }, cancel),
          catch: (e) => e,
        }).pipe(
          Effect.as(true),
          Effect.catch((e) => {
            const f2 = toFinError(e);
            return f2.code === "SHM_REFUSED" && (f2.details as { reason?: unknown } | undefined)?.reason === "exists" ? Effect.succeed(false) : Effect.fail(moveError(e, reportedFile(to, root)));
          }),
          Effect.onInterrupt(() => Effect.sync(() => cancel.cancel())),
        );
        if (!moved) continue;
        placed.push({ name: f.name, mediaType: f.mediaType, bytes: f.bytes, placed: reportedFile(to, root) });
        break;
      }
    }
    if (copy) yield* Effect.promise(() => settleExports(d.serverData, (id) => id === ctx.job.id).catch(() => undefined));
    return { files: placed };
  });
}
