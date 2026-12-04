// A file export across a real restart (#942 review round 3): the export runs as a `plugin.file`
// job of the real engine, a test seam holds it at one point of its placement, the engine is
// crashed there (`crashColdRig`: the row stays in `phase: hooks`), the disk is changed as a user or
// an agent could, and the next server starts over the same data: the start-up sweep of commit
// temporaries (`sweepExportTemporaries`, the stopped process's pid dead), then a new engine whose
// recovery re-runs the job's `onSucceeded` (`jobs/restart.ts`), and the job's terminal end deletes
// its folder (`jobs/engine.ts`). Invariants: nothing the export did not provably create is removed
// or replaced; after a failure no file of it stays, unless its removal failed, whose record then
// outlives the job and is tried again at the next start.
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, renameSync, rmSync, statSync, symlinkSync, truncateSync, unlinkSync, writeFileSync } from "node:fs";
import { hostname, tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import type { FinError, JobView, Principal } from "@finisher/contracts";
import type { CommittedTx, FileExported, Permission } from "@finisher/core-types";
import { testHooks } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { authorOf } from "../src/chain/policy.ts";
import type { KindSpec } from "../src/jobs/kinds.ts";
import { FILE_KIND, type FileOutputCtx, fileKind } from "../src/jobs/kinds/plugin.file.ts";
import { readExportRecord, recordExport } from "../src/media/destination.ts";
import { sweepExportTemporaries } from "../src/media/export-sweep.ts";
import { tempRecordOf } from "../src/media/exports-record.ts";
import { ORIGINAL_FS } from "../src/media/original-fs.ts";
import { type ExportHooks, PLACED, type PlacedEntry } from "../src/plugins/files/export.ts";
import { makeFileRun } from "../src/plugins/files/run.ts";
import { LOCAL } from "../src/principal.ts";
import { makeProjectRegistry, type ProjectRegistryShape } from "../src/projects.ts";
import { until } from "./support/jobs.ts";
import { addAsset, insert, tx } from "./support/ndjson-client.ts";
import { closeColdRigs, type ColdRig, coldRig, crashColdRig, ID, probeDir, restartColdRig, VERSION } from "./support/plugin-cold-rig.ts";

const LONG = 120_000;
const VTT = "WEBVTT\n\n00:00.000 --> 00:01.000\nhello\n";
const ARGS = { type: "object", additionalProperties: true, properties: {} };
const EXPORT = { name: "vtt", title: "Export VTT", direction: "export", produces: ["text/vtt"], args: ARGS };
const GRANTS: Permission[] = [{ perm: "project:read" }];
const EXPORTS = "workspace/shared/exports/probe";

const cleanups: Array<() => Promise<void> | void> = [];

/**
 * This test's cleanups, then the cold rigs': the project registry (in the rig's server data) is
 * closed before that data is removed (Windows refuses to remove a file a handle holds; #942
 * review round 7). Each runs even when one before it fails, so a failed test strands no rig for
 * the next; the first failure is thrown after.
 */
async function finish(): Promise<void> {
  const failures: unknown[] = [];
  for (const c of cleanups.splice(0).reverse()) await Promise.resolve().then(c).catch((e: unknown) => failures.push(e));
  await closeColdRigs().catch((e: unknown) => failures.push(e));
  if (failures.length > 0) throw failures[0];
}

afterEach(finish);

/** The probe's export of `names`, each `VTT`. */
const files = (...names: string[]) => ({
  outputs: names.map((name) => ({ name, text: VTT })),
  answer: { direction: "export", files: names.map((name) => ({ name, mediaType: "text/vtt", bytes: VTT.length })) },
});

const idOf = (path: string): string => {
  const st = lstatSync(path, { bigint: true });
  return `${st.dev}:${st.ino}`;
};

interface Rig {
  readonly cold: ColdRig;
  readonly dir: string;
  readonly hooks: ExportHooks;
  /** The export of `probe`, left running (a crash ends nothing). */
  start(probe: Record<string, unknown>): Promise<Exit.Exit<FileExported, FinError>>;
  /** The export job (the only one). */
  job(): JobView;
  jobDir(job: JobView): string;
  ls(rel: string): string[];
  /** The next server: the sweep, then an engine that recovers the job; answers the job's end. */
  restart(job: JobView, opts?: { readonly manifest?: false; readonly afterCrash?: () => Promise<void>; readonly afterSweep?: () => Promise<void> }): Promise<{ end: JobView; swept: string[]; left: string[] }>;
}

async function rig(): Promise<Rig> {
  let run: ReturnType<typeof makeFileRun> | undefined;
  const hooks: ExportHooks = {};
  const cold = await coldRig({
    manifest: { contributes: { fileCommands: [EXPORT] } },
    register: (r, host, serverData) => {
      r.registerKind(fileKind({ serverData, host, tables: { installedFull: (id) => cold?.tables.installedFull(id) }, directions: { export: (ctx: FileOutputCtx) => run!.directions.export(ctx) } }) as unknown as KindSpec);
    },
  });
  writeFileSync(join(probeDir(cold.serverData), "kinds.json"), JSON.stringify([{ kind: FILE_KIND, version: 1 }]));
  const scope = Effect.runSync(Scope.make());
  const projects: ProjectRegistryShape = await Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(join(cold.serverData, "registry"))));
  cleanups.push(() => Effect.runPromise(Scope.close(scope, Exit.void)));
  const home = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-export-restart-")));
  cleanups.push(() => rmSync(home, { recursive: true, force: true }));
  const { projectId } = await Effect.runPromise(projects.create(join(home, "p"), "Exports", "30"));
  const committed = (await Effect.runPromise(projects.commit(projectId, tx("t-asset", 0, [addAsset()])))) as CommittedTx;
  await Effect.runPromise(projects.commit(projectId, tx("t-base", 1, [insert(0, 5, committed.bindings["$a"])])));
  const dir = realpathSync(projects.dirOf(projectId)!);
  mkdirSync(join(dir, "workspace", "shared"), { recursive: true });
  const live: Principal = LOCAL;
  cold.host.serve({ live: () => live, reach: { subtree: (_p, _root, _project, branch) => Effect.succeed(branch) }, snapshot: (id, branch) => projects.snapshot(id, branch) });
  run = makeFileRun({ host: cold.host, engine: cold.engine, projects, authorOf, serverData: cold.serverData, exportHooks: hooks });
  const jobs = () => cold.engine.list({ limit: 50 }).jobs.filter((j) => j.kind === FILE_KIND);
  return {
    cold,
    dir,
    hooks,
    start: (probe) => Effect.runPromiseExit(run!.runExport(live, { projectId, plugin: { id: ID, version: VERSION, grants: [...GRANTS] }, command: EXPORT as never, args: { probe } })),
    job: () => jobs()[0]!,
    jobDir: (job) => join(cold.serverData, "jobs", job.id),
    ls: (rel) => (existsSync(join(dir, rel)) ? readdirSync(join(dir, rel)).sort() : []),
    async restart(job, opts = {}) {
      await crashColdRig(cold);
      await opts.afterCrash?.();
      const left: string[] = [];
      const swept = await sweepExportTemporaries(cold.serverData, () => false, { left: (p) => left.push(p) });
      await opts.afterSweep?.();
      let again: ReturnType<typeof makeFileRun> | undefined;
      let ready!: (r: ReturnType<typeof makeFileRun>) => void;
      const made = new Promise<ReturnType<typeof makeFileRun>>((r) => (ready = r));
      const next = await restartColdRig(cold, (reg, host, serverData) => {
        reg.registerKind(fileKind({ serverData, host, tables: { installedFull: (id) => (opts.manifest === false ? undefined : cold.tables.installedFull(id)) }, directions: { export: (ctx: FileOutputCtx) => Effect.promise(() => made).pipe(Effect.flatMap((r) => r.directions.export(ctx))) } }) as unknown as KindSpec);
      });
      again = makeFileRun({ host: next.host, engine: next.engine, projects, authorOf, serverData: cold.serverData });
      ready(again);
      return { end: await next.wait(job.id, LONG / 2), swept, left };
    },
  };
}

