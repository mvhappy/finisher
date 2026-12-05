// The plugin UI host calls and their stream (plan 8K Task 9, Decision 7; first-class spec §5.4,
// §5.9, §5.15, §6.4): `ui.state.set`, `ui.notify` and `ui.reveal` from a plugin's command, the
// `plugin.ui.reveal` RPC an agent or a person calls, and `plugin.ui.subscribe` with
// `plugin.ui.subscribe.update`, the one stream a person's client reads toasts, reveals and state
// changes from. The commands run in the test-only probe (`fixtures/plugins/probe`) under the real
// plugin host and job engine (`plugin-command-rig.ts`); the RPCs through the real chain over
// several connections (people, a reader without `project.read`, an agent session rooted at `main`).
import { cpSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { defaultScopes, type FinError, type Principal, type Rule, type Session } from "@finisher/contracts";
import type { PluginCommandRunResult, PluginUiRenderResult, PluginUiStreamItem } from "@finisher/core-types";
import { Effect, Exit, Fiber, Stream } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { commandsOf } from "../src/agent/command-of.ts";
import { commandRules } from "../src/agent/command-rules.ts";
import { DEFAULT_RULES } from "../src/agent/default-rules.ts";
import type { GrantPort } from "../src/agent/grant-port.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { LayeredRules, type RuleSource } from "../src/agent/rules.ts";
// The agent tables (`agent_rules`) the real layers read.
import "../src/agent/store.ts";
import { branchNotAllowed } from "../src/chain/fixes.ts";
import { chainOf, withChain } from "../src/chain/chain.ts";
import type { PolicyRule } from "../src/chain/policy.ts";
import { Connections } from "../src/connections.ts";
import type { ControlStore } from "../src/control/db.ts";
import { finError } from "../src/errors.ts";
import { pluginRecordsFor } from "../src/plugins/agent-access.ts";
import type { InstalledFull } from "../src/plugins/tables.ts";
import { storedUi } from "../src/plugins/ui/contributions.ts";
import { makeUiBudgets } from "../src/plugins/ui/budget.ts";
import { uiHandlers } from "../src/plugins/ui/rpc.ts";
import { makeUiService, type UiService } from "../src/plugins/ui/service.ts";
import { makeUiStates, stateKey, viewerKey } from "../src/plugins/ui/state.ts";
import { UI_STREAMS_PER_CONNECTION } from "../src/plugins/ui/subscribe.ts";
import { CONSOLE, LOCAL } from "../src/principal.ts";
import { BUNDLED_ROLES } from "./support/agents-pack.ts";
import { until } from "./support/jobs.ts";
import { type CommandRig, commandRig, errorOf, value } from "./support/plugin-command-rig.ts";

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "fixtures", "plugins", "probe");
const ID = "@test/probe";
const NET = { perm: "net", origins: ["https://api.surface.test"] };
const GRANTS = [{ perm: "project:read" }, NET];

const CMD_ARGS = {
  type: "object",
  // `calls`: the host calls as a JSON string (an argument schema holds no open object).
  properties: { op: { type: "string", enum: ["command"] }, calls: { type: "string", maxLength: 8192 } },
  required: ["op"],
  additionalProperties: false,
};
const ROWS = {
  type: "object",
  properties: { rows: { type: "array", maxItems: 8, items: { type: "object", properties: { title: { type: "string", maxLength: 40 } }, required: ["title"], additionalProperties: false } } },
  required: ["rows"],
  additionalProperties: false,
};
const pane = (id: string, o: { state?: object; revealable?: boolean } = {}) => ({
  id,
  title: "pane.title",
  tree: [{ type: "text", text: { key: "pane.text" } }],
  ...(o.state === undefined ? {} : { state: o.state }),
  ...(o.revealable === undefined ? {} : { revealable: o.revealable }),
});
/** A render's own answer when it makes host calls (the probe's `{text}`). */
const TEXT = { type: "object", properties: { text: { type: "string", maxLength: 4000 } }, required: ["text"], additionalProperties: false };
/** `takes` (revealable, with a state), `other` (a second state surface), `plain` (not revealable), `bare` (revealable, host context alone), `calls` (its render makes host calls) and the toast `done`. */
const UI = (revealable = true) => ({
  surfaces: {
    panes: [pane("takes", { state: ROWS, revealable }), pane("other", { state: ROWS }), pane("plain", { revealable: false }), pane("bare", { revealable: true }), pane("calls", { state: TEXT })],
    toasts: [{ id: "done", message: "toast.done", level: "success" }],
  },
});

/** The probe as an installed code plugin with `act` (its host calls) and the surfaces above. */
function placeProbe(full: string, revealable = true): void {
  cpSync(FIXTURE, full, { recursive: true });
  const manifest = JSON.parse(readFileSync(join(full, "finisher-plugin.json"), "utf8")) as Record<string, unknown>;
  writeFileSync(
    join(full, "finisher-plugin.json"),
    JSON.stringify({
      ...manifest,
      hostApi: "^1.6.0",
      messages: "messages",
      locales: ["en"],
      permissions: GRANTS,
      preview: ["ui.surfaces"],
      requires: ["kind:commands", "kind:ui.surfaces", "field:preview", "field:ui.surfaces[].revealable"],
      contributes: { commands: [{ name: "act", title: "cmd.act", args: CMD_ARGS }], ui: UI(revealable) },
    }),
  );
  mkdirSync(join(full, "messages"), { recursive: true });
  writeFileSync(join(full, "messages", "en.json"), JSON.stringify({ "cmd.act": "Act", "pane.title": "Takes", "pane.text": "Pick one", "toast.done": "Done" }));
  writeFileSync(join(full, "kinds.json"), JSON.stringify([{ kind: "plugin.command", version: 1 }, { kind: "plugin.ui", version: 1 }]));
  const fromRender = [
    { method: "ui.state.set", params: { surface: "calls", documentJson: JSON.stringify({ text: "From a render" }) } },
    { method: "ui.notify", params: { toast: "done" } },
    { method: "ui.reveal", params: { surface: "takes" } },
    { method: "ui.state.set", params: { surface: "takes", documentJson: JSON.stringify({ rows: [{ title: "From a render" }] }) } },
  ];
  writeFileSync(join(full, "ui.json"), JSON.stringify({ surfaces: { takes: { state: { rows: [{ title: "Rendered" }] } }, other: { state: { rows: [] } }, calls: { calls: fromRender } } }));
}

const AGENT_ID = "01S0000000000000000000000S";
/** An agent session's principal, its session rooted at `main` (draft). */
const AGENT: Principal = { kind: "agent", id: AGENT_ID, scopes: defaultScopes("local").filter((s) => s.startsWith("project.") || s.startsWith("plugin.read") || s === "jobs.submit"), projects: "*", branches: "*", human: false };
const READER: Principal = { kind: "device", id: "01D0000000000000000000000D", scopes: ["project.read"], projects: "*", branches: "*", human: true };
const BLIND: Principal = { kind: "device", id: "01E0000000000000000000000E", scopes: [], projects: "*", branches: "*", human: true };
/** The connections: 1 the owner's console, 2 a paired reader, 3 the agent, 4 a reader without `project.read`, 5 another reader. */
const PRINCIPALS: Record<number, Principal> = { 1: CONSOLE, 2: READER, 3: AGENT, 4: BLIND, 5: { ...READER, id: "01F0000000000000000000000F" } };

