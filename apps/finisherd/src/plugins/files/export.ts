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
//   never follows a link out of a recorded folder (`sweepExportTemporaries`), and every file it
//   removes for an export is one of a recorded identity: a copy's temporary by the identity (and
//   birth time) the native move recorded right after making it, a stage or a placed file by its
//   identity, birth time, size and hash (step 4). Never by a name (#942 review round 4).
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
// 4. Each file is placed in two moves, each recorded before it is made (#942 review round 3):
//    - `stage`: copied from `out/` (the source kept) to `.<job>-<i>-<nonce>.fin-export.tmp` in the
//      destination folder, `nonce` a random `u64` drawn per attempt and recorded (`placed.json`,
//      and `exports.json` as `<job>:stage:<i>` with the nonce) before anything is made: no one can
//      know the name before then, the copy's own temporary is named with the same nonce
//      (`.<stage>.fin-shm-<pid>-<nonce>.tmp`, made exclusively) and its identity recorded by the
//      native move before anything is written to it (`tempRecordOf`), and the start-up sweep
//      removes that temporary only while it is that file (round 4), and, once it is gone (renamed
//      to the stage), the stage only while it is that file with the checked size and hash (the
//      registration carries them, round 5): a crash between the copy's rename and the stage's
//      record leaves nothing unowned. The temporary's record goes only once the stage is
//      registered, or once a failed move is known to have left no temporary. After the move the
//      entry names the stage by the identity and birth time the move answered, read from the
//      handle written after its rename (round 5), and the checked size and hash: the sweep removes
//      it only while it is that file with that content (`pluginFileRemove`), never by its name.
//    - `place`: the stage renamed, never over a file, to `<name>` (taken: `<stem>-<n>.<ext>`, n =
//      1, 2, …; `exists` past 999); no name tried in the project's own folder is a state file's
//      (`protected`). fin-shm opens the stage without following a link at any component and holds
//      it to the recorded identity and size (`changed` otherwise); the placed identity is that
//      handle's (a rename keeps it), or the copy's where the volume has no no-replace rename (its
//      temporary named with a nonce recorded as `<job>:place:<i>`, dropped once the move is made).
//      The placed birth time is the one the move answered, read from that handle after the move,
//      never the stage's: a rename can change a creation time (NTFS and FAT tunnelling: a name
//      removed from a folder within about 15 s hands its creation time on, round 5).
//    Every move and every check of a file there runs under the originals' limiter with a read's
//    deadline for its size (a dead mount never holds the hook); a move that answers after its call
//    was refused records what landed for removal (`<job>:late:<step>:<i>:<nonce>`), which the next start's
//    sweep removes under the same checks.
//    Every file is staged before any is placed. An agent may edit the stage in its own folder
//    between the moves: within the model (it could write any file there). The export is all or
//    nothing (#942 review round 1): a terminal failure of any move, or any failure after one,
//    removes every stage and every file this export placed, each relative to its folder's handle
//    and only while it is the file of its recorded identity with the checked size and hash (an
//    identity is reused once its file is gone; a file that is not provably the export's is left
//    and logged). Each removal is recorded first in `exports.json` (`<job>:remove:<key>`), which
//    outlives the job's folder: one that fails keeps it, and the next start's sweep tries it
//    again under the same checks. A stopped server answers nothing (no file is claimed placed):
//    the start-up sweep removes its stages and copies' temporaries, and its re-run places the rest
//    or undoes it all. 5C's refusal of the job's folder before the handler (a link planted in
//    `out/`) undoes it too (`FileOutputCtx.undo`).
// 5. The answer (`FileExported`) names each file as placed, relative to the project (a person's
//    folder outside it: its file name only).
// Replay (`FileOutputCtx.rerun`): the job directory's `placed.json` (the host's own, beside `out/`,
// written synced, the folder too) records the folder the moves are walked from (`root`, `rootId`:
// an undo reaches every file even when the destination cannot be resolved again, round 5) and per
// file the stage name and nonce with the checked size and hash before the first move, the stage's identity after it, the name tried and its copy's
// nonce before each second move (`attempted`), and the placed identity after it. A record that
// cannot be read whole is never taken for an empty one: the re-run places and removes nothing,
// fails `EXPORT_DESTINATION {reason: record}` and keeps the record in the server's data
// (`media/export-records/<job>.json`). Before anything may fail, a tried name holding its stage's
// identity, birth time and checked bytes is reconciled as placed (a rename keeps them), so every
// failure's undo reaches it. A file system that tunnels creation times (NTFS, FAT) gives a file
// renamed into a name removed there within about 15 s the removed file's: fin-shm sets the moved
// file's own back after the rename (round 7). A residual: a crash between the two, or a volume
// that refuses the change, leaves the placed file with another birth time than the stage's; it is
// not provably the export's then, so it is left and told to `d.log`. A re-run answers a placed file still of its identity and checked bytes. Ownership is
// identity, never bytes alone: a file at a tried name with the checked bytes but another identity
// (one that was there first, or a copy the crash left unrecorded) is not the export's, and is
// never answered nor removed. A stage is continued only while it holds its recorded identity and
// bytes. Anything else is placed again from `out/` (`EXPORT_DESTINATION {reason: changed}` if
// `out/` lost it); a re-run's refusal, of the outputs' check included, undoes what the earlier run
// placed.
import { createHash } from "node:crypto";
import { copyFile, lstat, mkdir, rm } from "node:fs/promises";
import { hostname } from "node:os";
import { basename, dirname, join } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { ExportFile, FileExported, FileOutput, FilePlaced } from "@finisher/core-types";
import { CommitCancel, type FileLanded, pluginFileMatches, pluginFileMove, pluginFileOutputs, pluginFileRemove } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import type { FileOutputCtx } from "../../jobs/kinds/plugin.file.ts";
import { isStateName, reportedFile } from "../../media/destination.ts";
import { dropExports, isPendingRemoval, readExportRecord, recordExport, settleExports, tempRecordOf } from "../../media/exports-record.ts";
import { forClient, isBusy, ORIGINAL_FS, readDeadlineFor } from "../../media/original-fs.ts";
import { destinationRefused, MAX_SUFFIX, moveError, newNonce, PLACED, type PlacedAnchor, type PlacedEntry, type PlacedRecord, readPlaced, reasonOf, suffixed, writePlaced } from "./export-record.ts";
import { type ExportTarget, targetOf, type Where, where } from "./export-where.ts";

