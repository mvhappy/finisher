// Crash loops counted and blocking per project (8J Task 1, Decisions 1–3; fc §6.5, owner answer
// 15): three `PLUGIN_CRASHED` ends of one `(plugin, scopeOfJob)` in ten minutes loop that scope
// only. A system job's scope is the server's (the row's `crashLoop`, every project blocked, as
// before); a project's or a library's is a `plugin_crash_loops` row, and the plugin stays
// `active` everywhere else. The runtime tests run the test-only probe (`fixtures/plugins/probe`)
// on a job engine of their own; every process here is one this test's engine started.
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { type HookEvent, type JobOwner, type JobView, PluginEnablePayload, type Principal, requiredScopes } from "@finisher/contracts";
import type { PluginHookRequest } from "@finisher/core-types";
import { Effect, Exit, Layer, Schema } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { checkScopes } from "../src/chain/authorize.ts";
import { infoLines, loopLines } from "../src/console/plugin-render.ts";
import { Audit } from "../src/control/audit.ts";
import { ControlStoreTag, openControlStore } from "../src/control/db.ts";
import { ChainRegistry, CONTROL_CHAINS } from "../src/control/migrations.ts";
import { CrashLoops } from "../src/plugins/crash-loops.ts";
import type { ConfiguredHook } from "../src/hooks/config.ts";
import { type HookAt, hookBlockedError } from "../src/hooks/engine.ts";
import type { JobEngine } from "../src/jobs/engine.ts";
import { RETIRE_GRACE_MS } from "../src/jobs/warm-worker.ts";
import { JobEventSinkTag, memorySink } from "../src/jobs/events.ts";
import { scopesOfJob } from "../src/jobs/job-scope.ts";
import type { KindSpec } from "../src/jobs/kinds.ts";
import { buildJobEngine } from "../src/jobs/layer.ts";
import { makeCrashLoop } from "../src/plugins/host/crash-loop.ts";
import { jobFailure, makePluginHooks } from "../src/plugins/host/hooks.ts";
import { bareKey, pluginWarmKey } from "../src/plugins/host/keys.ts";
import { makePluginHost, type PluginHost } from "../src/plugins/host/processes.ts";
import { crashLoopError, jobRow } from "../src/plugins/host/program.ts";
import { libraryOnlyRights, rightsFor } from "../src/plugins/host/rights.ts";
import { type InstalledFull, PluginTables } from "../src/plugins/tables.ts";
import { CONSOLE as CONSOLE_P, LOCAL as LOCAL_P } from "../src/principal.ts";
import { KERNEL_KEYS } from "@finisher/contracts/customise-keys";
import { projectStop } from "../src/customise/hook-stops.ts";
import { Enablement } from "../src/customise/offered.ts";
import { projectHandlers } from "../src/plugins/project-handlers.ts";
import { PluginProjects } from "../src/plugins/project-store.ts";
import { processGone, until } from "./support/jobs.ts";
import { as, CONSOLE, code, failure, plugins, run } from "./support/plugins-fixture.ts";

const PROBE = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "fixtures", "plugins", "probe", "main.mjs"), "utf8");
const ID = "@acme/tool";
/** Project ids as the server makes them (26 characters: what audit rows may name). */
const PA = "01projecta0000000000000000";
const PB = "01projectb0000000000000000";
const PL = "01projectl0000000000000000";
const L1 = "01library10000000000000000";
const L2 = "01library20000000000000000";
const PERSON: JobOwner = { kind: "local", id: "local" };
const ECHO: KindSpec = { kind: "test.echo", version: 1, family: "plugin", scopes: [], resources: [], warm: true, defaultPriority: "interactive", qos: "normal", timeoutS: 60, maxAttempts: 1 };
const probe = (version: string) => ({ ...code(ID, version), files: { "dist/plugin.mjs": PROBE } });
const PERSON_RIGHTS = () => rightsFor({ invoker: { ...PERSON, scopes: ["library.read"], projects: "*" }, grants: [{ perm: "media:read" }] as never, class: "person" });
/**
 * `library`/`libraries`: library-only rights (as `analysis.runLibrary`'s); `libraryField`: the
 * job's own `library` with the person's full rights (a system job's warm key).
 */
type RunOpts = { project?: string; library?: string; libraries?: string[]; libraryField?: string; priority?: "interactive" | "normal"; version?: string };

const f = plugins();
const engines: JobEngine[] = [];
afterEach(async () => {
  for (const e of engines.splice(0)) await run(e.close());
});