/** Holds the export at `at` (the seam's step and target), forever: what a crash there leaves. */
function holdAt(r: Rig, which: "moving" | "moved", at: (step: "stage" | "place", to: string) => boolean, then?: (to: string) => void): Promise<string> {
  return new Promise((held, failed) => {
    r.hooks[which] = (step, to) => {
      if (!at(step, to)) return;
      try {
        then?.(to);
      } catch (e) {
        failed(e);
        throw e;
      }
      held(to);
      return new Promise<void>(() => undefined);
    };
  });
}

/** Whether this file system keeps birth times (where it does not, an identity, size and hash are the evidence). */
const BIRTH = statSync(tmpdir(), { bigint: true }).birthtimeNs > 0n;
// The birth-time test is skipped where the temp folder keeps none: said, never silent (#942 review round 5).
if (!BIRTH) console.warn(`plugin-file-export-restart: ${tmpdir()} keeps no birth times; the birth-time rollback test is skipped`);

/**
 * Makes the place of `path` stuck in the process's limiter (a call under it that does not return)
 * until the test ends: then the call returns and frees its place in the limiter's lane, which
 * every later test of this file shares.
 */
const stick = (path: string): (() => void) => {
  let release: (() => void) | undefined;
  void ORIGINAL_FS.call(path, () => new Promise<void>((r) => (release = r)), { deadlineMs: 50 }).catch(() => undefined);
  cleanups.push(() => release?.());
  return () => release?.();
};