export { MAX_SUFFIX, PLACED, type PlacedEntry, suffixed } from "./export-record.ts";
export { type ExportTarget, type ExportTargetRequest, exportTarget, isShortName, normalizeLinkTarget, pluginLocal, shortNameIn, targetOf } from "./export-where.ts";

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
  /** Run before each removal of a terminal failure's clean-up, inside its limiter call: a throw stands for the removal's failure (an I/O error), a promise that never settles for a native removal that blocks. */
  removing?(path: string): void | Promise<void>;
  /** The removals' deadline in place of a read's for the file's size (tests). */
  removeDeadlineMs?: number;
  /** The moves' deadline in place of a read's for the file's size (tests: a move that answers after its call was refused). */
  moveDeadlineMs?: number;
  /** After the native move landed at `to`, before its answer reaches the limiter (tests: a move that answers late). */
  answering?(step: "stage" | "place", to: string): void | Promise<void>;
}

export interface PlaceDeps {
  readonly serverData: string;
  /** The start-up sweep of commit temporaries (`sweepExportTemporaries`): awaited before the record changes. */
  readonly swept?: PromiseLike<unknown>;
  readonly hooks?: ExportHooks;
  /** Told what a placement leaves that it cannot prove its own (a file of another identity or content at a name it recorded). */
  readonly log?: (message: string) => void;
}

/** One output as `pluginFileOutputs` checked it. */
type Checked = Awaited<ReturnType<typeof pluginFileOutputs>>[number];

/** A corrupt `placed.json` (#942 review round 3): kept for inspection in the server's data, nothing placed or removed. */
const RECORD_KEPT = ["media", "export-records"] as const;