interface Rig {
  readonly engine: JobEngine;
  readonly host: PluginHost;
  readonly s: Awaited<ReturnType<typeof f.setup>>;
  start(op: Record<string, unknown>, o?: RunOpts): Promise<JobView>;
  submit(op: Record<string, unknown>, o?: RunOpts): Promise<JobView>;
  /**
   * Three crashes in `o`'s scope, then waits for the loop's mark. The mark is the synchronous gate
   * (new jobs are refused at once); the scope's processes stop after it (`stopScope`: a retire grace
   * of up to 2 s, then a kill), so a test that checks a process waits for it with `gone`.
   */
  loop(o: RunOpts, done: () => boolean): Promise<void>;
}

async function rig(): Promise<Rig> {
  const serverData = realpathSync(f.serverData);
  const tables = new PluginTables(f.control);
  const host = makePluginHost({ serverData, control: f.control, tables, audit: new Audit(f.control, () => f.now) });
  const engine = await Effect.runPromise(
    buildJobEngine(serverData, {
      testKinds: false,
      cgroups: "off",
      cores: 4,
      timing: { killWaitMs: 2000 },
      register: (r) => {
        host.register(r);
        r.registerKind(ECHO);
      },
    }).pipe(Effect.provide(Layer.mergeAll(Layer.succeed(ControlStoreTag, f.control), Layer.succeed(JobEventSinkTag, memorySink())))),
  );
  engines.push(engine);
  host.bind(engine);
  const s = await f.setup({ packages: [probe("1.0.0")] }, { host: host.hooks });
  const plan = (await run(s.life.plan({ id: ID }, CONSOLE))).plan;
  await run(s.life.install({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } }, CONSOLE));
  await run(s.life.enable(ID));
  const r: Rig = {
    engine,
    host,
    s,
    start: (op, o = {}) =>
      run(
        engine.submit(PERSON, {
          kind: "test.echo",
          params: { value: op },
          via: { plugin: `${ID}@${o.version ?? "1.0.0"}` },
          // A library-only job carries library reach alone (as `analysis.runLibrary`'s, `libraryOnlyRights`).
          rights: o.library === undefined && o.libraries === undefined ? PERSON_RIGHTS() : libraryOnlyRights(PERSON_RIGHTS(), o.libraries ?? [o.library!]),
          priority: o.priority ?? "interactive",
          ...(o.project === undefined ? {} : { project: o.project }),
          ...(o.libraryField === undefined ? {} : { library: o.libraryField }),
        }),
      ),
    async submit(op, o = {}) {
      const v = await r.start(op, o);
      const [done] = await run(engine.wait([v.id], { timeoutMs: 20_000 }));
      return done!;
    },
    async loop(o, done) {
      for (let i = 0; i < 3; i++) expect((await r.submit({ op: "crash" }, { priority: "normal", ...o })).error?.code).toBe("PLUGIN_CRASHED");
      await until(done, 2_000);
    },
  };
  return r;
}

const looped = (r: Rig, scope: string) => r.s.tables.crashLoops.looped(ID, scope);
const pidOf = async (r: Rig, o: RunOpts): Promise<number> => {
  const v = await r.submit({ op: "pid" }, o);
  expect(v.state, JSON.stringify(v.error)).toBe("succeeded");
  return (v.result as { pid: number }).pid;
};
/**
 * Waits until `pid` is gone: no such process, or one killed and not yet reaped (`processGone`). The
 * stop gives a warm process `RETIRE_GRACE_MS` to exit and then kills it, and the probe lives until
 * that kill (measured: gone 2.0 s after the loop's mark on a quiet host), so the strict bound is the
 * grace plus 2 s, never the grace alone.
 */
const gone = (pid: number): Promise<true> => until(() => processGone(pid) || undefined, RETIRE_GRACE_MS + 2_000).then(() => true as const);

