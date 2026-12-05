// Surface writes (plan 8K Task 10; first-class spec §5.4, §5.14, §5.15; arch D41): the action
// references a render, `plugin.ui.actions` and `plugin.ui.card` mint for a connection, the one
// gate every write goes through (`plugin.ui.act`, the shell's `plugin.ui.confirm`, a panel
// instance's write), its confirmation tokens, the surfaces-edit record and `clientContext`. The
// commands run in the test-only probe (`fixtures/plugins/probe`) under the real plugin host, job
// engine, project registry and chain (`plugin-command-rig.ts`), on several connections: the
// owner's console on two, an agent session, another person, and `fin`. The surfaces are given to
// the UI service as the installed manifest would (`UI`); the gate's clock is the test's.
import { cpSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { type FinError, type JobView, type Principal, PluginCommandRunPayload, PluginUiActPayload, PluginUiConfirmPayload, type Session } from "@finisher/contracts";
import type { CommittedTx, PluginCommandRunResult, PluginUiActions, PluginUiCard, PluginUiEditList, PluginUiRenderResult, PluginUiStreamItem, UiActionRef } from "@finisher/core-types";
import { pluginUiMissingIds } from "@finisher/fin-node";
import { Effect, Exit, Schema } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { chainOf } from "../src/chain/chain.ts";
import type { AuditInput } from "../src/control/audit.ts";
import { finError } from "../src/errors.ts";
import { keyTmpDir } from "../src/plugins/host/keys.ts";
import type { InstalledFull } from "../src/plugins/tables.ts";
import { actHandlers } from "../src/plugins/ui/act-rpc.ts";
import { missingIds } from "../src/plugins/ui/action-bind.ts";
import { ACTION_RENDERS_KEPT } from "../src/plugins/ui/action-ref.ts";
import { type Caller, CONFIRM_TOKEN_TTL_MS, EXPIRED_KEPT_MS } from "../src/plugins/ui/confirm.ts";
import { makeUiEdits } from "../src/plugins/ui/edit-record.ts";
import { uiHandlers } from "../src/plugins/ui/rpc.ts";
import { makeUiService, type UiService } from "../src/plugins/ui/service.ts";
import { CONSOLE } from "../src/principal.ts";
import { until } from "./support/jobs.ts";
import { addAsset, insert, tx } from "./support/ndjson-client.ts";
import { type CommandRig, commandRig, errorOf, type RigParts, value } from "./support/plugin-command-rig.ts";

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "fixtures", "plugins", "probe");
const ID = "@test/probe";
const GRANTS = [{ perm: "project:read" }, { perm: "project:write" }];

const IDS = { type: "array", items: { type: "string", maxLength: 64 }, maxItems: 16 };
const POINT = { type: "object", properties: { x: { type: "number" }, y: { type: "number" } }, required: ["x", "y"], additionalProperties: false };
/** `write`: the probe's `command` op (a transaction as JSON in `out`), held while `waitFor` is absent from its temp. */
const WRITE_ARGS = { type: "object", properties: { op: { type: "string", enum: ["command"] }, out: { type: "string", maxLength: 100000 }, waitFor: { type: "string", pattern: "^[a-z]+$" }, title: { type: "string", maxLength: 40 } }, required: ["op"], additionalProperties: false };
/** `ctx`: answers its arguments and `clientContext` (the probe's `ctx`). */
const CTX_ARGS = { type: "object", properties: { ids: IDS, drop: IDS, point: POINT, n: { type: "integer" }, title: { type: "string", maxLength: 40 } }, additionalProperties: false };
/** `look`: echoes its arguments as data (a card's state). */
const LOOK_ARGS = { type: "object", properties: { op: { type: "string", enum: ["echo"] }, out: { type: "string", maxLength: 100000 }, next: { type: "string", enum: ["command"] } }, required: ["op"], additionalProperties: false };
/** `put`: the probe's `command` op making host calls (`calls`, JSON): a state set by a command. */
const PUT_ARGS = { type: "object", properties: { op: { type: "string", enum: ["command"] }, calls: { type: "string", maxLength: 100000 } }, required: ["op", "calls"], additionalProperties: false };
const COMMANDS = [
  { name: "write", title: "cmd.write", args: WRITE_ARGS, writes: true },
  { name: "ctx", title: "cmd.ctx", args: CTX_ARGS, writes: true },
  { name: "look", title: "cmd.look", args: LOOK_ARGS },
  { name: "put", title: "cmd.put", args: PUT_ARGS },
];
const DOC = {
  type: "object",
  properties: { op: { type: "string", enum: ["command"] }, out: { type: "string", maxLength: 100000 }, waitFor: { type: "string", pattern: "^[a-z]+$" }, rows: { type: "array", maxItems: 8, items: { type: "object", properties: { n: { type: "integer" } }, required: ["n"], additionalProperties: false } } },
  required: ["op", "out"],
  additionalProperties: false,
};
const WRITE_CALL = { name: "write", args: { op: { state: "/op" }, out: { state: "/out" }, waitFor: { state: "/waitFor" } } };
/** The pane `takes`: a button, a field bound to its `title`, a drop, a list of rows' buttons, another plugin's button. */
const TREE = [
  { type: "button", label: "btn.apply", command: WRITE_CALL },
  { type: "field", label: "field.title", input: { kind: "string", maxLength: 40 }, bind: { arg: { command: "write", pointer: "/title" } } },
  { type: "drop", label: "drop.here", accept: ["item"], command: { name: "ctx" } },
  { type: "list", items: { state: "/rows" }, item: { type: "button", label: "btn.row", command: { name: "ctx", args: { n: { item: "/n" } } } } },
  { type: "button", label: "btn.other", command: { name: "plugin:@test/other/do" } },
];
const UI = {
  surfaces: {
    panes: [{ id: "takes", title: "pane.title", tree: TREE, state: DOC, dependsOn: ["selection.count"], revealable: true }],
    statusItems: [{ id: "status", label: "status.label", state: DOC, dependsOn: ["selection.count"], command: WRITE_CALL }],
    cards: [{ for: "look", state: LOOK_ARGS, tree: [{ type: "button", label: "btn.card", command: { name: "write", args: { op: { state: "/next" }, out: { state: "/out" } } } }] }],
  },
  menus: [{ command: "ctx", where: "context:item", args: { ids: { context: "selection.ids" } } }],
  tools: [{ id: "pin", title: "tool.title", icon: "pin", on: "preview", gesture: "point", space: "canvas", commit: { command: "ctx" }, cursor: "crosshair", label: "tool.label" }],
  keybindings: [{ chord: "mod+k", command: "ctx" }],
};
const BUTTON = "/surfaces/panes/0/tree/0/command";
const DROP = "/surfaces/panes/0/tree/2/command";
const ROW = "/surfaces/panes/0/tree/3/item/command";

const AGENT_ID = "01S0000000000000000000000S";
const AGENT: Principal = { kind: "agent", id: AGENT_ID, scopes: ["project.read", "project.write", "plugin.read", "jobs.submit", "jobs.read"], projects: "*", branches: "*", human: false };
const PERSON2: Principal = { kind: "device", id: "01D0000000000000000000000D", scopes: ["project.read", "project.write", "jobs.read"], projects: "*", branches: "*", human: true };
/** The connections: 1 `fin` (the rig's own), 2 and 3 the owner's console, 4 an agent session, 5 another person. */
/** A person who reads the project but not others' jobs. */
const READER: Principal = { kind: "device", id: "01D0000000000000000000000E", scopes: ["project.read"], projects: "*", branches: "*", human: true };
const CLIENTS: Record<number, Principal> = { 2: CONSOLE, 3: CONSOLE, 4: AGENT, 5: PERSON2, 6: READER };