/** `stick(path)`, once the limiter took its place for stuck: the stuck call's release. */
const stuckAt = async (path: string): Promise<() => void> => {
  const release = stick(path);
  await until(() => ORIGINAL_FS.stuck().some((x) => x.mount === ORIGINAL_FS.placeOf(path)), LONG / 4);
  return release;
};

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
/** How long the throttled copy of `VTT` sleeps (`commitThrottle`, bytes a second). */
const COPY_MS = 2500;

/**
 * Starts an export of `subs.vtt` whose stage copy is throttled, and stops it once the copy made
 * its temporary and recorded its identity (`tempRecordOf`): the job and the temporary's path.
 * Every copy stays throttled until the caller's crash ended this one (`copyStopped`), or the test
 * ends: the record is written before the copy reads the throttle, so lifting it at once could let
 * this copy finish before the crash (#942 review round 5). A cancelled copy is left as a killed
 * process leaves it (`commitAbandon`): its temporary where it is, no handle open (round 7).
 */
async function midCopy(r: Rig): Promise<{ job: JobView; temp: string }> {
  const temps = join(r.cold.serverData, "media", "export-temps");
  testHooks!.commitThrottle(Math.ceil((VTT.length * 1000) / COPY_MS));
  testHooks!.commitAbandon(true);
  cleanups.push(unthrottle, () => testHooks!.commitAbandon(false));
  void r.start(files("subs.vtt"));
  const nonce = await until(() => (existsSync(temps) ? readdirSync(temps).find((n) => /^[0-9]+$/u.test(n)) : undefined), LONG / 4);
  const job = r.job();
  const stage = placed(r, job)["subs.vtt"]!.stage;
  const temp = join(dirname(stage), `.${basename(stage)}.fin-shm-${process.pid}-${nonce}.tmp`);
  expect(existsSync(temp)).toBe(true);
  return { job, temp };
}

/** Every later copy unthrottled (`midCopy`). */
const unthrottle = () => testHooks!.commitThrottle(0);

/**
 * After the crash: the stopped copy wakes from its throttle, finds itself cancelled and stops as
 * a killed process does (`midCopy`), so the next start finds its temporary with no handle on it,
 * as after a real crash (Windows refuses to remove or replace a file another handle holds open,
 * and the copy shares its temporary with no one). Later copies run unthrottled.
 */
const copyStopped = async (): Promise<void> => {
  // wall-clock: the stopped copy sleeps out its throttle (COPY_MS) before its cancel check; nothing to wait on.
  await sleep(COPY_MS + 500);
  unthrottle();
};

const placed = (r: Rig, job: JobView): Record<string, PlacedEntry> => (JSON.parse(readFileSync(join(r.jobDir(job), PLACED), "utf8")) as { files: Record<string, PlacedEntry> }).files;