/** The kind's export handler (module docs, steps 2-5); with `ctx.undo`, only the undo of what an earlier run placed, failing with `undo`. */
export function placeExport(d: PlaceDeps, ctx: FileOutputCtx): Effect.Effect<FileExported, FinError> {
  return Effect.gen(function* () {
    if (ctx.result.direction !== "export") return yield* Effect.fail(finError("INTERNAL", "an export handler got another direction's answer", { direction: ctx.result.direction }));
    const declared: ReadonlyArray<FileOutput> = ctx.result.files;
    const target = targetOf(ctx.host);
    if (target === undefined) return yield* Effect.fail(ctx.undo ?? finError("JOB_PARAMS_INVALID", "the export has no destination the host resolved (run the file command again)", { field: "out" }, "file commands are started by the host; report it if it repeats"));
    // The record of commit temporaries changes only once the start-up sweep read it.
    if (d.swept !== undefined) yield* Effect.promise(() => Promise.resolve(d.swept));
    const job = ctx.job.id;
    const recordPath = join(dirname(ctx.outDir), PLACED);
    // A destination that cannot be resolved now (busy, stuck, changed: a typed failure, #942 review
    // round 4) still undoes an earlier run's files, from the folder its moves were recorded under.
    const w = yield* where(target, [d.serverData]).pipe(Effect.catch((err: FinError) => undoRecorded(d, job, recordPath).pipe(Effect.andThen(Effect.fail(err)))));
    const report = (path: string): ExportFile => reportedFile(path, w.root);
    const read = yield* Effect.promise(() => readPlaced(recordPath));
    if (read === undefined) {
      // Never taken for an empty record: nothing is placed or removed, and the record is kept.
      const kept = join(d.serverData, ...RECORD_KEPT, `${job}.json`);
      yield* Effect.promise(() => mkdir(dirname(kept), { recursive: true }).then(() => copyFile(recordPath, kept)).catch(() => undefined));
      d.log?.(`export ${job}: its placement record is unreadable; nothing was placed or removed, and the record is kept at ${kept}`);
      return yield* Effect.fail(destinationRefused("record", report(w.dir), { cause: "unreadable" }));
    }
    const record: PlacedRecord = read.files;
    // Saved with every entry, before any move (#942 review round 5): what an undo walks from when
    // the destination cannot be resolved again.
    const anchor: PlacedAnchor = { walkRoot: w.walkRoot, walkRootId: w.walkRootId };
    const save = Effect.tryPromise({ try: () => writePlaced(recordPath, record, anchor), catch: toFinError });
    const cleanUp = undoAll(d, w, job, record, save);
    // Before anything else may fail (#942 review round 3): a tried name that holds its stage's
    // identity, birth time and checked bytes is the export's (a rename keeps them), so a clean-up
    // removes it. Its own failure (a busy destination) is within the undo's reach too (round 4).
    const reconcile = Effect.gen(function* () {
      let reconciled = false;
      for (const [name, e] of Object.entries(record)) {
        if (e.placed !== undefined || e.attempted !== true || e.candidate === undefined || e.stagedId === undefined) continue;
        const staged = { id: e.stagedId, ...(e.stagedBirth === undefined ? {} : { birth: e.stagedBirth }) };
        if (!(yield* holds(e.candidate, e, staged))) {
          // A rename can change a creation time (tunnelling): its identity and bytes alone never
          // make it the export's, but it is told (module docs, Replay).
          if (e.stagedBirth !== undefined && (yield* holds(e.candidate, e, { id: e.stagedId }))) {
            d.log?.(`export ${job}: left ${e.candidate}: it has the identity and bytes of the file the export staged but another birth time, so it is not provably the export's`);
          }
          continue;
        }
        record[name] = { ...e, placed: { path: e.candidate, ...staged } };
        reconciled = true;
      }
      if (reconciled) yield* save;
    });
    const placed = yield* reconcile.pipe(
      Effect.andThen(ctx.undo === undefined ? placeAll(d, ctx, w, report, record, save, declared) : Effect.fail(ctx.undo)),
      Effect.catch((err: FinError) => cleanUp.pipe(Effect.andThen(Effect.fail(err)))),
    );
    // What this run answers as placed is no longer to be removed (#942 review round 6): an earlier
    // run's undo that stopped after recording a removal of it (its sweep failing too) leaves a
    // pending entry of that name and identity, which the next start's sweep would act on.
    const answered = new Set(Object.values(record).flatMap((e) => (e.placed === undefined ? [] : [`${e.placed.path}\0${e.placed.id}`])));
    yield* Effect.promise(() => dropExports(d.serverData, (x) => x.job.startsWith(`${job}:`) && isPendingRemoval(x.job) && answered.has(`${x.path}\0${x.id ?? ""}`)).catch(() => undefined));
    yield* Effect.promise(() => settleExports(d.serverData, (id) => id === job || id.startsWith(`${job}:`)).catch(() => undefined));
    return { files: placed };
  });
}