const cleanups: Array<() => Promise<void> | void> = [];
afterEach(async () => {
  for (const c of cleanups.splice(0).reverse()) await c();
});

/** A gate a read waits on while closed (the race tests hold a read open); `waiting`: the reads held now; `count`: every read. */
function gate() {
  let open: () => void = () => {};
  let p: Promise<void> | undefined;
  const g = {
    waiting: 0,
    count: 0,
    close() {
      p = new Promise((r) => (open = r));
    },
    open() {
      p = undefined;
      open();
    },
    async wait() {
      g.count++;
      if (p === undefined) return;
      g.waiting++;
      await p;
      g.waiting--;
    },
  };
  return g;
}

interface Rig extends CommandRig {
  readonly ui: UiService;
  readonly connections: Connections;
  readonly mainId: string;
  /** The rig's clock for budgets and reveals (ms). */
  now: number;
  /** The installed row as the UI service reads it: disabled, or its tree changed. */
  rowPatch: Partial<InstalledFull>;
  /** Whether the project offers the plugin (8I's enablement). */
  offered: boolean;
  /** Held while closed: the UI service's snapshot reads. */
  readonly reads: ReturnType<typeof gate>;
  /** Waits until every stream subscribed has registered (or failed) and has read every item pushed to it. */
  settle(): Promise<void>;
  ask(client: number, tag: string, payload: unknown): Promise<Exit.Exit<unknown, FinError>>;
  subscribe(client: number, branch?: string): Sub;
  branch(name: string): Promise<string>;
  /** Adds a track on `branch` and answers its id. */
  track(branch?: string): Promise<string>;
  /** Removes `id` (a track) on `branch`. */
  drop(id: string, branch?: string): Promise<void>;
  /** `act` as `p` with these host calls; each call's answer (`{status: null}` or `{error: code}`). */
  act(p: Principal, calls: ReadonlyArray<{ method: string; params: object }>): Promise<Array<{ status?: null; error?: string }>>;
}

interface Sub {
  readonly got: PluginUiStreamItem[];
  readonly failure: FinError | undefined;
  stop(): Promise<void>;
}

/** The production rule layers and plugin records over `control` (as `agent-rules-plugin-egress-bound.test.ts`). */
const production = (o: { grants?: GrantPort; rules?: readonly Rule[] } = {}) => (control: ControlStore): PolicyRule[] => {
  // The real layers (the default layer for every agent principal), or the bundled defaults and the person's own rules.
  const sd = mkdtempSync(join(tmpdir(), "ui-sd-"));
  cleanups.push(() => rmSync(sd, { recursive: true, force: true }));
  const source: RuleSource = o.rules === undefined ? new LayeredRules({ serverData: sd, store: new RuleStore(control.db), roles: BUNDLED_ROLES, dirOf: () => undefined }) : { layers: () => ({ rules: [...DEFAULT_RULES, ...(o.rules ?? [])], projects: new Map() }) };
  return [commandRules(source, { get: () => undefined }, { plugins: pluginRecordsFor(control), ...(o.grants === undefined ? {} : { grants: o.grants }) })];
};

async function rig(o: { policies?: (control: ControlStore) => ReadonlyArray<PolicyRule>; agentsUnasked?: boolean; jobRules?: readonly Rule[] } = {}): Promise<Rig> {
  const r = await commandRig({
    id: ID,
    cleanups,
    grants: GRANTS,
    setup: [],
    sessions: (id) => (id === AGENT_ID ? { id } : undefined),
    place: placeProbe,
    ...(o.agentsUnasked === undefined ? {} : { agentsUnasked: o.agentsUnasked }),
  });
  const mainId = await Effect.runPromise(r.projects.resolveBranch(r.projectId, "main"));
  const reads = gate();
  const state = { now: 1_000_000, rowPatch: {} as Partial<InstalledFull>, offered: true };
  const session = { id: AGENT_ID, projectId: r.projectId, mode: "draft", rootBranch: mainId, base: { branch: mainId } } as unknown as Session;
  const chainProjects = {
    isOpen: r.projects.isOpen,
    dirOf: r.projects.dirOf,
    indexedDirOf: r.projects.indexedDirOf,
    resolveBranch: r.projects.resolveBranch,
    branches: (id: string) => Effect.map(r.projects.branches(id, true), (x) => x.branches),
  };
  // The command rules an agent's job's reveal meets, as `rpc.ts` wires them (`jobRules`: the bundled defaults and these).
  const jobRules = o.jobRules === undefined ? undefined : production({ rules: o.jobRules })(r.control)[0]!;
  const ui = makeUiService({
    host: r.host,
    engine: r.engine,
    ...(jobRules === undefined ? {} : { rules: { check: jobRules, projects: chainProjects } }),
    projects: {
      known: (id) => r.projects.isOpen(id) || r.projects.indexedDirOf(id) !== undefined,
      resolveBranch: r.projects.resolveBranch,
      snapshot: (p, b) => Effect.flatMap(Effect.promise(() => reads.wait()), () => r.projects.snapshot(p, b)),
    },
    installed: (id) => {
      const row = r.tables.installedFull(id);
      return row === undefined ? undefined : { ...row, ...state.rowPatch };
    },
    grantRows: (id) => r.tables.grants(id),
    readUi: storedUi(r.serverData),
    documents: r.host.uiDocuments,
    offer: (projectId, pluginId) =>
      state.offered ? Effect.void : Effect.fail(finError("PLUGIN_NOT_ENABLED_FOR_PROJECT", `${pluginId} is not enabled in ${projectId}`, { plugin: pluginId, projectId, by: "projectFile" })),
    // The agent's session reaches `main` alone (its subtree, as 7A-2's reach answers it).
    reach: () => ({
      subtree: (_p, root, projectId, branch) => Effect.flatMap(r.projects.resolveBranch(projectId, branch), (id) => (id === root ? Effect.succeed(id) : Effect.fail(branchNotAllowed("plugin.call", branch)))),
    }),
    sessionOf: (p) => (p.id === AGENT_ID ? session : undefined),
    noticeClock: () => state.now,
  });
  // As `rpc.ts` wires it: the plugin host's UI calls are the service's.
  r.host.ui = ui.hostCalls;
  // The streams' flow, for `settle`: subscriptions not yet registered, items pushed and read.
  const flow = { pending: 0, pushed: 0, got: 0 };
  const add = ui.hub.add;
  (ui.hub as { add: typeof add }).add = (sub) => {
    const off = add({ ...sub, push: (i) => (flow.pushed++, sub.push(i)) });
    // One not added fails its stream, which counts it (`subscribe`).
    if (off !== undefined) flow.pending--;
    return off;
  };
  const connections = new Connections("socket", () => "/sd/run/fin.sock");
  for (const [id, p] of Object.entries(PRINCIPALS)) {
    connections.attach(Number(id), { close() {}, closeAfterReply() {}, terminate() {} });
    connections.get(Number(id))!.principal = p;
  }
  const handlers = uiHandlers({ guard: (_t, self) => self, service: ui, principalOf: (options) => chainOf(options)?.principal, connections });
  const chained = withChain(handlers as never, { connections, projects: chainProjects, reviews: { item: () => undefined, protectedBranches: () => [] }, ...(o.policies === undefined ? {} : { policies: o.policies(r.control) }) }) as unknown as Record<string, (p: unknown, o: unknown) => unknown>;
  const opts = (client: number) => ({ client: { id: client }, headers: {} });
  let txn = 0;
  const commitOn = async (branch: string, ops: unknown[]) => {
    const head = await Effect.runPromise(r.projects.snapshot(r.projectId, branch));
    return Effect.runPromise(r.projects.commit(r.projectId, { txId: `ui-${++txn}`, author: "test", branch, baseRev: head.rev, schemaVersion: (head.project as { schemaVersion: number }).schemaVersion, ops } as never));
  };
  const live = <K extends keyof typeof state>(k: K) => ({ get: () => state[k], set: (v: (typeof state)[K]) => void (state[k] = v), enumerable: true });
  const self: Rig = Object.defineProperties(Object.assign(r, {
    ui,
    connections,
    mainId,
    reads,
    settle: () => until(() => flow.pending === 0 && flow.got === flow.pushed).then(() => undefined),
    ask: (client: number, tag: string, payload: unknown) => Effect.runPromiseExit(chained[tag]!(payload, opts(client)) as Effect.Effect<unknown, FinError>),
    subscribe(client: number, branch = "main"): Sub {
      const got: PluginUiStreamItem[] = [];
      let failure: FinError | undefined;
      const stream = chained["plugin.ui.subscribe"]!({ projectId: r.projectId, branch }, opts(client)) as Stream.Stream<PluginUiStreamItem, FinError>;
      flow.pending++;
      const fiber = Effect.runFork(
        Stream.runForEach(stream, (i) => Effect.sync(() => void (got.push(i), flow.got++))).pipe(
          Effect.catch((e: FinError) =>
            Effect.sync(() => {
              failure = e;
              flow.pending--;
            }),
          ),
        ),
      );
      const sub = {
        got,
        get failure() {
          return failure;
        },
        stop: () => Effect.runPromise(Fiber.interrupt(fiber)).then(() => undefined),
      };
      cleanups.push(sub.stop);
      return sub;
    },
    branch: async (name: string) => {
      const out = await Effect.runPromise(r.projects.history(r.projectId, "branchCreate", { projectId: r.projectId, txId: `b-${name}`, author: "test", name, from: "main" } as never, { author: "test" } as never));
      return (out as { branchInfo: { id: string } }).branchInfo.id;
    },
    track: async (branch = "main") => {
      const c = (await commitOn(branch, [{ op: "track.add", id: "$t", timeline: "tl1", kind: "video" }])) as { bindings: Record<string, string> };
      return c.bindings["$t"]!;
    },
    drop: async (id: string, branch = "main") => {
      await commitOn(branch, [{ op: "track.remove", track: id }]);
    },
    act: async (p: Principal, calls: ReadonlyArray<{ method: string; params: object }>) => {
      r.as(p);
      const out = value(await r.run("act", { op: "command", calls: JSON.stringify(calls) }));
      return (out as PluginCommandRunResult).data as Array<{ status?: null; error?: string }>;
    },
  }) as unknown as Rig, { now: live("now"), rowPatch: live("rowPatch"), offered: live("offered") });
  return self;
}