const cleanups: Array<() => Promise<void> | void> = [];
afterEach(async () => {
  for (const c of cleanups.splice(0).reverse()) await c();
});

const txOut = (ops: unknown[]): string => JSON.stringify({ kind: "tx", ops });
const opts = (client: number) => ({ client: { id: client }, headers: {} });

interface Rig extends CommandRig {
  readonly ui: UiService;
  readonly parts: RigParts;
  readonly main: string;
  readonly audits: AuditInput[];
  /** The gate's and reveals' clock (ms). */
  now: number;
  offered: boolean;
  rowPatch: Partial<InstalledFull>;
  /** What the next renders of `takes` and `status` answer. */
  setState(doc: object): void;
  /** The pane's render makes `calls` (host calls, in order) first, then answers `doc`. */
  setCalls(calls: ReadonlyArray<object>, doc: object): void;
  /** A clip insert at `at` as the probe's `write` state. */
  doc(at: number, more?: object): { op: string; out: string; rows?: unknown[] };
  /** `plugin.ui.render` of `surface` on `client`, a new context each time unless given. */
  render(client?: number, more?: Record<string, unknown>, surface?: string): Promise<PluginUiRenderResult>;
  act(client: number, actionRef: string, inputs?: Record<string, unknown>): Promise<Exit.Exit<PluginCommandRunResult, FinError>>;
  confirm(client: number, payload: object): Promise<Exit.Exit<PluginCommandRunResult, FinError>>;
  /** "Let this plugin's surfaces edit this project", as the console. */
  allow(on?: boolean): Promise<void>;
  /** A rewind of `main` from `fromRev`, as an import records one. */
  rewind(fromRev: number): Promise<void>;
  /** A caller of the gate directly (a panel instance's writes, Task 17). */
  caller(client: number, p: Principal): Caller;
  /** The `plugin.command` jobs, newest first. */
  jobs(): JobView[];
}

async function rig(): Promise<Rig> {
  const state = { now: 1_000_000, offered: true, rowPatch: {} as Partial<InstalledFull> };
  const audits: AuditInput[] = [];
  let full = "";
  let made: { ui: UiService; parts: RigParts } | undefined;
  const r = await commandRig({
    id: ID,
    cleanups,
    grants: GRANTS,
    clients: CLIENTS,
    sessions: (id) => (id === AGENT_ID ? { id } : undefined),
    setup: [() => tx("t-asset", 0, [addAsset()]), (_rev, ids) => tx("t-base", 1, [insert(0, 5, ids["$a"])])],
    place: (dir) => {
      full = dir;
      cpSync(FIXTURE, dir, { recursive: true });
      const manifest = JSON.parse(readFileSync(join(dir, "finisher-plugin.json"), "utf8")) as Record<string, unknown>;
      writeFileSync(join(dir, "finisher-plugin.json"), JSON.stringify({ ...manifest, messages: "messages", locales: ["en"], permissions: GRANTS, contributes: { commands: COMMANDS } }));
      mkdirSync(join(dir, "messages"), { recursive: true });
      writeFileSync(join(dir, "messages", "en.json"), JSON.stringify({ "cmd.write": "Write", "cmd.ctx": "Context", "cmd.look": "Look", "cmd.put": "Put" }));
      writeFileSync(join(dir, "kinds.json"), JSON.stringify([{ kind: "plugin.command", version: 1 }, { kind: "plugin.ui", version: 1 }]));
    },
    extra: (x) => {
      const mainOf = (projectId: string) => Effect.runSync(Effect.orElseSucceed(x.projects.resolveBranch(projectId, "main"), () => "main"));
      const ui = makeUiService({
        host: x.host,
        engine: x.engine,
        gapMs: 0,
        projects: { known: (id) => x.projects.isOpen(id), resolveBranch: x.projects.resolveBranch, snapshot: x.projects.snapshot },
        installed: (id) => {
          const row = x.tables.installedFull(id);
          return row === undefined ? undefined : { ...row, ...state.rowPatch };
        },
        grantRows: (id) => x.tables.grants(id),
        readUi: async () => UI as never,
        documents: x.host.uiDocuments,
        offer: (projectId, pluginId) => (state.offered ? Effect.void : Effect.fail(finError("PLUGIN_NOT_ENABLED_FOR_PROJECT", `${pluginId} is off in ${projectId}`, { plugin: pluginId, projectId, by: "projectFile" }))),
        reach: () => ({ subtree: (_p, _root, _project, branch) => Effect.succeed(branch) }),
        sessionOf: (p) => (p.id === AGENT_ID ? ({ id: AGENT_ID, projectId: x.projectId, mode: "draft", rootBranch: mainOf(x.projectId), base: { branch: mainOf(x.projectId) } } as unknown as Session) : undefined),
        noticeClock: () => state.now,
        writes: { edits: makeUiEdits(x.control), resolve: (p, name) => x.registry.resolve(p, name), clock: () => state.now },
      });
      x.host.ui = ui.hostCalls;
      made = { ui, parts: x };
      const principalOf = (options: object) => chainOf(options)?.principal;
      const calls = uiHandlers({ guard: (_t, self) => self, service: ui, principalOf, connections: x.connections });
      const writes = actHandlers({ guard: (_t, self) => self, principalOf, service: ui, connections: x.connections, runner: x.runner, audit: { append: (a) => void audits.push(a) }, clock: () => state.now });
      return { ...calls, ...writes } as never;
    },
  });
  const { ui, parts } = made!;
  const main = await Effect.runPromise(r.projects.resolveBranch(r.projectId, "main"));
  let count = 0;
  const live = <K extends keyof typeof state>(k: K) => ({ get: () => state[k], set: (v: (typeof state)[K]) => void (state[k] = v), enumerable: true });
  const self: Rig = Object.defineProperties(
    Object.assign(r, {
      ui,
      parts,
      main,
      audits,
      setState(doc: object) {
        writeFileSync(join(full, "ui.json"), JSON.stringify({ surfaces: { takes: { state: doc }, status: { state: doc } } }));
      },
      setCalls(calls: ReadonlyArray<object>, doc: object) {
        writeFileSync(join(full, "ui.json"), JSON.stringify({ surfaces: { takes: { calls, state: doc }, status: { state: doc } } }));
      },
      doc: (at: number, more: object = {}) => ({ op: "command", out: txOut([insert(at, 1, r.ids["$a"])]), ...more }),
      async render(client = 2, more: Record<string, unknown> = {}, surface = "takes") {
        return value(await r.call<PluginUiRenderResult>("plugin.ui.render", { projectId: r.projectId, plugin: ID, surface, context: { "selection.count": ++count }, ...more }, client));
      },
      act: (client: number, actionRef: string, inputs?: Record<string, unknown>) => r.call<PluginCommandRunResult>("plugin.ui.act", { actionRef, ...(inputs === undefined ? {} : { inputs }) }, client),
      confirm: (client: number, payload: object) => r.call<PluginCommandRunResult>("plugin.ui.confirm", payload, client),
      async allow(on = true) {
        value(await r.call("plugin.ui.edit.set", { projectId: r.projectId, plugin: ID, allow: on }, 2));
      },
      rewind: (fromRev: number) => Effect.runPromise(r.projects.on<number>(r.projectId, async (e) => String(e.recordRewindForTest(main, fromRev)))).then(() => undefined),
      caller: (client: number, p: Principal): Caller => ({ conn: `socket:${client}`, principal: p, run: (req, pinned) => parts.runner(opts(client))!.run(p, req, { agent: false }, { pinned }) }),
      jobs: () => r.engine.list({ limit: 100 }).jobs.filter((j) => j.kind === "plugin.command"),
    }),
    { now: live("now"), offered: live("offered"), rowPatch: live("rowPatch") },
  ) as Rig;
  self.setState(self.doc(5, { rows: [{ n: 1 }, { n: 2 }] }));
  return self;
}