/** The folder an undo's removals are confined to (`Where`'s, or the one `placed.json` recorded). */
type Anchor = PlacedAnchor;

/**
 * Whether `path` is the regular file of `held`'s identity (and birth time, when given) with `e`'s
 * checked size and hash, all read from one handle (`pluginFileMatches`, #942 review round 5),
 * under the originals' limiter with a read's deadline: its refusal (a busy or stuck place) is a
 * typed failure, so a caller's undo still runs; any other error is `false`.
 */
function holds(path: string, e: PlacedEntry, held: { readonly id: string; readonly birth?: string }): Effect.Effect<boolean, FinError> {
  return Effect.tryPromise({
    try: () => ORIGINAL_FS.call(dirname(path), () => pluginFileMatches(path, e.bytes, e.blake3, held).catch(() => false), { kind: "read", deadlineMs: readDeadlineFor(e.bytes) }),
    catch: (x) => toFinError(forClient(x)),
  });
}

/**
 * The undo when the destination cannot be resolved now (#942 review rounds 4-5): from the folder
 * `placed.json` recorded the moves under (a record of an earlier build without one: the folder its
 * moves were registered under in the server's `exports.json`, while a `<job>:stage:<i>` entry is
 * left), under the same checks; nothing when no move was recorded or the record cannot be read
 * (the corrupt record is reported by the re-run that can resolve its destination).
 */
function undoRecorded(d: PlaceDeps, job: string, recordPath: string): Effect.Effect<void> {
  return Effect.gen(function* () {
    const read = yield* Effect.promise(() => readPlaced(recordPath));
    if (read === undefined || Object.keys(read.files).length === 0) return;
    let anchor = read.anchor;
    if (anchor === undefined) {
      const entries = yield* Effect.promise(() => readExportRecord(d.serverData).catch(() => []));
      const at = entries.find((x) => x.job.startsWith(`${job}:stage:`) && x.root !== undefined && x.rootId !== undefined);
      if (at === undefined) return;
      anchor = { walkRoot: at.root!, walkRootId: at.rootId! };
    }
    const at = anchor;
    yield* undoAll(d, at, job, read.files, Effect.tryPromise({ try: () => writePlaced(recordPath, read.files, at), catch: toFinError }));
  });
}

/**
 * A terminal failure undoes the whole export (#942 review rounds 1-4): every file it placed and
 * every stage, and every name a second move tried (a rename a crash left unrecorded holds the
 * stage's identity there), each removed relative to its folder's handle only while it is the file
 * of its recorded identity, birth time (where the file system keeps one) and checked size and hash
 * (an identity can be reused once its file is gone: a file that is not provably the export's is
 * left, and told to `d.log`). Each removal is recorded first in the server's `exports.json`, which
 * outlives the job's folder, and runs under the originals' limiter with a read's deadline for its
 * size (a stuck volume never holds the job or a shutdown): one that fails or times out keeps both
 * records, and the next start's sweep tries it again under the same checks
 * (`sweepExportTemporaries`); one that settles drops it. The entries go back to "nothing proven
 * staged", and once nothing is left the job's `exports.json` entries settle.
 */
/**
 * A removal's key in `exports.json` (`<job>:remove:<key>`, #942 review round 6): a digest of what it
 * removes (the path, identity, size, hash and birth time), so another removal never replaces it,
 * and the same removal recorded again (the export's undo, then the kind's rollback; an earlier
 * run's, then a re-run's) is one entry.
 */
function removalKey(path: string, id: string, e: PlacedEntry, birth: string | undefined): string {
  return createHash("sha256").update(JSON.stringify([path, id, e.bytes, e.blake3, birth ?? ""])).digest().readBigUInt64BE().toString();
}

