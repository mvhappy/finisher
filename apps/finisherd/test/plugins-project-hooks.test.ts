// A person's per-project hook stop (8I Task 11b; plugins-first-class §4.6 part 2): only a person's
// own `plugin.project.set` (or the server's switch, or `managed`) stops a plugin's hooks for a
// project; a project file or a profile never does. Where the plugin contributes a handler on a
// blocking event the console asks for its id typed back and the change is audited
// `plugin.project.disable {hooks: true}`; the plugin's processes that served the project stop. And
// `managed`'s `forbid.plugins` applies where a call names no project: the plugin's offer is hidden
// server-wide (`PLUGIN_NOT_ENABLED_FOR_PROJECT {by: managed}`, no project) and its hooks stop
// everywhere, blocking guards included. Pure: the plugin layer over fake tables and a developer
// plugin's folder, no server and no native module.

import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import type { FinError, HookEvent, Principal } from "@finisher/contracts";
import { KERNEL_KEYS } from "@finisher/contracts/customise-keys";
import type { PluginHookRequest } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { plugin as pluginCommand } from "../src/console/plugin.ts";
import { parseArgs } from "../src/console/format.ts";
import type { ConsoleConnection } from "../src/console/client.ts";
import { Audit, type AuditInput } from "../src/control/audit.ts";
import { openControlStore } from "../src/control/db.ts";
import { plugins0014 } from "../src/control/migrations/plugins/0014.ts";
import { hookStops } from "../src/customise/hook-stops.ts";
import { Enablement } from "../src/customise/offered.ts";
import type { ManagedDoc, Snapshot } from "../src/customise/types.ts";
import type { ConfiguredHook } from "../src/hooks/config.ts";
import type { HookAt } from "../src/hooks/engine.ts";
import { makePluginHooks } from "../src/plugins/host/hooks.ts";
import { pluginHookKind } from "../src/jobs/kinds/plugin.hook.ts";
import { pluginFamily } from "../src/plugins/host/family.ts";
import { MANIFEST_FILE } from "../src/plugins/host/program.ts";
import { rpcHandlers as mediaHandlers } from "../src/media/rpc.ts";
import { projectHandlers } from "../src/plugins/project-handlers.ts";
import { PluginProjects } from "../src/plugins/project-store.ts";
import "../src/plugins/tables.ts"; // registers the `plugins` chain (`plugin_project`) for a real control store
import { packTemplate } from "./support/pack-templates.ts";
import { person } from "./support/person.ts";

const P = "01P00000000000000000000001";
const Q = "01P00000000000000000000002";
const GATE = "@dev/gate";
const NOTE = "@dev/note";
const OWNER: Principal = { kind: "console", id: "owner", scopes: ["plugin.admin", "plugin.read"], projects: "*", branches: "*", human: true } as unknown as Principal;
const AT_SERVER: HookAt = { principal: OWNER };
const at = (projectId: string): HookAt => ({ principal: OWNER, projectId });
const REQ: PluginHookRequest = { event: "PreCommand", v: 1, payload: {} };
const hookRow = (plugin: string, handler: string, event: HookEvent = "PreCommand"): ConfiguredHook => ({ layer: "plugin", source: plugin, id: handler, event, plugin });

let tmp: string;
let db: DatabaseSync;
beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "fin-project-hooks-"));
  db = new DatabaseSync(":memory:");
  plugins0014.up(db);
});
afterEach(() => {
  db.close();
  rmSync(tmp, { recursive: true, force: true });
});

/** A developer plugin's folder with `hooks` (its own folder: `storeDirOf` reads it there). */
function devPlugin(id: string, hooks: ReadonlyArray<object>, state = "active") {
  const dir = mkdtempSync(join(tmp, "p-"));
  writeFileSync(join(dir, MANIFEST_FILE), JSON.stringify({ id, version: "1.0.0", kind: "code", contributes: { hooks } }));
  const events = [...new Set(hooks.map((h) => (h as { event: string }).event))];
  return { row: { id, version: "1.0.0", dir, treeHash: "t", kind: "code", enabled: true, state, source: "dev" }, grants: [JSON.stringify({ perm: "hooks:observe", hooks: events })] };
}