/** The action of `out` at `pointer` (and list `items`). */
const at = (out: { readonly actions?: ReadonlyArray<UiActionRef> }, pointer: string, items: number[] = []): UiActionRef => {
  const a = (out.actions ?? []).find((x) => x.pointer === pointer && JSON.stringify(x.items ?? []) === JSON.stringify(items));
  if (a === undefined) throw new Error(`no action at ${pointer} ${JSON.stringify(items)} in ${JSON.stringify(out.actions)}`);
  return a;
};
const tokenOf = (e: FinError | undefined): string => {
  expect(e?.code).toBe("UI_CONFIRMATION_REQUIRED");
  return (e!.details as { token: string }).token;
};
const challenged = async (r: Rig, client: number, ref: string, inputs?: Record<string, unknown>) => tokenOf(errorOf(await r.act(client, ref, inputs)));
/** How many render jobs ran. */
const uiJobs = (r: Rig): number => r.engine.list({ limit: 100 }).jobs.filter((j) => j.kind === "plugin.ui").length;

describe("surface writes are host-confirmed", () => {
  test("surface_write_needs_confirmation", async () => {
    const r = await rig();
    const head = await r.head();
    const out = await r.render();
    const e = errorOf(await r.act(2, at(out, BUTTON).actionRef));
    expect(e).toMatchObject({ code: "UI_CONFIRMATION_REQUIRED", details: { plugin: ID, command: "write", title: "cmd.write", args: { op: "command", out: r.doc(5).out }, origin: "person", via: "pane:takes" } });
    expect((e!.details as { token: string }).token).toMatch(/^[0-9a-f]{32}$/);
    // Nothing ran: no job, no commit.
    expect(r.jobs()).toHaveLength(0);
    expect(await r.head()).toBe(head);
  });

  test("confirmation_shows_command_title_not_button_label", async () => {
    const r = await rig();
    const e = errorOf(await r.act(2, at(await r.render(), BUTTON).actionRef));
    expect((e!.details as { title: string }).title).toBe("cmd.write");
    expect(JSON.stringify(e!.details)).not.toContain("btn.apply");
  });

  test("confirmed_run_with_token_commits", async () => {
    const r = await rig();
    const head = await r.head();
    const a = at(await r.render(), BUTTON);
    const token = await challenged(r, 2, a.actionRef);
    const done = value(await r.confirm(2, { actionRef: a.actionRef, token }));
    expect(done).toMatchObject({ outcome: "accepted", rev: head + 1 });
    const got = (await Effect.runPromise(r.projects.txGet(r.projectId, done.txId!))) as CommittedTx;
    // `via` is the record's plugin and command; judged at the render's revision.
    expect(got.tx.via).toEqual({ plugin: `${ID}@1.0.0`, command: "write" });
    expect(r.commits.at(-1)!.payload.tx).toMatchObject({ txId: done.txId, seenRev: head });
  });

  test("act_again_challenged_again", async () => {
    const r = await rig();
    const a = at(await r.render(), BUTTON);
    const first = await challenged(r, 2, a.actionRef);
    const second = await challenged(r, 2, a.actionRef);
    expect(second).not.toBe(first);
    expect(r.jobs()).toHaveLength(0);
  });

  test("confirmed_retry_commits_once", async () => {
    const r = await rig();
    const head = await r.head();
    const a = at(await r.render(), BUTTON);
    const token = await challenged(r, 2, a.actionRef);
    const one = value(await r.confirm(2, { actionRef: a.actionRef, token }));
    const two = value(await r.confirm(2, { actionRef: a.actionRef, token }));
    expect(two.txId).toBe(one.txId);
    expect(await r.head()).toBe(head + 1);
    expect(r.jobs()).toHaveLength(1);
  });

  test("concurrent_identical_retries_join_first_run", async () => {
    const r = await rig();
    // The run is held in the plugin until `go`.
    r.setState(r.doc(5, { waitFor: "go" }));
    const head = await r.head();
    const a = at(await r.render(), BUTTON);
    const token = await challenged(r, 2, a.actionRef);
    const first = r.confirm(2, { actionRef: a.actionRef, token });
    const job = await until(() => r.jobs().find((j) => j.state === "running"));
    // The 2nd and 3rd confirm while it runs: each joins it as it is asked (the gate reserves
    // synchronously), and no run of their own starts.
    const caller = r.caller(2, CONSOLE);
    const rest = [1, 2].map(() => Effect.runPromiseExit(r.ui.gate!.confirm(caller, { actionRef: a.actionRef, token })));
    expect(r.jobs().map((j) => [j.id, j.state])).toEqual([[job.id, "running"]]);
    writeFileSync(join(keyTmpDir(r.serverData, r.host.warmKeyOf(job)), "go"), "");
    const all = [await first, ...(await Promise.all(rest))];
    const ids = all.map((e) => value(e).txId);
    expect(new Set(ids).size).toBe(1);
    expect(ids[0]).toBeDefined();
    expect(await r.head()).toBe(head + 1);
    expect(r.jobs()).toHaveLength(1);
    expect(r.commits).toHaveLength(1);
  });

  test("token_bound_to_ref_instance_connection", async () => {
    const r = await rig();
    const a1 = at(await r.render(), BUTTON);
    const a2 = at(await r.render(), BUTTON);
    const token = await challenged(r, 2, a1.actionRef);
    for (const [client, payload] of [
      [2, { actionRef: a2.actionRef, token }],
      [2, { instance: "i-1", token }],
      [3, { actionRef: a1.actionRef, token }],
    ] as const) {
      expect(errorOf(await r.confirm(client, payload))).toMatchObject({ code: "UI_CONFIRMATION_INVALID", details: { reason: "mismatch" } });
    }
    expect(r.jobs()).toHaveLength(0);
    // A refused confirm spends nothing: the right one still runs.
    expect(value(await r.confirm(2, { actionRef: a1.actionRef, token }))).toMatchObject({ outcome: "accepted" });
  });

  test("token_from_other_connection_refused", async () => {
    const r = await rig();
    const a = at(await r.render(), BUTTON);
    const token = await challenged(r, 2, a.actionRef);
    // The same person on another connection, and another person.
    for (const client of [3, 5]) expect(errorOf(await r.confirm(client, { actionRef: a.actionRef, token }))).toMatchObject({ code: "UI_CONFIRMATION_INVALID", details: { reason: "mismatch" } });
    expect(errorOf(await r.confirm(2, { actionRef: a.actionRef, token: "f".repeat(32) }))).toMatchObject({ code: "UI_CONFIRMATION_INVALID", details: { reason: "unknown" } });
    expect(r.jobs()).toHaveLength(0);
  });

  test("token_expires (the injected clock, at the boundary)", async () => {
    const r = await rig();
    const a = at(await r.render(), BUTTON);
    const t0 = r.now;
    const token = await challenged(r, 2, a.actionRef);
    r.now = t0 + CONFIRM_TOKEN_TTL_MS;
    expect(errorOf(await r.confirm(2, { actionRef: a.actionRef, token }))).toMatchObject({ code: "UI_CONFIRMATION_INVALID", details: { reason: "expired" } });
    expect(r.jobs()).toHaveLength(0);
    // One millisecond before its end, a token runs.
    const fresh = await challenged(r, 2, a.actionRef);
    r.now += CONFIRM_TOKEN_TTL_MS - 1;
    expect(value(await r.confirm(2, { actionRef: a.actionRef, token: fresh }))).toMatchObject({ outcome: "accepted" });
    // An expired token is forgotten once it has answered `expired` long enough (the map is pruned).
    r.now = t0 + CONFIRM_TOKEN_TTL_MS + EXPIRED_KEPT_MS;
    await challenged(r, 2, at(await r.render(), BUTTON).actionRef);
    expect(errorOf(await r.confirm(2, { actionRef: a.actionRef, token }))).toMatchObject({ code: "UI_CONFIRMATION_INVALID", details: { reason: "unknown" } });
  });

  test("tokens: one open per reference whatever its inputs, and dropped with the connection (the bound: plugin-ui-mint)", async () => {
    const r = await rig();
    const out = await r.render();
    const [a, row] = [at(out, BUTTON), at(out, ROW, [0])];
    const first = await challenged(r, 2, a.actionRef, { "/title": "first" });
    const second = await challenged(r, 2, a.actionRef, { "/title": "second" });
    await challenged(r, 2, row.actionRef);
    expect(r.ui.gate!.sizes()).toEqual({ tokens: 2, connections: 1 });
    expect(errorOf(await r.confirm(2, { actionRef: a.actionRef, token: first }))).toMatchObject({ code: "UI_CONFIRMATION_INVALID", details: { reason: "unknown" } });
    expect(value(await r.confirm(2, { actionRef: a.actionRef, token: second }))).toMatchObject({ outcome: "accepted" });
    expect(r.jobs()[0]!.params).toMatchObject({ args: { title: "second" } });
    r.connections.close(2);
    expect(r.ui.gate!.sizes()).toEqual({ tokens: 0, connections: 0 });
  });
});