const reveals = (s: Sub) => s.got.filter((i): i is Extract<PluginUiStreamItem, { kind: "reveal" }> => i.kind === "reveal");
const toasts = (s: Sub) => s.got.filter((i): i is Extract<PluginUiStreamItem, { kind: "toast" }> => i.kind === "toast");
const states = (s: Sub) => s.got.filter((i): i is Extract<PluginUiStreamItem, { kind: "stateChanged" }> => i.kind === "stateChanged");
const code = (e: Exit.Exit<unknown, FinError>) => errorOf(e)?.code;
const reveal = (r: Rig, client: number, more: Record<string, unknown> = {}) => r.ask(client, "plugin.ui.reveal", { projectId: r.projectId, branch: "main", plugin: ID, surface: "takes", ...more });
const open = (r: Rig, client: number, revealId: string, more: Record<string, unknown> = {}) =>
  r.ask(client, "plugin.ui.render", { projectId: r.projectId, branch: "main", plugin: ID, surface: "takes", reveal: revealId, ...more }) as Promise<Exit.Exit<PluginUiRenderResult, FinError>>;
const setState = (surface: string, rows: Array<{ title: string }>) => ({ method: "ui.state.set", params: { surface, documentJson: JSON.stringify({ rows }) } });
const uiJobs = (r: Rig) => r.engine.list({ limit: 100 }).jobs.filter((j) => j.kind === "plugin.ui");

describe("budgets (fc §6.4)", () => {
  test("state_set_4_per_second_per_surface: the fifth within a second is refused with its retry time; another surface is its own", () => {
    let now = 0;
    const b = makeUiBudgets({ clock: () => now });
    for (let i = 0; i < 4; i++) expect(b.stateSet(ID, "takes")).toBeUndefined();
    expect(b.stateSet(ID, "takes")).toBe(1000);
    expect(b.stateSet(ID, "other")).toBeUndefined();
    now = 400;
    expect(b.stateSet(ID, "takes")).toBe(600);
    now = 1000;
    expect(b.stateSet(ID, "takes")).toBeUndefined();
    expect(b.dropped(ID)).toBe(2);
  });

  test("notify_and_reveal_share_budget: 1 per 10 s and 6 a minute per plugin; the excess is dropped and counted", () => {
    let now = 0;
    const b = makeUiBudgets({ clock: () => now });
    expect(b.notice(ID)).toBeUndefined();
    expect(b.notice(ID)).toBe(10_000);
    now = 9_000;
    expect(b.notice(ID)).toBe(1_000);
    expect(b.notice("@other/plugin")).toBeUndefined();
    // Never more than 6 in any minute, at any spacing the 10 s window lets through.
    const taken: number[] = [0];
    for (now = 10_000; now <= 180_000; now += 2_500) if (b.notice(ID) === undefined) taken.push(now);
    for (const t of taken) expect(taken.filter((x) => x > t - 60_000 && x <= t).length).toBeLessThanOrEqual(6);
    expect(b.dropped(ID)).toBeGreaterThan(2);
  });
});

