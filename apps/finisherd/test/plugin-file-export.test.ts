// A file export's placement (8L Task 6, Decision 6): the plugin reads the branch snapshot held at
// submit and writes its declared files to `out/`; after its process exited the host holds `out/`
// to the answer (fin-shm's rule 1, the declared size, a declared type's extension, nothing else:
// `FILE_OUTPUT_INVALID {file, reason}`, 5C's own refusal of a link in `out/` read the same way)
// and moves each into `workspace/shared/exports/<plugin-local>/<name>` (or a person's `out`) under
// `exportDestination`'s rules, walked from a pinned folder without following a link, never over a
// file there or at a project state file's name (a taken name gains `-<n>`); the answer names each
// file as placed, relative to the project. An agent's (here an MCP client's) folder stays in its
// workspace. A re-run after a crash answers only what it can prove this job placed. The
// fixture plugin (the 8B probe) is installed straight into the control tables through the cold rig
// (`fileCommands` is not consumable until Task 7), under the real plugin host, job engine and
// project registry. Every wait is on a gate the test opens or a state it polls, never on the clock.
import { chmodSync, existsSync, linkSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, renameSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { hostname, tmpdir } from "node:os";
import { basename, dirname, join, sep } from "node:path";
import { defaultScopes, type FinError, type JobView, type Principal } from "@finisher/contracts";
import type { CommittedTx, FileExported, FileRun, Permission } from "@finisher/core-types";
import { Effect, Exit, Fiber, Scope } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { authorOf } from "../src/chain/policy.ts";
import type { KindSpec } from "../src/jobs/kinds.ts";
import { FILE_KIND, type FileOutputCtx, fileKind } from "../src/jobs/kinds/plugin.file.ts";
import { blake3Hex, pluginFileMove, testHooks } from "@finisher/fin-node";
import { readExportRecord, recordExport } from "../src/media/destination.ts";
import { sweepExportTemporaries } from "../src/media/export-sweep.ts";
import { tempRecordOf } from "../src/media/exports-record.ts";
import { type ExportHooks, type ExportTarget, exportTarget, isShortName, normalizeLinkTarget, PLACED, type PlacedEntry, shortNameIn } from "../src/plugins/files/export.ts";
import { makeFileRun } from "../src/plugins/files/run.ts";
import type { RunDecision } from "../src/plugins/host/command-run.ts";
import { grantsDigest } from "../src/agent/egress-authorization.ts";
import { LOCAL } from "../src/principal.ts";
import { makeProjectRegistry, type ProjectRegistryShape } from "../src/projects.ts";
import { until } from "./support/jobs.ts";
import { addAsset, insert, tx } from "./support/ndjson-client.ts";
import { closeColdRigs, type ColdRig, coldRig, ID, probeDir, VERSION } from "./support/plugin-cold-rig.ts";

const LONG = 60_000;
const VTT = "WEBVTT\n\n00:00.000 --> 00:01.000\nhello\n";
const ARGS = { type: "object", additionalProperties: true, properties: {} };
const EXPORT = { name: "vtt", title: "Export VTT", direction: "export", produces: ["text/vtt"], args: ARGS };
const JSON_EXPORT = { name: "json", title: "Export JSON", direction: "export", produces: ["application/json"], args: ARGS };
const GRANTS: Permission[] = [{ perm: "project:read" }];
/** Where the probe's exports go by default (`<plugin-local>` of `@test/probe`). */
const EXPORTS = "workspace/shared/exports/probe";
const MCP_ID = "01mcp00000000000000000000a";
const mcp = (): Principal => ({ kind: "mcp", id: MCP_ID, scopes: defaultScopes("local").filter((s) => s.startsWith("project.") || s.startsWith("plugin.read") || s === "jobs.submit"), projects: "*", branches: "*", human: false });
const AGENT = { kind: "agent", id: "s1", scopes: defaultScopes("local"), projects: "*", branches: "*", human: false } as unknown as Principal;

const cleanups: Array<() => Promise<void> | void> = [];
afterEach(async () => {
  for (const c of cleanups.splice(0).reverse()) await c();
  await closeColdRigs();
});

interface Rig {
  readonly cold: ColdRig;
  readonly projects: ProjectRegistryShape;
  readonly projectId: string;
  /** The project folder (canonical). */
  readonly dir: string;
  /** The project's asset. */
  readonly asset: string;
  readonly kind: KindSpec;
  readonly files: ReturnType<typeof makeFileRun>;
  /** The placement's test seams (set per test). */
  readonly hooks: ExportHooks;
  as(p: Principal): void;
  /** An export of `probe` (the probe's `args.probe`) as the current invoker, to `out` if given. */
  run(probe: Record<string, unknown>, out?: string, command?: Record<string, unknown>, decided?: RunDecision): Promise<Exit.Exit<FileExported, FinError>>;
  head(): Promise<number>;
  commit(t: Record<string, unknown>): Promise<CommittedTx>;
  /** The export jobs, newest last. */
  jobs(): JobView[];
  /** Opens the probe's gate `name`. */
  open(name: string): void;
  /** The job's `out/` on the host. */
  outOf(job: JobView): string;
  /** The names in the project's folder `rel`, sorted (none when it is missing). */
  ls(rel: string): string[];
}

async function rig(o: { readonly swept?: PromiseLike<unknown> } = {}): Promise<Rig> {
  let files: ReturnType<typeof makeFileRun> | undefined;
  let tables: ColdRig["tables"] | undefined;
  let kind: KindSpec | undefined;
  const cold = await coldRig({
    manifest: { contributes: { fileCommands: [EXPORT, JSON_EXPORT] } },
    register: (r, host, serverData) => {
      kind = fileKind({ serverData, host, tables: { installedFull: (id) => tables?.installedFull(id) }, directions: { export: (ctx: FileOutputCtx) => files!.directions.export(ctx) } }) as unknown as KindSpec;
      r.registerKind(kind);
    },
  });
  tables = cold.tables;
  writeFileSync(join(probeDir(cold.serverData), "kinds.json"), JSON.stringify([{ kind: FILE_KIND, version: 1 }]));
  const scope = Effect.runSync(Scope.make());
  const projects = await Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(join(cold.serverData, "registry"))));
  cleanups.push(() => Effect.runPromise(Scope.close(scope, Exit.void)));
  // The project lies outside the server's data (an export into the server's data is refused).
  const home = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-export-p-")));
  cleanups.push(() => rmSync(home, { recursive: true, force: true }));
  const { projectId } = await Effect.runPromise(projects.create(join(home, "p"), "Exports", "30"));
  const committed = (await Effect.runPromise(projects.commit(projectId, tx("t-asset", 0, [addAsset()])))) as CommittedTx;
  await Effect.runPromise(projects.commit(projectId, tx("t-base", 1, [insert(0, 5, committed.bindings["$a"])])));
  const dir = realpathSync(projects.dirOf(projectId)!);
  for (const d of ["workspace/s1", "workspace/s2", "workspace/shared", "assets"]) mkdirSync(join(dir, d), { recursive: true });
  let live: Principal = LOCAL;
  cold.host.serve({
    live: (owner) => (owner.kind === live.kind && owner.id === live.id ? live : undefined),
    reach: { subtree: (_p, _root, _project, branch) => Effect.succeed(branch) },
    snapshot: (id, branch) => projects.snapshot(id, branch),
  });
  const hooks: ExportHooks = {};
  files = makeFileRun({ host: cold.host, engine: cold.engine, projects, authorOf, serverData: cold.serverData, exportHooks: hooks, ...(o.swept === undefined ? {} : { swept: o.swept }) });
  return {
    cold,
    projects,
    projectId,
    dir,
    asset: committed.bindings["$a"]!,
    kind: kind!,
    files,
    hooks,
    as(p) {
      live = p;
    },
    run: (probe, out, command = EXPORT, decided) =>
      Effect.runPromiseExit(
        files!.runExport(live, { projectId, plugin: { id: ID, version: VERSION, grants: [...GRANTS] }, command: command as never, args: { probe }, ...(out === undefined ? {} : { out }), ...(decided === undefined ? {} : { decided }) }),
      ),
    head: async () => (await Effect.runPromise(projects.snapshot(projectId, "main"))).rev,
    commit: (t) => Effect.runPromise(projects.commit(projectId, t)) as Promise<CommittedTx>,
    jobs: () => cold.engine.list({ limit: 50 }).jobs.filter((j) => j.kind === FILE_KIND).sort((a, b) => a.createdAt - b.createdAt || (a.id < b.id ? -1 : 1)),
    open: (name) => writeFileSync(join(probeDir(cold.serverData), name), ""),
    outOf: (job) => join(cold.serverData, "jobs", job.id, "out"),
    ls: (rel) => (existsSync(join(dir, rel)) ? readdirSync(join(dir, rel)).sort() : []),
  };
}