describe("the surfaces-edit record", () => {
  test("edit_record_lifts_for_panes", async () => {
    const r = await rig();
    const head = await r.head();
    await r.allow();
    expect(value(await r.act(2, at(await r.render(), BUTTON).actionRef))).toMatchObject({ outcome: "accepted", rev: head + 1 });
    // A status item's command too; cleared, confirmed again.
    r.setState(r.doc(7));
    expect(value(await r.act(2, at(await r.render(2, {}, "status"), "/surfaces/statusItems/0/command").actionRef))).toMatchObject({ outcome: "accepted" });
    await r.allow(false);
    await challenged(r, 2, at(await r.render(), BUTTON).actionRef);
  });

  test("edit_set_human_only_and_audited", async () => {
    const r = await rig();
    // `fin` and an agent are refused by the chain (people only).
    for (const client of [1, 4]) expect(errorOf(await r.call("plugin.ui.edit.set", { projectId: r.projectId, plugin: ID, allow: true }, client))).toMatchObject({ code: "SCOPE_DENIED" });
    expect(r.audits).toHaveLength(0);
    const set = value(await r.call<PluginUiEditList>("plugin.ui.edit.set", { projectId: r.projectId, plugin: ID, allow: true }, 2));
    expect(set.records).toEqual([{ plugin: ID, setBy: "console:console", setAt: r.now }]);
    expect(r.audits).toEqual([{ kind: "plugin.uiEdit", principal: { kind: "console", id: "console" }, outcome: "ok", details: { rpc: "plugin.ui.edit.set", pluginId: ID, projectId: r.projectId, allow: true } }]);
    expect(value(await r.call<PluginUiEditList>("plugin.ui.edit.list", { projectId: r.projectId }, 5)).records).toHaveLength(1);
    // Another person clears it (audited as theirs).
    value(await r.call("plugin.ui.edit.set", { projectId: r.projectId, plugin: ID, allow: false }, 5));
    expect(r.audits.at(-1)).toMatchObject({ principal: { kind: "device" }, details: { allow: false } });
    expect(value(await r.call<PluginUiEditList>("plugin.ui.edit.list", { projectId: r.projectId }, 2)).records).toEqual([]);
    expect(errorOf(await r.call("plugin.ui.edit.set", { projectId: r.projectId, plugin: "@test/none", allow: true }, 2))).toMatchObject({ code: "PLUGIN_NOT_FOUND" });
  });

  test("edit_record_cleared_on_uninstall", async () => {
    const r = await rig();
    await r.allow();
    expect(r.ui.edits!.allowed(ID, r.projectId)).toBe(true);
    r.tables.deletePlugin(ID);
    expect(r.ui.edits!.allowed(ID, r.projectId)).toBe(false);
    expect(r.ui.edits!.list(r.projectId)).toEqual([]);
  });
});