describe("ui.state.set", () => {
  test("state_set_4_per_second_per_surface: four a second per surface from a command; the person's render answers the state set, with no job", async () => {
    const r = await rig();
    const person = r.subscribe(1);
    await r.settle();
    const answers = await r.act(CONSOLE, [1, 2, 3, 4, 5].map((n) => setState("takes", [{ title: `Set ${n}` }])).concat([setState("other", [{ title: "Other" }])]));
    expect(answers).toEqual([{ status: null }, { status: null }, { status: null }, { status: null }, { error: "UI_RATE_LIMITED" }, { status: null }]);
    expect(r.ui.budgets.dropped(ID)).toBe(1);
    // The fourth is the surface's state now, under the person's own authority: no render job.
    const got = value(await r.ask(1, "plugin.ui.render", { projectId: r.projectId, plugin: ID, surface: "takes" })) as PluginUiRenderResult;
    expect(JSON.parse(got.documentJson!)).toEqual({ rows: [{ title: "Set 4" }] });
    expect(uiJobs(r)).toEqual([]);
    // The state never enters a job's result (its args are the test's own calls).
    expect(JSON.stringify(r.engine.list({ limit: 100 }).jobs.map((j) => [j.result, j.error]))).not.toContain("Set 1");
    await r.settle();
    // Its watcher was told, as JSON text, under its authority.
    expect(states(person).map((s) => [s.surface, JSON.parse(s.documentJson)])).toEqual([
      ["takes", { rows: [{ title: "Set 1" }] }],
      ["takes", { rows: [{ title: "Set 2" }] }],
      ["takes", { rows: [{ title: "Set 3" }] }],
      ["takes", { rows: [{ title: "Set 4" }] }],
      ["other", { rows: [{ title: "Other" }] }],
    ]);
  });

  test("state_set_same_plugin_only: a call names its own surfaces only; another plugin, an unknown surface or an invalid state is refused", async () => {
    const r = await rig();
    const answers = await r.act(CONSOLE, [
      { method: "ui.state.set", params: { plugin: "@other/plugin", surface: "takes", documentJson: "{}" } },
      setState("nope", []),
      // `plain` declares no state.
      setState("plain", []),
      { method: "ui.state.set", params: { surface: "takes", documentJson: JSON.stringify({ rows: [{ title: 3 }] }) } },
      { method: "ui.state.set", params: { surface: "takes", documentJson: "{not json" } },
    ]);
    expect(answers).toEqual([{ error: "PLUGIN_PROTOCOL" }, { error: "UI_SURFACE_UNKNOWN" }, { error: "UI_SURFACE_UNKNOWN" }, { error: "UI_STATE_INVALID" }, { error: "UI_STATE_INVALID" }]);
  });

  test("render_job_calls: a render sets its own surface's state, its viewer's, never another surface's (O5); it may neither toast nor reveal; no state in any job view", async () => {
    const r = await rig();
    // The render's host calls run under its live viewer (the rig's one live invoker).
    r.as(CONSOLE);
    const person = r.subscribe(1);
    await r.settle();
    const got = value(await r.ask(1, "plugin.ui.render", { projectId: r.projectId, plugin: ID, surface: "calls" })) as PluginUiRenderResult;
    expect(JSON.parse(JSON.parse(got.documentJson!).text)).toEqual([
      { value: "ok" },
      { error: "INVALID_REQUEST", reason: "surfaceJob" },
      { error: "INVALID_REQUEST", reason: "surfaceJob" },
      { error: "INVALID_REQUEST", reason: "otherSurface" },
    ]);
    // O6: the state the render put is newer than the render's own answer, which it does not replace: the viewer's next render answers it, with no job.
    const again = value(await r.ask(1, "plugin.ui.render", { projectId: r.projectId, plugin: ID, surface: "calls" })) as PluginUiRenderResult;
    expect(JSON.parse(again.documentJson!)).toEqual({ text: "From a render" });
    // `takes` was never set: its render is a job of its own.
    const takes = value(await r.ask(1, "plugin.ui.render", { projectId: r.projectId, plugin: ID, surface: "takes" })) as PluginUiRenderResult;
    expect(JSON.parse(takes.documentJson!)).toEqual({ rows: [{ title: "Rendered" }] });
    expect(uiJobs(r).map((j) => (j.params as { surface: string }).surface).sort()).toEqual(["calls", "takes"]);
    await r.settle();
    expect(toasts(person)).toEqual([]);
    expect(reveals(person)).toEqual([]);
    expect(states(person).map((x) => x.surface)).toEqual(["calls"]);
    expect(JSON.stringify(r.engine.list({ limit: 100 }))).not.toContain("From a render");
  });

  test("O6 put_not_overwritten_by_older_render: a render asked before a put does not replace the put state; one asked after it does", () => {
    const s = makeUiStates();
    const parts = { plugin: ID, version: "1.0.0", surface: "takes", schema: "s", authority: "a", project: "01P", branch: "01B" };
    const key = stateKey(parts, {});
    const asked = s.supersede(key);
    s.put(viewerKey(parts), { v: "put" });
    s.set(key, { v: "render" }, asked);
    expect(s.get(key)).toEqual({ v: "put" });
    const later = s.supersede(key);
    s.set(key, { v: "newer" }, later);
    expect(s.get(key)).toEqual({ v: "newer" });
  });

  test("O8 host_calls_check_offer_and_version: a state set needs the project's offer; a toast, reveal or set from a job of a plugin version no longer installed is refused; nothing is sent", async () => {
    const r = await rig();
    const person = r.subscribe(1);
    await r.settle();
    r.offered = false;
    expect(await r.act(CONSOLE, [setState("takes", [{ title: "Not offered" }])])).toEqual([{ error: "PLUGIN_NOT_ENABLED_FOR_PROJECT" }]);
    r.offered = true;
    r.rowPatch = { version: "2.0.0" };
    expect(await r.act(CONSOLE, [{ method: "ui.notify", params: { toast: "done" } }, { method: "ui.reveal", params: { surface: "takes" } }, setState("takes", [])])).toEqual([
      { error: "PLUGIN_NOT_FOUND" },
      { error: "PLUGIN_NOT_FOUND" },
      { error: "PLUGIN_NOT_FOUND" },
    ]);
    await r.settle();
    expect(person.got).toEqual([]);
  });

  test("agent_state_never_served_to_person: a state set by a command an agent ran is the agent's; a person's stream and render never see it", async () => {
    const r = await rig({ agentsUnasked: true });
    const person = r.subscribe(1);
    await r.settle();
    expect(await r.act(AGENT, [setState("takes", [{ title: "Agent only" }])])).toEqual([{ status: null }]);
    await r.settle();
    expect(states(person)).toEqual([]);
    const got = value(await r.ask(1, "plugin.ui.render", { projectId: r.projectId, plugin: ID, surface: "takes" })) as PluginUiRenderResult;
    expect(JSON.parse(got.documentJson!)).toEqual({ rows: [{ title: "Rendered" }] });
  });
});

