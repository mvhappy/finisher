// Crash loops counted and blocking per project (8J Task 1, Decisions 1–3; fc §6.5, owner answer
// 15): three `PLUGIN_CRASHED` ends of one `(plugin, scopeOfJob)` in ten minutes loop that scope
// only. A system job's scope is the server's (the row's `crashLoop`, every project blocked, as
// before); a project's or a library's is a `plugin_crash_loops` row, and the plugin stays
// `active` everywhere else. The runtime tests run the test-only probe (`fixtures/plugins/probe`)
// on a job engine of their own; every process here is one this test's engine started.
import { mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { type HookEvent, type JobOwner, type JobView, type Principal, requiredScopes } from "@finisher/contracts";
import type { PluginHookRequest } from "@finisher/core-types";
import { Effect, Layer } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { checkScopes } from "../src/chain/authorize.ts";
import { Audit } from "../src/control/audit.ts";
import { ControlStoreTag } from "../src/control/db.ts";
import type { ConfiguredHook } from "../src/hooks/config.ts";
import { type HookAt, hookBlockedError } from "../src/hooks/engine.ts";
import type { JobEngine } from "../src/jobs/engine.ts";
import { JobEventSinkTag, memorySink } from "../src/jobs/events.ts";
import { scopeOfJob } from "../src/jobs/job-scope.ts";
import type { KindSpec } from "../src/jobs/kinds.ts";
import { buildJobEngine } from "../src/jobs/layer.ts";
import { makeCrashLoop } from "../src/plugins/host/crash-loop.ts";
import { jobFailure, makePluginHooks } from "../src/plugins/host/hooks.ts";
import { bareKey, pluginWarmKey } from "../src/plugins/host/keys.ts";
import { makePluginHost, type PluginHost } from "../src/plugins/host/processes.ts";
import { jobRow } from "../src/plugins/host/program.ts";
import { libraryOnlyRights, rightsFor } from "../src/plugins/host/rights.ts";
import { type InstalledFull, PluginTables } from "../src/plugins/tables.ts";
import { CONSOLE as CONSOLE_P, LOCAL as LOCAL_P } from "../src/principal.ts";
import { as, CONSOLE, code, plugins, run } from "./support/plugins-fixture.ts";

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
type RunOpts = { project?: string; library?: string; priority?: "interactive" | "normal"; version?: string };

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
  /** Three crashes in `o`'s scope, then waits for the loop's mark. */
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
      timing: { killWaitMs: 2000, exitDrainMs: 100, hungMs: 1500 },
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
          rights: o.library === undefined ? PERSON_RIGHTS() : libraryOnlyRights(PERSON_RIGHTS(), [o.library]),
          priority: o.priority ?? "interactive",
          ...(o.project === undefined ? {} : { project: o.project }),
        }),
      ),
    async submit(op, o = {}) {
      const v = await r.start(op, o);
      const [done] = await run(engine.wait([v.id], { timeoutMs: 20_000 }));
      return done!;
    },
    async loop(o, done) {
      for (let i = 0; i < 3; i++) expect((await r.submit({ op: "crash" }, { priority: "normal", ...o })).error?.code).toBe("PLUGIN_CRASHED");
      for (let i = 0; i < 100 && !done(); i++) await new Promise((x) => setTimeout(x, 20));
      expect(done()).toBe(true);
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
const exists = (pid: number): boolean => {
  try {
    process.kill(pid, 0); // signal 0 only asks whether the process exists
    return true;
  } catch {
    return false;
  }
};
const alive = async (pid: number): Promise<boolean> => {
  for (let i = 0; i < 100 && exists(pid); i++) await new Promise((x) => setTimeout(x, 20));
  return exists(pid);
};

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
    expect(scopeOfJob(job)).toBe(PL);
    expect(pluginWarmKey(job).split("|")[1]).toBe(PL);
    const { marks, loop } = counter();
    for (let i = 0; i < 3; i++) loop.onDone(crashed({ params: { projectId: PL } }));
    expect(marks).toEqual([`loop:${PL}`, `stop:${PL}`]);
  });

  test("a library-only job's scope is its library, a system job's the server's", () => {
    expect(scopeOfJob({ rights: libraryOnlyRights(PERSON_RIGHTS(), [L1]) } as unknown as JobView)).toBe(`library:${L1}`);
    expect(scopeOfJob({ library: L2 } as unknown as JobView)).toBe(`library:${L2}`);
    expect(scopeOfJob({ rights: PERSON_RIGHTS() } as unknown as JobView)).toBe("");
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
    expect(await alive(lib)).toBe(false);
    expect(exists(system)).toBe(true);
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

  test("project_loop_survives_restart: the row persists in control.db", { timeout: 30_000 }, async () => {
    const r = await rig();
    await r.loop({ project: PA }, () => looped(r, PA));
    // A server started again reads the same database: a fresh table reader still refuses.
    const again = new PluginTables(f.control);
    const job = { id: "j", via: { plugin: `${ID}@1.0.0` }, project: PA } as unknown as JobView;
    const found = jobRow((id) => again.installedFull(id), job, (id, scope) => again.crashLoops.looped(id, scope));
    expect("error" in found && found.error).toMatchObject({ code: "PLUGIN_CRASH_LOOP", details: { projectId: PA } });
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

  test("looped_project_ontimeout_allow_still_fails_closed (until 7F Task 14)", async () => {
    const { p } = source();
    expect(await p.run(hook("PreCommand", "advice"), req("PreCommand"), at(PA))).toMatchObject({ closed: "crashLoop", closedProject: PA });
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