describe("provenance comes from the server's record", () => {
  /** An agent's reveal of `takes` (with `args`), opened by the console on connection 2: its render. */
  const revealed = async (r: Rig, by: Principal, args: Record<string, string> = {}) => {
    const got: PluginUiStreamItem[] = [];
    const off = r.ui.hub.add({ conn: "socket:2", projectId: r.projectId, branch: r.main, who: { kind: "console", id: "console" }, principal: () => CONSOLE, push: (i) => void got.push(i) });
    cleanups.push(() => off?.());
    // Past the plugin's reveal budget's gap: each reveal here is a new one.
    r.now += 60_000;
    await Effect.runPromise(r.ui.notices.reveal({ principal: by }, { projectId: r.projectId, branch: "main", plugin: ID, surface: "takes", args, method: "plugin.ui.reveal" }));
    const item = got.find((i) => i.kind === "reveal") as { reveal: string } | undefined;
    expect(item).toBeDefined();
    return r.render(2, { reveal: item!.reveal });
  };

  test("reveal_supplied_args_always_confirmed", async () => {
    const r = await rig();
    await r.allow();
    // An agent's reveal, and a person's reveal whose ids the plugin's code supplied: agent origin.
    for (const [by, args] of [
      [AGENT, {}],
      [CONSOLE, { clip: r.ids["$c"]! }],
    ] as const) {
      const e = errorOf(await r.act(2, at(await revealed(r, by, args), BUTTON).actionRef));
      expect(e).toMatchObject({ code: "UI_CONFIRMATION_REQUIRED", details: { origin: "agent" } });
    }
    // The person's own reveal without ids is the person's open: the record lifts it.
    expect(value(await r.act(2, at(await revealed(r, CONSOLE), BUTTON).actionRef))).toMatchObject({ outcome: "accepted" });
  });

  test("revealed_instance_confirms_every_write_despite_edit_record", async () => {
    const r = await rig();
    await r.allow();
    const snap = await Effect.runPromise(r.projects.snapshot(r.projectId, "main"));
    const row = r.tables.installedFull(ID)!;
    // A panel instance an agent's reveal opened (Task 17 mints these when it opens one).
    r.ui.refs.mint(
      { conn: "socket:2", principal: { kind: "console", id: "console" }, origin: { kind: "agent", via: "reveal" }, plugin: { id: ID, version: row.version, treeHash: row.treeHash, grants: r.ui.grantsDigestOf(ID) }, site: { kind: "instance", instance: "i-1" }, projectId: r.projectId, branch: r.main, rev: snap.rev, generation: snap.generation },
      [{ pointer: "/surfaces/panels/0", items: [], command: "write", args: { op: "command", out: r.doc(5).out }, inputs: [{ name: "/title", pointer: "/title", ids: false }] }],
    );
    const c = r.caller(2, CONSOLE);
    for (let i = 0; i < 3; i++) {
      const e = errorOf(await Effect.runPromiseExit(r.ui.gate!.actInstance(c, "i-1", { command: "write" }, i === 0 ? {} : { "/title": `t${i}` })));
      expect(e).toMatchObject({ code: "UI_CONFIRMATION_REQUIRED", details: { origin: "agent", via: "panel:write", ...(i === 0 ? {} : { args: { title: `t${i}` } }) } });
    }
    expect(r.jobs()).toHaveLength(0);
  });

  test("panel_ref_for_other_command_refused", async () => {
    const r = await rig();
    const snap = await Effect.runPromise(r.projects.snapshot(r.projectId, "main"));
    const row = r.tables.installedFull(ID)!;
    r.ui.refs.mint(
      { conn: "socket:2", principal: { kind: "console", id: "console" }, origin: { kind: "person" }, plugin: { id: ID, version: row.version, treeHash: row.treeHash, grants: r.ui.grantsDigestOf(ID) }, site: { kind: "instance", instance: "i-1" }, projectId: r.projectId, branch: r.main, rev: snap.rev, generation: snap.generation },
      [{ pointer: "/surfaces/panels/0", items: [], command: "write", args: { op: "command", out: r.doc(5).out }, inputs: [] }],
    );
    const c = r.caller(2, CONSOLE);
    const run = (want: { command: string } | { target: string }, instance = "i-1", caller = c) => Effect.runPromiseExit(r.ui.gate!.actInstance(caller, instance, want));
    expect(errorOf(await run({ command: "ctx" }))).toMatchObject({ code: "UI_ACTION_REF_INVALID", details: { reason: "mismatch", field: "command" } });
    expect(errorOf(await run({ target: "@test/probe:slot/x" }))).toMatchObject({ code: "UI_ACTION_REF_INVALID", details: { reason: "mismatch", field: "target" } });
    // Another connection holds no reference for that instance.
    expect(errorOf(await run({ command: "write" }, "i-1", r.caller(3, CONSOLE)))).toMatchObject({ code: "UI_ACTION_REF_INVALID", details: { reason: "mismatch", field: "command" } });
    expect(errorOf(await run({ command: "write" }))).toMatchObject({ code: "UI_CONFIRMATION_REQUIRED" });
    expect(r.jobs()).toHaveLength(0);
  });

  /** `look` run by `client` (its result `next`/`out` a write), then its card on connection 2. */
  const card = async (r: Rig, client: number): Promise<PluginUiCard> => {
    value(await r.call("plugin.command.run", { projectId: r.projectId, name: `plugin:${ID}/look`, args: { op: "echo", next: "command", out: r.doc(9).out } }, client));
    const job = r.jobs().find((j) => (j.params as { command?: string }).command === "look" && j.owner.id === CLIENTS[client]!.id)!;
    return value(await r.call<PluginUiCard>("plugin.ui.card", { projectId: r.projectId, job: job.id }, 2));
  };
  const CARD_BUTTON = "/surfaces/cards/0/tree/0/command";

  test("card_on_agent_result_always_confirmed", async () => {
    const r = await rig();
    await r.allow();
    const fromAgent = await card(r, 4);
    expect(fromAgent).toMatchObject({ plugin: ID, command: "look" });
    expect(JSON.parse(fromAgent.documentJson)).toMatchObject({ op: "echo", next: "command" });
    expect(errorOf(await r.act(2, at(fromAgent, CARD_BUTTON).actionRef))).toMatchObject({ code: "UI_CONFIRMATION_REQUIRED", details: { origin: "agent", args: { op: "command", out: r.doc(9).out } } });
    // The same card on the person's own result follows the record.
    const own = await card(r, 2);
    expect(value(await r.act(2, at(own, CARD_BUTTON).actionRef))).toMatchObject({ outcome: "accepted" });
  });

  test("person_and_agent_card_refs_confirm_per_record", async () => {
    const r = await rig();
    await r.allow();
    const agents = at(await card(r, 4), CARD_BUTTON);
    const persons = at(await card(r, 2), CARD_BUTTON);
    expect(agents.command).toBe(persons.command);
    expect(value(await r.act(2, persons.actionRef))).toMatchObject({ outcome: "accepted" });
    expect(errorOf(await r.act(2, agents.actionRef))).toMatchObject({ code: "UI_CONFIRMATION_REQUIRED", details: { origin: "agent" } });
  });

  test("card_of_another_persons_job_without_jobs_read_not_found", async () => {
    const r = await rig();
    value(await r.call("plugin.command.run", { projectId: r.projectId, name: `plugin:${ID}/look`, args: { op: "echo", next: "command", out: r.doc(9).out } }, 2));
    const job = r.jobs()[0]!;
    expect(errorOf(await r.call("plugin.ui.card", { projectId: r.projectId, job: job.id }, 6))).toMatchObject({ code: "NOT_FOUND", details: { kind: "card", id: job.id } });
    expect(errorOf(await r.call("plugin.ui.card", { projectId: r.projectId, job: "01J0000000000000000000000Z" }, 6))).toMatchObject({ code: "NOT_FOUND" });
    // Another person who reads jobs sees it.
    expect(value(await r.call<PluginUiCard>("plugin.ui.card", { projectId: r.projectId, job: job.id }, 5))).toMatchObject({ plugin: ID, command: "look" });
  });

  test("provenance_from_server_record_only", async () => {
    const r = await rig();
    await r.allow();
    const agents = at(await card(r, 4), CARD_BUTTON);
    // Nothing a request could add to claim another origin passes the schema.
    for (const extra of [{ via: "person" }, { instance: "i-1" }, { card: "j" }, { origin: "person" }]) {
      expect(Exit.isFailure(Schema.decodeUnknownExit(PluginUiActPayload)({ actionRef: agents.actionRef, ...extra }))).toBe(true);
    }
    // The gate reads the record: still an agent's.
    expect(errorOf(await r.act(2, agents.actionRef))).toMatchObject({ code: "UI_CONFIRMATION_REQUIRED", details: { origin: "agent", via: expect.stringMatching(/^card:/) } });
  });

  test("request_args_project_branch_ignored", async () => {
    const r = await rig();
    const a = at(await r.render(), BUTTON);
    for (const extra of [{ args: { op: "command", out: txOut([]) } }, { projectId: "other" }, { branch: "elsewhere" }, { name: `plugin:${ID}/ctx` }]) {
      expect(Exit.isFailure(Schema.decodeUnknownExit(PluginUiActPayload)({ actionRef: a.actionRef, ...extra }))).toBe(true);
    }
    for (const bad of [{ actionRef: "a", token: "t", via: "x" }, { actionRef: "a", instance: "i", token: "t" }, { token: "t" }]) expect(Exit.isFailure(Schema.decodeUnknownExit(PluginUiConfirmPayload)(bad))).toBe(true);
    // The run uses the record's: its bound arguments, project and branch.
    const token = await challenged(r, 2, a.actionRef);
    const done = value(await r.confirm(2, { actionRef: a.actionRef, token }));
    const job = r.jobs()[0]!;
    expect(job.params).toMatchObject({ command: "write", args: { op: "command", out: r.doc(5).out }, project: r.projectId, branch: r.main });
    expect(done.outcome).toBe("accepted");
  });
});