describe("ui.notify", () => {
  test("agent_toast_goes_to_watchers_not_session: an agent's command's toast reaches the people watching the project, labelled, and nothing of it returns", async () => {
    const r = await rig({ agentsUnasked: true });
    const person = r.subscribe(1);
    const other = r.subscribe(2);
    await r.settle();
    // The command's answer of the call is an empty acknowledgement: nothing of the toast.
    expect(await r.act(AGENT, [{ method: "ui.notify", params: { toast: "done" } }])).toEqual([{ status: null }]);
    await r.settle();
    for (const s of [person, other]) expect(toasts(s)).toEqual([{ kind: "toast", plugin: ID, toast: "done", projectId: r.projectId, origin: "agent" }]);
    // An agent has no stream to receive it on (people only).
    const mine = r.subscribe(3);
    await r.settle();
    expect(mine.failure?.code).toBe("SCOPE_DENIED");
    // An unknown toast is refused.
    r.now += 60_000;
    expect(await r.act(AGENT, [{ method: "ui.notify", params: { toast: "nope" } }])).toEqual([{ error: "UI_SURFACE_UNKNOWN" }]);
  });

  test("notify_and_reveal_share_budget: a toast then a reveal from one command within 10 s: the reveal is dropped and counted", async () => {
    const r = await rig();
    const person = r.subscribe(1);
    await r.settle();
    expect(await r.act(CONSOLE, [{ method: "ui.notify", params: { toast: "done" } }, { method: "ui.reveal", params: { surface: "takes" } }, { method: "ui.notify", params: { toast: "done" } }])).toEqual([
      { status: null },
      { error: "UI_RATE_LIMITED" },
      { error: "UI_RATE_LIMITED" },
    ]);
    await r.settle();
    expect(toasts(person)).toHaveLength(1);
    expect(reveals(person)).toEqual([]);
    expect(r.ui.budgets.dropped(ID)).toBe(2);
    const e = errorOf(await reveal(r, 1));
    expect(e).toMatchObject({ code: "UI_RATE_LIMITED", details: { plugin: ID, method: "plugin.ui.reveal" } });
    expect((e!.details as { retryAfterMs: number }).retryAfterMs).toBeGreaterThan(0);
    r.now += 10_000;
    expect(value(await reveal(r, 1))).toEqual({});
  });
});