describe("the key", () => {
  const crashed = (o: Partial<JobView>): JobView => ({ id: "j", family: "plugin", via: { plugin: `${ID}@1.0.0` }, error: { code: "PLUGIN_CRASHED", message: "m", details: {} }, ...o }) as unknown as JobView;
  /** A crash loop over fake tables: what it marked and stopped. */
  const counter = () => {
    const marks: string[] = [];
    const row = { id: ID, version: "1.0.0", enabled: true, state: "active" };
    const tables = {
      installedOne: () => row,
      store: { tx: (g: () => void) => g() },
      setState: (_: string, __: boolean, st: string) => marks.push(`state:${st}`),
      setProblem: () => {},
      crashLoops: { add: (_: string, scope: string) => (marks.push(`loop:${scope}`), true) },
    };
    let now = 0;
    const loop = makeCrashLoop({ tables: tables as never, clock: () => ++now, stop: () => marks.push("stop"), stopScope: (_, scope) => marks.push(`stop:${scope}`) });
    return { marks, loop };
  };

  test("crashes_across_projects_do_not_sum: two in A and two in B make no loop", () => {
    const { marks, loop } = counter();
    for (const p of [PA, PA, PB, PB]) loop.onDone(crashed({ project: p }));
    expect(marks).toEqual([]);
    loop.onDone(crashed({ project: PA }));
    expect(marks).toEqual([`loop:${PA}`, `stop:${PA}`]);
  });

  test("media_look_job_keyed_by_params_project: the scope is the warm key's project", () => {
    const job = { id: "j", owner: PERSON, via: { plugin: `${ID}@1.0.0` }, params: { projectId: PL }, rights: PERSON_RIGHTS() } as unknown as JobView;
    expect(scopesOfJob(job)).toEqual([PL]);
    expect(pluginWarmKey(job).split("|")[1]).toBe(PL);
    const { marks, loop } = counter();
    for (let i = 0; i < 3; i++) loop.onDone(crashed({ params: { projectId: PL } }));
    expect(marks).toEqual([`loop:${PL}`, `stop:${PL}`]);
  });

  test("a library-only job's scope is its library, a system job's the server's", () => {
    expect(scopesOfJob({ rights: libraryOnlyRights(PERSON_RIGHTS(), [L1]) } as unknown as JobView)).toEqual([`library:${L1}`]);
    expect(scopesOfJob({ library: L2 } as unknown as JobView)).toEqual([`library:${L2}`]);
    expect(scopesOfJob({ rights: PERSON_RIGHTS() } as unknown as JobView)).toEqual([""]);
  });

  test("a job reaching two libraries counts in each: one loop per library, never `library:A,B`", () => {
    const two = libraryOnlyRights(PERSON_RIGHTS(), [L2, L1]);
    expect(scopesOfJob({ rights: two } as unknown as JobView)).toEqual([`library:${L1}`, `library:${L2}`]);
    const { marks, loop } = counter();
    loop.onDone(crashed({ rights: libraryOnlyRights(PERSON_RIGHTS(), [L1]) }));
    for (let i = 0; i < 2; i++) loop.onDone(crashed({ rights: two }));
    expect(marks).toEqual([`loop:library:${L1}`, `stop:library:${L1}`]);
    loop.onDone(crashed({ rights: two }));
    expect(marks).toEqual([`loop:library:${L1}`, `stop:library:${L1}`, `loop:library:${L2}`, `stop:library:${L2}`]);
  });

  test("a library's loop error names one library, and its fix warns the plain enable ends every loop", () => {
    const e = crashLoopError(ID, `library:${L1}`);
    expect(e.details).toEqual({ plugin: ID, libraryId: L1 });
    expect(e.fix).toContain(`finisherd plugin enable ${ID})`);
    expect(e.fix).toContain("also ends its crash loop in every project and library");
    expect(crashLoopError(ID, PA).fix).toContain(`--project ${PA}`);
  });
});