describe("the action reference check runs first", () => {
  test("action_ref_for_other_connection_refused", async () => {
    const r = await rig();
    const a = at(await r.render(2), BUTTON);
    for (const client of [3, 5]) expect(errorOf(await r.act(client, a.actionRef))).toMatchObject({ code: "UI_ACTION_REF_INVALID", details: { reason: "mismatch", field: "connection" } });
    expect(errorOf(await r.act(2, "0".repeat(32)))).toMatchObject({ code: "UI_ACTION_REF_INVALID", details: { reason: "unknown" } });
    // `fin` and an agent cannot act at all.
    for (const client of [1, 4]) expect(errorOf(await r.act(client, a.actionRef))).toMatchObject({ code: "SCOPE_DENIED" });
    expect(r.jobs()).toHaveLength(0);
  });

  test("action_ref_ended_refused (withdrawn, disabled, updated, regranted, connection closed)", async () => {
    const r = await rig();
    await r.allow();
    const ended = async (prepare: () => void | Promise<void>, undo: () => void) => {
      const a = at(await r.render(), BUTTON);
      await prepare();
      expect(errorOf(await r.act(2, a.actionRef))).toMatchObject({ code: "UI_ACTION_REF_INVALID", details: { reason: "ended" } });
      undo();
      // Ended for good, whatever comes back.
      expect(errorOf(await r.act(2, a.actionRef))).toMatchObject({ details: { reason: "ended" } });
    };
    await ended(() => void (r.offered = false), () => void (r.offered = true));
    await ended(() => void (r.rowPatch = { enabled: false }), () => void (r.rowPatch = {}));
    await ended(() => void (r.rowPatch = { version: "1.0.1" }), () => void (r.rowPatch = {}));
    await ended(() => void (r.rowPatch = { treeHash: "u" }), () => void (r.rowPatch = {}));
    await ended(
      () => r.tables.setGrants(ID, "1.0.0", [JSON.stringify({ perm: "project:read" })], "console:console", 1),
      () => r.tables.setGrants(ID, "1.0.0", GRANTS.map((g) => JSON.stringify(g)), "console:console", 2),
    );
    const a = at(await r.render(), BUTTON);
    r.connections.close(2);
    expect(r.ui.refs.get(a.actionRef)).toEqual({ ended: { conn: "socket:2" } });
    expect(r.jobs()).toHaveLength(0);
  });

  test("retained_refs_run_their_own_render", async () => {
    const r = await rig();
    await r.allow();
    const refs: Array<{ a: UiActionRef; rev: number; at: number }> = [];
    for (let i = 0; i < ACTION_RENDERS_KEPT; i++) {
      // Each render binds its own arguments at its own revision.
      r.setState(r.doc(10 + i * 2));
      refs.push({ a: at(await r.render(), BUTTON), rev: await r.head(), at: 10 + i * 2 });
      // Another author's commit the write does not read (a ripple insert reads the track after
      // its position, so a clip there would be the store's MOVED_SINCE_SEEN): an asset.
      await r.commit(tx(`t-between-${i}`, await r.head(), [addAsset("$b", `media/b${i}.mov`)]));
    }
    for (const { a, rev, at: x } of refs) {
      const done = value(await r.act(2, a.actionRef));
      expect(done.outcome).toBe("accepted");
      const sent = r.commits.find((c) => c.payload.tx["txId"] === done.txId)!.payload.tx;
      expect(sent["seenRev"]).toBe(rev);
      expect((sent["ops"] as Array<{ at: string }>)[0]!.at).toBe(String(x));
    }
  });

  test("fifth_oldest_and_withdrawn_refs_refused", async () => {
    const r = await rig();
    await r.allow();
    const first = at(await r.render(), BUTTON);
    const kept: UiActionRef[] = [];
    for (let i = 0; i < ACTION_RENDERS_KEPT; i++) kept.push(at(await r.render(), BUTTON));
    expect(errorOf(await r.act(2, first.actionRef))).toMatchObject({ code: "UI_ACTION_REF_INVALID", details: { reason: "ended" } });
    // Another connection's renders keep their own four.
    const other = at(await r.render(3), BUTTON);
    expect(value(await r.act(2, kept[0]!.actionRef))).toMatchObject({ outcome: "accepted" });
    // Withdrawn from this project: every one of them ends.
    r.offered = false;
    for (const a of [...kept.slice(1), other]) expect(errorOf(await r.act(a === other ? 3 : 2, a.actionRef))).toMatchObject({ details: { reason: "ended" } });
    // Memory: the store holds at most its renders' references, and forgets a closed connection's.
    r.connections.close(2);
    r.connections.close(3);
    expect(r.ui.refs.sizes()).toMatchObject({ live: 0, groups: 0, connections: 0 });
  });

  test("rewind_ends_refs_before_store", async () => {
    const r = await rig();
    await r.allow(false);
    const before = at(await r.render(), BUTTON);
    const challengedRef = at(await r.render(), BUTTON);
    const token = await challenged(r, 2, challengedRef.actionRef);
    const head = await r.head();
    await r.rewind(head);
    const commits = r.commits.length;
    expect(errorOf(await r.act(2, before.actionRef))).toMatchObject({ code: "UI_ACTION_REF_INVALID", details: { reason: "ended" } });
    expect(errorOf(await r.confirm(2, { actionRef: challengedRef.actionRef, token }))).toMatchObject({ code: "UI_ACTION_REF_INVALID", details: { reason: "ended" } });
    // Nothing reached the store.
    expect(r.commits.length).toBe(commits);
    expect(r.jobs()).toHaveLength(0);
    // A render after the rewind mints references that run.
    const fresh = at(await r.render(), BUTTON);
    const t2 = await challenged(r, 2, fresh.actionRef);
    expect(value(await r.confirm(2, { actionRef: fresh.actionRef, token: t2 }))).toMatchObject({ outcome: "accepted" });
  });

  test("store_rewound_on_surface_write_answered_ended", async () => {
    const r = await rig();
    await r.allow();
    // The button's write waits in the plugin for `go`; a rewind lands between the check and the commit.
    r.setState(r.doc(5, { waitFor: "go" }));
    const a = at(await r.render(), BUTTON);
    const head = await r.head();
    const g0 = (await Effect.runPromise(r.projects.snapshot(r.projectId, "main"))).generation;
    const running = r.act(2, a.actionRef);
    const job = await until(() => r.jobs().find((j) => j.state === "running"));
    await r.rewind(head);
    writeFileSync(join(keyTmpDir(r.serverData, r.host.warmKeyOf(job)), "go"), "");
    expect(errorOf(await running)).toMatchObject({ code: "UI_ACTION_REF_INVALID", details: { reason: "ended" } });
    expect(r.ui.refs.get(a.actionRef)).toEqual({ ended: { conn: "socket:2" } });
    expect(await r.head()).toBe(head);
    // An ordinary run read before the rewind is the store's HISTORY_REWOUND, as before.
    const ordinary = r.call("plugin.command.run", { projectId: r.projectId, name: `plugin:${ID}/write`, args: r.doc(5), seenRev: head, seenGeneration: g0 }, 2);
    expect(errorOf(await ordinary)).toMatchObject({ code: "HISTORY_REWOUND" });
  });

  test("stale_seen_rev_refused_with_conflict", async () => {
    const r = await rig();
    const read = await r.head();
    const a = at(await r.render(), BUTTON);
    const token = await challenged(r, 2, a.actionRef);
    // Another author puts a clip where the write will, after the render.
    await r.commit(tx("t-other", read, [insert(5, 2, r.ids["$a"])]));
    const out = value(await r.confirm(2, { actionRef: a.actionRef, token }));
    expect(out).toMatchObject({ outcome: "conflict", rev: read + 1, details: { seen: { seenRev: read, head: read + 1 } } });
    expect(await r.head()).toBe(read + 1);
  });

  test("same context: an overlapping commit by another conflicts, then a render again runs (its kept state is older than the head)", async () => {
    const r = await rig();
    await r.allow();
    const same = { context: { "selection.count": 1000 } };
    const read = await r.head();
    at(await r.render(2, same), BUTTON);
    // Unchanged branch: the kept state answers, with no job.
    const jobs = uiJobs(r);
    const before = at(await r.render(2, same), BUTTON);
    expect(uiJobs(r)).toBe(jobs);
    await r.commit(tx("t-other", read, [insert(5, 2, r.ids["$a"])]));
    expect(value(await r.act(2, before.actionRef))).toMatchObject({ outcome: "conflict", details: { seen: { seenRev: read, head: read + 1 } } });
    const again = at(await r.render(2, same), BUTTON);
    expect(uiJobs(r)).toBe(jobs + 1);
    expect(value(await r.act(2, again.actionRef))).toMatchObject({ outcome: "accepted" });
    expect(await r.head()).toBe(read + 2);
  });

  test("same context: a render that sets its own state before it reads: the state is made at the ask's head, and answers the next ask with no job", async () => {
    const r = await rig();
    await r.allow();
    const same = { context: { "selection.count": 1002 } };
    const put = r.doc(5, { rows: [{ n: 7 }] });
    r.setCalls([{ method: "ui.state.set", params: { surface: "takes", documentJson: JSON.stringify(put) } }], r.doc(5));
    const read = await r.head();
    // The render's own answer; the state it put, newer than its ask, is the one kept.
    expect(JSON.parse((await r.render(2, same)).documentJson!)).toEqual(r.doc(5));
    const jobs = uiJobs(r);
    const again = await r.render(2, same);
    expect(JSON.parse(again.documentJson!)).toEqual(put);
    expect(uiJobs(r)).toBe(jobs);
    expect(value(await r.act(2, at(again, ROW, [0]).actionRef))).toMatchObject({ outcome: "data", data: { args: { n: 7 } } });
    expect(value(await r.act(2, at(again, BUTTON).actionRef))).toMatchObject({ outcome: "accepted" });
    expect(await r.head()).toBe(read + 1);
  });

  test("same context: after a rewind the references end, and a render again runs", async () => {
    const r = await rig();
    await r.allow();
    const same = { context: { "selection.count": 1001 } };
    const before = at(await r.render(2, same), BUTTON);
    const head = await r.head();
    await r.rewind(head);
    expect(errorOf(await r.act(2, before.actionRef))).toMatchObject({ code: "UI_ACTION_REF_INVALID", details: { reason: "ended" } });
    const again = at(await r.render(2, same), BUTTON);
    expect(value(await r.act(2, again.actionRef))).toMatchObject({ outcome: "accepted" });
  });

  test("a state a command set answers at the command's revision; once the branch moved, a render again", async () => {
    const r = await rig();
    await r.allow();
    const same = { context: { "selection.count": 2000 } };
    at(await r.render(2, same), BUTTON);
    const put = r.doc(5, { rows: [{ n: 7 }] });
    const set = { method: "ui.state.set", params: { surface: "takes", documentJson: JSON.stringify(put) } };
    expect(value(await r.call("plugin.command.run", { projectId: r.projectId, name: `plugin:${ID}/put`, args: { op: "command", calls: JSON.stringify([set]) } }, 2))).toMatchObject({ outcome: "data", data: [{ status: null }] });
    const read = await r.head();
    const jobs = uiJobs(r);
    const out = await r.render(2, same);
    expect(JSON.parse(out.documentJson!)).toEqual(put);
    expect(uiJobs(r)).toBe(jobs);
    await r.commit(tx("t-other", read, [insert(5, 2, r.ids["$a"])]));
    expect(value(await r.act(2, at(out, ROW, [0]).actionRef))).toMatchObject({ outcome: "data", data: { args: { n: 7 } } });
    expect(value(await r.act(2, at(out, BUTTON).actionRef))).toMatchObject({ outcome: "conflict", details: { seen: { seenRev: read, head: read + 1 } } });
    // Older than the head now: rendered again (the plugin's own state, not the one it set).
    const again = await r.render(2, same);
    expect(JSON.parse(again.documentJson!)).toEqual(r.doc(5, { rows: [{ n: 1 }, { n: 2 }] }));
    expect(value(await r.act(2, at(again, BUTTON).actionRef))).toMatchObject({ outcome: "accepted" });
  });

  test("a card's references are its run's revision's", async () => {
    const r = await rig();
    await r.allow();
    const read = await r.head();
    value(await r.call("plugin.command.run", { projectId: r.projectId, name: `plugin:${ID}/look`, args: { op: "echo", next: "command", out: r.doc(5).out } }, 2));
    await r.commit(tx("t-other", read, [insert(5, 2, r.ids["$a"])]));
    const job = r.jobs().find((j) => (j.params as { command?: string }).command === "look")!;
    const card = value(await r.call<PluginUiCard>("plugin.ui.card", { projectId: r.projectId, job: job.id }, 2));
    expect(value(await r.act(2, at(card, "/surfaces/cards/0/tree/0/command").actionRef))).toMatchObject({ outcome: "conflict", details: { seen: { seenRev: read, head: read + 1 } } });
    // The run recorded its generation: after a rewind, however far the branch grows again, its card has no references.
    await r.rewind(await r.head());
    await r.commit(tx("t-regrow", await r.head(), [addAsset("$z", "media/z.mov")]));
    const after = value(await r.call<PluginUiCard>("plugin.ui.card", { projectId: r.projectId, job: job.id }, 2));
    expect(after.actions).toEqual([]);
    expect(JSON.parse(after.documentJson)).toMatchObject({ op: "echo", next: "command" });
  });

  test("an input's ids are looked up in the snapshot as fin-core lists them", async () => {
    const r = await rig();
    const snap = await Effect.runPromise(r.projects.snapshot(r.projectId, "main"));
    const ids = [...Object.values(r.ids), "gone", r.main, "a1_nope"];
    expect(missingIds(snap.project, ids)).toEqual(pluginUiMissingIds(JSON.stringify(snap.project), ids));
    expect(missingIds(snap.project, ids)).toContain("gone");
  });
});