describe("ui.reveal", () => {
  test("person_reveal_opens and agent_reveal_is_suggestion_never_focus", async () => {
    const r = await rig({ agentsUnasked: true });
    const person = r.subscribe(1);
    await r.settle();
    expect(value(await reveal(r, 2))).toEqual({});
    r.now += 10_000;
    expect(value(await reveal(r, 3))).toEqual({});
    r.now += 10_000;
    // From a command: the job's owner decides (other ids: not the agent's reveal above again, which collapses).
    expect(await r.act(AGENT, [{ method: "ui.reveal", params: { surface: "takes", args: { timeline: "tl1" } } }])).toEqual([{ status: null }]);
    r.now += 10_000;
    expect(await r.act(CONSOLE, [{ method: "ui.reveal", params: { surface: "bare" } }])).toEqual([{ status: null }]);
    await r.settle();
    // Another person's reveal (the reader's) is a suggestion here (O11); this person's own opens.
    expect(reveals(person).map((x) => [x.surface, x.mode, x.origin])).toEqual([
      ["takes", "suggest", "person"],
      ["takes", "suggest", "agent"],
      ["takes", "suggest", "agent"],
      ["bare", "open", "person"],
    ]);
    for (const x of reveals(person)) expect(x).toMatchObject({ plugin: ID, projectId: r.projectId, branch: r.mainId, reveal: expect.stringMatching(/^[0-9a-f]{32}$/) });
  });

  test("repeated_reveal_collapses: the same reveal again is one, and spends the budget once", async () => {
    const r = await rig();
    const person = r.subscribe(1);
    await r.settle();
    expect(value(await reveal(r, 1, { args: { takes: ["tl1"] } }))).toEqual({});
    r.now += 2_000;
    expect(value(await reveal(r, 1, { args: { takes: ["tl1"] } }))).toEqual({});
    await r.settle();
    expect(reveals(person)).toHaveLength(1);
    expect(r.ui.budgets.dropped(ID)).toBe(0);
    // Another reveal within the 10 s is not a repeat.
    expect(code(await reveal(r, 1, { args: { takes: ["t1"] } }))).toBe("UI_RATE_LIMITED");
  });

  test("reveal_only_enabled_revealable: a surface not revealable, an unknown one, or a plugin disabled: refused, nothing sent", async () => {
    const r = await rig();
    const person = r.subscribe(1);
    await r.settle();
    expect(errorOf(await reveal(r, 1, { surface: "plain" }))).toMatchObject({ code: "UI_SURFACE_UNKNOWN", details: { plugin: ID, surface: "plain", reason: "notRevealable" } });
    expect(errorOf(await reveal(r, 1, { surface: "nope" }))).toMatchObject({ code: "UI_SURFACE_UNKNOWN", details: { plugin: ID, surface: "nope" } });
    r.rowPatch = { enabled: false };
    expect(code(await reveal(r, 1))).toBe("PLUGIN_NOT_FOUND");
    await r.settle();
    expect(reveals(person)).toEqual([]);
    // None of them spent the budget.
    r.rowPatch = {};
    expect(value(await reveal(r, 1))).toEqual({});
  });

  test("reveal_args_ids_only_schema_checked: text, numbers, objects or too many ids are refused; ids pass", async () => {
    const r = await rig();
    for (const args of [{ note: "pick one" }, { n: 3 }, { o: { id: "t1" } }, { ids: Array.from({ length: 17 }, (_, i) => `t${i}`) }, { Bad: "t1" }]) {
      expect(errorOf(await reveal(r, 1, { args }))).toMatchObject({ code: "INVALID_REQUEST", details: { reason: "revealArgs" } });
    }
    expect(value(await reveal(r, 1, { args: { takes: ["t1", "t2"], timeline: "tl1" } }))).toEqual({});
  });

  test("reveal_ids_resolved_on_that_branch: an id that exists only on another branch is refused, nothing sent", async () => {
    const r = await rig();
    const b = await r.branch("b");
    const onlyOnB = await r.track("b");
    const person = r.subscribe(1);
    const onB = r.subscribe(2, "b");
    await r.settle();
    expect(errorOf(await reveal(r, 1, { args: { take: onlyOnB } }))).toMatchObject({ code: "NOT_FOUND", details: { id: onlyOnB, branch: r.mainId } });
    expect(value(await reveal(r, 1, { branch: "b", args: { take: onlyOnB } }))).toEqual({});
    await r.settle();
    expect(reveals(person)).toEqual([]);
    expect(reveals(onB).map((x) => [x.branch, x.args])).toEqual([[b, { take: onlyOnB }]]);
  });

  test("reveal_plugin_enabled_in_project: PLUGIN_NOT_ENABLED_FOR_PROJECT, nothing sent", async () => {
    const r = await rig();
    const person = r.subscribe(1);
    await r.settle();
    r.offered = false;
    expect(code(await reveal(r, 1))).toBe("PLUGIN_NOT_ENABLED_FOR_PROJECT");
    expect(await r.act(CONSOLE, [{ method: "ui.reveal", params: { surface: "takes" } }])).toEqual([{ error: "PLUGIN_NOT_ENABLED_FOR_PROJECT" }]);
    await r.settle();
    expect(reveals(person)).toEqual([]);
  });

  test("reveal_bound_to_caller_project_and_branch: outside the caller's reach, PROJECT_NOT_FOUND or BRANCH_NOT_ALLOWED, nothing sent", async () => {
    const r = await rig({ agentsUnasked: true });
    await r.branch("b");
    const onMain = r.subscribe(1);
    const onB = r.subscribe(2, "b");
    await r.settle();
    // The agent's session reaches `main` alone.
    expect(code(await reveal(r, 3, { branch: "b" }))).toBe("BRANCH_NOT_ALLOWED");
    // A project outside its credential.
    r.connections.get(3)!.principal = { ...AGENT, projects: ["01P0000000000000000000000X"] };
    expect(code(await reveal(r, 3))).toBe("PROJECT_NOT_FOUND");
    // A project that does not exist, for a person.
    expect(code(await reveal(r, 1, { projectId: "01P0000000000000000000000Y" }))).toBe("PROJECT_NOT_FOUND");
    await r.settle();
    expect([...reveals(onMain), ...reveals(onB)]).toEqual([]);
  });

  test("reveal_reaches_viewers_of_that_project_and_branch_only and reveal_viewers_from_subscription_not_caller", async () => {
    const r = await rig();
    const b = await r.branch("b");
    const onMain = r.subscribe(1);
    const onB = r.subscribe(2, "b");
    const alsoMain = r.subscribe(5);
    await r.settle();
    // The caller cannot name recipients or their branch: whatever it adds, the viewers of `main` get it.
    expect(value(await reveal(r, 1, { to: [2], viewers: ["socket:2"], recipients: { branch: b } }))).toEqual({});
    await r.settle();
    expect(reveals(onMain)).toHaveLength(1);
    expect(reveals(alsoMain)).toHaveLength(1);
    expect(reveals(onB)).toEqual([]);
  });

  test("O11 person_reveal_opens_on_own_connections_only, and O7 the server keeps its origin: every other viewer gets a suggestion", async () => {
    const r = await rig();
    const own = r.subscribe(1);
    const reader = r.subscribe(2);
    const other = r.subscribe(5);
    await r.settle();
    expect(value(await reveal(r, 1))).toEqual({});
    await r.settle();
    expect([own, reader, other].map((s) => reveals(s).map((x) => [x.mode, x.origin]))).toEqual([[["open", "person"]], [["suggest", "person"]], [["suggest", "person"]]]);
    expect(r.ui.notices.record(reveals(own)[0]!.reveal)).toEqual({ plugin: ID, surface: "takes", projectId: r.projectId, branch: r.mainId, origin: "person", by: { kind: CONSOLE.kind, id: CONSOLE.id } });
    r.now += 10_000;
    expect(value(await reveal(r, 1, { surface: "bare" }))).toEqual({});
    await r.settle();
    expect(r.ui.notices.record(reveals(reader)[1]!.reveal)?.origin).toBe("person");
  });

  test("O10 other_callers_labelled_other: a toast and a reveal from local fin's command are labelled `other`, and the reveal suggests", async () => {
    const r = await rig();
    const person = r.subscribe(1);
    await r.settle();
    expect(await r.act(LOCAL, [{ method: "ui.notify", params: { toast: "done" } }])).toEqual([{ status: null }]);
    r.now += 10_000;
    expect(await r.act(LOCAL, [{ method: "ui.reveal", params: { surface: "takes" } }])).toEqual([{ status: null }]);
    await r.settle();
    expect(toasts(person).map((t) => t.origin)).toEqual(["other"]);
    expect(reveals(person).map((x) => [x.mode, x.origin])).toEqual([["suggest", "other"]]);
    expect(r.ui.notices.record(reveals(person)[0]!.reveal)?.origin).toBe("other");
  });

  test("O12 streams_per_connection_capped: a connection's ninth stream is refused; another connection has its own", async () => {
    const r = await rig();
    const subs = Array.from({ length: UI_STREAMS_PER_CONNECTION + 1 }, () => r.subscribe(2));
    const elsewhere = r.subscribe(5);
    await r.settle();
    expect(subs.flatMap((s) => (s.failure === undefined ? [] : [s.failure]))).toMatchObject([{ code: "INVALID_REQUEST", details: { reason: "tooManyStreams", limit: UI_STREAMS_PER_CONNECTION } }]);
    expect(elsewhere.failure).toBeUndefined();
    expect(r.ui.hub.size()).toBe(UI_STREAMS_PER_CONNECTION + 1);
    // One closed makes room for another.
    await subs.find((s) => s.failure === undefined)!.stop();
    const next = r.subscribe(2);
    await r.settle();
    expect(next.failure).toBeUndefined();
  });

  test("O2 cost_before_budget: a reveal with no ids reads no snapshot; one over budget is refused before its ids are read", async () => {
    const r = await rig();
    expect(value(await reveal(r, 1))).toEqual({});
    expect(r.reads.count).toBe(0);
    expect(code(await reveal(r, 1, { args: { timeline: "tl1" } }))).toBe("UI_RATE_LIMITED");
    expect(r.reads.count).toBe(0);
    r.now += 10_000;
    expect(value(await reveal(r, 1, { args: { timeline: "tl1" } }))).toEqual({});
    expect(r.reads.count).toBe(1);
  });

  test("reveal_follows_branch_switch_on_existing_subscription: moved from main to b, it gets b's reveals and no longer main's, on the same stream", async () => {
    const r = await rig();
    const b = await r.branch("b");
    const sub = r.subscribe(2);
    await r.settle();
    expect(value(await r.ask(2, "plugin.ui.subscribe.update", { projectId: r.projectId, branch: "b" }))).toEqual({});
    expect(value(await reveal(r, 1))).toEqual({});
    r.now += 10_000;
    expect(value(await reveal(r, 1, { branch: "b" }))).toEqual({});
    await r.settle();
    expect(reveals(sub).map((x) => x.branch)).toEqual([b]);
    expect(sub.failure).toBeUndefined();
    // A connection with no subscription on the project has nothing to move.
    expect(code(await r.ask(5, "plugin.ui.subscribe.update", { projectId: r.projectId, branch: "b" }))).toBe("INVALID_REQUEST");
  });

  test("subscribe_needs_project_read: a reader without it, and an agent, are refused", async () => {
    const r = await rig();
    const blind = r.subscribe(4);
    const agent = r.subscribe(3);
    const reader = r.subscribe(2);
    await r.settle();
    expect(blind.failure?.code).toBe("SCOPE_DENIED");
    expect(agent.failure?.code).toBe("SCOPE_DENIED");
    expect(reader.failure).toBeUndefined();
    expect(code(await r.ask(4, "plugin.ui.subscribe.update", { projectId: r.projectId, branch: "main" }))).toBe("SCOPE_DENIED");
  });

  test("nothing_returns_to_agent: the agent's reveal answers {}, and it can neither open it nor watch for it", async () => {
    const r = await rig({ agentsUnasked: true });
    const person = r.subscribe(1);
    await r.settle();
    const answer = value(await reveal(r, 3, { args: { timeline: "tl1" } }));
    expect(answer).toEqual({});
    await r.settle();
    const [sent] = reveals(person);
    expect(code(await open(r, 3, sent!.reveal))).toBe("SCOPE_DENIED");
  });
});