function undoAll(d: PlaceDeps, w: Anchor, job: string, record: PlacedRecord, save: Effect.Effect<void, FinError>): Effect.Effect<void> {
  return Effect.gen(function* () {
    let open = false;
    for (const [name, e] of Object.entries(record)) {
      const id = e.placed?.id ?? e.stagedId;
      if (id === undefined) continue;
      const birth = e.placed !== undefined ? e.placed.birth : e.stagedBirth;
      const targets = e.placed !== undefined ? [{ path: e.placed.path, mine: true }] : [{ path: e.stage, mine: true }, ...(e.attempted === true && e.candidate !== undefined ? [{ path: e.candidate, mine: false }] : [])];
      let settled = true;
      for (const { path, mine } of targets) {
        const pending = { job: `${job}:remove:${removalKey(path, id, e, birth)}`, path, host: hostname(), pid: process.pid, root: w.walkRoot, rootId: w.walkRootId, id, bytes: e.bytes, blake3: e.blake3, ...(birth === undefined ? {} : { birth }) };
        const removal = yield* Effect.promise(() =>
          recordExport(d.serverData, pending)
            .then(() =>
              ORIGINAL_FS.call(
                dirname(path),
                async () => {
                  await d.hooks?.removing?.(path);
                  return pluginFileRemove(w.walkRoot, w.walkRootId, path, id, { bytes: e.bytes, blake3: e.blake3, ...(birth === undefined ? {} : { birth }) });
                },
                { kind: "read", deadlineMs: d.hooks?.removeDeadlineMs ?? readDeadlineFor(e.bytes) },
              ),
            )
            .catch(() => undefined),
        );
        if (removal === undefined) {
          settled = false;
          continue;
        }
        // A tried name holding another file is the name's own (the move found it taken): not told.
        if (removal === "other" && mine) d.log?.(`export ${job}: left ${path}: another file than the one it placed is there`);
        yield* Effect.promise(() => dropExports(d.serverData, (x) => x.job === pending.job).catch(() => undefined));
      }
      if (settled) record[name] = { stage: e.stage, k: e.k, nonce: e.nonce, bytes: e.bytes, blake3: e.blake3 };
      else open = true;
    }
    yield* save.pipe(Effect.ignore);
    if (!open) yield* Effect.promise(() => settleExports(d.serverData, (id) => id === job || id.startsWith(`${job}:`)).catch(() => undefined));
  });
}