describe("inputs, every edge's references, clientContext", () => {
  test("gesture_input_outside_schema_refused", async () => {
    const r = await rig();
    await r.allow();
    const out = await r.render();
    const button = at(out, BUTTON);
    expect(button.inputs).toEqual(["/title"]);
    const refused = async (ref: string, inputs: Record<string, unknown>, name: string) =>
      expect(errorOf(await r.act(2, ref, inputs))).toMatchObject({ code: "UI_INPUT_INVALID", details: { name } });
    await refused(button.actionRef, { "/out": txOut([]) }, "/out");
    await refused(button.actionRef, { "/title": "x".repeat(41) }, "/title");
    await refused(button.actionRef, { "/title": 3 }, "/title");
    // A tool drawn as a point takes no `rect`.
    const tool = at(value(await r.call<PluginUiActions>("plugin.ui.actions", { projectId: r.projectId, plugin: ID }, 2)), "/tools/0/commit");
    expect(tool.inputs).toEqual(["point"]);
    await refused(tool.actionRef, { rect: { x: 0, y: 0, w: 1, h: 1 } }, "rect");
    await refused(tool.actionRef, { point: { x: "a", y: 0 } }, "point");
    // A drop's ids resolve on the record's branch.
    await refused(at(out, DROP).actionRef, { drop: ["01NOPE000000000000000000000"] }, "drop");
    expect(r.jobs()).toHaveLength(0);
    // In schema, it runs with the input in place.
    expect(value(await r.act(2, button.actionRef, { "/title": "Take two" }))).toMatchObject({ outcome: "accepted" });
    expect(r.jobs()[0]!.params).toMatchObject({ args: { title: "Take two" } });
  });

  test("menu_tool_and_card_runs_carry_action_refs", async () => {
    const r = await rig();
    await r.allow();
    const out = await r.render();
    // The pane: its own buttons, the drop and each row; never another plugin's command.
    expect(out.actions!.map((a) => [a.pointer, a.items ?? [], a.command])).toEqual([
      [BUTTON, [], "write"],
      [DROP, [], "ctx"],
      [ROW, [0], "ctx"],
      [ROW, [1], "ctx"],
    ]);
    expect(value(await r.act(2, at(out, ROW, [1]).actionRef))).toMatchObject({ outcome: "data", data: { args: { n: 2 } } });
    expect(value(await r.act(2, at(out, DROP).actionRef, { drop: [r.ids["$c"]!] }))).toMatchObject({ data: { args: { drop: [r.ids["$c"]] } } });
    // Menus, tools and keybindings.
    const menus = value(await r.call<PluginUiActions>("plugin.ui.actions", { projectId: r.projectId, plugin: ID }, 2));
    expect(menus.actions.map((a) => [a.pointer, a.command, a.inputs ?? []])).toEqual([
      ["/menus/0", "ctx", ["ids"]],
      ["/tools/0/commit", "ctx", ["point"]],
      ["/keybindings/0", "ctx", []],
    ]);
    expect(value(await r.act(2, at(menus, "/menus/0").actionRef, { ids: [r.ids["$c"]!] }))).toMatchObject({ data: { args: { ids: [r.ids["$c"]] } } });
    expect(value(await r.act(2, at(menus, "/tools/0/commit").actionRef, { point: { x: 0.5, y: 0.25 } }))).toMatchObject({ data: { args: { point: { x: 0.5, y: 0.25 } } } });
    expect(value(await r.act(2, at(menus, "/keybindings/0").actionRef))).toMatchObject({ outcome: "data" });
    // A card's button: in `card_on_agent_result_always_confirmed`. Without a reference nothing runs.
    expect(errorOf(await r.act(2, ""))).toMatchObject({ code: "UI_ACTION_REF_INVALID", details: { reason: "missing" } });
  });

  test("client_context_attached", async () => {
    const r = await rig();
    await r.allow();
    const clientContext = { selection: [{ kind: "item", id: r.ids["$c"]! }], playhead: "3/2", branch: r.main, rev: await r.head() };
    const out = await r.render(2, { clientContext });
    expect(value(await r.act(2, at(out, ROW, [0]).actionRef))).toMatchObject({ data: { clientContext } });
    const menus = value(await r.call<PluginUiActions>("plugin.ui.actions", { projectId: r.projectId, plugin: ID, clientContext }, 2));
    expect(value(await r.act(2, at(menus, "/keybindings/0").actionRef))).toMatchObject({ data: { clientContext } });
    // `plugin.command.run` passes its own.
    expect(value(await r.call("plugin.command.run", { projectId: r.projectId, name: `plugin:${ID}/ctx`, args: {}, clientContext }, 2))).toMatchObject({ data: { clientContext } });
    expect(value(await r.call("plugin.command.run", { projectId: r.projectId, name: `plugin:${ID}/ctx`, args: {} }, 2))).toMatchObject({ data: { clientContext: null } });
  });

  test("the run's generation is the host's bookkeeping: the job keeps it, the plugin is never given it", async () => {
    const r = await rig();
    const got = value(await r.call<PluginCommandRunResult>("plugin.command.run", { projectId: r.projectId, name: `plugin:${ID}/ctx`, args: {} }, 2)) as unknown as { data: { params: string[] } };
    expect(got.data.params).toEqual(expect.arrayContaining(["branch", "command", "project", "rev", "snapshot"]));
    expect(got.data.params).not.toContain("generation");
    const job = r.jobs().find((j) => (j.params as { command?: string }).command === "ctx")!;
    expect((job.params as { generation?: unknown }).generation).toMatchObject({ incarnation: expect.any(String) });
  });
});