describe("runtime", () => {
  test("three_crashes_in_one_project_loop_that_project_only: the other project's jobs run", { timeout: 30_000 }, async () => {
    const r = await rig();
    await r.loop({ project: PA }, () => looped(r, PA));
    expect(r.s.tables.installedOne(ID)).toMatchObject({ enabled: true, state: "active" });
    expect(await pidOf(r, { project: PB })).toBeGreaterThan(0);
    expect(await pidOf(r, {})).toBeGreaterThan(0);
    expect(looped(r, PB)).toBe(false);
  });

  test("looped_project_job_refused_crash_loop: PLUGIN_CRASH_LOOP {plugin, projectId}", { timeout: 30_000 }, async () => {
    const r = await rig();
    await r.loop({ project: PA }, () => looped(r, PA));
    for (const priority of ["interactive", "normal"] as const) {
      const v = await r.submit({ op: "pid" }, { project: PA, priority });
      expect(v.error).toMatchObject({ code: "PLUGIN_CRASH_LOOP", details: { plugin: ID, projectId: PA } });
      expect(v.error?.fix).toContain(`finisherd plugin enable ${ID} --project ${PA}`);
    }
  });

  test("system_job_counts_under_server_key: a job with no project and no library loops the row, and every project blocks", { timeout: 30_000 }, async () => {
    const r = await rig();
    await r.loop({}, () => r.s.tables.installedOne(ID)?.state === "crashLoop");
    expect(r.s.tables.installedOne(ID)).toMatchObject({ state: "crashLoop", problem: "PLUGIN_CRASH_LOOP" });
    expect(r.s.tables.crashLoops.of(ID)).toEqual([]);
    for (const project of [PA, PB]) expect((await r.submit({ op: "pid" }, { project })).error).toMatchObject({ code: "PLUGIN_CRASH_LOOP", details: { plugin: ID } });
  });

  test("agent_library_crashes_do_not_loop_server: a library-only job's crashes loop library:<id> only", { timeout: 30_000 }, async () => {
    const r = await rig();
    await r.loop({ library: L1 }, () => looped(r, `library:${L1}`));
    expect(r.s.tables.installedOne(ID)).toMatchObject({ state: "active" });
    expect(await pidOf(r, { project: PA })).toBeGreaterThan(0);
  });

  test("looped_library_job_refused: that library's job is refused, another library's runs", { timeout: 30_000 }, async () => {
    const r = await rig();
    await r.loop({ library: L1 }, () => looped(r, `library:${L1}`));
    expect((await r.submit({ op: "pid" }, { library: L1 })).error).toMatchObject({ code: "PLUGIN_CRASH_LOOP", details: { plugin: ID, libraryId: L1 } });
    expect(await pidOf(r, { library: L2 })).toBeGreaterThan(0);
  });

  test("library_loop_leaves_system_jobs_running: only the processes that served the library stop", { timeout: 30_000 }, async () => {
    const r = await rig();
    // A system job's warm process and a library job's both sit in the key's `none` project slot.
    const system = await pidOf(r, {});
    const lib = await pidOf(r, { library: L1 });
    const keys = r.engine.workers().warm.filter((w) => w.family === "plugin").map((w) => bareKey(w.key).split("|")[1]);
    expect(keys).toEqual(["none", "none"]);
    await r.loop({ library: L1 }, () => looped(r, `library:${L1}`));
    // The loop's mark comes before the stop: the library's process exits on the stop's own time.
    expect(await gone(lib)).toBe(true);
    expect(processGone(system)).toBe(false);
    expect(await pidOf(r, {})).toBe(system);
  });

  test("crash_loop_audit_names_project", { timeout: 30_000 }, async () => {
    const r = await rig();
    await r.loop({ project: PA }, () => looped(r, PA));
    expect(r.s.rows().filter((x) => x.kind === "plugin.crashLoop")).toMatchObject([{ principalKind: "system", outcome: "ok", code: "PLUGIN_CRASH_LOOP", details: { pluginId: ID, projectId: PA, auto: true } }]);
  });

  test("project_enable_clears_only_that_project, and server_enable_clears_every_project", { timeout: 30_000 }, async () => {
    const r = await rig();
    await r.loop({ project: PA }, () => looped(r, PA));
    await r.loop({ project: PB }, () => looped(r, PB));
    await r.loop({ library: L1 }, () => looped(r, `library:${L1}`));
    const out = await run(r.s.h["plugin.enable"]({ id: ID, projectId: PA }, as(CONSOLE)));
    expect(out.plugin).toMatchObject({ id: ID, enabled: true, state: "active" });
    expect([looped(r, PA), looped(r, PB), looped(r, `library:${L1}`)]).toEqual([false, true, true]);
    expect(await pidOf(r, { project: PA })).toBeGreaterThan(0);
    expect(r.s.rows().filter((x) => x.kind === "plugin.enable")).toMatchObject([{ outcome: "ok", details: { pluginId: ID, projectId: PA } }]);
    // Its count starts again: two more crashes in A make no loop.
    for (let i = 0; i < 2; i++) await r.submit({ op: "crash" }, { priority: "normal", project: PA });
    expect(looped(r, PA)).toBe(false);
    await run(r.s.h["plugin.enable"]({ id: ID }, as(CONSOLE)));
    expect(r.s.tables.crashLoops.of(ID)).toEqual([]);
    expect(await pidOf(r, { project: PB })).toBeGreaterThan(0);
  });

  test("project_loop_survives_restart: the row persists in control.db across a close and a reopen", { timeout: 30_000 }, async () => {
    const r = await rig();
    await r.loop({ project: PA }, () => looped(r, PA));
    // The server stops: its engine, then its control store; a new one opens the same file.
    await run(r.engine.close());
    engines.splice(engines.indexOf(r.engine), 1);
    await f.control.close();
    f.control = openControlStore(f.serverData, { serverId: "sid-1", checkpoint: false });
    const again = new PluginTables(f.control);
    expect(again.crashLoops.of(ID)).toMatchObject([{ scope: PA }]);
    // Every job has an owner (here a person's): the stage hold reads it (8J Task 4).
    const job = (project: string) => ({ id: "j", via: { plugin: `${ID}@1.0.0` }, project, owner: { kind: "local", id: "local" } }) as unknown as JobView;
    const of = (project: string) => jobRow((id) => again.installedFull(id), job(project), (id, scope) => again.crashLoops.looped(id, scope));
    expect("error" in of(PA) && of(PA)).toMatchObject({ error: { code: "PLUGIN_CRASH_LOOP", details: { projectId: PA } } });
    expect("row" in of(PB)).toBe(true);
  });

  test("two_libraries_loop_each: a job reaching both loops each, and each audit row keeps its details", { timeout: 30_000 }, async () => {
    const r = await rig();
    await r.loop({ libraries: [L1, L2] }, () => looped(r, `library:${L1}`) && looped(r, `library:${L2}`));
    const rows = r.s.rows().filter((x) => x.kind === "plugin.crashLoop");
    expect(rows.map((x) => x.details.libraryId).sort()).toEqual([L1, L2]);
    for (const x of rows) expect(x.details).toMatchObject({ pluginId: ID, auto: true, code: "PLUGIN_CRASH_LOOP" });
    // Each library's job is refused alone, naming its library; a third library's runs.
    expect((await r.submit({ op: "pid" }, { library: L2 })).error).toMatchObject({ code: "PLUGIN_CRASH_LOOP", details: { libraryId: L2 } });
    expect(await pidOf(r, { library: "01library30000000000000000" })).toBeGreaterThan(0);
  });

  test("one warm key serves a library-scoped and a system job: a library's loop stops that process, the system job runs on", { timeout: 30_000 }, async () => {
    const r = await rig();
    // A job naming its library but carrying the person's full rights has the system job's key.
    const system = await pidOf(r, {});
    expect(await pidOf(r, { libraryField: L1 })).toBe(system);
    expect(r.engine.workers().warm.filter((w) => w.family === "plugin")).toHaveLength(1);
    await r.loop({ libraryField: L1 }, () => looped(r, `library:${L1}`));
    expect(r.s.tables.installedOne(ID)?.state).toBe("active");
    expect((await r.submit({ op: "pid" }, { libraryField: L1 })).error).toMatchObject({ code: "PLUGIN_CRASH_LOOP", details: { libraryId: L1 } });
    expect(await pidOf(r, {})).toBeGreaterThan(0);
  });

  test("warm_process_stopped_for_project (8I Task 11b): a person's off retires that project's worker, not another's", { timeout: 30_000 }, async () => {
    const r = await rig();
    const a = await pidOf(r, { project: PA });
    const b = await pidOf(r, { project: PB });
    expect(a).not.toBe(b);
    // `plugin.project.set` off as the server wires it: the handler, the person's store and the host's stop.
    const people = new PluginProjects(f.control);
    const snapshot = { kernel: KERNEL_KEYS, packs: [], server: {}, user: {}, managed: {}, activeProfiles: [] };
    const h = projectHandlers({
      guard: (_t, self) => self,
      enablement: new Enablement({ sources: { build: async () => ({ snapshot, problems: [] }) }, rows: () => [{ id: ID, enabled: true, state: "active" }], people }),
      people,
      installed: () => true,
      principalOf: () => CONSOLE_P,
      presentOf: () => true,
      authorizedDir: () => undefined,
      audit: { append: () => {} },
      hooks: { guards: () => false, stop: projectStop(r.host.hooks) },
    });
    await run(h["plugin.project.set"]({ projectId: PA, id: ID, enabled: false }, {}));
    expect(await gone(a)).toBe(true);
    // Project B's worker serves on, the same process.
    expect(processGone(b)).toBe(false);
    expect(await pidOf(r, { project: PB })).toBe(b);
    // The plugin stays active on the server: no crash loop, nothing switched off there.
    expect(r.s.tables.installedOne(ID)).toMatchObject({ enabled: true, state: "active" });
    expect(looped(r, PA)).toBe(false);
  });

  test("scope_records_go_with_their_keys: a stop leaves no key's scopes behind", { timeout: 30_000 }, async () => {
    const r = await rig();
    await pidOf(r, { project: PA });
    await pidOf(r, { library: L1 });
    expect(r.host.scopedKeys().length).toBeGreaterThan(0);
    await run(r.s.h["plugin.disable"]({ id: ID }, as(CONSOLE)));
    await until(() => r.host.scopedKeys().length === 0, 2_000);
    expect(r.host.scopedKeys()).toEqual([]);
  });

  test("plugin.list and plugin.info show each project's and library's loop as a problem", { timeout: 30_000 }, async () => {
    const r = await rig();
    expect((await run(r.s.h["plugin.list"]())).plugins.find((p) => p.id === ID)?.problems).toBeUndefined();
    await r.loop({ project: PA }, () => looped(r, PA));
    await r.loop({ library: L1 }, () => looped(r, `library:${L1}`));
    // By scope: a project's id sorts before `library:`.
    const problems = [
      { code: "PLUGIN_CRASH_LOOP", projectId: PA, startedAt: expect.any(Number) },
      { code: "PLUGIN_CRASH_LOOP", libraryId: L1, startedAt: expect.any(Number) },
    ];
    const listed = (await run(r.s.h["plugin.list"]())).plugins.find((p) => p.id === ID)!;
    expect(listed.problems).toEqual(problems);
    const info = await run(r.s.h["plugin.info"]({ id: ID }));
    expect(info.installed?.problems).toEqual(problems);
    // The console's lines: what ends each loop.
    const lines = loopLines(listed);
    expect(lines[0]).toContain(`finisherd plugin enable ${ID} --project ${PA}`);
    expect(lines[1]).toContain(`crash loop for library ${L1}`);
    expect(lines[1]).toContain("ends every crash loop of it");
    expect(infoLines(ID, info.installed, [])).toEqual(expect.arrayContaining(lines.map((l) => `  ${l}`)));
  });

  test("project_enable_says_what_is_true: no loop, no such project, a disabled or server-looped plugin", { timeout: 30_000 }, async () => {
    const r = await rig();
    const enable = (projectId: string) => failure(r.s.h["plugin.enable"]({ id: ID, projectId }, as(CONSOLE)));
    f.projects.add(PB);
    expect(await enable(PB)).toMatchObject({ code: "INVALID_REQUEST", details: { field: "projectId", reason: "noCrashLoop", projectId: PB } });
    expect(await enable(PA)).toMatchObject({ code: "INVALID_REQUEST", details: { reason: "unknownProject", projectId: PA } });
    // The audit row of a refused enable keeps its details (the id is a project's).
    expect(r.s.rows().filter((x) => x.kind === "plugin.enable" && x.outcome !== "ok").map((x) => x.details)).toMatchObject([
      { pluginId: ID, projectId: PB, code: "INVALID_REQUEST" },
      { pluginId: ID, projectId: PA, code: "INVALID_REQUEST" },
    ]);
    // A loop of a project the server no longer knows still ends.
    await r.loop({ project: PA }, () => looped(r, PA));
    expect((await run(r.s.h["plugin.enable"]({ id: ID, projectId: PA }, as(CONSOLE)))).plugin.state).toBe("active");
    expect(looped(r, PA)).toBe(false);
    await run(r.s.h["plugin.disable"]({ id: ID }, as(CONSOLE)));
    expect(await enable(PB)).toMatchObject({ code: "PLUGIN_DISABLED", fix: `enable it (finisherd plugin enable ${ID})` });
    await run(r.s.h["plugin.enable"]({ id: ID }, as(CONSOLE)));
    await r.loop({}, () => r.s.tables.installedOne(ID)?.state === "crashLoop");
    const server = await enable(PB);
    expect(server).toMatchObject({ code: "PLUGIN_CRASH_LOOP", details: { plugin: ID } });
    expect(server?.fix).toContain(`finisherd plugin enable ${ID})`);
    expect(r.s.tables.installedOne(ID)?.state).toBe("crashLoop");
  });

  test("remove_clears_project_loops, and update_keeps_project_loops", { timeout: 60_000 }, async () => {
    const r = await rig();
    await r.loop({ project: PA }, () => looped(r, PA));
    f.publish(r.s.reg, { packages: [probe("1.1.0")] });
    await run(r.s.h["registry.refresh"]({ id: "team" }, as(CONSOLE)));
    const plan = (await run(r.s.life.plan({ id: ID, update: true }, CONSOLE))).plan;
    await run(r.s.life.install({ planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } }, CONSOLE));
    expect(r.s.tables.installedOne(ID)?.version).toBe("1.1.0");
    expect(looped(r, PA)).toBe(true);
    expect((await r.submit({ op: "pid" }, { project: PA, version: "1.1.0" })).error?.code).toBe("PLUGIN_CRASH_LOOP");
    await run(r.s.life.remove(ID, false));
    expect(r.s.tables.crashLoops.of(ID)).toEqual([]);
  });
});

