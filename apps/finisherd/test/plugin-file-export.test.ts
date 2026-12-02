// A file export's placement (8L Task 6, Decision 6): the plugin reads the branch snapshot held at
// submit and writes its declared files to `out/`; after its process exited the host holds `out/`
// to the answer (fin-shm's rule 1, the declared size, a declared type's extension, nothing else:
// `FILE_OUTPUT_INVALID {file, reason}`; a symlink or a hard link in `out/` is refused before that
// by 5C's own walk of the job directory, `JOB_FAILED {problem}`) and copies each into
// `workspace/shared/exports/<plugin-local>/<name>` (or a person's `out`) under `exportDestination`'s
// rules, never over a file there (a taken name gains `-<n>`); the answer names each file as placed,
// relative to the project. An agent's (here an MCP client's) folder stays in its workspace. The
// fixture plugin (the 8B probe) is installed straight into the control tables through the cold rig
// (`fileCommands` is not consumable until Task 7), under the real plugin host, job engine and
// project registry. Every wait is on a gate the test opens or a state it polls, never on the clock.
import { existsSync, linkSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { defaultScopes, type FinError, type JobView, type Principal } from "@finisher/contracts";
import type { CommittedTx, FileExported, FileRun, Permission } from "@finisher/core-types";
import { Effect, Exit, Fiber, Scope } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { authorOf } from "../src/chain/policy.ts";
import type { KindSpec } from "../src/jobs/kinds.ts";
import { FILE_KIND, type FileOutputCtx, fileKind } from "../src/jobs/kinds/plugin.file.ts";
import { exportTarget } from "../src/plugins/files/export.ts";
import { makeFileRun } from "../src/plugins/files/run.ts";
import { LOCAL } from "../src/principal.ts";
import { makeProjectRegistry, type ProjectRegistryShape } from "../src/projects.ts";
import { until } from "./support/jobs.ts";
import { addAsset, insert, tx } from "./support/ndjson-client.ts";
import { closeColdRigs, type ColdRig, coldRig, ID, probeDir, VERSION } from "./support/plugin-cold-rig.ts";

const LONG = 60_000;
const VTT = "WEBVTT\n\n00:00.000 --> 00:01.000\nhello\n";
const ARGS = { type: "object", additionalProperties: true, properties: {} };
const EXPORT = { name: "vtt", title: "Export VTT", direction: "export", produces: ["text/vtt"], args: ARGS };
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
  as(p: Principal): void;
  /** An export of `probe` (the probe's `args.probe`) as the current invoker, to `out` if given. */
  run(probe: Record<string, unknown>, out?: string): Promise<Exit.Exit<FileExported, FinError>>;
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

async function rig(): Promise<Rig> {
  let files: ReturnType<typeof makeFileRun> | undefined;
  let tables: ColdRig["tables"] | undefined;
  let kind: KindSpec | undefined;
  const cold = await coldRig({
    manifest: { contributes: { fileCommands: [EXPORT] } },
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
  files = makeFileRun({ host: cold.host, engine: cold.engine, projects, authorOf, serverData: cold.serverData });
  return {
    cold,
    projects,
    projectId,
    dir,
    asset: committed.bindings["$a"]!,
    kind: kind!,
    files,
    as(p) {
      live = p;
    },
    run: (probe, out) =>
      Effect.runPromiseExit(files!.runExport(live, { projectId, plugin: { id: ID, version: VERSION, grants: [...GRANTS] }, command: EXPORT as never, args: { probe }, ...(out === undefined ? {} : { out }) })),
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
      // directory refuses it before the export's check (which refuses it `link` as well, and a
      // reparse point `lstat` does not see: `tests/file_out.rs`).
      const link = await refusal(subs(), (out) => {
        unlinkSync(join(out, "subs.vtt"));
        symlinkSync(join(elsewhere, "secret.vtt"), join(out, "subs.vtt"));
      });
      expect(link).toMatchObject({ code: "JOB_FAILED", details: { problem: "link" } });
      // A folder of the declared name.
      const dir = await refusal(subs(), (out) => {
        unlinkSync(join(out, "subs.vtt"));
        mkdirSync(join(out, "subs.vtt"));
      });
      expect(dir).toMatchObject(reason("subs.vtt", "notRegular"));
      // A second link to the declared file (from outside `out/`): refused by the same walk
      // (`linked` in the export's own check).
      const linked = await refusal(subs(), (out) => linkSync(join(out, "subs.vtt"), join(out, "..", "hard.vtt")));
      expect(linked).toMatchObject({ code: "JOB_FAILED", details: { problem: "hardLink" } });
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
      // A restart's re-run of the handler (`rerun`), its job directory as the crash left it.
      const jobs = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-export-jobs-")));
      cleanups.push(() => rmSync(jobs, { recursive: true, force: true }));
      const out = join(jobs, "01jobrerun0000000000000000", "out");
      mkdirSync(out, { recursive: true });
      writeFileSync(join(out, "subs.vtt"), VTT);
      const target = await Effect.runPromise(exportTarget({ principal: LOCAL, projectDir: r.dir, pluginId: ID, protect: [r.cold.serverData] }));
      const job = { id: "01jobrerun0000000000000000", kind: FILE_KIND, owner: { kind: "local", id: "local" }, project: r.projectId, params: { command: "vtt", direction: "export", args: {} } } as unknown as FileOutputCtx["job"];
      const ctx = (rerun: boolean): FileOutputCtx => ({ job, result: subs().answer as FileOutputCtx["result"], outDir: out, command: EXPORT as never, rerun, host: { out: target } });
      const placed = [{ name: "subs.vtt", mediaType: "text/vtt", bytes: VTT.length, placed: placedAt(`${EXPORTS}/subs.vtt`) }];
      expect(await Effect.runPromise(r.files.directions.export(ctx(false)))).toEqual({ files: placed });
      // Placed and gone from `out/`: answered as placed, never placed again.
      expect(await Effect.runPromise(r.files.directions.export(ctx(true)))).toEqual({ files: placed });
      // Copied but still in `out/` (a crash before the copy's source was removed): the same.
      writeFileSync(join(out, "subs.vtt"), VTT);
      expect(await Effect.runPromise(r.files.directions.export(ctx(true)))).toEqual({ files: placed });
      expect(existsSync(join(out, "subs.vtt"))).toBe(false);
      expect(r.ls(EXPORTS)).toEqual(["subs.vtt"]);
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