describe("the ordinary path and the shell's confirm", () => {
  test("ordinary_command_run_judged_as_before", async () => {
    const r = await rig();
    const head = await r.head();
    // No reference, no confirmation: the console's run commits at once.
    expect(value(await r.call("plugin.command.run", { projectId: r.projectId, name: `plugin:${ID}/write`, args: r.doc(5) }, 2))).toMatchObject({ outcome: "accepted", rev: head + 1 });
    // A stale seenRev is judged by the store as before.
    await r.commit(tx("t-other", head + 1, [insert(30, 2, r.ids["$a"])]));
    expect(value(await r.call("plugin.command.run", { projectId: r.projectId, name: `plugin:${ID}/write`, args: r.doc(30), seenRev: head + 1 }, 2))).toMatchObject({ outcome: "conflict" });
    for (const extra of [{ actionRef: "a" }, { inputs: {} }, { token: "t" }]) {
      expect(Exit.isFailure(Schema.decodeUnknownExit(PluginCommandRunPayload)({ projectId: r.projectId, name: `plugin:${ID}/write`, ...extra }))).toBe(true);
    }
    expect(Exit.isSuccess(Schema.decodeUnknownExit(PluginCommandRunPayload)({ projectId: r.projectId, name: `plugin:${ID}/write`, clientContext: { playhead: "1" } }))).toBe(true);
  });

  test("confirm_is_shell_only", async () => {
    const r = await rig();
    const a = at(await r.render(), BUTTON);
    const token = await challenged(r, 2, a.actionRef);
    for (const client of [1, 4]) expect(errorOf(await r.confirm(client, { actionRef: a.actionRef, token }))).toMatchObject({ code: "SCOPE_DENIED" });
    expect(value(await r.confirm(2, { actionRef: a.actionRef, token }))).toMatchObject({ outcome: "accepted" });
  });
});

describe("races", () => {
  test("a connection close mid-confirm interrupts the run: nothing commits, the token and references are gone", async () => {
    const r = await rig();
    r.setState(r.doc(5, { waitFor: "go" }));
    const head = await r.head();
    const a = at(await r.render(), BUTTON);
    const token = await challenged(r, 2, a.actionRef);
    const running = r.confirm(2, { actionRef: a.actionRef, token });
    const job = await until(() => r.jobs().find((j) => j.state === "running"));
    r.connections.close(2);
    // Its job is cancelled; released afterwards, it commits nothing.
    await until(() => r.jobs().find((j) => j.id === job.id && j.state !== "running" && j.state !== "queued"));
    writeFileSync(join(keyTmpDir(r.serverData, r.host.warmKeyOf(job)), "go"), "");
    expect(Exit.isSuccess(await running)).toBe(false);
    expect(await r.head()).toBe(head);
    expect(r.commits).toHaveLength(0);
    // The same person on another connection: the token is unknown, the reference another connection's.
    expect(errorOf(await r.confirm(3, { actionRef: a.actionRef, token }))).toMatchObject({ code: "UI_CONFIRMATION_INVALID", details: { reason: "unknown" } });
    expect(errorOf(await r.act(3, a.actionRef))).toMatchObject({ code: "UI_ACTION_REF_INVALID", details: { reason: "mismatch", field: "connection" } });
    expect(r.ui.gate!.sizes()).toEqual({ tokens: 0, connections: 0 });
  });

  test("a confirm racing an expiry at the boundary: the first reserves, one past the life is expired", async () => {
    const r = await rig();
    r.setState(r.doc(5, { waitFor: "go" }));
    const head = await r.head();
    const a = at(await r.render(), BUTTON);
    const t0 = r.now;
    const token = await challenged(r, 2, a.actionRef);
    r.now = t0 + CONFIRM_TOKEN_TTL_MS - 1;
    const first = r.confirm(2, { actionRef: a.actionRef, token });
    const job = await until(() => r.jobs().find((j) => j.state === "running"));
    // Past its life while the first runs: expired, nothing joins or runs.
    r.now = t0 + CONFIRM_TOKEN_TTL_MS;
    expect(errorOf(await r.confirm(2, { actionRef: a.actionRef, token }))).toMatchObject({ code: "UI_CONFIRMATION_INVALID", details: { reason: "expired" } });
    writeFileSync(join(keyTmpDir(r.serverData, r.host.warmKeyOf(job)), "go"), "");
    expect(value(await first)).toMatchObject({ outcome: "accepted", rev: head + 1 });
    expect(r.jobs()).toHaveLength(1);
  });
});