/** The plugin layer over `plugins`, a job engine that answers every handler, and the jobs it was asked to run. */
function layer(plugins: ReadonlyArray<ReturnType<typeof devPlugin>>, wait: () => unknown = () => ({ state: "succeeded", result: { reply: "allow" } })) {
  const rows = new Map(plugins.map((p) => [p.row.id, p]));
  const tables = {
    installed: () => [...rows.values()].map((p) => p.row),
    installedFull: (id: string) => rows.get(id)?.row,
    grants: (id: string) => rows.get(id)?.grants ?? [],
  };
  const hooks = makePluginHooks({ serverData: tmp, tables: tables as never, rightsOf: () => ({ projects: "all" }) as never });
  const submitted: string[] = [];
  hooks.bind({
    submit: (_owner: unknown, spec: { params: { handler: string } }) => {
      submitted.push(spec.params.handler);
      return Effect.succeed({ id: `j${submitted.length}` } as never);
    },
    wait: (ids: readonly string[]) => Effect.sync(() => [{ id: ids[0], ...(wait() as object) }] as never),
    cancel: () => Effect.void,
  } as never);
  return { hooks, submitted };
}

const people = () => new PluginProjects({ db }, () => 1234);
const stopsOf = (managed: ManagedDoc, store = people()) => hookStops({ managed: () => managed, person: (projectId, pluginId) => store.get(projectId, pluginId) });
const notReceived = (r: unknown): boolean => (r as { notRun?: string }).notRun === "notReceived";