const value = <A>(e: Exit.Exit<A, FinError>): A => {
  if (Exit.isSuccess(e)) return e.value;
  throw new Error(`expected success, got ${JSON.stringify(Exit.findErrorOption(e))}`);
};
const errorOf = (e: Exit.Exit<unknown, FinError>): FinError | undefined => (Exit.isSuccess(e) ? undefined : (Exit.findErrorOption(e) as { value?: FinError }).value);
/** A probe that writes `subs.vtt` and declares it. */
const subs = (more: Record<string, unknown> = {}) => ({ outputs: [{ name: "subs.vtt", text: VTT }], answer: { direction: "export", files: [{ name: "subs.vtt", mediaType: "text/vtt", bytes: VTT.length }] }, ...more });
const placedAt = (path: string) => ({ external: false, path });
/** `"<dev>:<ino>"` of `path` itself. */
const idOf = (path: string): string => {
  const st = lstatSync(path, { bigint: true });
  return `${st.dev}:${st.ino}`;
};

/**
 * A server restart after a crash (#942 review round 2): the start-up sweep of commit temporaries
 * runs with this process taken for dead (`sweepExportTemporaries`), as the next server's start
 * runs it before any export, so every stage the crash left is gone before the re-run.
 */
const restart = (r: Rig): Promise<string[]> => sweepExportTemporaries(r.cold.serverData, () => false);
/** The job's `placed.json` entries. */
const placedRecord = (d: { readonly out: string }): Record<string, PlacedEntry> =>
  (JSON.parse(readFileSync(join(d.out, "..", PLACED), "utf8")) as { files: Record<string, PlacedEntry> }).files;

/** A JSON export of one file `name`. */
const json = (name: string) => ({ outputs: [{ name, text: "{}" }], answer: { direction: "export", files: [{ name, mediaType: "application/json", bytes: 2 }] } });

interface Direct {
  readonly id: string;
  readonly out: string;
  /** The kind's export handler on this job (`rerun` as a restart runs it). */
  call(rerun: boolean): Promise<Exit.Exit<FileExported, FinError>>;
}

/** A job directory of the test's own, its `out/` holding `files`, for the export handler run directly. */
async function direct(r: Rig, id = "01jobrerun0000000000000000", files: Record<string, string> = { "subs.vtt": VTT }, over: Partial<ExportTarget> = {}): Promise<Direct> {
  const jobs = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-export-jobs-")));
  cleanups.push(() => rmSync(jobs, { recursive: true, force: true }));
  const out = join(jobs, id, "out");
  mkdirSync(out, { recursive: true });
  for (const [name, text] of Object.entries(files)) writeFileSync(join(out, name), text);
  const target = { ...(await Effect.runPromise(exportTarget({ principal: LOCAL, projectDir: r.dir, pluginId: ID, protect: [r.cold.serverData] }))), ...over };
  const job = { id, kind: FILE_KIND, owner: { kind: "local", id: "local" }, project: r.projectId, params: { command: "vtt", direction: "export", args: {} } } as unknown as FileOutputCtx["job"];
  const result = { direction: "export", files: Object.entries(files).map(([name, text]) => ({ name, mediaType: "text/vtt", bytes: Buffer.byteLength(text) })) } as FileOutputCtx["result"];
  return { id, out, call: (rerun) => Effect.runPromiseExit(r.files.directions.export({ job, result, sent: result, outDir: out, command: EXPORT as never, rerun, host: { out: target } }) as Effect.Effect<FileExported, FinError>) };
}

/**
 * `start`ed export held on `gate`: refused at once (its submit), or, once its probe wrote its
 * outputs, `during` runs and the gate opens. Answers the run's end.
 */
async function raced(r: Rig, start: () => Promise<Exit.Exit<FileExported, FinError>>, gate: string, during: () => void): Promise<Exit.Exit<FileExported, FinError>> {
  const before = r.jobs().length;
  let finished = false;
  const done = start().then((e) => ((finished = true), e));
  await until(() => {
    if (finished) return true;
    const job = r.jobs()[before];
    if (job === undefined) return undefined;
    try {
      r.cold.observed(job);
      return true;
    } catch {
      return undefined;
    }
  }, LONG / 2);
  if (!finished) {
    during();
    r.open(gate);
  }
  return done;
}

/** The export job after the first `before` once its probe wrote its outputs (and is held on its gate). */
async function written(r: Rig, before: number): Promise<JobView> {
  return until(() => {
    const job = r.jobs()[before];
    if (job === undefined) return undefined;
    try {
      r.cold.observed(job);
      return job;
    } catch {
      return undefined;
    }
  }, LONG / 2);
}