/** Every file staged first, then each staged one placed (module docs, step 4); the caller undoes it all on any failure. */
function placeAll(d: PlaceDeps, ctx: FileOutputCtx, w: Where, report: (path: string) => ExportFile, record: PlacedRecord, save: Effect.Effect<void, FinError>, declared: ReadonlyArray<FileOutput>) {
  return Effect.gen(function* () {
    const job = ctx.job.id;
    const cancel = new CommitCancel();
    const hook = (which: "moving" | "moved", step: Step, to: string): Effect.Effect<void> => {
      const h = d.hooks?.[which];
      return h === undefined ? Effect.void : Effect.promise(async () => h.call(d.hooks, step, to));
    };
    const register = (role: string, entry: { readonly path: string; readonly nonce?: string; readonly id?: string; readonly bytes?: number; readonly blake3?: string; readonly birth?: string }) =>
      Effect.tryPromise({ try: () => recordExport(d.serverData, { job: `${job}:${role}`, host: hostname(), pid: process.pid, root: w.walkRoot, rootId: w.walkRootId, ...entry }), catch: toFinError });
    /** A copy's temporary's record (`tempRecordOf`), dropped once the sweep needs it no more. */
    const dropTemp = (nonce: string) => Effect.promise(() => rm(tempRecordOf(d.serverData, nonce), { force: true }).catch(() => undefined));
    /**
     * What a move landed after its call was refused (its deadline passed, #942 review round 5):
     * recorded for removal by its identity, birth time and the entry's checked bytes, which the next
     * start's sweep removes under the same checks; never left unrecorded.
     */
    const lateLanded = (step: Step, i: number, nonce: string, to: string, landed: FileLanded, e: PlacedEntry) =>
      void recordExport(d.serverData, { job: `${job}:late:${step}:${i}:${nonce}`, path: to, host: hostname(), pid: process.pid, root: w.walkRoot, rootId: w.walkRootId, id: landed.id, bytes: e.bytes, blake3: e.blake3, ...(landed.birth === undefined ? {} : { birth: landed.birth }) }).catch(() => undefined);
    /**
     * One confined, no-replace move (module docs, steps 3-4), under the originals' limiter with a
     * read's deadline for its size: what landed at `to` (its identity and birth time, from the
     * handle after the move), or `undefined` when `to` exists.
     */
    const move = (step: Step, i: number, from: string, to: string, f: FileOutput, nonce: string, expectId?: string): Effect.Effect<FileLanded | undefined, FinError> =>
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
          tempNonce: nonce,
          // Its copy's temporary's identity, recorded by the native move right after it makes it
          // (#942 review round 4): what the start-up sweep removes it by after a crash.
          tempRecord: tempRecordOf(d.serverData, nonce),
          ...(expectId === undefined ? {} : { expectId, expectSize: f.bytes }),
          ...(step === "place" && d.hooks?.linkFallback === true ? { linkFallback: true } : {}),
        };
        const entry = record[f.name]!;
        const moving = () =>
          ORIGINAL_FS.call(dirname(to), () => pluginFileMove(from, to, f.bytes, options, cancel).then(async (l) => (await d.hooks?.answering?.(step, to), l)), { kind: "read", deadlineMs: d.hooks?.moveDeadlineMs ?? readDeadlineFor(f.bytes), discard: (late) => lateLanded(step, i, nonce, to, late, entry) }).catch((e: unknown) => {
            // Refused by the limiter: the copy stops at its next check (`discard` records it if it lands).
            if (isBusy(e)) cancel.cancel();
            throw forClient(e);
          });
        const landed = yield* Effect.tryPromise({ try: moving, catch: (e) => e }).pipe(
          // Its temporary's record stays unless the move answered and left none (#942 review rounds
          // 5-6): the start-up sweep removes a temporary only by it. A refusal by the limiter is no
          // answer (the native move may still run and make it), and only `ENOENT` proves it gone.
          Effect.tapError((e) =>
            isBusy(e)
              ? Effect.void
              : Effect.promise(async () => {
                  const temp = join(dirname(to), `.${basename(to)}.fin-shm-${process.pid}-${nonce}.tmp`);
                  const gone = await ORIGINAL_FS.call(dirname(to), () => lstat(temp).then(() => false, (x: unknown) => ((x as { code?: unknown }).code === "ENOENT" ? true : Promise.reject(x)))).catch(() => false);
                  if (gone) await rm(options.tempRecord, { force: true }).catch(() => undefined);
                }),
          ),
          Effect.catch((e) => (reasonOf(e) === "exists" ? Effect.succeed(undefined) : Effect.fail(moveError(e, report(to), f.name)))),
          Effect.onInterrupt(() => Effect.sync(() => cancel.cancel())),
        );
        if (landed !== undefined) yield* hook("moved", step, to);
        return landed;
      });
    // The outputs' check is inside the undo's reach: a re-run that finds `out/` changed after a
    // crash undoes what the earlier run placed (#942 review round 2).
    const checked = yield* Effect.tryPromise({ try: () => pluginFileOutputs(ctx.outDir, declared, ctx.command.produces ?? [], Object.keys(record)), catch: toFinError });
    const answers: FilePlaced[] = [];
    const staged: Array<{ readonly i: number; readonly f: Checked; readonly e: PlacedEntry }> = [];
    const answer = (i: number, f: Checked, path: string) => {
      answers[i] = { name: f.name, mediaType: f.mediaType, bytes: f.bytes, placed: report(path) };
    };
    /** Whether `path` is still the file of identity `id` (and `birth`, when recorded) with the entry's checked bytes (an identity can be reused). */
    const still = (path: string, id: string, birth: string | undefined, e: PlacedEntry) => holds(path, e, { id, ...(birth === undefined ? {} : { birth }) });
    for (const [i, f] of checked.entries()) {
      const from = join(ctx.outDir, f.name);
      const old = record[f.name];
      let e: PlacedEntry | undefined = old;
      // Replay: what the evidence proves (module docs), the tried names reconciled already.
      if (e?.placed !== undefined) {
        if (yield* still(e.placed.path, e.placed.id, e.placed.birth, e)) {
          answer(i, f, e.placed.path);
          continue;
        }
        e = undefined;
      } else if (e?.stagedId === undefined || !(yield* still(e.stage, e.stagedId, e.stagedBirth, e))) {
        // Nothing proven staged: a file at the stage's name is never adopted.
        e = undefined;
      }
      // The first move: out/ copied (kept) to a stage of this attempt's nonce, never a name
      // anyone could know before it was recorded (#942 review round 3).
      if (e === undefined) {
        if (f.blake3 === undefined) return yield* Effect.fail(destinationRefused("changed", report(join(w.dir, f.name)), {}));
        if (w.atRoot && isStateName(f.name)) return yield* Effect.fail(destinationRefused("protected", report(join(w.dir, f.name))));
        for (let k = (old?.k ?? -1) + 1; e === undefined; k++) {
          if (k > (old?.k ?? -1) + 8) return yield* Effect.fail(destinationRefused("notWritable", report(join(w.dir, f.name)), { cause: "exists" }));
          const nonce = newNonce();
          const stage = join(w.dir, `.${job}-${i}-${nonce}.fin-export.tmp`);
          record[f.name] = { stage, k, nonce, bytes: f.bytes, blake3: f.blake3 };
          yield* save;
          // Its copy's temporary, by its nonce, and the stage it becomes, by the temporary's
          // recorded identity and this content: what a crash mid-move leaves for the start-up sweep.
          yield* register(`stage:${i}:${nonce}`, { path: stage, nonce, bytes: f.bytes, blake3: f.blake3 });
          const landed = yield* move("stage", i, from, stage, f, nonce);
          if (landed !== undefined) {
            // Its identity and birth straight from the move, before any other call (#942 review round 5).
            const birth = landed.birth;
            e = { ...record[f.name]!, stagedId: landed.id, ...(birth === undefined ? {} : { stagedBirth: birth }) };
            record[f.name] = e;
            yield* save;
            // Then the stage itself, by its identity, birth and content: removed by the next start's
            // sweep if this job stops; its temporary's record is needed no more.
            yield* register(`stage:${i}:${nonce}`, { path: stage, id: landed.id, bytes: f.bytes, blake3: f.blake3, ...(birth === undefined ? {} : { birth }) });
            yield* dropTemp(nonce);
          }
        }
      }
      staged.push({ i, f, e });
    }
    // The second moves: each stage renamed to a free name, held to its recorded identity and size.
    for (const { i, f, e: first } of staged) {
      let e = first;
      for (let n = 0; ; n++) {
        const name = suffixed(f.name, n);
        const to = join(w.dir, name);
        if (w.atRoot && isStateName(name)) return yield* Effect.fail(destinationRefused("protected", report(to)));
        if (n > MAX_SUFFIX) return yield* Effect.fail(destinationRefused("exists", report(to)));
        const placeNonce = newNonce();
        e = { ...e, candidate: to, attempted: true, placeNonce };
        record[f.name] = e;
        yield* save;
        yield* register(`place:${i}:${placeNonce}`, { path: to, nonce: placeNonce, bytes: e.bytes, blake3: e.blake3 });
        const landed = yield* move("place", i, e.stage, to, f, placeNonce, e.stagedId);
        if (landed === undefined) continue;
        // The birth the move read after it, never the stage's: a rename can change it (tunnelling).
        record[f.name] = { ...e, placed: { path: to, id: landed.id, ...(landed.birth === undefined ? {} : { birth: landed.birth }) } };
        yield* save;
        // Its copy's temporary is gone with the move: its name is no longer the export's.
        yield* Effect.promise(() => dropExports(d.serverData, (x) => x.job === `${job}:place:${i}:${placeNonce}`).catch(() => undefined));
        yield* dropTemp(placeNonce);
        answer(i, f, to);
        break;
      }
    }
    return answers;
  });
}