describe("a person's per-project hook stop", () => {
  test("person_project_disable_stops_hooks", async () => {
    const store = people();
    const { hooks, submitted } = layer([devPlugin(GATE, [{ event: "PreCommand", handler: "guard" }])]);
    hooks.useStops(stopsOf({}, store));
    store.set(P, GATE, false, "console:owner");
    // Off in P: the guard does not run there (a pass, as a handler that is not received).
    expect(notReceived(await hooks.run(hookRow(GATE, "guard"), REQ, at(P)))).toBe(true);
    expect(submitted).toEqual([]);
    // Another project and the server's own events still run it.
    await hooks.run(hookRow(GATE, "guard"), REQ, at(Q));
    await hooks.run(hookRow(GATE, "guard"), REQ, AT_SERVER);
    expect(submitted).toEqual(["guard", "guard"]);
    // Switched on again: it runs in P.
    store.set(P, GATE, true, "console:owner");
    await hooks.run(hookRow(GATE, "guard"), REQ, at(P));
    expect(submitted).toHaveLength(3);
  });

  test("person_project_disable_stops_a_closed_guard_there_only", async () => {
    const store = people();
    // A crash-looping plugin's guard blocks without running (fail closed); a person's off lifts it for P alone.
    const { hooks } = layer([devPlugin(GATE, [{ event: "PreCommand", handler: "guard" }], "crashLoop")]);
    hooks.useStops(stopsOf({}, store));
    store.set(P, GATE, false, "console:owner");
    expect(notReceived(await hooks.run(hookRow(GATE, "guard"), REQ, at(P)))).toBe(true);
    expect(await hooks.run(hookRow(GATE, "guard"), REQ, at(Q))).toMatchObject({ closed: "crashLoop" });
  });

  test("project_file_disable_still_runs_hooks", async () => {
    // The project file disables the plugin: it is not offered there, and its hooks still run.
    const snapshot: Snapshot = { kernel: KERNEL_KEYS, packs: [], server: {}, user: {}, managed: {}, activeProfiles: [], project: { trusted: { plugins: { disable: [GATE] } } } };
    const e = new Enablement({ sources: { build: async () => ({ snapshot, problems: [] }) }, rows: () => [{ id: GATE, enabled: true, state: "active" }], people: people() });
    const offer = await e.forProject(P, { captured: "/x" });
    expect(offer.get(GATE)).toMatchObject({ offered: false, narrowedBy: [{ by: "projectFile" }] });
    const { hooks, submitted } = layer([devPlugin(GATE, [{ event: "PreCommand", handler: "guard" }])]);
    hooks.useStops(stopsOf(snapshot.managed));
    await hooks.run(hookRow(GATE, "guard"), REQ, at(P));
    expect(submitted).toEqual(["guard"]);
  });

  test("stopped_after_queued_never_starts: the hook kind's prepare asks the stop again (8I review)", async () => {
    const store = people();
    let managed: ManagedDoc = {};
    const { hooks } = layer([devPlugin(GATE, [{ event: "PreMerge", handler: "guard" }])]);
    hooks.useStops(hookStops({ managed: () => managed, person: (projectId, pluginId) => store.get(projectId, pluginId) }));
    const kind = pluginHookKind({ contextOf: () => ({}) as never, source: hooks });
    const job = { via: { plugin: `${GATE}@1.0.0` }, project: P, params: { handler: "guard", request: { ...REQ, event: "PreMerge" } } };
    const prepare = () => Effect.runPromiseExit(kind.prepare!({ job } as never) as Effect.Effect<unknown, FinError>);
    // Queued while nothing stopped it: it would start.
    expect(Exit.isSuccess(await prepare())).toBe(true);
    const refusal = async () => {
      const exit = await prepare();
      if (Exit.isSuccess(exit)) throw new Error("expected a refusal");
      return (exit.cause.reasons.find((r) => r._tag === "Fail") as unknown as { error: FinError }).error;
    };
    managed = { forbid: { plugins: [GATE] } };
    expect([(await refusal()).code, (await refusal()).details]).toEqual(["PLUGIN_NOT_ENABLED_FOR_PROJECT", { plugin: GATE, projectId: P, by: "managed" }]);
    managed = { forbid: { kinds: ["hooks"] } };
    expect((await refusal()).details).toEqual({ plugin: GATE, projectId: P, by: "managed", kind: "hooks" });
    managed = {};
    store.set(P, GATE, false, "console:owner");
    expect((await refusal()).details).toEqual({ plugin: GATE, projectId: P, by: "person" });
  });

  test("stopped_while_waiting_is_not_received: a refused, cancelled or answered job never blocks (8I review)", async () => {
    const store = people();
    let managed: ManagedDoc = {};
    // The stop lands while the job waits; the job then ends as the stop made it, or answered block.
    let end: object = {};
    const { hooks, submitted } = layer([devPlugin(GATE, [{ event: "PreMerge", handler: "guard" }])], () => {
      managed = { forbid: { plugins: [GATE] } };
      return end;
    });
    hooks.useStops(hookStops({ managed: () => managed, person: (projectId, pluginId) => store.get(projectId, pluginId) }));
    const run = () => hooks.run(hookRow(GATE, "guard", "PreMerge"), { ...REQ, event: "PreMerge" }, at(P));
    for (const ended of [
      { state: "failed", error: { code: "PLUGIN_NOT_ENABLED_FOR_PROJECT", message: "m", details: { plugin: GATE, projectId: P, by: "managed" } } },
      { state: "cancelled" },
      { state: "succeeded", result: { reply: "block", reason: "no" } },
    ]) {
      managed = {};
      end = ended;
      expect(await run()).toEqual({ notRun: "notReceived", detail: "managed-settings.json forbids the plugin" });
    }
    expect(submitted).toHaveLength(3);
    // Not stopped: a block stands.
    const plain = layer([devPlugin(GATE, [{ event: "PreMerge", handler: "guard" }])], () => ({ state: "succeeded", result: { reply: "block", reason: "no" } }));
    plain.hooks.useStops(hookStops({ managed: () => ({}), person: () => undefined }));
    expect(await plain.hooks.run(hookRow(GATE, "guard", "PreMerge"), { ...REQ, event: "PreMerge" }, at(P))).toMatchObject({ reply: "block" });
  });

  test("recovered_hook_job_at_start: prepare waits for the stops, a managed forbid present at start refuses it (8I review B1)", async () => {
    const { hooks } = layer([devPlugin(GATE, [{ event: "PreMerge", handler: "guard" }])]);
    // `server.ts` announces the stops before the engine recovers queued work; the wiring installs them later.
    const abort = hooks.awaitStops();
    const kind = pluginHookKind({ contextOf: () => ({}) as never, source: hooks });
    const job = { kind: "plugin.hook", via: { plugin: `${GATE}@1.0.0` }, project: P, params: { handler: "guard", request: { ...REQ, event: "PreMerge" } } };
    let settled = false;
    const prepared = Effect.runPromiseExit(kind.prepare!({ job } as never) as Effect.Effect<unknown, FinError>).then((exit) => ((settled = true), exit));
    // Its spawn is refused meanwhile, never let through (the family's check before a process starts).
    const pending = hooks.refusedNow(GATE, P);
    expect(pending).toMatchObject({ code: "WORKER_UNAVAILABLE", details: { family: "plugin", reason: "policyPending" } });
    // A hook job has one attempt: it fails closed, never starts later (8I review wording).
    expect(pending?.fix).toBe("this event's hook does not run; the next event's runs once the server has started");
    await Promise.resolve();
    expect(settled).toBe(false);
    hooks.useStops(stopsOf({ forbid: { plugins: [GATE] } }));
    const exit = await prepared;
    expect(Exit.isFailure(exit) && (exit.cause.reasons.find((r) => r._tag === "Fail") as unknown as { error: FinError }).error.details).toEqual({ plugin: GATE, projectId: P, by: "managed" });
    expect(hooks.refusedNow(GATE, P)?.code).toBe("PLUGIN_NOT_ENABLED_FOR_PROJECT");
    expect(hooks.refusedNow(NOTE, P)).toBeUndefined();
    abort();
  });

  test("a stopped plugin's hook job starts no process: the family refuses its spawn (8I review S3)", () => {
    const gate = devPlugin(GATE, [{ event: "PreMerge", handler: "guard" }]);
    const { hooks } = layer([gate]);
    hooks.useStops(stopsOf({ forbid: { kinds: ["hooks"] } }));
    // As the host wires the family (`processes.ts`): a hook job asks the stops before any process.
    const family = pluginFamily({ serverData: tmp, installed: (id) => (id === GATE ? (gate.row as never) : undefined), held: (row, job) => (job.kind === "plugin.hook" ? hooks.refusedNow(row.id, job.project) : undefined) });
    const job = { id: "j1", kind: "plugin.hook", via: { plugin: `${GATE}@1.0.0` }, project: P, owner: { kind: "console", id: "owner" }, params: { handler: "guard", request: REQ } } as never;
    expect(family.usable?.(job)).toMatchObject({ code: "PLUGIN_NOT_ENABLED_FOR_PROJECT", details: { plugin: GATE, projectId: P, by: "managed", kind: "hooks" } });
    expect(() => (family.program as (j: unknown, k: string) => unknown)(job, "none")).toThrow(/does not run/);
  });

  test("an aborted start fails a waiting prepare, never lets it through (8I review S5)", async () => {
    const { hooks } = layer([devPlugin(GATE, [{ event: "PreMerge", handler: "guard" }])]);
    const abort = hooks.awaitStops();
    const kind = pluginHookKind({ contextOf: () => ({}) as never, source: hooks });
    const job = { kind: "plugin.hook", via: { plugin: `${GATE}@1.0.0` }, project: P, params: { handler: "guard", request: { ...REQ, event: "PreMerge" } } };
    const prepared = Effect.runPromiseExit(kind.prepare!({ job } as never) as Effect.Effect<unknown, FinError>);
    abort();
    const exit = await prepared;
    expect(Exit.isFailure(exit) && (exit.cause.reasons.find((r) => r._tag === "Fail") as unknown as { error: FinError }).error.code).toBe("SERVER_SHUTTING_DOWN");
  });

  test("a stop's refusal stays not received after the stop is lifted (8I review S4)", async () => {
    let managed: ManagedDoc = { forbid: { plugins: [GATE] } };
    // The prepare refused for the stop; the ban is lifted before the outcome is read.
    const { hooks } = layer([devPlugin(GATE, [{ event: "PreMerge", handler: "guard" }])], () => {
      managed = {};
      return { state: "failed", error: { code: "PLUGIN_NOT_ENABLED_FOR_PROJECT", message: "stopped", details: { plugin: GATE, projectId: P, by: "managed" } } };
    });
    hooks.useStops(hookStops({ managed: () => managed, person: () => undefined }));
    // Allowed at the run's own check, so the job is submitted; the stop lands, refuses it, and lifts.
    managed = {};
    const ran = await hooks.run(hookRow(GATE, "guard", "PreMerge"), { ...REQ, event: "PreMerge" }, at(P));
    expect(ran).toEqual({ notRun: "notReceived", detail: "stopped" });
  });

  test("a stop that cannot be read keeps the guard", async () => {
    const { hooks, submitted } = layer([devPlugin(GATE, [{ event: "PreCommand", handler: "guard" }])]);
    hooks.useStops(() => {
      throw new Error("control.db is gone");
    });
    await hooks.run(hookRow(GATE, "guard"), REQ, at(P));
    expect(submitted).toEqual(["guard"]);
  });

  test("guards: a handler on a blocking-before event (an unreadable manifest counts)", () => {
    const broken = devPlugin("@dev/broken", []);
    writeFileSync(join(broken.row.dir, MANIFEST_FILE), "{");
    const { hooks } = layer([devPlugin(GATE, [{ event: "PreCommand", handler: "guard" }]), devPlugin(NOTE, [{ event: "PostCommand", handler: "note" }]), broken]);
    expect(hooks.guards(GATE)).toBe(true);
    expect(hooks.guards(NOTE)).toBe(false);
    expect(hooks.guards("@dev/broken")).toBe(true);
    expect(hooks.guards("@dev/none")).toBe(false);
  });
});