describe("reveal rules (M5, M6)", () => {
  /** A grant port that records each ask and grants `rule`'s (the next ask is then made: `command-rules.ts`). */
  const asks = (grant?: string) => {
    const seen: Array<{ command: string; rule: string }> = [];
    const port: GrantPort = (_input, ask) =>
      Effect.sync(() => {
        seen.push({ command: ask.command, rule: ask.rule });
        return ask.rule === grant ? { undo: Effect.void } : undefined;
      });
    return { seen, port };
  };

  test("agent_reveal_meets_ask_rule: default.plugin-egress and a built rule both hold an agent's reveal; ticked, the built rule alone; nothing is sent", async () => {
    // The probe holds `net`, not ticked: the default layer's egress rule asks.
    const egress = asks();
    const e = await rig({ policies: production({ grants: egress.port }) });
    expect(errorOf(await reveal(e, 3))).toMatchObject({ code: "APPROVAL_REQUIRED", details: { reason: expect.stringContaining("default.plugin-egress") } });
    expect(egress.seen).toEqual([{ command: `plugin:${ID}/reveal:takes`, rule: "default.plugin-egress" }]);
    // And the person's own rule too: granted, the egress ask still holds it.
    const rule: Rule = { id: "local.reveals", effect: "ask", command: `plugin:${ID}/reveal:*`, layer: "local", source: "agent.rules.add", createdAt: 1 };
    const both = asks("local.reveals");
    const r = await rig({ policies: production({ grants: both.port, rules: [rule] }) });
    const person = r.subscribe(1);
    await r.settle();
    expect(errorOf(await reveal(r, 3))).toMatchObject({ code: "APPROVAL_REQUIRED", details: { reason: expect.stringContaining("default.plugin-egress") } });
    expect(both.seen).toEqual([
      { command: `plugin:${ID}/reveal:takes`, rule: "local.reveals" },
      { command: `plugin:${ID}/reveal:takes`, rule: "default.plugin-egress" },
    ]);
    await r.settle();
    expect(reveals(person)).toEqual([]);
    // A person is not held by them.
    expect(value(await reveal(r, 1))).toEqual({});
    await r.settle();
    expect(reveals(person).map((x) => x.origin)).toEqual(["person"]);

    // Ticked "agents may call this plugin unasked": only the person's own rule asks.
    const built = asks();
    const t = await rig({ agentsUnasked: true, policies: production({ grants: built.port, rules: [rule] }) });
    expect(code(await reveal(t, 3))).toBe("APPROVAL_REQUIRED");
    expect(built.seen.map((x) => x.rule)).toEqual(["local.reveals"]);
    // Ticked and no rule of the person's: the reveal goes, a suggestion.
    const free = await rig({ agentsUnasked: true, policies: production() });
    const watching = free.subscribe(1);
    await free.settle();
    expect(value(await reveal(free, 3))).toEqual({});
    await free.settle();
    expect(reveals(watching).map((x) => [x.mode, x.origin])).toEqual([["suggest", "agent"]]);
  });

  test("a reveal is named by its plugin and surface first, then the RPC; one of no plugin's shape as an unresolved plugin's, so it fails closed", () => {
    expect(commandsOf("plugin.ui.reveal", { projectId: "01P", branch: "main", plugin: ID, surface: "takes" })).toEqual([`plugin:${ID}/reveal:takes`, "rpc:plugin.ui.reveal"]);
    expect(commandsOf("plugin.ui.reveal", { projectId: "01P", branch: "main", plugin: "not an id", surface: "takes" })).toEqual(["plugin:?/reveal:takes", "rpc:plugin.ui.reveal"]);
    expect(commandsOf("plugin.ui.reveal", { projectId: "01P", branch: "main", plugin: ID, surface: "Not A Surface" })).toEqual(["plugin:?/reveal:?", "rpc:plugin.ui.reveal"]);
  });

  test("O4 agent_job_reveal_meets_rules: an agent's command's reveal is named as the RPC's; a deny refuses it, and an ask too (a job has no one to ask); nothing is sent or spent", async () => {
    const deny: Rule = { id: "local.no-reveals", effect: "deny", command: `plugin:${ID}/reveal:*`, layer: "local", source: "agent.rules.add", createdAt: 1 };
    const r = await rig({ agentsUnasked: true, jobRules: [deny] });
    const person = r.subscribe(1);
    await r.settle();
    expect(await r.act(AGENT, [{ method: "ui.reveal", params: { surface: "takes" } }])).toEqual([{ error: "RULE_DENIED" }]);
    // A person's job meets no rule.
    expect(await r.act(CONSOLE, [{ method: "ui.reveal", params: { surface: "takes" } }])).toEqual([{ status: null }]);
    await r.settle();
    expect(reveals(person).map((x) => x.origin)).toEqual(["person"]);

    const ask: Rule = { ...deny, id: "local.ask-reveals", effect: "ask" };
    const a = await rig({ agentsUnasked: true, jobRules: [ask] });
    const watching = a.subscribe(1);
    await a.settle();
    // The rule only asks: refused all the same (`RULE_DENIED {reason: noAskChannel}`; a command's answer carries the code alone).
    expect(await a.act(AGENT, [{ method: "ui.reveal", params: { surface: "takes" } }])).toEqual([{ error: "RULE_DENIED" }]);
    // Its toast is no reveal: no rule names it.
    expect(await a.act(AGENT, [{ method: "ui.notify", params: { toast: "done" } }])).toEqual([{ status: null }]);
    await a.settle();
    expect(reveals(watching)).toEqual([]);
    expect(a.ui.budgets.dropped(ID)).toBe(0);
  });
});