describe("the payload and the database", () => {
  test("enable_project_id_is_a_project_id: `typo` and `library:<id>` are refused by the payload's schema", () => {
    const decode = (projectId: string) => Exit.isSuccess(Schema.decodeUnknownExit(PluginEnablePayload)({ id: ID, projectId, challenge: "c" }));
    expect(decode(PA)).toBe(true);
    for (const bad of ["typo", `library:${L1}`, "", `${PA}x`]) expect(decode(bad), bad).toBe(false);
  });

  const chains = (upTo: number, minReaderVersion?: number): ChainRegistry => {
    const r = new ChainRegistry();
    const core = CONTROL_CHAINS.get("core")!;
    r.register("core", core.migrations, core);
    const plugins = CONTROL_CHAINS.get("plugins")!;
    r.register("plugins", plugins.migrations.slice(0, upTo), upTo === plugins.migrations.length ? plugins : { minReaderVersion: minReaderVersion ?? 1 });
    return r;
  };
  const dirs: string[] = [];
  afterEach(() => {
    for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
  });
  const fresh = (): string => {
    const d = mkdtempSync(join(tmpdir(), "finisherd-crash-loops-"));
    dirs.push(d);
    return d;
  };

  test("migration_0009_on_a_version_8_database: the table is added, the rows kept, and readers before 9 refused", async () => {
    const dir = fresh();
    const old = openControlStore(dir, { serverId: "sid-1", checkpoint: false, chains: chains(8) });
    old.db.prepare("INSERT INTO plugins (id, version, source, kind, enabled, state, autoUpdate, installedBy, installedAt, updatedAt, treeHash, dir) VALUES (?, '1.0.0', 'registry', 'code', 1, 'active', 0, 'console:console', 1, 1, 't', 'd')").run(ID);
    expect(old.db.prepare("SELECT 1 FROM sqlite_master WHERE name = 'plugin_crash_loops'").get()).toBeUndefined();
    await old.close();
    const now = openControlStore(dir, { serverId: "sid-1", checkpoint: false, chains: chains(9, 9) });
    const loops = new CrashLoops(now);
    expect(loops.add(ID, PA, 7)).toBe(true);
    expect(loops.add(ID, PA, 8)).toBe(false);
    expect(loops.of(ID)).toEqual([{ scope: PA, since: 7 }]);
    expect(now.db.prepare("SELECT id FROM plugins").all().map((x) => ({ ...x }))).toEqual([{ id: ID }]);
    expect(now.db.prepare("SELECT value FROM meta WHERE key = 'minReaderVersion.plugins'").get()).toMatchObject({ value: "9" });
    await now.close();
    // A server before 0009 would run a looped project's plugin again: it refuses the database.
    let err: unknown;
    try {
      openControlStore(dir, { serverId: "sid-1", checkpoint: false, chains: chains(8) });
    } catch (e) {
      err = e;
    }
    expect(err).toMatchObject({ code: "CONTROL_DB_TOO_NEW", details: { chains: [{ chain: "plugins", minReaderVersion: 9, readerVersion: 8 }] } });
  });
});