describe("plugin.project.set with hooks", () => {
  const harness = (guards: boolean | (() => boolean)) => {
    const audit: AuditInput[] = [];
    const stopped: Array<{ id: string; projectId: string }> = [];
    const snapshot: Snapshot = { kernel: KERNEL_KEYS, packs: [], server: {}, user: {}, managed: {}, activeProfiles: [] };
    const store = people();
    const enablement = new Enablement({ sources: { build: async () => ({ snapshot, problems: [] }) }, rows: () => [{ id: GATE, enabled: true, state: "active" }], people: store });
    const h = projectHandlers({
      guard: (_t, self) => self,
      enablement,
      people: store,
      installed: () => true,
      principalOf: () => OWNER,
      presentOf: () => true,
      authorizedDir: () => undefined,
      audit: { append: (a) => void audit.push(a) },
      hooks: { guards: typeof guards === "function" ? guards : () => guards, stop: (id, projectId) => Effect.sync(() => void stopped.push({ id, projectId })) },
    });
    return { h, audit, stopped, store };
  };

  test("blocking_hook_disable_needs_typed_id: audited plugin.project.disable {hooks: true}, the list says so", async () => {
    const { h, audit } = harness(true);
    const listed = await Effect.runPromise(h["plugin.project.list"]({ projectId: P }, {}));
    expect(listed.plugins[0]).toMatchObject({ id: GATE, blockingHooks: true });
    const off = await Effect.runPromise(h["plugin.project.set"]({ projectId: P, id: GATE, enabled: false, confirm: GATE }, {}));
    expect(off.pluginProject).toMatchObject({ offered: false, blockingHooks: true });
    expect(audit).toEqual([expect.objectContaining({ kind: "plugin.project.disable", details: { rpc: "plugin.project.set", pluginId: GATE, projectId: P, hooks: true } })]);
    // Switching it back on is a plain enable.
    await Effect.runPromise(h["plugin.project.set"]({ projectId: P, id: GATE, enabled: true }, {}));
    expect(audit[1]).toMatchObject({ kind: "plugin.enable", details: { rpc: "plugin.project.set", pluginId: GATE, projectId: P } });
  });

  test("the audit row keeps its details through the real audit (hooks: true)", async () => {
    const control = openControlStore(mkdtempSync(join(tmp, "control-")), { serverId: "sid", checkpoint: false });
    try {
      const audit = new Audit(control);
      const store = new PluginProjects(control);
      const snapshot: Snapshot = { kernel: KERNEL_KEYS, packs: [], server: {}, user: {}, managed: {}, activeProfiles: [] };
      const enablement = new Enablement({ sources: { build: async () => ({ snapshot, problems: [] }) }, rows: () => [{ id: GATE, enabled: true, state: "active" }], people: store });
      const h = projectHandlers({
        guard: (_t, self) => self,
        enablement,
        people: store,
        installed: () => true,
        principalOf: () => OWNER,
        presentOf: () => true,
        authorizedDir: () => undefined,
        audit,
        hooks: { guards: () => true, stop: () => Effect.void },
      });
      await Effect.runPromise(h["plugin.project.set"]({ projectId: P, id: GATE, enabled: false, confirm: GATE }, {}));
      const [row] = audit.list({ kind: "plugin.project.disable" }).entries;
      expect(row?.details).toEqual({ rpc: "plugin.project.set", pluginId: GATE, projectId: P, hooks: true });
    } finally {
      await control.close();
    }
  });

  test("blocking_hook_disable_needs_typed_id: the server holds the guard state now, not the one the console saw", async () => {
    // The console listed it without a guard; an update adds one before the set reaches the server.
    let guarding = false;
    const { h, audit, stopped, store } = harness(() => guarding);
    const listed = await Effect.runPromise(h["plugin.project.list"]({ projectId: P }, {}));
    expect(listed.plugins[0]).not.toHaveProperty("blockingHooks");
    guarding = true;
    const refusal = async (confirm?: string) => {
      const exit = await Effect.runPromiseExit(h["plugin.project.set"]({ projectId: P, id: GATE, enabled: false, ...(confirm === undefined ? {} : { confirm }) }, {}));
      if (Exit.isSuccess(exit)) throw new Error("expected a refusal");
      return (exit.cause.reasons.find((r) => r._tag === "Fail") as unknown as { error: FinError }).error;
    };
    for (const confirm of [undefined, "@dev/other"]) {
      const why = await refusal(confirm);
      expect([why.code, why.details]).toEqual(["CONFIRMATION_REQUIRED", { reason: "blockingHooks", tag: "plugin.project.set" }]);
    }
    // Refused before anything: no write, no audit, no stop.
    expect(store.get(P, GATE)).toBeUndefined();
    expect(audit).toEqual([]);
    expect(stopped).toEqual([]);
    // The id typed back covers it.
    await Effect.runPromise(h["plugin.project.set"]({ projectId: P, id: GATE, enabled: false, confirm: GATE }, {}));
    expect(store.get(P, GATE)).toMatchObject({ enabled: false });
    expect(audit[0]).toMatchObject({ kind: "plugin.project.disable" });
    // On never needs it.
    await Effect.runPromise(h["plugin.project.set"]({ projectId: P, id: GATE, enabled: true }, {}));
  });

  test("a plugin with no blocking handler: plugin.disable, as before", async () => {
    const { h, audit } = harness(false);
    const listed = await Effect.runPromise(h["plugin.project.list"]({ projectId: P }, {}));
    expect(listed.plugins[0]).not.toHaveProperty("blockingHooks");
    await Effect.runPromise(h["plugin.project.set"]({ projectId: P, id: GATE, enabled: false }, {}));
    expect(audit[0]).toMatchObject({ kind: "plugin.disable", details: { rpc: "plugin.project.set", pluginId: GATE, projectId: P } });
  });

  test("warm_process_stopped_for_project", async () => {
    const { h, stopped } = harness(false);
    await Effect.runPromise(h["plugin.project.set"]({ projectId: P, id: GATE, enabled: false }, {}));
    expect(stopped).toEqual([{ id: GATE, projectId: P }]);
    // Switching on stops nothing.
    await Effect.runPromise(h["plugin.project.set"]({ projectId: P, id: GATE, enabled: true }, {}));
    expect(stopped).toHaveLength(1);
  });
});