describe("the open of a reveal (fc §5.15: reach checked again at click)", () => {
  test("reveal_reach_rechecked_on_open: it opens once; then after a disable, an offer withdrawn, the surface no longer revealable or the opener's rights narrowed, nothing opens", async () => {
    const r = await rig();
    const person = r.subscribe(1);
    await r.settle();
    expect(value(await reveal(r, 2, { args: { timeline: "tl1" } }))).toEqual({});
    await r.settle();
    const [sent] = reveals(person);
    // Opens: the render runs, and the reveal's ids reach it.
    expect(JSON.parse((value(await open(r, 1, sent!.reveal)) as PluginUiRenderResult).documentJson!)).toEqual({ rows: [{ title: "Rendered" }] });
    expect((uiJobs(r)[0]!.params as { args?: unknown }).args).toEqual({ timeline: "tl1" });
    // Only on the connection it was sent to, for its project, branch and surface.
    expect(code(await open(r, 4, sent!.reveal))).toBe("SCOPE_DENIED");
    expect(code(await open(r, 1, sent!.reveal, { surface: "other" }))).toBe("NOT_FOUND");
    expect(code(await open(r, 1, "f".repeat(32)))).toBe("NOT_FOUND");
    const jobs = uiJobs(r).length;
    r.rowPatch = { enabled: false };
    expect(code(await open(r, 1, sent!.reveal))).toBe("PLUGIN_NOT_FOUND");
    r.rowPatch = {};
    r.offered = false;
    expect(code(await open(r, 1, sent!.reveal))).toBe("PLUGIN_NOT_ENABLED_FOR_PROJECT");
    r.offered = true;
    // The surface no longer revealable (its manifest edited, a new tree).
    const dir = join(r.serverData, "plugins", "store", ID, "1.0.0-t");
    const manifest = JSON.parse(readFileSync(join(dir, "finisher-plugin.json"), "utf8")) as { contributes: { ui: unknown } };
    writeFileSync(join(dir, "finisher-plugin.json"), JSON.stringify({ ...manifest, contributes: { ...manifest.contributes, ui: UI(false) } }));
    r.rowPatch = { treeHash: "t2" };
    expect(errorOf(await open(r, 1, sent!.reveal))).toMatchObject({ code: "UI_SURFACE_UNKNOWN", details: { reason: "notRevealable" } });
    writeFileSync(join(dir, "finisher-plugin.json"), JSON.stringify(manifest));
    r.rowPatch = { treeHash: "t3" };
    // The opener's rights narrowed to another project.
    r.connections.get(1)!.principal = { ...CONSOLE, projects: ["01P0000000000000000000000X"] };
    expect(code(await open(r, 1, sent!.reveal))).toBe("PROJECT_NOT_FOUND");
    r.connections.get(1)!.principal = CONSOLE;
    expect(uiJobs(r)).toHaveLength(jobs);
    // Whole again, it opens.
    expect(Exit.isSuccess(await open(r, 1, sent!.reveal))).toBe(true);
  });

  test("O9 reach_checked_by_the_handlers_themselves: a reveal or an open called past the chain, by one whose rights do not reach the project, is refused", async () => {
    const r = await rig();
    const person = r.subscribe(1);
    await r.settle();
    const X = "01P0000000000000000000000X";
    const q = { projectId: r.projectId, branch: "main", plugin: ID, surface: "takes" };
    expect(errorOf(await Effect.runPromiseExit(r.ui.notices.reveal({ principal: { ...AGENT, projects: [X] } }, { ...q, method: "plugin.ui.reveal" })))?.code).toBe("PROJECT_NOT_FOUND");
    expect(value(await reveal(r, 1, { args: { timeline: "tl1" } }))).toEqual({});
    await r.settle();
    const [sent] = reveals(person);
    expect(errorOf(await Effect.runPromiseExit(r.ui.notices.open("socket:1", { ...CONSOLE, projects: [X] }, sent!.reveal, q)))?.code).toBe("PROJECT_NOT_FOUND");
    // Whole, it opens.
    expect(Exit.isSuccess(await Effect.runPromiseExit(r.ui.notices.open("socket:1", CONSOLE, sent!.reveal, q)))).toBe(true);
  });

  test("O1 version_gap_at_open: the plugin's files change while an open or a reveal is being checked: CONFLICT pluginChanged, nothing renders or is sent", async () => {
    const r = await rig();
    const person = r.subscribe(1);
    await r.settle();
    expect(value(await reveal(r, 1, { args: { timeline: "tl1" } }))).toEqual({});
    await r.settle();
    const [sent] = reveals(person);
    r.reads.close();
    const clicked = open(r, 1, sent!.reveal);
    await until(() => r.reads.waiting === 1);
    r.rowPatch = { treeHash: "t2" };
    r.reads.open();
    expect(errorOf(await clicked)).toMatchObject({ code: "CONFLICT", details: { reason: "pluginChanged", name: `plugin:${ID}/reveal:takes` } });
    expect(uiJobs(r)).toEqual([]);
    // A reveal whose plugin changes while its ids are read sends nothing, and spends nothing.
    r.now += 61_000;
    r.reads.close();
    const pending = reveal(r, 1, { args: { timeline: "tl1" } });
    await until(() => r.reads.waiting === 1);
    r.rowPatch = { treeHash: "t3" };
    r.reads.open();
    expect(errorOf(await pending)).toMatchObject({ code: "CONFLICT", details: { reason: "pluginChanged" } });
    await r.settle();
    expect(reveals(person)).toHaveLength(1);
    expect(r.ui.budgets.dropped(ID)).toBe(0);
  });

  test("reveal_ids_rechecked_at_click_after_target_removed: the target deleted on that branch since the suggestion: nothing opens", async () => {
    const r = await rig();
    const t = await r.track();
    const person = r.subscribe(1);
    await r.settle();
    expect(value(await reveal(r, 1, { args: { take: t } }))).toEqual({});
    await r.settle();
    const [sent] = reveals(person);
    await r.drop(t);
    expect(errorOf(await open(r, 1, sent!.reveal))).toMatchObject({ code: "NOT_FOUND", details: { id: t, branch: r.mainId } });
    expect(uiJobs(r)).toEqual([]);
  });

  test("a surface opened without its reveal gets none of the reveal's args", async () => {
    const r = await rig();
    const person = r.subscribe(1);
    await r.settle();
    expect(value(await reveal(r, 1, { args: { timeline: "tl1" } }))).toEqual({});
    await r.settle();
    expect(reveals(person)).toHaveLength(1);
    value(await r.ask(1, "plugin.ui.render", { projectId: r.projectId, plugin: ID, surface: "takes" }));
    expect((uiJobs(r)[0]!.params as { args?: unknown }).args).toBeUndefined();
  });
});

describe("races", () => {
  test("race_subscription_update_vs_reveal: a subscription moved to b while a reveal for main is being checked gets nothing of it", async () => {
    const r = await rig();
    const b = await r.branch("b");
    const sub = r.subscribe(2);
    const stay = r.subscribe(1);
    await r.settle();
    r.reads.close();
    const pending = reveal(r, 1, { args: { timeline: "tl1" } });
    await until(() => r.reads.waiting === 1);
    // The reveal holds its read of `main`; the client switches meanwhile.
    expect(value(await r.ask(2, "plugin.ui.subscribe.update", { projectId: r.projectId, branch: "b" }))).toEqual({});
    r.reads.open();
    expect(value(await pending)).toEqual({});
    await r.settle();
    expect(reveals(sub)).toEqual([]);
    expect(reveals(stay).map((x) => x.branch)).toEqual([r.mainId]);
    // And back: moved to main while a reveal for b is held, it gets nothing of b's.
    r.now += 10_000;
    r.reads.close();
    const forB = reveal(r, 1, { branch: "b", args: { timeline: "tl1" } });
    await until(() => r.reads.waiting === 1);
    expect(value(await r.ask(2, "plugin.ui.subscribe.update", { projectId: r.projectId, branch: "main" }))).toEqual({});
    r.reads.open();
    expect(value(await forB)).toEqual({});
    await r.settle();
    expect(reveals(sub)).toEqual([]);
    void b;
  });

  test("race_disable_vs_click: the plugin disabled while an open is being checked: nothing opens", async () => {
    const r = await rig();
    const person = r.subscribe(1);
    await r.settle();
    expect(value(await reveal(r, 1, { args: { timeline: "tl1" } }))).toEqual({});
    await r.settle();
    const [sent] = reveals(person);
    r.reads.close();
    const clicked = open(r, 1, sent!.reveal);
    await until(() => r.reads.waiting === 1);
    r.rowPatch = { enabled: false };
    r.reads.open();
    expect(code(await clicked)).toBe("PLUGIN_NOT_FOUND");
    expect(uiJobs(r)).toEqual([]);
  });

  test("race_concurrent_reveals_budget: five reveals at once: one is sent, four are dropped and counted", async () => {
    const r = await rig();
    const person = r.subscribe(1);
    await r.settle();
    const all = await Promise.all(["tl1", "t1", "t2", "tl1", "t1"].map((id, i) => reveal(r, 1, { args: { [`a${i}`]: id } })));
    expect(all.filter(Exit.isSuccess)).toHaveLength(1);
    expect(all.map(code).filter((c) => c !== undefined)).toEqual(["UI_RATE_LIMITED", "UI_RATE_LIMITED", "UI_RATE_LIMITED", "UI_RATE_LIMITED"]);
    expect(r.ui.budgets.dropped(ID)).toBe(4);
    await r.settle();
    expect(reveals(person)).toHaveLength(1);
  });
});