describe("plugin.file export", () => {
  // The #877 merge: an export runs a plugin, so it carries its call's egress decision as an import
  // does. The plugin decided on is checked again before any job (`pluginChanged`), the call's
  // one-time grant is spent at the submit, and the job holds the decision (`host.egress`).
  test(
    "export_carries_its_egress_decision",
    async () => {
      const r = await rig();
      const decision = (version: string) => ({ plugin: ID, version, grants: grantsDigest(GRANTS), entry: "vtt", basis: { kind: "none" as const } });
      // Another version than the installed one: refused before any job, the grant kept.
      let spent = 0;
      const changed = errorOf(await r.run(subs(), undefined, EXPORT, { authorization: decision("0.9.0"), spend: () => void spent++ }));
      expect(changed).toMatchObject({ code: "CONFLICT", details: { reason: "pluginChanged" } });
      expect(spent).toBe(0);
      expect(r.jobs()).toHaveLength(0);
      // The installed plugin: spent once at the submit, the job carries the decision beside its destination.
      value(await r.run(subs(), undefined, EXPORT, { authorization: decision(VERSION), spend: () => void spent++ }));
      expect(spent).toBe(1);
      const host = (id: string) => JSON.parse((r.cold.control.db.prepare("SELECT host FROM jobs WHERE id = ?").get(id) as { host: string }).host) as { egress?: unknown; out?: unknown };
      const job = r.jobs()[0]!;
      expect(host(job.id).egress).toEqual(decision(VERSION));
      expect(host(job.id).out).toBeDefined();
      // A run with no decision (a person's) carries none.
      value(await r.run(subs()));
      expect(host(r.jobs().at(-1)!.id).egress).toBeUndefined();
    },
    LONG,
  );

  test(
    "export_reads_held_snapshot",
    async () => {
      const r = await rig();
      const base = await r.head();
      // The probe reads `project.snapshot` once the test committed on top of the held rev.
      const probe = subs({ calls: [{ waitFor: "go-held-939" }, { method: "project.snapshot", params: {} }] });
      const fiber = Effect.runFork(Effect.promise(() => r.run(probe)));
      await expect.poll(() => r.cold.host.calls.heldSnapshots(), { timeout: LONG / 2, interval: 20 }).toBe(1);
      await r.commit(tx("t-between", base, [insert(20, 2, r.asset)]));
      expect(await r.head()).toBe(base + 1);
      r.open("go-held-939");
      const done = value(await Effect.runPromise(Fiber.join(fiber)));
      const job = r.jobs().at(-1)!;
      expect((job.params as FileRun).snapshot?.rev).toBe(base);
      expect(r.cold.observed(job)).toMatchObject({ calls: [{ rev: base }] });
      expect(done.files).toEqual([{ name: "subs.vtt", mediaType: "text/vtt", bytes: VTT.length, placed: placedAt(`${EXPORTS}/subs.vtt`) }]);
      expect(readFileSync(join(r.dir, EXPORTS, "subs.vtt"), "utf8")).toBe(VTT);
      expect(r.cold.host.calls.heldSnapshots()).toBe(0);
    },
    LONG,
  );

  test(
    "outputs_checked_after_exit",
    async () => {
      const r = await rig();
      const elsewhere = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-export-")));
      cleanups.push(() => rmSync(elsewhere, { recursive: true, force: true }));
      writeFileSync(join(elsewhere, "secret.vtt"), VTT);
      /** The job held on `gate` once it wrote its outputs: `plant` changes its `out/`, then it answers. */
      const refusal = async (probe: Record<string, unknown>, plant?: (out: string) => void) => {
        const gate = `gate-${Math.random().toString(36).slice(2)}`;
        const before = r.jobs().length;
        const fiber = Effect.runFork(Effect.promise(() => r.run({ ...probe, gate })));
        const job = await written(r, before);
        plant?.(r.outOf(job));
        r.open(gate);
        const e = errorOf(await Effect.runPromise(Fiber.join(fiber)));
        expect(r.jobs()[before]).toMatchObject({ id: job.id, state: "failed" });
        return e;
      };
      const reason = (file: string, why: string) => ({ code: "FILE_OUTPUT_INVALID", details: { file, reason: why } });
      // A link, planted where the declared file was once the plugin wrote it: 5C's walk of the job
      // directory refuses it first, and the caller gets the export's own reason (as the export's
      // check gives it for a reparse point `lstat` does not see: `tests/file_out.rs`).
      const link = await refusal(subs(), (out) => {
        unlinkSync(join(out, "subs.vtt"));
        symlinkSync(join(elsewhere, "secret.vtt"), join(out, "subs.vtt"));
      });
      expect(link).toMatchObject(reason("subs.vtt", "link"));
      // A link the answer does not declare is undeclared.
      const stray = await refusal(subs(), (out) => symlinkSync(join(elsewhere, "secret.vtt"), join(out, "stray.vtt")));
      expect(stray).toMatchObject(reason("stray.vtt", "undeclared"));
      // A folder of the declared name.
      const dir = await refusal(subs(), (out) => {
        unlinkSync(join(out, "subs.vtt"));
        mkdirSync(join(out, "subs.vtt"));
      });
      expect(dir).toMatchObject(reason("subs.vtt", "notRegular"));
      // A second link to the declared file (from outside `out/`): refused by the same walk, read the same way.
      const linked = await refusal(subs(), (out) => linkSync(join(out, "subs.vtt"), join(out, "..", "hard.vtt")));
      expect(linked).toMatchObject(reason("subs.vtt", "linked"));
      // Rewritten after the answer was sent, before the process exited: checked after exit.
      const size = await refusal(subs({ rewrite: { name: "subs.vtt", text: `${VTT}more\n` } }));
      expect(size).toMatchObject(reason("subs.vtt", "size"));
      // A declared `.srt` named as `text/vtt`.
      const extension = await refusal({ outputs: [{ name: "subs.srt", text: VTT }], answer: { direction: "export", files: [{ name: "subs.srt", mediaType: "text/vtt", bytes: VTT.length }] } });
      expect(extension).toMatchObject(reason("subs.srt", "extension"));
      // A file in `out/` the answer does not declare.
      const undeclared = await refusal(subs({ outputs: [{ name: "subs.vtt", text: VTT }, { name: "extra.vtt", text: VTT }] }));
      expect(undeclared).toMatchObject(reason("extra.vtt", "undeclared"));
      // Nothing of any of them was placed.
      expect(r.ls(EXPORTS)).toEqual([]);
    },
    LONG,
  );

  test(
    "placed_no_replace_with_suffix",
    async () => {
      const r = await rig();
      mkdirSync(join(r.dir, EXPORTS), { recursive: true });
      writeFileSync(join(r.dir, EXPORTS, "subs.vtt"), "mine\n");
      const first = value(await r.run(subs()));
      expect(first.files[0]?.placed).toEqual(placedAt(`${EXPORTS}/subs-1.vtt`));
      const second = value(await r.run(subs()));
      expect(second.files[0]?.placed).toEqual(placedAt(`${EXPORTS}/subs-2.vtt`));
      // The file that was there is untouched; the placed ones are the plugin's.
      expect(readFileSync(join(r.dir, EXPORTS, "subs.vtt"), "utf8")).toBe("mine\n");
      expect(readFileSync(join(r.dir, EXPORTS, "subs-2.vtt"), "utf8")).toBe(VTT);
      expect(r.ls(EXPORTS)).toEqual(["subs-1.vtt", "subs-2.vtt", "subs.vtt"]);
    },
    LONG,
  );

  test(
    "export_rerun_answers_placed_files",
    async () => {
      const r = await rig();
      const d = await direct(r);
      const placed = [{ name: "subs.vtt", mediaType: "text/vtt", bytes: VTT.length, placed: placedAt(`${EXPORTS}/subs.vtt`) }];
      expect(value(await d.call(false))).toEqual({ files: placed });
      // Placed and gone from `out/`: a restart's re-run answers it as placed, never places it again.
      expect(value(await d.call(true))).toEqual({ files: placed });
      expect(r.ls(EXPORTS)).toEqual(["subs.vtt"]);
    },
    LONG,
  );

  test(
    "replay_after_a_crash_before_the_move_takes_no_file_already_there",
    async () => {
      const r = await rig();
      // The same bytes already lie at the name the export would take: not this job's file.
      mkdirSync(join(r.dir, EXPORTS), { recursive: true });
      writeFileSync(join(r.dir, EXPORTS, "subs.vtt"), VTT);
      const theirs = idOf(join(r.dir, EXPORTS, "subs.vtt"));
      const d = await direct(r);
      let crash = true;
      r.hooks.moving = () => {
        if (!crash) return;
        crash = false;
        throw new Error("the server stopped before the move");
      };
      expect(Exit.isFailure(await d.call(false))).toBe(true);
      // The re-run places the file itself, under a free name, and leaves the other file alone.
      expect(value(await d.call(true)).files[0]?.placed).toEqual(placedAt(`${EXPORTS}/subs-1.vtt`));
      expect(r.ls(EXPORTS)).toEqual(["subs-1.vtt", "subs.vtt"]);
      expect(idOf(join(r.dir, EXPORTS, "subs.vtt"))).toBe(theirs);
      // `out/` keeps its file until the job ends (its directory goes with it).
      expect(existsSync(join(d.out, "subs.vtt"))).toBe(true);
    },
    LONG,
  );

  test(
    "stage_occupant_never_adopted_by_its_bytes",
    async () => {
      const r = await rig();
      const d = await direct(r);
      // Stopped after the stage was recorded, before it was written: a file the agent puts at the
      // stage's name, with the very bytes, is not this job's.
      let crash = true;
      r.hooks.moving = (step) => {
        if (step !== "stage" || !crash) return;
        crash = false;
        throw new Error("the server stopped before the first move");
      };
      expect(Exit.isFailure(await d.call(false))).toBe(true);
      const stage = (JSON.parse(readFileSync(join(d.out, "..", PLACED), "utf8")) as { files: Record<string, PlacedEntry> }).files["subs.vtt"]!.stage;
      mkdirSync(dirname(stage), { recursive: true });
      writeFileSync(stage, VTT);
      const planted = idOf(stage);
      expect(value(await d.call(true)).files[0]?.placed).toEqual(placedAt(`${EXPORTS}/subs.vtt`));
      // The planted file is still there, untouched, and what was placed is another file.
      expect(idOf(stage)).toBe(planted);
      expect(idOf(join(r.dir, EXPORTS, "subs.vtt"))).not.toBe(planted);
      const entry = (JSON.parse(readFileSync(join(d.out, "..", PLACED), "utf8")) as { files: Record<string, PlacedEntry> }).files["subs.vtt"]!;
      expect(entry.placed?.id).toBe(idOf(join(r.dir, EXPORTS, "subs.vtt")));
    },
    LONG,
  );

  test(
    "replay_refuses_a_placement_it_cannot_verify",
    async () => {
      const r = await rig();
      const d = await direct(r);
      expect(value(await d.call(false)).files[0]?.placed).toEqual(placedAt(`${EXPORTS}/subs.vtt`));
      // Replaced since by another file (another inode, the same bytes): not what this job placed.
      // `out/` still has it, so the re-run places it again, beside the other file.
      const replace = (name: string) => {
        const other = join(r.dir, EXPORTS, "other.tmp");
        writeFileSync(other, VTT);
        renameSync(other, join(r.dir, EXPORTS, name));
      };
      replace("subs.vtt");
      expect(value(await d.call(true)).files[0]?.placed).toEqual(placedAt(`${EXPORTS}/subs-1.vtt`));
      // Replaced again, and `out/` lost it: nothing proves a placement, so the re-run refuses.
      replace("subs-1.vtt");
      unlinkSync(join(d.out, "subs.vtt"));
      expect(errorOf(await d.call(true))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "changed" } });
    },
    LONG,
  );

  test(
    "copy_interrupted_around_final_placement_completes",
    async () => {
      const r = await rig();
      const crashing = (when: "moving" | "moved") => {
        let crash = true;
        delete r.hooks.moving;
        delete r.hooks.moved;
        r.hooks[when] = (step) => {
          if (step !== "place" || !crash) return;
          crash = false;
          throw new Error(`the server stopped ${when === "moving" ? "before" : "after"} the final move`);
        };
      };
      // Stopped before the final rename: the re-run continues from the stage it still holds.
      crashing("moving");
      const before = await direct(r, "01jobbefore000000000000000");
      expect(Exit.isFailure(await before.call(false))).toBe(true);
      await restart(r);
      expect(value(await before.call(true)).files[0]?.placed).toEqual(placedAt(`${EXPORTS}/subs.vtt`));
      // Stopped after the final rename, before it was recorded: the tried name holds the stage's identity.
      crashing("moved");
      const after = await direct(r, "01jobafter0000000000000000");
      expect(Exit.isFailure(await after.call(false))).toBe(true);
      await restart(r);
      expect(value(await after.call(true)).files[0]?.placed).toEqual(placedAt(`${EXPORTS}/subs-1.vtt`));
      // A volume without a no-replace rename copies the final move (fin-shm's fallback): stopped
      // after it, before the record, the stage is gone and the tried name holds the checked bytes.
      r.hooks.linkFallback = true;
      crashing("moved");
      const copied = await direct(r, "01jobcopied000000000000000");
      expect(Exit.isFailure(await copied.call(false))).toBe(true);
      await restart(r);
      // The copy is a new identity the crash left unrecorded in `placed.json`: its bytes alone
      // prove nothing (a file that was there first may share them, #942 review round 2), but it is
      // the copy's temporary renamed, whose identity the native move recorded before writing it,
      // so the next start's sweep removes it by that identity and the checked bytes (round 5) and
      // the re-run places the file anew at the freed name.
      expect(value(await copied.call(true)).files[0]?.placed).toEqual(placedAt(`${EXPORTS}/subs-2.vtt`));
      expect(r.ls(EXPORTS)).toEqual(["subs-1.vtt", "subs-2.vtt", "subs.vtt"]);
    },
    LONG,
  );

  test(
    "stranded_stage_removed_on_a_refused_final_move",
    async () => {
      const r = await rig();
      const d = await direct(r);
      // The final move fails for want of space (a copy across, as fin-shm's fallback makes one,
      // its writes failing ENOSPC): the stage is removed, by its identity, and the job's record
      // entries settle.
      r.hooks.linkFallback = true;
      r.hooks.moving = (step) => {
        // ENOSPC; Windows' ERROR_DISK_FULL.
        if (step === "place") testHooks!.commitFail(process.platform === "win32" ? 112 : 28);
      };
      cleanups.push(() => testHooks!.commitFail(0));
      const e = errorOf(await d.call(false));
      testHooks!.commitFail(0);
      expect(e).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "space" } });
      expect(r.ls(EXPORTS)).toEqual([]);
      const mine = (await readExportRecord(r.cold.serverData)).filter((x) => x.job.startsWith(`${d.id}:`));
      expect(mine.length).toBeGreaterThan(0);
      for (const x of mine) expect(x, x.job).toMatchObject({ settled: true });
      // A refusal in place of the move (the seam) is cleaned up the same way.
      delete r.hooks.moving;
      r.hooks.refuse = (step) => (step === "place" ? "noSpace" : undefined);
      expect(errorOf(await d.call(false))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "space" } });
      expect(r.ls(EXPORTS)).toEqual([]);
    },
    LONG,
  );

  test(
    "export_is_all_or_nothing_when_a_later_move_fails",
    async () => {
      const r = await rig();
      const three = { "a.vtt": VTT, "b.vtt": VTT, "c.vtt": VTT };
      // The 2nd of 3 final moves is refused (`changed`): nothing of the export stays, stages or
      // files placed before it (review round 1 of #942).
      const d = await direct(r, "01jobpartial00000000000000", three);
      r.hooks.refuse = (step, to) => (step === "place" && basename(to) === "b.vtt" ? "changed" : undefined);
      expect(errorOf(await d.call(false))).toMatchObject({ code: "FILE_OUTPUT_INVALID", details: { file: "b.vtt", reason: "changed" } });
      expect(r.ls(EXPORTS)).toEqual([]);
      // The 2nd of 3 first moves (the copies out of `out/`) refused alike: no stage stays.
      r.hooks.refuse = (step, to) => (step === "stage" && /-1-[0-9]+\.fin-export\.tmp$/u.test(to) ? "noSpace" : undefined);
      const staged = await direct(r, "01jobpartialstage000000000", three);
      expect(errorOf(await staged.call(false))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "space" } });
      expect(r.ls(EXPORTS)).toEqual([]);
      // Once nothing refuses, a re-run places all three.
      delete r.hooks.refuse;
      expect(value(await d.call(true)).files.map((f) => f.placed)).toEqual(["a.vtt", "b.vtt", "c.vtt"].map((n) => placedAt(`${EXPORTS}/${n}`)));
    },
    LONG,
  );

  test(
    "export_rollback_keeps_a_destination_that_appeared",
    async () => {
      const r = await rig();
      const d = await direct(r, "01jobappeared0000000000000", { "a.vtt": VTT, "b.vtt": VTT, "c.vtt": VTT });
      // `b.vtt` appears between the check and its move: the export takes `b-1.vtt`. `c.vtt`'s
      // move then fails: what the export placed goes, the file that appeared keeps its bytes.
      let theirs = "";
      r.hooks.moving = (step, to) => {
        if (step !== "place" || basename(to) !== "b.vtt" || theirs !== "") return;
        writeFileSync(to, "theirs");
        theirs = idOf(to);
      };
      r.hooks.refuse = (step, to) => (step === "place" && basename(to) === "c.vtt" ? "noSpace" : undefined);
      expect(errorOf(await d.call(false))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "space" } });
      expect(r.ls(EXPORTS)).toEqual(["b.vtt"]);
      expect([idOf(join(r.dir, EXPORTS, "b.vtt")), readFileSync(join(r.dir, EXPORTS, "b.vtt"), "utf8")]).toEqual([theirs, "theirs"]);
      // A crash after the first file was placed answers nothing: no file is claimed as a success,
      // and the re-run answers each file once.
      delete r.hooks.refuse;
      delete r.hooks.moving;
      let crash = true;
      r.hooks.moved = (step) => {
        if (step !== "place" || !crash) return;
        crash = false;
        throw new Error("the server stopped after the first final move");
      };
      const crashed = await direct(r, "01jobcrashed00000000000000", { "a.vtt": VTT, "c.vtt": VTT });
      expect(Exit.isSuccess(await crashed.call(false))).toBe(false);
      await restart(r);
      expect(value(await crashed.call(true)).files.map((f) => f.placed)).toEqual([placedAt(`${EXPORTS}/a.vtt`), placedAt(`${EXPORTS}/c.vtt`)]);
      expect(r.ls(EXPORTS)).toEqual(["a.vtt", "b.vtt", "c.vtt"]);
    },
    LONG,
  );

  test(
    "replay_never_adopts_a_destination_by_its_bytes",
    async () => {
      const r = await rig();
      // A byte-identical `b.vtt` is at the destination before the export.
      mkdirSync(join(r.dir, EXPORTS), { recursive: true });
      const theirs = join(r.dir, EXPORTS, "b.vtt");
      writeFileSync(theirs, VTT);
      const theirsId = idOf(theirs);
      const d = await direct(r, "01jobbytes0000000000000000", { "a.vtt": VTT, "b.vtt": VTT });
      // Stopped after `b.vtt` was recorded as the candidate, before its move.
      r.hooks.moving = (step, to) => {
        if (step === "place" && basename(to) === "b.vtt") throw new Error("the server stopped before b.vtt's move");
      };
      expect(Exit.isSuccess(await d.call(false))).toBe(false);
      delete r.hooks.moving;
      // The restart's sweep removes b.vtt's stage; `a.vtt` is replaced since (not the export's file),
      // so the re-run places `a` again, and that move fails: the rollback runs.
      expect((await restart(r)).length).toBeGreaterThan(0);
      const other = join(r.dir, EXPORTS, "a.tmp");
      writeFileSync(other, VTT);
      renameSync(other, join(r.dir, EXPORTS, "a.vtt"));
      const replacedA = idOf(join(r.dir, EXPORTS, "a.vtt"));
      r.hooks.refuse = (step, to) => (step === "place" && basename(to).startsWith("a") ? "noSpace" : undefined);
      expect(errorOf(await d.call(true))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "space" } });
      // Neither file that was there first is touched, and nothing of the export stays.
      expect([idOf(theirs), readFileSync(theirs, "utf8")]).toEqual([theirsId, VTT]);
      expect(idOf(join(r.dir, EXPORTS, "a.vtt"))).toBe(replacedA);
      expect(r.ls(EXPORTS)).toEqual(["a.vtt", "b.vtt"]);
      expect(placedRecord(d)["b.vtt"]?.placed).toBeUndefined();
    },
    LONG,
  );

  test(
    "replay_validation_failure_rolls_back_what_was_placed",
    async () => {
      const r = await rig();
      const d = await direct(r, "01jobreplayinvalid00000000", { "a.vtt": VTT, "b.vtt": VTT });
      // Stopped after `a.vtt` was placed and recorded, before `b.vtt`'s move.
      r.hooks.moving = (step, to) => {
        if (step === "place" && basename(to) === "b.vtt") throw new Error("the server stopped before b.vtt's move");
      };
      expect(Exit.isSuccess(await d.call(false))).toBe(false);
      delete r.hooks.moving;
      expect(r.ls(EXPORTS)).toContain("a.vtt");
      await restart(r);
      // `out/b.vtt` is cut short before the re-run: the output check refuses it, and the placed
      // `a.vtt` goes with the refusal.
      writeFileSync(join(d.out, "b.vtt"), "WEBVTT");
      expect(errorOf(await d.call(true))).toMatchObject({ code: "FILE_OUTPUT_INVALID", details: { file: "b.vtt", reason: "size" } });
      expect(r.ls(EXPORTS)).toEqual([]);
    },
    LONG,
  );

  test(
    "rollback_keeps_the_record_when_a_removal_fails",
    async () => {
      const r = await rig();
      const d = await direct(r, "01jobremovalfails000000000", { "a.vtt": VTT, "b.vtt": VTT });
      r.hooks.refuse = (step, to) => (step === "place" && basename(to) === "b.vtt" ? "noSpace" : undefined);
      // Removing the placed `a.vtt` fails: its recorded identity stays, and the job's
      // `exports.json` entries stay open for the sweep.
      r.hooks.removing = (path) => {
        if (basename(path) === "a.vtt") throw new Error("EIO");
      };
      expect(errorOf(await d.call(false))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "space" } });
      expect(r.ls(EXPORTS)).toEqual(["a.vtt"]);
      expect(placedRecord(d)["a.vtt"]?.placed).toMatchObject({ path: join(r.dir, EXPORTS, "a.vtt"), id: idOf(join(r.dir, EXPORTS, "a.vtt")) });
      const mine = (await readExportRecord(r.cold.serverData)).filter((x) => x.job.startsWith(`${d.id}:`));
      expect(mine.some((x) => x.settled !== true)).toBe(true);
      // A later attempt that fails the same way finishes the clean-up from the record.
      delete r.hooks.removing;
      expect(errorOf(await d.call(true))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "space" } });
      expect(r.ls(EXPORTS)).toEqual([]);
    },
    LONG,
  );

  test(
    "every_move_registered_after_the_sweep",
    async () => {
      // The start-up sweep of commit temporaries, a thenable that notes it was awaited.
      let awaited = false;
      const swept: PromiseLike<unknown> = {
        then: (ok) => {
          awaited = true;
          return Promise.resolve(ok?.(undefined));
        },
      } as PromiseLike<unknown>;
      const r = await rig({ swept });
      const d = await direct(r);
      const seen: string[] = [];
      r.hooks.moving = async (step, to) => {
        // Before any record changes, the sweep ran; every move is in the record first, by the
        // nonce its copy's temporary will be named with (#942 review round 3): the stage's name
        // carries it too, so neither is a name anyone could know before it was recorded.
        if (!awaited) throw new Error("the record changed before the sweep ran");
        const entries = (await readExportRecord(r.cold.serverData)).filter((e) => e.job.startsWith(`${d.id}:`));
        const entry = entries.find((e) => e.job.startsWith(`${d.id}:${step}:0:`));
        if (entry?.path !== to || entry.nonce === undefined || entry.id !== undefined) throw new Error(`the ${step} move to ${to} is not in the record by its nonce`);
        if (step === "stage" && !basename(to).endsWith(`-${entry.nonce}.fin-export.tmp`)) throw new Error(`the stage ${to} is not named with its nonce`);
        seen.push(step);
      };
      value(await d.call(false));
      expect(seen).toEqual(["stage", "place"]);
      // Once placed: the place's temporary entry is gone, the stage's is by its identity and settled.
      const mine = (await readExportRecord(r.cold.serverData)).filter((e) => e.job.startsWith(`${d.id}:`));
      expect(mine.map((e) => e.job)).toEqual([expect.stringMatching(new RegExp(`^${d.id}:stage:0:[0-9]+$`, "u"))]);
      expect(mine[0]).toMatchObject({ settled: true, id: expect.any(String), bytes: VTT.length });
    },
    LONG,
  );

  test(
    "sweep_never_follows_a_link_out_of_agent_space",
    async () => {
      const r = await rig();
      // A stopped server's entry for a move into `workspace/shared/drop/`; before the next start the
      // agent swaps `drop` for a link to `assets/`, where a file of the temporaries' form lies.
      const dead = 2 ** 30 + 7;
      const drop = join(r.dir, "workspace", "shared", "drop");
      mkdirSync(drop);
      await recordExport(r.cold.serverData, { job: "01jobsweep0000000000000000:place", path: join(drop, "subs.vtt"), host: hostname(), pid: dead });
      rmSync(drop, { recursive: true });
      symlinkSync(join(r.dir, "assets"), drop);
      const owners = join(r.dir, "assets", `.subs.vtt.fin-shm-${dead}-0.tmp`);
      writeFileSync(owners, "the owner's");
      expect(await sweepExportTemporaries(r.cold.serverData, () => false)).toEqual([]);
      expect(readFileSync(owners, "utf8")).toBe("the owner's");
      // The same entry over a real folder: its temporary is removed.
      unlinkSync(drop);
      mkdirSync(drop);
      writeFileSync(join(drop, `.subs.vtt.fin-shm-${dead}-0.tmp`), "left");
      expect(await sweepExportTemporaries(r.cold.serverData, () => false)).toEqual([join(drop, `.subs.vtt.fin-shm-${dead}-0.tmp`)]);
    },
    LONG,
  );

  test(
    "sweep_removes_only_through_the_folder_it_walked",
    async () => {
      const r = await rig();
      // The folder is real when the sweep checks it; the agent swaps it for a link to `assets/`
      // right before the removals, where a file of the temporaries' form lies.
      const dead = 2 ** 30 + 9;
      const drop = join(r.dir, "workspace", "shared", "drop2");
      mkdirSync(drop);
      writeFileSync(join(drop, `.subs.vtt.fin-shm-${dead}-0.tmp`), "left");
      await recordExport(r.cold.serverData, { job: "01jobsweep1000000000000000:place", path: join(drop, "subs.vtt"), host: hostname(), pid: dead });
      const owners = join(r.dir, "assets", `.subs.vtt.fin-shm-${dead}-0.tmp`);
      writeFileSync(owners, "the owner's");
      const swept = await sweepExportTemporaries(r.cold.serverData, () => false, {
        removing: () => {
          renameSync(drop, `${drop}-moved`);
          symlinkSync(join(r.dir, "assets"), drop);
        },
      });
      expect(readFileSync(owners, "utf8")).toBe("the owner's");
      expect(swept.every((p) => !p.includes(`${sep}assets${sep}`))).toBe(true);
    },
    LONG,
  );

  test(
    "sweep_removes_a_copy_linked_into_place_by_a_move_stopped_before_its_unlink",
    async () => {
      const r = await rig();
      // The copy fallback links its temporary to the destination, then unlinks the temporary: a
      // stop between the two leaves both names on one file (#942 review round 6). The sweep
      // removes the temporary by its recorded identity, then the destination while it is that same
      // file with the recorded content; a byte-identical file of another identity there is left.
      const dead = 2 ** 30 + 11;
      const drop = join(r.dir, "workspace", "shared", "drop3");
      mkdirSync(drop);
      mkdirSync(join(r.cold.serverData, "media", "export-temps"), { recursive: true });
      const temps: string[] = [];
      for (const [nonce, name, linked] of [["21", "a.vtt", true], ["22", "b.vtt", false]] as const) {
        const to = join(drop, name);
        const temp = join(drop, `.${name}.fin-shm-${dead}-${nonce}.tmp`);
        temps.push(temp);
        writeFileSync(temp, VTT);
        const st = lstatSync(temp, { bigint: true });
        if (linked) linkSync(temp, to);
        else writeFileSync(to, VTT);
        writeFileSync(tempRecordOf(r.cold.serverData, nonce), `${st.dev}:${st.ino}${st.birthtimeNs > 0n ? `:${st.birthtimeNs}` : ""}\n`);
        await recordExport(r.cold.serverData, { job: `01jobsweep2000000000000000:place:0:${nonce}`, path: to, nonce, bytes: VTT.length, blake3: blake3Hex(new TextEncoder().encode(VTT)), root: drop, rootId: idOf(drop), host: hostname(), pid: dead });
      }
      const swept = await sweepExportTemporaries(r.cold.serverData, () => false);
      expect(swept.sort()).toEqual([...temps, join(drop, "a.vtt")].sort());
      expect(readdirSync(drop)).toEqual(["b.vtt"]);
      expect(readFileSync(join(drop, "b.vtt"), "utf8")).toBe(VTT);
    },
    LONG,
  );

  test(
    "person_export_never_re_resolved_at_placement",
    async () => {
      const r = await rig();
      // A person's export to the default folder; while the plugin runs, the agent makes
      // `workspace/shared/exports` a link to a project folder outside agent-writable space.
      const media = join(r.dir, "media");
      mkdirSync(media);
      const gate = "gate-reresolve-939";
      const before = r.jobs().length;
      const fiber = Effect.runFork(Effect.promise(() => r.run(subs({ gate }))));
      await written(r, before);
      symlinkSync(media, join(r.dir, "workspace", "shared", "exports"));
      r.open(gate);
      const e = errorOf(await Effect.runPromise(Fiber.join(fiber)));
      expect(e).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "protected" } });
      expect(readdirSync(media)).toEqual([]);
    },
    LONG,
  );

  test(
    "person_export_spelled_inside_never_follows_a_pre_link",
    async () => {
      const r = await rig();
      // Before the person submits, the agent points `workspace/shared/exports` at a folder outside
      // the project (and, if the run got past its submit, at the project's `media/` while the
      // plugin runs): a link located in agent-writable space is never trusted, so the submit is
      // refused and nothing lands in either folder.
      const outside = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-export-pre-")));
      cleanups.push(() => rmSync(outside, { recursive: true, force: true }));
      const media = join(r.dir, "media");
      mkdirSync(media);
      const link = join(r.dir, "workspace", "shared", "exports");
      symlinkSync(outside, link);
      const gate = "gate-prelink-939";
      const end = await raced(r, () => r.run(subs({ gate })), gate, () => {
        unlinkSync(link);
        symlinkSync(media, link);
      });
      expect(errorOf(end)).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "linkedFolder" } });
      expect(r.jobs()).toEqual([]);
      expect(readdirSync(media)).toEqual([]);
      expect(readdirSync(outside)).toEqual([]);
    },
    LONG,
  );

  test(
    "person_export_through_an_owner_alias_never_trusts_an_agent_link",
    async () => {
      const r = await rig();
      // The owner's alias outside the project leads to `workspace/shared` (followed: the owner's);
      // `drop` below it is the agent's, a link to a folder outside the project at the submit, then
      // to the project's `media/` while the plugin runs.
      const external = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-export-ext-")));
      const home = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-export-alias-")));
      cleanups.push(() => rmSync(external, { recursive: true, force: true }));
      cleanups.push(() => rmSync(home, { recursive: true, force: true }));
      const alias = join(home, "alias");
      symlinkSync(join(r.dir, "workspace", "shared"), alias);
      const media = join(r.dir, "media");
      mkdirSync(media);
      const drop = join(r.dir, "workspace", "shared", "drop");
      symlinkSync(external, drop);
      const gate = "gate-alias-939";
      const end = await raced(r, () => r.run(subs({ gate }), join(alias, "drop")), gate, () => {
        unlinkSync(drop);
        symlinkSync(media, drop);
      });
      expect(errorOf(end)).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "linkedFolder" } });
      expect(readdirSync(media)).toEqual([]);
      expect(readdirSync(external)).toEqual([]);
      // `drop` a link to `media/` just before the submit: refused the same way.
      unlinkSync(drop);
      symlinkSync(media, drop);
      expect(errorOf(await r.run(subs(), join(alias, "drop")))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "linkedFolder" } });
      expect(readdirSync(media)).toEqual([]);
      expect(r.jobs()).toEqual([]);
      // The owner's alias alone (no agent link on the way) is followed.
      unlinkSync(drop);
      mkdirSync(drop);
      expect(value(await r.run(subs(), join(alias, "drop"))).files[0]?.placed).toEqual(placedAt("workspace/shared/drop/subs.vtt"));
    },
    LONG,
  );

  test(
    "relocated_workspace_agent_link_refused",
    async () => {
      const r = await rig();
      // The owner keeps the workspace elsewhere (`<project>/workspace` a link to it, as the sandbox
      // allows); a link the agent puts in the relocated `shared/` is still never trusted.
      const moved = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-export-ws-")));
      const external = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-export-ext-")));
      cleanups.push(() => rmSync(moved, { recursive: true, force: true }));
      cleanups.push(() => rmSync(external, { recursive: true, force: true }));
      renameSync(join(r.dir, "workspace"), join(moved, "workspace"));
      symlinkSync(join(moved, "workspace"), join(r.dir, "workspace"));
      symlinkSync(external, join(moved, "workspace", "shared", "drop"));
      expect(errorOf(await r.run(subs(), "workspace/shared/drop"))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "linkedFolder" } });
      expect(readdirSync(external)).toEqual([]);
      expect(r.jobs()).toEqual([]);
    },
    LONG,
  );

  test(
    "agent_link_named_with_leading_dots_refused",
    async () => {
      const r = await rig();
      // `..drop` is a name inside `shared/`, not its parent: the agent's link there is never trusted.
      const external = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-export-dots-")));
      cleanups.push(() => rmSync(external, { recursive: true, force: true }));
      symlinkSync(external, join(r.dir, "workspace", "shared", "..drop"));
      expect(errorOf(await r.run(subs(), "workspace/shared/..drop"))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "linkedFolder" } });
      expect(readdirSync(external)).toEqual([]);
    },
    LONG,
  );

  test(
    "relocated_search_only_workspace_agent_link_refused",
    async () => {
      if (process.platform === "win32") return;
      const r = await rig();
      // The owner keeps the workspace elsewhere and it may be searched but not listed: every link
      // below it is still the agent's, no listing needed.
      const moved = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-export-ws3-")));
      const external = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-export-ext3-")));
      cleanups.push(() => rmSync(moved, { recursive: true, force: true }));
      cleanups.push(() => rmSync(external, { recursive: true, force: true }));
      const ws = join(moved, "workspace");
      renameSync(join(r.dir, "workspace"), ws);
      symlinkSync(ws, join(r.dir, "workspace"));
      symlinkSync(external, join(ws, "shared", "drop"));
      chmodSync(ws, 0o311);
      cleanups.push(() => chmodSync(ws, 0o755));
      expect(errorOf(await r.run(subs(), "workspace/shared/drop"))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "linkedFolder" } });
      expect(readdirSync(external)).toEqual([]);
    },
    LONG,
  );

  test(
    "in_project_folder_named_with_a_backslash_on_posix",
    async () => {
      if (process.platform === "win32") return;
      const r = await rig();
      // An owner's link in the project to a project folder literally named `a\b`: fixed as that name.
      mkdirSync(join(r.dir, "a\\b"));
      symlinkSync("a\\b", join(r.dir, "deliver"));
      expect(value(await r.run(subs(), "deliver")).files[0]?.placed).toEqual(placedAt("a\\b/subs.vtt"));
      expect(readFileSync(join(r.dir, "a\\b", "subs.vtt"), "utf8")).toBe(VTT);
    },
    LONG,
  );

  test(
    "the_native_move_answers_the_identity_and_birth_of_the_file_it_placed",
    async () => {
      // A rename can give a file another creation time (NTFS tunnelling: a name removed in the
      // same folder within ~15 s hands its creation time on to the next file there), so the move
      // answers the birth time read from the handle moved or written after the move, never the
      // stage's (#942 review round 5).
      const dir = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-move-")));
      cleanups.push(() => rmSync(dir, { recursive: true, force: true }));
      const facts = (path: string) => lstatSync(path, { bigint: true });
      const rootId = `${facts(dir).dev}:${facts(dir).ino}`;
      for (const copy of [false, true]) {
        const from = join(dir, `from-${copy}`);
        writeFileSync(from, VTT);
        const to = join(dir, `to-${copy}.vtt`);
        const landed = await pluginFileMove(from, to, VTT.length, { copy, keepSource: copy, publicMode: false, root: dir, rootId });
        const st = facts(to);
        expect(landed, String(copy)).toEqual({ id: `${st.dev}:${st.ino}`, ...(st.birthtimeNs > 0n ? { birth: String(st.birthtimeNs) } : {}) });
      }
    },
    LONG,
  );

  test("short_name_form_recognised", () => {
    // The 8.3 form, case ignored; anything else is a full name.
    for (const n of ["PROGRA~1", "export~2", "EXPORT~12.TXT", "a~1.b", "AB12CD~9"]) expect(isShortName(n), n).toBe(true);
    for (const n of ["exports", "PROGRAM~", "~1", "TOOLONGX~1", "a.b~1", "x~1.long", "with space~1", "a~b", "a~1.b.c"]) expect(isShortName(n), n).toBe(false);
    // Refused on Windows only: elsewhere `~1` is an ordinary name.
    expect(shortNameIn(["workspace", "EXPORT~1"], "win32")).toBe("EXPORT~1");
    expect(shortNameIn(["workspace", "EXPORT~1"], "linux")).toBeUndefined();
    expect(shortNameIn(["workspace", "exports"], "win32")).toBeUndefined();
  });

  test("normalize_link_target_strips_windows_prefixes_and_refuses_device_roots", () => {
    // Extended-length and NT prefixes from Windows junctions/symlinks normalise to the volume spelling `inside()` compares.
    expect(normalizeLinkTarget("\\\\?\\C:\\Users\\alice\\proj\\workspace\\s1", "C:\\", "win32")).toEqual({
      root: "C:\\",
      names: ["Users", "alice", "proj", "workspace", "s1"],
    });
    expect(normalizeLinkTarget("\\??\\D:\\server-data\\secrets", "C:\\", "win32")).toEqual({
      root: "D:\\",
      names: ["server-data", "secrets"],
    });
    expect(normalizeLinkTarget("\\\\?\\UNC\\srv\\share\\out\\sub", "C:\\", "win32")).toEqual({
      root: "\\\\srv\\share\\",
      names: ["out", "sub"],
    });
    // Rooted-without-drive targets keep the current drive or share instead of dropping it to `\`.
    expect(normalizeLinkTarget("\\Users\\alice\\out", "D:\\", "win32")).toEqual({
      root: "D:\\",
      names: ["Users", "alice", "out"],
    });
    expect(normalizeLinkTarget("/Users/alice/out", "\\\\srv\\share\\", "win32")).toEqual({
      root: "\\\\srv\\share\\",
      names: ["Users", "alice", "out"],
    });
    // Relative targets stay relative.
    expect(normalizeLinkTarget("..\\sibling\\out", "C:\\", "win32")).toEqual({
      names: ["..", "sibling", "out"],
    });
    // Non-drive device/object-manager prefixes and drive-relative targets are refused fail-closed.
    for (const bad of ["\\\\?\\Volume{01234567-89ab-cdef-0123-456789abcdef}\\out", "\\??\\GLOBALROOT\\Device\\HarddiskVolume1\\out", "\\\\.\\pipe\\fin", "C:relative"]) {
      expect(normalizeLinkTarget(bad, "C:\\", "win32"), bad).toEqual({ refused: true });
    }
    // POSIX keeps literal backslashes inside file names and only treats `/` as a separator.
    expect(normalizeLinkTarget("/var/out/sub", "/", "linux")).toEqual({ root: "/", names: ["var", "out", "sub"] });
    expect(normalizeLinkTarget("a\\b/c", "/", "linux")).toEqual({ names: ["a\\b", "c"] });
  });

  test(
    "short_name_destination_refused_on_windows",
    async () => {
      const r = await rig();
      const out = join("workspace", "shared", "EXPORT~1");
      const end = await r.run(subs(), out);
      if (process.platform === "win32") {
        expect(errorOf(end)).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "shortName", dir: "EXPORT~1" } });
        expect(r.jobs()).toEqual([]);
      } else {
        // Elsewhere a full name like any other.
        expect(value(end).files[0]?.placed).toEqual(placedAt("workspace/shared/EXPORT~1/subs.vtt"));
      }
    },
    LONG,
  );

  test(
    "link_target_named_with_a_backslash_kept_on_posix",
    async () => {
      if (process.platform === "win32") return;
      const r = await rig();
      // An owner's link (outside agent space) to a folder literally named `a\b`: on POSIX a
      // backslash is part of a name, never a separator.
      const home = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-export-bs-")));
      cleanups.push(() => rmSync(home, { recursive: true, force: true }));
      mkdirSync(join(home, "a\\b"));
      symlinkSync("a\\b", join(home, "link"));
      expect(value(await r.run(subs(), join(home, "link"))).files[0]?.placed).toEqual({ external: true, name: "subs.vtt" });
      expect(readFileSync(join(home, "a\\b", "subs.vtt"), "utf8")).toBe(VTT);
      expect(existsSync(join(home, "a"))).toBe(false);
    },
    LONG,
  );

  test(
    "nested_finisher_never_written",
    async () => {
      const r = await rig();
      // `drop` is a link at the submit to a folder whose `.finisher` is itself a link elsewhere; before
      // the placement the agent makes `drop` a real folder with a real `.finisher` in it.
      const q = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-export-q-")));
      const elsewhere = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-export-r-")));
      cleanups.push(() => rmSync(q, { recursive: true, force: true }));
      cleanups.push(() => rmSync(elsewhere, { recursive: true, force: true }));
      symlinkSync(elsewhere, join(q, ".finisher"));
      const drop = join(r.dir, "workspace", "shared", "drop");
      symlinkSync(q, drop);
      const gate = "gate-nested-939";
      const end = await raced(r, () => r.run(subs({ gate }), "workspace/shared/drop/.finisher/out"), gate, () => {
        unlinkSync(drop);
        mkdirSync(join(drop, ".finisher"), { recursive: true });
      });
      expect(Exit.isFailure(end)).toBe(true);
      expect(existsSync(join(drop, ".finisher", "out"))).toBe(false);
      expect(readdirSync(elsewhere)).toEqual([]);
      // A fixed destination is held to the protected names on every name walked, not only the first.
      if (!existsSync(join(drop, ".finisher"))) mkdirSync(join(drop, ".finisher"), { recursive: true });
      const d = await direct(r, "01jobnested000000000000000", { "subs.vtt": VTT }, { parts: ["workspace", "shared", "drop", ".finisher", "out"] });
      expect(errorOf(await d.call(false))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "protected" } });
      expect(existsSync(join(drop, ".finisher", "out"))).toBe(false);
    },
    LONG,
  );

  test(
    "concurrent_exports_never_share_a_name",
    async () => {
      const r = await rig();
      const a = await direct(r, "01jobconcurrenta0000000000");
      const b = await direct(r, "01jobconcurrentb0000000000");
      // Both reach their final rename together.
      let arrived = 0;
      let release: () => void = () => undefined;
      const both = new Promise<void>((ok) => (release = ok));
      r.hooks.moving = async (step) => {
        if (step !== "place") return;
        if (++arrived === 2) release();
        await both;
      };
      const placed = (await Promise.all([a.call(false), b.call(false)])).map((e) => value(e).files[0]?.placed.path).sort();
      expect(placed).toEqual([`${EXPORTS}/subs-1.vtt`, `${EXPORTS}/subs.vtt`]);
      for (const n of ["subs.vtt", "subs-1.vtt"]) expect(readFileSync(join(r.dir, EXPORTS, n), "utf8")).toBe(VTT);
      expect(r.ls(EXPORTS)).toEqual(["subs-1.vtt", "subs.vtt"]);
    },
    LONG,
  );

  test(
    "protected_state_names_refused",
    async () => {
      const r = await rig();
      // The project's own folder: a state file's name is never taken, in any case, suffixed or not.
      for (const name of ["finisher.rules.json", "FINISHER.Rules.json", "finisher.remembered.json"]) {
        expect(errorOf(await r.run(json(name), ".", JSON_EXPORT)), name).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "protected" } });
      }
      expect(r.ls(".").filter((n) => n.toLowerCase().startsWith("finisher.r"))).toEqual(r.ls(".").filter((n) => ["finisher.rules.json", "finisher.remembered.json"].includes(n)));
      expect(existsSync(join(r.dir, "finisher.remembered.json"))).toBe(false);
      // The same name in a folder of its own is no state file.
      expect(value(await r.run(json("finisher.rules.json"), "deliver", JSON_EXPORT)).files[0]?.placed).toEqual(placedAt("deliver/finisher.rules.json"));
    },
    LONG,
  );

  test(
    "agent_out_link_in_workspace_refused",
    async () => {
      const r = await rig();
      r.as(mcp());
      const s2 = join(r.dir, "workspace", "s2");
      symlinkSync(s2, join(r.dir, "workspace", "shared", "to-s2"));
      // At the run: a link below the folder it may use is never followed, there or deeper.
      for (const out of ["workspace/shared/to-s2", "workspace/shared/to-s2/deeper"]) {
        expect(errorOf(await r.run(subs(), out)), out).toMatchObject({ code: "PATH_NOT_ALLOWED", details: { reason: "linkedFolder" } });
      }
      expect(r.jobs()).toEqual([]);
      // Swapped for a link after the checks, before the move: the walk from the pinned folder refuses it.
      const mine = join(r.dir, "workspace", "shared", "mine");
      mkdirSync(mine);
      let swap = true;
      r.hooks.moving = () => {
        if (!swap) return;
        swap = false;
        rmSync(mine, { recursive: true });
        symlinkSync(s2, mine);
      };
      expect(errorOf(await r.run(subs(), "workspace/shared/mine"))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "protected" } });
      expect(readdirSync(s2)).toEqual([]);
    },
    LONG,
  );

  test(
    "person_out_swapped_for_link_refused",
    async () => {
      const r = await rig();
      const assets = join(r.dir, "assets");
      const deliver = join(r.dir, "deliver");
      mkdirSync(deliver);
      let swap: (() => void) | undefined = () => {
        rmSync(deliver, { recursive: true });
        symlinkSync(assets, deliver);
      };
      r.hooks.moving = () => {
        swap?.();
        swap = undefined;
      };
      // The checked folder swapped for a link to `assets/` before the move: nothing lands there.
      expect(errorOf(await r.run(subs(), "deliver"))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "protected" } });
      expect(readdirSync(assets)).toEqual([]);
      // A folder the placement makes: a link put where it goes is never followed either.
      swap = () => symlinkSync(assets, join(r.dir, "later"));
      expect(errorOf(await r.run(subs(), `later${sep}sub`))).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "protected" } });
      expect(readdirSync(assets)).toEqual([]);
    },
    LONG,
  );

  test(
    "swap_in_shared_never_reaches_assets",
    async () => {
      const r = await rig();
      const assets = join(r.dir, "assets");
      // Between the checks and the placement the agent swaps `a` (its own, in `shared/`) for a
      // link to `assets/`: a person's export and an agent's are refused, and nothing lands there.
      for (const who of [LOCAL, mcp()]) {
        r.as(who);
        const a = join(r.dir, "workspace", "shared", "a");
        mkdirSync(join(a, "b"), { recursive: true });
        let swap = true;
        r.hooks.moving = () => {
          if (!swap) return;
          swap = false;
          renameSync(a, join(r.dir, "workspace", "shared", "a-moved"));
          symlinkSync(join("..", "..", "assets"), a);
        };
        expect(errorOf(await r.run(subs(), "workspace/shared/a/b")), who.kind).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "protected" } });
        expect(readdirSync(assets)).toEqual([]);
        unlinkSync(a);
        rmSync(join(r.dir, "workspace", "shared", "a-moved"), { recursive: true });
      }
    },
    LONG,
  );

  test(
    "out_dir_inside_finisher_or_assets_refused",
    async () => {
      const r = await rig();
      symlinkSync(join(r.dir, "assets"), join(r.dir, "to-assets"));
      for (const out of [".finisher", ".finisher/exports", "assets", "assets/subs", "to-assets", "to-assets/x", join(r.dir, "assets", "y"), r.cold.serverData, join(r.cold.serverData, "x")]) {
        expect(errorOf(await r.run(subs(), out)), out).toMatchObject({ code: "EXPORT_DESTINATION", details: { reason: "protected" } });
      }
      // Refused before any job ran, and nothing was made there.
      expect(r.jobs()).toEqual([]);
      expect(r.ls("assets")).toEqual([]);
      // A person's own folder elsewhere in the project is made and used.
      expect(value(await r.run(subs(), "deliver/subs")).files[0]?.placed).toEqual(placedAt("deliver/subs/subs.vtt"));
    },
    LONG,
  );

  test(
    "agent_out_outside_workspace_refused",
    async () => {
      const r = await rig();
      r.as(mcp());
      const outside = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-export-out-")));
      cleanups.push(() => rmSync(outside, { recursive: true, force: true }));
      symlinkSync(outside, join(r.dir, "workspace", "shared", "escape"));
      for (const [out, why] of [
        ["deliver", "outsideWorkspace"],
        [outside, "outsideWorkspace"],
        ["workspace", "outsideWorkspace"],
        ["workspace/s1/mine", "otherSession"],
      ] as const) {
        expect(errorOf(await r.run(subs(), out)), out).toMatchObject({ code: "PATH_NOT_ALLOWED", details: { reason: why } });
      }
      expect(r.jobs()).toEqual([]);
      // A link inside the workspace to a folder outside it is never followed.
      expect(errorOf(await r.run(subs(), "workspace/shared/escape"))?.code).toMatch(/^(PATH_NOT_ALLOWED|EXPORT_DESTINATION)$/u);
      expect(readdirSync(outside)).toEqual([]);
      // Its default and a folder of `workspace/shared/` are its to use.
      expect(value(await r.run(subs())).files[0]?.placed).toEqual(placedAt(`${EXPORTS}/subs.vtt`));
      expect(value(await r.run(subs(), "workspace/shared/mine")).files[0]?.placed).toEqual(placedAt("workspace/shared/mine/subs.vtt"));
      // An agent session's own folder is its, another session's is not.
      const own = await Effect.runPromiseExit(exportTarget({ principal: AGENT, projectDir: r.dir, pluginId: ID, out: "workspace/s1/out", protect: [] }));
      expect(Exit.isSuccess(own)).toBe(true);
      const other = await Effect.runPromiseExit(exportTarget({ principal: AGENT, projectDir: r.dir, pluginId: ID, out: "workspace/s2/out", protect: [] }));
      expect(errorOf(other)).toMatchObject({ code: "PATH_NOT_ALLOWED", details: { reason: "otherSession" } });
    },
    LONG,
  );

  test(
    "answer_lists_project_relative_paths",
    async () => {
      const r = await rig();
      const two = {
        outputs: [
          { name: "b.vtt", text: VTT },
          { name: "a.vtt", text: "WEBVTT\n" },
        ],
        answer: {
          direction: "export",
          files: [
            { name: "b.vtt", mediaType: "text/vtt", bytes: VTT.length },
            { name: "a.vtt", mediaType: "text/vtt", bytes: 7 },
          ],
        },
      };
      // In the plugin's order, each by its path relative to the project, `/`-separated.
      expect(value(await r.run(two)).files).toEqual([
        { name: "b.vtt", mediaType: "text/vtt", bytes: VTT.length, placed: placedAt(`${EXPORTS}/b.vtt`) },
        { name: "a.vtt", mediaType: "text/vtt", bytes: 7, placed: placedAt(`${EXPORTS}/a.vtt`) },
      ]);
      // The job's answer is the same.
      expect(r.jobs().at(-1)?.result).toMatchObject({ files: [{ name: "b.vtt" }, { name: "a.vtt" }] });
      // A person's folder outside the project: named by the file's name only, never a path.
      const outside = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-export-out-")));
      cleanups.push(() => rmSync(outside, { recursive: true, force: true }));
      expect(value(await r.run(subs(), outside)).files[0]?.placed).toEqual({ external: true, name: "subs.vtt" });
      expect(readFileSync(join(outside, "subs.vtt"), "utf8")).toBe(VTT);
    },
    LONG,
  );
});