describe("console: plugin project set", () => {
  /** A console connection whose plugin answers `blockingHooks`; the calls it was sent. */
  const connection = (blockingHooks: boolean, guardsAtServer = blockingHooks) => {
    const calls: Array<{ tag: string; payload: Record<string, unknown> }> = [];
    const entry = (enabled: boolean) => ({ id: GATE, offered: enabled, narrowedBy: enabled ? [] : [{ by: "person" }], ...(blockingHooks ? { blockingHooks: true } : {}) });
    const c: ConsoleConnection = {
      call: async (tag, payload) => {
        calls.push({ tag, payload: payload as Record<string, unknown> });
        if (tag === "console.challenge") return { ok: true, value: { code: "c", expiresAt: 0 } } as never;
        if (tag === "plugin.project.list") return { ok: true, value: { projectId: P, plugins: [entry(true)] } } as never;
        const p = payload as { enabled: boolean; confirm?: string };
        if (!p.enabled && guardsAtServer && p.confirm !== GATE) {
          return { ok: false, error: { code: "CONFIRMATION_REQUIRED", message: "m", details: { reason: "blockingHooks", tag: "plugin.project.set" } } } as never;
        }
        return { ok: true, value: { projectId: P, pluginProject: entry(p.enabled) } } as never;
      },
      stream: () => ({ done: Promise.resolve({ ok: true, value: undefined } as never), stop: () => undefined }),
      close: async () => undefined,
    };
    return { c, calls };
  };
  const run = async (argv: string[], c: ConsoleConnection, who = person()) => {
    const out: string[] = [];
    let code: number;
    try {
      code = await pluginCommand({ args: parseArgs(argv), serverData: tmp, prompt: who, output: { out: (t) => void out.push(t), err: (t) => void out.push(t) }, connect: async () => c });
    } catch (e) {
      // The console's exit for a confirmation not given (`ConsoleError`), else a failure.
      code = (e as { error?: { code?: string } }).error?.code === "CONFIRMATION_REQUIRED" ? 7 : 1;
    }
    return { code, out: out.join("\n"), who };
  };

  test("blocking_hook_disable_needs_typed_id: off takes the id typed back", async () => {
    const { c, calls } = connection(true);
    // A y is not enough: nothing is sent.
    expect((await run(["project", "set", P, GATE, "off"], c, person("y"))).code).toBe(7);
    expect(calls.map((x) => x.tag)).toEqual(["plugin.project.list"]);
    const typed = await run(["project", "set", P, GATE, "off"], c);
    expect(typed.code).toBe(0);
    expect(typed.who.asked).toEqual(["Type the plugin's id to confirm: "]);
    expect(typed.who.shown.join("\n")).toContain("its hooks stop");
    expect(calls.at(-1)).toEqual({ tag: "plugin.project.set", payload: { projectId: P, id: GATE, enabled: false, confirm: GATE, challenge: "c" } });
    expect(typed.out).toContain("off");
  });

  test("blocking_hook_disable_needs_typed_id: a guard added after the list is typed back, then resent", async () => {
    const { c, calls } = connection(false, true);
    const done = await run(["project", "set", P, GATE, "off"], c);
    expect(done.code).toBe(0);
    expect(done.who.asked).toEqual(["Proceed? [y/N] ", "Type the plugin's id to confirm: "]);
    const sets = calls.filter((x) => x.tag === "plugin.project.set").map((x) => x.payload.confirm);
    expect(sets).toEqual([undefined, GATE]);
    // A y is not enough for the second question: nothing more is sent.
    const again = connection(false, true);
    expect((await run(["project", "set", P, GATE, "off"], again.c, person("y", "y"))).code).toBe(7);
    expect(again.calls.filter((x) => x.tag === "plugin.project.set")).toHaveLength(1);
  });

  test("on, or a plugin without a blocking handler: a y is enough", async () => {
    const plain = connection(false);
    const off = await run(["project", "set", P, NOTE, "off"], plain.c);
    expect(off.who.asked).toEqual(["Proceed? [y/N] "]);
    const guarded = connection(true);
    const on = await run(["project", "set", P, GATE, "on"], guarded.c);
    expect(on.code).toBe(0);
    expect(on.who.asked).toEqual(["Proceed? [y/N] "]);
    expect(guarded.calls.at(-1)?.payload).toMatchObject({ enabled: true });
  });

  test("usage: on or off", async () => {
    const { c } = connection(false);
    expect((await run(["project", "set", P, GATE, "maybe"], c)).code).not.toBe(0);
  });
});