describe("a file export across a restart", () => {
  test(
    "rollback_never_removes_a_file_that_reused_the_placed_identity",
    async () => {
      const r = await rig();
      // Crash with `a.vtt` placed and recorded, before `b.vtt`'s move.
      const held = holdAt(r, "moving", (step, to) => step === "place" && basename(to) === "b.vtt");
      void r.start(files("a.vtt", "b.vtt"));
      await held;
      const job = r.job();
      // The user replaces `a.vtt` with a file of their own; its identity is taken for the placed
      // one's (as an inode reused once the first file was deleted).
      const a = join(r.dir, EXPORTS, "a.vtt");
      unlinkSync(a);
      writeFileSync(a, "the user's own a.vtt");
      const theirs = idOf(a);
      const record = JSON.parse(readFileSync(join(r.jobDir(job), PLACED), "utf8")) as { version: number; files: Record<string, PlacedEntry> };
      record.files["a.vtt"] = { ...record.files["a.vtt"]!, placed: { path: a, id: theirs } };
      writeFileSync(join(r.jobDir(job), PLACED), JSON.stringify(record));
      // The re-run's outputs' check refuses `b.vtt`: the undo must not take the user's file.
      truncateSync(join(r.jobDir(job), "out", "b.vtt"), 3);
      const { end } = await r.restart(job);
      expect(end).toMatchObject({ state: "failed", error: { code: "FILE_OUTPUT_INVALID", details: { file: "b.vtt", reason: "size" } } });
      expect([idOf(a), readFileSync(a, "utf8")]).toEqual([theirs, "the user's own a.vtt"]);
      expect(r.ls(EXPORTS)).toEqual(["a.vtt"]);
    },
    LONG,
  );

  test(
    "sweep_never_removes_a_file_at_a_recorded_stage_name",
    async () => {
      const r = await rig();
      // Stopped after the stage was recorded and registered, before its move; a file is at the
      // stage's name by then (its owner learnt it): never the export's.
      let occupant = "";
      const held = holdAt(
        r,
        "moving",
        (step) => step === "stage",
        (to) => {
          // Before the stage's move its folder may not exist yet (fin-shm makes it).
          mkdirSync(dirname(to), { recursive: true });
          writeFileSync(to, "an occupant");
          occupant = idOf(to);
        },
      );
      void r.start(files("subs.vtt"));
      const stage = await held;
      const job = r.job();
      const { end, swept } = await r.restart(job);
      expect(swept).not.toContain(stage);
      expect([idOf(stage), readFileSync(stage, "utf8")]).toEqual([occupant, "an occupant"]);
      // The re-run staged again under a new name and placed the file.
      expect(end).toMatchObject({ state: "succeeded" });
      expect(r.ls(EXPORTS)).toEqual([basename(stage), "subs.vtt"].sort());
    },
    LONG,
  );

  test(
    "a_crash_mid_copy_leaves_only_its_temporary_which_the_next_start_removes_by_its_identity",
    async () => {
      const r = await rig();
      // A real copy, stopped while its temporary exists: the native move made it exclusively and
      // recorded its identity before writing (#942 review round 4).
      const { job, temp } = await midCopy(r);
      const { end, swept } = await r.restart(job, { afterCrash: async () => {
        await copyStopped();
        expect(existsSync(temp)).toBe(true);
      } });
      expect(swept).toContain(temp);
      expect(end).toMatchObject({ state: "succeeded" });
      expect(r.ls(EXPORTS)).toEqual(["subs.vtt"]);
    },
    LONG,
  );

  test(
    "a_temporary_replaced_after_the_crash_is_left_by_the_sweep",
    async () => {
      const r = await rig();
      const { job, temp } = await midCopy(r);
      let theirs = "";
      const { end, swept, left } = await r.restart(job, {
        afterCrash: async () => {
          await copyStopped();
          // Someone puts another file at the temporary's name (a new file, renamed over it).
          writeFileSync(`${temp}.theirs`, "someone else's");
          renameSync(`${temp}.theirs`, temp);
          theirs = idOf(temp);
        },
      });
      expect(swept).not.toContain(temp);
      expect(left).toContain(temp);
      expect(end).toMatchObject({ state: "succeeded" });
      expect([idOf(temp), readFileSync(temp, "utf8")]).toEqual([theirs, "someone else's"]);
      expect(r.ls(EXPORTS)).toEqual([basename(temp), "subs.vtt"].sort());
    },
    LONG,
  );

  test(
    "validation_failure_after_an_unrecorded_rename_undoes_it",
    async () => {
      const r = await rig();
      // Crash right after `a.vtt`'s rename, before it was recorded placed.
      const held = holdAt(r, "moved", (step, to) => step === "place" && basename(to) === "a.vtt");
      void r.start(files("a.vtt", "b.vtt"));
      await held;
      const job = r.job();
      expect(placed(r, job)["a.vtt"]?.placed).toBeUndefined();
      truncateSync(join(r.jobDir(job), "out", "b.vtt"), 3);
      const { end } = await r.restart(job);
      expect(end).toMatchObject({ state: "failed", error: { code: "FILE_OUTPUT_INVALID", details: { file: "b.vtt", reason: "size" } } });
      expect(r.ls(EXPORTS)).toEqual([]);
      // The engine's terminal end deletes the job's folder (after the end is answered).
      await until(() => !existsSync(r.jobDir(job)), LONG / 4);
    },
    LONG,
  );

  test(
    "a_linked_output_refused_before_the_handler_still_undoes_the_placement",
    async () => {
      const r = await rig();
      const held = holdAt(r, "moved", (step, to) => step === "place" && basename(to) === "a.vtt");
      void r.start(files("a.vtt", "b.vtt"));
      await held;
      const job = r.job();
      // 5C's tree check refuses a link in `out/` before the handler runs at all.
      const b = join(r.jobDir(job), "out", "b.vtt");
      unlinkSync(b);
      symlinkSync(join(r.jobDir(job), "out", "a.vtt"), b);
      const { end } = await r.restart(job);
      expect(end).toMatchObject({ state: "failed", error: { code: "FILE_OUTPUT_INVALID", details: { file: "b.vtt", reason: "link" } } });
      expect(r.ls(EXPORTS)).toEqual([]);
    },
    LONG,
  );

  test(
    "a_stuck_destination_on_the_re_run_keeps_a_removal_record_for_each_file_of_the_earlier_run",
    async () => {
      for (const at of ["placed", "renamedUnrecorded"] as const) {
        const r = await rig();
        // Stopped with `a.vtt` placed and recorded (before `b.vtt`'s move), or right after
        // `a.vtt`'s rename, before it was recorded placed (#942 review round 4).
        const held = at === "placed" ? holdAt(r, "moving", (step, to) => step === "place" && basename(to) === "b.vtt") : holdAt(r, "moved", (step, to) => step === "place" && basename(to) === "a.vtt");
        void r.start(files("a.vtt", "b.vtt"));
        await held;
        const job = r.job();
        const record = placed(r, job);
        // The project's folder stops answering (a stuck share): every call on an original under
        // its place is refused `MEDIA_BUSY`, so the re-run cannot resolve its destination, nor
        // remove anything there now. Each file of the earlier run keeps a removal record (in the
        // server's data, outliving the job) of its identity: the next start's sweep tries again.
        stick(r.dir);
        await until(() => ORIGINAL_FS.stuck().some((x) => x.mount === ORIGINAL_FS.placeOf(r.dir)), LONG / 4);
        const { end } = await r.restart(job);
        expect(end, at).toMatchObject({ state: "failed", error: { code: "MEDIA_BUSY" } });
        const pending = (await readExportRecord(r.cold.serverData)).filter((e) => e.job.startsWith(`${job.id}:remove:`));
        const a = join(r.dir, EXPORTS, "a.vtt");
        expect(
          pending.filter((e) => e.path === a).map((e) => e.id),
          at,
        ).toEqual([record["a.vtt"]!.stagedId]);
        expect(
          pending.filter((e) => e.path === record["b.vtt"]!.stage).map((e) => e.id),
          at,
        ).toEqual([record["b.vtt"]!.stagedId]);
        await finish();
      }
    },
    LONG * 2,
  );

  test(
    "a_stuck_destination_after_a_clean_sweep_still_keeps_a_removal_record_for_each_file_of_the_earlier_run",
    async () => {
      for (const at of ["placed", "renamedUnrecorded"] as const) {
        const r = await rig();
        const held = at === "placed" ? holdAt(r, "moving", (step, to) => step === "place" && basename(to) === "b.vtt") : holdAt(r, "moved", (step, to) => step === "place" && basename(to) === "a.vtt");
        void r.start(files("a.vtt", "b.vtt"));
        await held;
        const job = r.job();
        const record = placed(r, job);
        // The next start's sweep runs on a folder that answers, and settles the earlier run's
        // stage entries (b.vtt's stage removed, a.vtt's gone by its rename); only then does the
        // folder stop answering, so the re-run cannot resolve its destination (#942 review round
        // 5). Its undo still knows the folder the earlier run walked (`placed.json`), and keeps a
        // removal record of a.vtt for the start after.
        const { end, swept } = await r.restart(job, { afterSweep: async () => void (await stuckAt(r.dir)) });
        expect(swept, at).toContain(record["b.vtt"]!.stage);
        expect(end, at).toMatchObject({ state: "failed", error: { code: "MEDIA_BUSY" } });
        const pending = (await readExportRecord(r.cold.serverData)).filter((e) => e.job.startsWith(`${job.id}:remove:`));
        const a = join(r.dir, EXPORTS, "a.vtt");
        expect(
          pending.filter((e) => e.path === a).map((e) => e.id),
          at,
        ).toEqual([record["a.vtt"]!.stagedId]);
        await finish();
      }
    },
    LONG * 2,
  );

  test(
    "a_failure_right_after_the_stage_move_leaves_the_stage_to_the_undo_and_the_sweep",
    async () => {
      const r = await rig();
      // Right after the stage's move its folder stops answering (#942 review round 5): the move's
      // identity and birth are recorded before any other call there, so the undo records the
      // stage's removal and the next start's sweep, once the folder answers, removes it.
      let stage = "";
      let release: (() => void) | undefined;
      r.hooks.moved = async (step, to) => {
        if (step !== "stage") return;
        stage = to;
        release = await stuckAt(r.dir);
      };
      const exit = await r.start(files("subs.vtt"));
      expect(Exit.isFailure(exit)).toBe(true);
      const job = r.job();
      await until(() => !existsSync(r.jobDir(job)), LONG / 4);
      const mine = idOf(stage);
      const pending = (await readExportRecord(r.cold.serverData)).filter((e) => e.job.startsWith(`${job.id}:remove:`));
      expect(pending.filter((e) => e.path === stage).map((e) => e.id)).toEqual([mine]);
      release!();
      await until(() => !ORIGINAL_FS.stuck().some((x) => x.mount === ORIGINAL_FS.placeOf(r.dir)), LONG / 4);
      const swept = await sweepExportTemporaries(r.cold.serverData, () => false);
      expect(swept).toContain(stage);
      expect(r.ls(EXPORTS)).toEqual([]);
    },
    LONG,
  );

  test(
    "a_move_that_answers_after_its_deadline_records_what_landed_and_the_next_start_removes_only_that",
    async () => {
      for (const swapped of [false, true]) {
        const r = await rig();
        // The stage's move lands, then answers after its deadline (a slow share): its call is
        // refused `MEDIA_BUSY` and the job fails knowing nothing of the stage; the late answer
        // records it for removal by its identity and content (#942 review round 6). With the
        // stage swapped for another file of the same bytes before the answer, that file is left.
        let release!: () => void;
        const answered = new Promise<void>((res) => (release = res));
        cleanups.push(() => release());
        let stage = "";
        r.hooks.moveDeadlineMs = 300;
        r.hooks.answering = (step, to) => {
          if (step !== "stage") return;
          stage = to;
          return answered;
        };
        const exit = await r.start(files("subs.vtt"));
        expect(Exit.isFailure(exit) ? (Exit.findErrorOption(exit) as { value?: FinError }).value?.code : "succeeded", String(swapped)).toBe("MEDIA_BUSY");
        const job = r.job();
        const landed = idOf(stage);
        if (swapped) {
          writeFileSync(`${stage}.theirs`, VTT);
          renameSync(`${stage}.theirs`, stage);
        }
        const theirs = idOf(stage);
        release();
        const late = await until(async () => (await readExportRecord(r.cold.serverData)).find((e) => e.job.startsWith(`${job.id}:late:stage:0:`)), LONG / 4);
        expect([late.path, late.id], String(swapped)).toEqual([stage, landed]);
        await until(() => !ORIGINAL_FS.stuck().some((x) => x.mount === ORIGINAL_FS.placeOf(r.dir)), LONG / 4);
        const left: string[] = [];
        const swept = await sweepExportTemporaries(r.cold.serverData, () => false, { left: (p) => left.push(p) });
        if (swapped) {
          expect(swept, "swapped").not.toContain(stage);
          expect(left, "swapped").toContain(stage);
          expect([idOf(stage), readFileSync(stage, "utf8")]).toEqual([theirs, VTT]);
          expect(r.ls(EXPORTS)).toEqual([basename(stage)]);
        } else {
          expect(swept, "landed").toContain(stage);
          expect(r.ls(EXPORTS)).toEqual([]);
        }
        expect((await readExportRecord(r.cold.serverData)).filter((e) => e.job.startsWith(`${job.id}:late:`)), String(swapped)).toEqual([]);
        await finish();
      }
    },
    LONG * 2,
  );

  test(
    "a_move_that_fails_after_making_its_temporary_drops_the_temporary_record_once_it_is_gone",
    async () => {
      const r = await rig();
      // The stage's copy makes its temporary, records it, then its writes fail (a full disk): it
      // removes the temporary and answers `noSpace`. The temporary is gone (ENOENT), so its record
      // goes too (#942 review rounds 5-6); nothing is left in the destination.
      // A full disk: ENOSPC (28) on Linux and macOS, ERROR_DISK_FULL (112) on Windows.
      testHooks!.commitFail(process.platform === "win32" ? 112 : 28);
      cleanups.push(() => testHooks!.commitFail(0));
      const exit = await r.start(files("subs.vtt"));
      expect(Exit.isFailure(exit) ? (Exit.findErrorOption(exit) as { value?: FinError }).value?.details : undefined).toMatchObject({ reason: "space" });
      testHooks!.commitFail(0);
      const job = r.job();
      const stage = (await readExportRecord(r.cold.serverData)).find((e) => e.job.startsWith(`${job.id}:stage:0:`));
      expect(stage?.nonce).toMatch(/^[0-9]+$/u);
      expect(existsSync(tempRecordOf(r.cold.serverData, stage!.nonce!))).toBe(false);
      expect(r.ls(EXPORTS)).toEqual([]);
    },
    LONG,
  );

  test(
    "a_re_run_that_answers_a_file_placed_drops_the_earlier_removals_of_that_file",
    async () => {
      for (const at of ["placed", "renamedUnrecorded"] as const) {
        const r = await rig();
        const held = at === "placed" ? holdAt(r, "moving", (step, to) => step === "place" && basename(to) === "b.vtt") : holdAt(r, "moved", (step, to) => step === "place" && basename(to) === "a.vtt");
        void r.start(files("a.vtt", "b.vtt"));
        await held;
        const job = r.job();
        const raw = JSON.parse(readFileSync(join(r.jobDir(job), PLACED), "utf8")) as { root: string; rootId: string; files: Record<string, PlacedEntry> };
        const e = raw.files["a.vtt"]!;
        const a = join(r.dir, EXPORTS, "a.vtt");
        // An earlier undo of this job recorded a.vtt's removal and stopped before it settled (its
        // sweep failing too): the re-run adopts a.vtt and answers it placed, so that removal is
        // dropped; the start after must never remove the user's exported file (#942 review round 6).
        const id = e.placed?.id ?? e.stagedId!;
        const birth = e.placed?.birth ?? e.stagedBirth;
        const pending = { job: `${job.id}:remove:1:0`, path: a, host: hostname(), pid: process.pid, root: raw.root, rootId: raw.rootId, id, bytes: e.bytes, blake3: e.blake3, ...(birth === undefined ? {} : { birth }) };
        const { end } = await r.restart(job, { afterSweep: () => recordExport(r.cold.serverData, pending) });
        expect(end, at).toMatchObject({ state: "succeeded" });
        expect((await readExportRecord(r.cold.serverData)).filter((x) => x.path === a && x.job.includes(":remove:")), at).toEqual([]);
        await sweepExportTemporaries(r.cold.serverData, () => false);
        expect([idOf(a), readFileSync(a, "utf8")], at).toEqual([id, VTT]);
        expect(r.ls(EXPORTS), at).toEqual(["a.vtt", "b.vtt"]);
        await finish();
      }
    },
    LONG * 2,
  );

  test(
    "a_re_run_whose_command_is_gone_still_undoes_the_earlier_run",
    async () => {
      const r = await rig();
      // Stopped right after `a.vtt`'s rename, before it was recorded placed; the plugin's manifest
      // no longer declares the command at the next start: the job fails before its handler, and
      // still undoes what the earlier run did (#942 review round 4).
      const held = holdAt(r, "moved", (step, to) => step === "place" && basename(to) === "a.vtt");
      void r.start(files("a.vtt", "b.vtt"));
      await held;
      const job = r.job();
      const { end } = await r.restart(job, { manifest: false });
      expect(end).toMatchObject({ state: "failed", error: { code: "PLUGIN_NOT_FOUND" } });
      expect(r.ls(EXPORTS)).toEqual([]);
    },
    LONG,
  );

  test(
    "a_removal_that_blocks_times_out_keeps_its_record_and_never_holds_the_job",
    async () => {
      const r = await rig();
      // `b.vtt`'s move is refused; the native removal of `a.vtt` never answers (a dead mount).
      r.hooks.refuse = (step, to) => (step === "place" && basename(to) === "b.vtt" ? "noSpace" : undefined);
      // It answers once the test ends (a lane's place held for good would starve every later test).
      let unblock!: () => void;
      const blocked = new Promise<void>((r) => (unblock = r));
      cleanups.push(() => unblock());
      r.hooks.removing = (path) => (basename(path) === "a.vtt" ? blocked : undefined);
      r.hooks.removeDeadlineMs = 300;
      const exit = await r.start(files("a.vtt", "b.vtt"));
      expect(Exit.isFailure(exit)).toBe(true);
      const job = r.job();
      await until(() => !existsSync(r.jobDir(job)), LONG / 4);
      // The timed-out call marks its folder stuck: `b.vtt`'s stage there is not tried either.
      // Each keeps its removal record (the job's folder is gone) for the next start's sweep.
      const left = r.ls(EXPORTS);
      expect(left).toEqual([expect.stringMatching(/-1-[0-9]+\.fin-export\.tmp$/u), "a.vtt"]);
      const pending = (await readExportRecord(r.cold.serverData)).filter((e) => e.job.startsWith(`${job.id}:remove:`));
      expect(pending.map((e) => basename(e.path))).toEqual(expect.arrayContaining(left));
    },
    LONG,
  );

  // CI's hosts (Linux ext4 and tmpfs, macOS APFS, Windows NTFS) keep birth times: the test below must run there.
  test.runIf(process.env.CI !== undefined)("ci_hosts_keep_birth_times", () => {
    expect(BIRTH).toBe(true);
  });

  // Not on Windows (#942 review round 7), where its case cannot happen: an NTFS file ID carries its
  // MFT record's sequence number, which changes when the record is reused, so a new file never
  // takes the placed file's identity; this test forges that, and NTFS tunnelling gives the copy
  // written at the name within about 15 s the placed file's creation time too, so nothing would
  // tell them apart but the identity it forged.
  test.skipIf(!BIRTH || process.platform === "win32")(
    "rollback_never_removes_an_identical_copy_that_reused_the_placed_identity",
    async () => {
      const r = await rig();
      const held = holdAt(r, "moving", (step, to) => step === "place" && basename(to) === "b.vtt");
      void r.start(files("a.vtt", "b.vtt"));
      await held;
      const job = r.job();
      // The user replaces `a.vtt` with a byte-identical file; its identity is taken for the placed
      // one's (as an inode reused): only the birth time recorded tells them apart (#942 review round 4).
      const a = join(r.dir, EXPORTS, "a.vtt");
      unlinkSync(a);
      writeFileSync(a, VTT);
      const theirs = idOf(a);
      const record = JSON.parse(readFileSync(join(r.jobDir(job), PLACED), "utf8")) as { version: number; files: Record<string, PlacedEntry> };
      const was = record.files["a.vtt"]!.placed!;
      expect(was.birth).toMatch(/^[1-9][0-9]*$/u);
      record.files["a.vtt"] = { ...record.files["a.vtt"]!, placed: { ...was, id: theirs } };
      writeFileSync(join(r.jobDir(job), PLACED), JSON.stringify(record));
      truncateSync(join(r.jobDir(job), "out", "b.vtt"), 3);
      const { end } = await r.restart(job);
      expect(end).toMatchObject({ state: "failed", error: { code: "FILE_OUTPUT_INVALID", details: { file: "b.vtt", reason: "size" } } });
      expect([idOf(a), readFileSync(a, "utf8")]).toEqual([theirs, VTT]);
      expect(r.ls(EXPORTS)).toEqual(["a.vtt"]);
    },
    LONG,
  );

  test(
    "a_failed_removal_outlives_the_job_and_the_next_start_retries_it",
    async () => {
      const r = await rig();
      // `b.vtt`'s move is refused; removing `a.vtt` fails (an I/O error) in this server, the
      // export's undo and the kind's rollback after it both.
      r.hooks.refuse = (step, to) => (step === "place" && basename(to) === "b.vtt" ? "noSpace" : undefined);
      r.hooks.removing = (path) => {
        if (basename(path) === "a.vtt") throw new Error("EIO");
      };
      const exit = await r.start(files("a.vtt", "b.vtt"));
      expect(Exit.isFailure(exit)).toBe(true);
      const job = r.job();
      // The engine's terminal path ran: the job's folder (and its `placed.json`) is gone.
      await until(() => !existsSync(r.jobDir(job)), LONG / 4);
      expect(r.ls(EXPORTS)).toEqual(["a.vtt"]);
      const pending = (await readExportRecord(r.cold.serverData)).filter((e) => e.job.startsWith(`${job.id}:remove:`));
      expect(pending.map((e) => basename(e.path))).toEqual(["a.vtt"]);
      // The next start's sweep removes it, under the same checks, and drops its record.
      const { swept } = await r.restart(job);
      expect(swept).toEqual([join(r.dir, EXPORTS, "a.vtt")]);
      expect(r.ls(EXPORTS)).toEqual([]);
      expect((await readExportRecord(r.cold.serverData)).filter((e) => e.job.startsWith(`${job.id}:remove:`))).toEqual([]);
    },
    LONG,
  );

  test(
    "a_corrupt_record_places_and_removes_nothing_and_is_kept",
    async () => {
      for (const corrupt of ["truncated", "nullEntry"] as const) {
        const r = await rig();
        const held = holdAt(r, "moving", (step, to) => step === "place" && basename(to) === "b.vtt");
        void r.start(files("a.vtt", "b.vtt"));
        await held;
        const job = r.job();
        const path = join(r.jobDir(job), PLACED);
        const text = readFileSync(path, "utf8");
        const bad = corrupt === "truncated" ? text.slice(0, Math.floor(text.length / 2)) : JSON.stringify({ ...JSON.parse(text), files: { ...JSON.parse(text).files, "a.vtt": null } });
        writeFileSync(path, bad);
        const a = join(r.dir, EXPORTS, "a.vtt");
        const mine = idOf(a);
        const { end, swept } = await r.restart(job);
        expect(end, corrupt).toMatchObject({ state: "failed", error: { code: "EXPORT_DESTINATION", details: { reason: "record" } } });
        // The re-run placed and removed nothing: `a.vtt` stays as it was. Only the sweep removed
        // `b.vtt`'s stage, by the identity and content it recorded in the server's data.
        expect(swept.map((p) => basename(p)), corrupt).toEqual([expect.stringMatching(/-1-[0-9]+\.fin-export\.tmp$/u)]);
        expect(r.ls(EXPORTS), corrupt).toEqual(["a.vtt"]);
        expect(idOf(a), corrupt).toBe(mine);
        expect(readFileSync(join(r.cold.serverData, "media", "export-records", `${job.id}.json`), "utf8"), corrupt).toBe(bad);
        await finish();
      }
    },
    LONG * 2,
  );
});