describe("who may end a project's loop", () => {
  test("project_enable_is_human_only: HUMAN_ONLY for agent, mcp and local", () => {
    const required = requiredScopes("plugin.enable", { id: ID, projectId: PA });
    const all = [...new Set([...CONSOLE_P.scopes, ...required])];
    const agent: Principal = { ...LOCAL_P, kind: "agent", id: "01agent000000000000000000a", scopes: all } as Principal;
    const mcp: Principal = { ...LOCAL_P, kind: "mcp", id: "01mcp00000000000000000000a", scopes: all } as Principal;
    for (const p of [agent, mcp, { ...LOCAL_P, scopes: all } as Principal]) expect(checkScopes("plugin.enable", required, p)?.code).toBe("HUMAN_ONLY");
    expect(checkScopes("plugin.enable", required, CONSOLE_P)).toBeUndefined();
  });
});

describe("hooks", () => {
  const serverData = () => realpathSync(f.serverData);
  const DIR = `store/${ID}/1.0.0-h`;
  const row = { id: ID, version: "1.0.0", source: "registry", treeHash: "t", dir: DIR, kind: "code", enabled: true, state: "active" } as InstalledFull;
  const writeManifest = () => {
    const dir = join(serverData(), "plugins", ...DIR.split("/"));
    mkdirSync(dir, { recursive: true });
    const hooks = [
      { event: "PreCommand", handler: "guard" },
      { event: "PreCommand", handler: "advice", onTimeout: "allow" },
      { event: "SessionEnd", handler: "seen" },
      { event: "PostCommand", handler: "after" },
    ];
    writeFileSync(join(dir, "finisher-plugin.json"), JSON.stringify({ id: ID, contributes: { hooks } }));
  };
  const observe = { perm: "hooks:observe", hooks: ["PreCommand", "SessionEnd", "PostCommand"] };
  /** The plugin hooks over a plugin looped in `pA`; every job it submits answers `allow` and is counted. */
  const source = () => {
    writeManifest();
    const submitted: string[] = [];
    const p = makePluginHooks({
      serverData: serverData(),
      tables: { installed: () => [row], installedFull: () => row, grants: () => [JSON.stringify(observe)] } as never,
      rightsOf: () => ({ projects: "all" }) as never,
      looped: (id, scope) => id === ID && scope === PA,
    });
    p.bind({
      submit: (_o: unknown, spec: { params: { handler: string } }) => Effect.sync(() => (submitted.push(spec.params.handler), { id: `j${submitted.length}` }) as unknown as JobView),
      wait: (ids: string[]) => Effect.succeed([{ id: ids[0], state: "succeeded", result: { reply: "allow" } }] as unknown as JobView[]),
      cancel: () => Effect.void,
    } as never);
    return { p, submitted };
  };
  const hook = (event: HookEvent, id: string) => ({ layer: "plugin", source: ID, plugin: ID, event, id }) as unknown as ConfiguredHook;
  const at = (projectId?: string) => ({ principal: CONSOLE, ...(projectId === undefined ? {} : { projectId }) }) as unknown as HookAt;
  const req = (event: HookEvent) => ({ event, v: 1, payload: {} }) as unknown as PluginHookRequest;

  test("looped_project_blocking_hook_fails_closed: HOOK_BLOCKED {reason: crashLoop, projectId}", async () => {
    const { p, submitted } = source();
    const r = await p.run(hook("PreCommand", "guard"), req("PreCommand"), at(PA));
    expect(r).toMatchObject({ kind: "unavailable", closed: "crashLoop", closedProject: PA });
    expect(submitted).toEqual([]);
    const e = hookBlockedError("PreCommand", { hook: `plugin:${ID}/guard`, reason: "crashLoop", layer: "plugin", plugin: { id: ID, state: "crashLoop", projectId: PA } } as never);
    expect(e).toMatchObject({ code: "HOOK_BLOCKED", details: { reason: "crashLoop", plugin: ID, pluginState: "crashLoop", projectId: PA } });
    expect(e.fix).toContain(`finisherd plugin enable ${ID} --project ${PA}`);
    // Another project's event runs the handler.
    expect(await p.run(hook("PreCommand", "guard"), req("PreCommand"), at(PB))).toMatchObject({ reply: "allow" });
    expect(submitted).toEqual(["guard"]);
  });

  test("looped_project_observe_awaited_postcommand_handlers_lapse", async () => {
    const { p, submitted } = source();
    for (const [event, id] of [["SessionEnd", "seen"], ["PostCommand", "after"]] as const) expect(await p.run(hook(event, id), req(event), at(PA))).toMatchObject({ notRun: "notReceived" });
    expect(submitted).toEqual([]);
    // Listed as before: another project's events reach them.
    expect(p.rows().map((x) => x.handler)).toEqual(["guard", "advice", "seen", "after"]);
  });

  // The plugin layer answers `closed` for an advisory handler too; the engine lets it lapse (OD1, plugins-hooks-closed).
  test("looped_project_ontimeout_allow_answers_closed: no job runs", async () => {
    const { p, submitted } = source();
    expect(await p.run(hook("PreCommand", "advice"), req("PreCommand"), at(PA))).toMatchObject({ closed: "crashLoop", closedProject: PA });
    expect(submitted).toEqual([]);
  });

  test("server_scoped_event_blocked_only_by_server_loop: an event without a project ignores project rows", async () => {
    const { p, submitted } = source();
    expect(await p.run(hook("PreCommand", "guard"), req("PreCommand"), at())).toMatchObject({ reply: "allow" });
    expect(submitted).toEqual(["guard"]);
  });

  test("a hook job refused at dispatch for a project's loop blocks naming the project", () => {
    expect(jobFailure({ code: "PLUGIN_CRASH_LOOP", details: { plugin: ID, projectId: PA } })).toMatchObject({ closed: "crashLoop", closedProject: PA });
  });
});