describe("managed forbid.plugins", () => {
  const snapshotOf = (managed: ManagedDoc): Snapshot => ({ kernel: KERNEL_KEYS, packs: [], server: {}, user: {}, managed, activeProfiles: [] });
  const failure = async (e: Effect.Effect<unknown, FinError>): Promise<FinError> => {
    const exit = await Effect.runPromiseExit(e);
    if (Exit.isSuccess(exit)) throw new Error("expected a failure");
    return (exit.cause.reasons.find((r) => r._tag === "Fail") as unknown as { error: FinError }).error;
  };

  test("managed_forbid_applies_without_project", async () => {
    const built: Array<string | undefined> = [];
    const e = new Enablement({
      sources: {
        build: async (projectId) => {
          built.push(projectId);
          // A profile switched on that leaves `@dev/note` out: not a term without a project.
          return { snapshot: { ...snapshotOf({ forbid: { plugins: [GATE] } }), activeProfiles: [{ id: "@x/p:q", layer: "user", sha256: "", current: true }] }, problems: [] };
        },
      },
      rows: () => [
        { id: GATE, enabled: true, state: "active" },
        { id: NOTE, enabled: true, state: "active" },
      ],
      people: people(),
    });
    const offer = await e.forProject(undefined, { captured: undefined });
    expect(built).toEqual([undefined]);
    expect(offer.projectId).toBeUndefined();
    expect(offer.get(GATE)).toMatchObject({ offered: false, narrowedBy: [{ by: "managed" }] });
    expect(offer.offered(NOTE)).toBe(true);
    const why = await failure(e.check(undefined, GATE, { captured: undefined }));
    expect(why.code).toBe("PLUGIN_NOT_ENABLED_FOR_PROJECT");
    expect(why.details).toEqual({ plugin: GATE, by: "managed" });
    await Effect.runPromise(e.check(undefined, NOTE, { captured: undefined }));
    // Through a real RPC with no project (`media.templates` over this enablement): the forbidden pack's templates are left out.
    const t = packTemplate("av1-web")!;
    const packs = () => Effect.succeed([GATE, NOTE].map((id) => ({ id, version: "1.0.0", ref: `${id}:web`, template: t })));
    const h = mediaHandlers({ plugins: { content: { definers: () => Effect.succeed([]), templates: packs } }, admin: { control: {} }, customise: { enablement: e }, guard: (_t: string, x: unknown) => x } as never);
    const listed = await Effect.runPromise(h["media.templates"]({}, {} as never));
    expect(listed.templates.map((x) => x.name)).toEqual([`${NOTE}:web`]);
    expect(built.at(-1)).toBeUndefined();
  });

  test("managed_forbid_stops_hooks_everywhere", async () => {
    const { hooks, submitted } = layer([devPlugin(GATE, [{ event: "PreCommand", handler: "guard" }]), devPlugin(NOTE, [{ event: "PreCommand", handler: "note" }], "crashLoop")]);
    hooks.useStops(stopsOf({ forbid: { plugins: ["@dev/*"] } }));
    for (const where of [at(P), at(Q), AT_SERVER]) {
      expect(notReceived(await hooks.run(hookRow(GATE, "guard"), REQ, where))).toBe(true);
      // A crash-looping plugin's guard too: forbidden, it neither runs nor blocks.
      expect(notReceived(await hooks.run(hookRow(NOTE, "note"), REQ, where))).toBe(true);
    }
    expect(submitted).toEqual([]);
  });

  test("forbidden_hooks_kind_stops_handlers: at the run, guards included (8I Task 11c)", async () => {
    const { hooks, submitted } = layer([devPlugin(GATE, [{ event: "PreCommand", handler: "guard" }]), devPlugin(NOTE, [{ event: "PreCommand", handler: "note" }], "revoked")]);
    hooks.useStops(stopsOf({ forbid: { kinds: ["hooks"] } }));
    for (const where of [at(P), AT_SERVER]) {
      expect(notReceived(await hooks.run(hookRow(GATE, "guard"), REQ, where))).toBe(true);
      expect(notReceived(await hooks.run(hookRow(NOTE, "note"), REQ, where))).toBe(true);
    }
    expect(submitted).toEqual([]);
  });

  test("an unreadable managed hides offers but keeps every guard", async () => {
    const { hooks, submitted } = layer([devPlugin(GATE, [{ event: "PreCommand", handler: "guard" }])]);
    hooks.useStops(stopsOf({ forbid: { plugins: [GATE] }, unreadable: true }));
    await hooks.run(hookRow(GATE, "guard"), REQ, at(P));
    expect(submitted).toEqual(["guard"]);
  });
});
