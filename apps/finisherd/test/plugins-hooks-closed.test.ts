// An advisory plugin handler while its plugin is down (owner decision OD1, 2026-11-17; 7F plan
// Task 14, #980): the plugin layer (`plugins/host/hooks.ts`) over fake plugin tables and a fake
// job engine, in the real hook engine (`hooks/engine.ts`).
//
// - A handler whose manifest says `onTimeout: allow`, on an event other than `PreMerge` and
//   `PreRender`, **lapses** while its plugin is `crashLoop` or `revoked`, server-wide or in the
//   event's project alone (8J Task 1): the call goes on, one `failed` notice names the plugin and
//   its state, and no job is submitted.
// - Guard handlers (no `onTimeout: allow`, or on `PreMerge`/`PreRender` whatever they declare)
//   still fail closed with `HOOK_BLOCKED {reason: crashLoop | revoked}`.
// - `unreadable` and `storeMissing` keep blocking every handler: no manifest says one is advisory.
// - A lapse is granted only on the installed manifest as it is at the handler's turn: re-read,
//   its store folder's tree hash the one recorded at install (#980 review), and declaring the
//   handler `onTimeout: allow` as the engine's snapshot did; anything else fails closed.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { HookEvent, JobView, Principal, Session } from "@finisher/contracts";
import type { HookContribution } from "@finisher/core-types";
import { testHooks } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { HookConfig } from "../src/hooks/config.ts";
import { type HookAt, type HookNotice, type HookOutcome, makeHookEngine, type HookEngineImpl } from "../src/hooks/engine.ts";
import { makePluginHooks } from "../src/plugins/host/hooks.ts";
import { type PackageTree, treeOf } from "../src/plugins/host/tree-hash.ts";
import type { InstalledFull } from "../src/plugins/tables.ts";

const ID = "@x/p";
const PA = "pa";
const PB = "pb";
const DIR = `store/${ID}/1.0.0-t`;
const AGENT: Principal = { kind: "agent", id: "s1", scopes: [], projects: "*", branches: "*", human: false } as unknown as Principal;
const session = (projectId: string) => ({ id: "s1", projectId, harness: "fake", role: "editor", mode: "draft", rootBranch: "b1" }) as unknown as Session;

let tmp: string;
const engines: HookEngineImpl[] = [];
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "plugins-hooks-closed-")));
});
afterEach(async () => {
  for (const e of engines.splice(0)) await e.close();
  rmSync(tmp, { recursive: true, force: true, maxRetries: 3 });
});

type State = InstalledFull["state"];
interface World {
  /** The plugin row's state, version and recorded tree hash now. */
  state: State;
  version: string;
  treeHash: string;
  /** Called while a submitted job waits, before it answers. */
  onWait?: (() => void) | undefined;
  /** The projects the plugin is in a crash loop in (8J Task 1). */
  readonly looped: Set<string>;
  /** What a submitted job ends with (default: `allow`). */
  answer: { readonly result?: unknown; readonly error?: { readonly code: string; readonly details?: unknown } };
  readonly submitted: string[];
  readonly notices: HookNotice[];
  readonly engine: HookEngineImpl;
}

const store = () => join(tmp, "server-data", "plugins", ...DIR.split("/"));
const writeManifest = (hooks: readonly HookContribution[] | string) => {
  mkdirSync(store(), { recursive: true });
  writeFileSync(join(store(), "finisher-plugin.json"), typeof hooks === "string" ? hooks : JSON.stringify({ id: ID, contributes: { hooks } }));
};
/** The store folder's tree hash, as the store records it at install. */
const treeHashNow = () => testHooks!.treeHash(store());
/** An approved update landing: a new version whose manifest declares `hooks`. */
const update = (w: World, hooks: readonly HookContribution[]) => {
  writeManifest(hooks);
  w.version = "1.1.0";
  w.treeHash = treeHashNow();
};

/** The plugin, enabled with `hooks` and an observe grant on every blocking-before event, in the engine. */
function world(hooks: readonly HookContribution[] | string, state: State = "active", readTree?: (root: string, keep: string) => Promise<PackageTree | undefined>): World {
  const serverData = join(tmp, "server-data");
  writeManifest(hooks);
  const w = { state, version: "1.0.0", treeHash: treeHashNow(), looped: new Set<string>(), answer: { result: { reply: "allow" } }, submitted: [] as string[], notices: [] as HookNotice[] } as Omit<World, "engine"> & { engine?: HookEngineImpl };
  const row = (): InstalledFull => ({ id: ID, version: w.version, source: "registry", treeHash: w.treeHash, dir: DIR, kind: "code", enabled: true, state: w.state }) as InstalledFull;
  const grant = { perm: "hooks:observe", hooks: ["PreCommand", "UserPrompt", "PreMerge", "PreRender", "SessionEnd"] };
  const p = makePluginHooks({
    serverData,
    tables: { installed: () => [row()], installedFull: () => row(), grants: () => [JSON.stringify(grant)] } as never,
    rightsOf: () => ({ projects: "all" }) as never,
    looped: (id, scope) => id === ID && w.looped.has(scope),
    ...(readTree === undefined ? {} : { readTree }),
  });
  p.bind({
    submit: (_o: unknown, spec: { params: { handler: string } }) => Effect.sync(() => (w.submitted.push(spec.params.handler), { id: `j${w.submitted.length}` }) as unknown as JobView),
    wait: (ids: string[]) => Effect.sync(() => (w.onWait?.(), [{ id: ids[0], state: w.answer.error === undefined ? "succeeded" : "failed", ...w.answer }] as unknown as JobView[])),
    cancel: () => Effect.void,
  } as never);
  const config = new HookConfig({ serverData, trustOf: () => undefined, dirOf: () => undefined, plugins: () => p.rows() });
  const engine = makeHookEngine({
    config,
    serverData,
    audit: { append: () => undefined },
    notices: { notice: (_a, n) => void w.notices.push(n), deliver: () => undefined },
    plugins: p,
  });
  engines.push(engine);
  w.engine = engine;
  return w as World;
}

const fire = (w: World, event: HookEvent, projectId: string | undefined): Promise<HookOutcome> =>
  Effect.runPromise(w.engine.fire(event, { principal: AGENT, ...(projectId === undefined ? {} : { projectId, session: session(projectId) }) } as HookAt, {}));

const advice = (event: HookEvent = "PreCommand"): HookContribution => ({ event, handler: "advice", onTimeout: "allow" }) as HookContribution;
const guard = (event: HookEvent = "PreCommand"): HookContribution => ({ event, handler: "guard" }) as HookContribution;

/** The one notice a lapsed handler leaves: a failure `allow` let through, naming the plugin and its state. */
const lapsed = (w: World, state: "crashLoop" | "revoked", event: HookEvent = "PreCommand", projectId?: string) => {
  expect(w.notices).toHaveLength(1);
  expect(w.notices[0]).toMatchObject({ hook: { event, id: `plugin:${ID}/advice`, layer: "plugin", failed: "unavailable", plugin: ID, pluginState: state, ...(projectId === undefined ? {} : { projectId }) } });
  const detail = (w.notices[0] as { hook: { detail: string } }).hook.detail;
  expect(detail).toContain(ID);
  expect(detail).toContain(state === "crashLoop" ? "crash loop" : "revoked");
  if (projectId !== undefined) expect(detail).toContain(projectId);
};

describe("the plugin is crash-looped or revoked server-wide", () => {
  test("advisory_handler_lapses_while_crash_looped: the command runs, one notice names the plugin and crashLoop, no job is submitted", async () => {
    const w = world([advice()], "crashLoop");
    expect((await fire(w, "PreCommand", PA)).blocked).toBeUndefined();
    lapsed(w, "crashLoop");
    expect(w.submitted).toEqual([]);
  });

  test("advisory_handler_lapses_while_revoked", async () => {
    const w = world([advice(), advice("UserPrompt")], "revoked");
    expect((await fire(w, "PreCommand", PA)).blocked).toBeUndefined();
    lapsed(w, "revoked");
    // A server-scoped event too.
    w.notices.length = 0;
    expect((await fire(w, "UserPrompt", undefined)).blocked).toBeUndefined();
    lapsed(w, "revoked", "UserPrompt");
    expect(w.submitted).toEqual([]);
  });

  test("guard_handler_still_blocks_while_crash_looped: HOOK_BLOCKED {reason: crashLoop}, the advisory one before it lapsing", async () => {
    const w = world([advice(), guard()], "crashLoop");
    expect((await fire(w, "PreCommand", PA)).blocked).toEqual({ hook: `plugin:${ID}/guard`, reason: "crashLoop", layer: "plugin", plugin: { id: ID, state: "crashLoop" } });
    expect(w.submitted).toEqual([]);
    for (const state of ["revoked"] as const) {
      w.state = state;
      expect((await fire(w, "PreCommand", PA)).blocked).toMatchObject({ hook: `plugin:${ID}/guard`, reason: state });
    }
    // A guard that declares `onTimeout: block` blocks as one with none does.
    const v = world([{ event: "PreCommand", handler: "guard", onTimeout: "block" } as HookContribution], "crashLoop");
    expect((await fire(v, "PreCommand", PA)).blocked).toMatchObject({ reason: "crashLoop" });
  });

  test("advisory_on_pre_merge_still_blocks", async () => {
    for (const state of ["crashLoop", "revoked"] as const) {
      const w = world([advice("PreMerge")], state);
      expect((await fire(w, "PreMerge", PA)).blocked, state).toEqual({ hook: `plugin:${ID}/advice`, reason: state, layer: "plugin", plugin: { id: ID, state } });
      expect(w.notices).toEqual([]);
    }
  });

  test("advisory_on_pre_render_still_blocks", async () => {
    for (const state of ["crashLoop", "revoked"] as const) {
      const w = world([advice("PreRender")], state);
      expect((await fire(w, "PreRender", PA)).blocked, state).toEqual({ hook: `plugin:${ID}/advice`, reason: state, layer: "plugin", plugin: { id: ID, state } });
      expect(w.notices).toEqual([]);
    }
  });

  test("unreadable_manifest_still_blocks_every_handler: no manifest says a handler is advisory", async () => {
    for (const state of ["active", "crashLoop", "revoked"] as const) {
      const w = world("{ not json", state);
      for (const event of ["PreCommand", "UserPrompt", "PreMerge"] as const) {
        expect((await fire(w, event, PA)).blocked, `${state} ${event}`).toEqual({ hook: `plugin:${ID}/.manifest`, reason: "unreadable", layer: "plugin", plugin: { id: ID, state: "unreadable" } });
      }
    }
  });

  test("store_missing_still_blocks_an_advisory_handler: a folder gone while the server runs", async () => {
    const w = world([advice()], "crashLoop");
    rmSync(store(), { recursive: true });
    expect((await fire(w, "PreCommand", PA)).blocked).toMatchObject({ hook: `plugin:${ID}/.manifest`, reason: "storeMissing", plugin: { id: ID, state: "storeMissing" } });
    expect(w.notices).toEqual([]);
  });

  test("crash_loop_at_dispatch_advisory_lapses: PLUGIN_CRASH_LOOP answered while the job waited", async () => {
    const w = world([advice(), advice("UserPrompt")]);
    w.answer = { error: { code: "PLUGIN_CRASH_LOOP", details: { plugin: ID } } };
    expect((await fire(w, "PreCommand", PA)).blocked).toBeUndefined();
    lapsed(w, "crashLoop");
    // A revocation while the job waited too.
    w.notices.length = 0;
    w.answer = { error: { code: "PLUGIN_REVOKED", details: { plugin: ID } } };
    expect((await fire(w, "UserPrompt", PA)).blocked).toBeUndefined();
    lapsed(w, "revoked", "UserPrompt");
  });

  test("crash_loop_at_dispatch_guard_blocks: a guard's job refused PLUGIN_CRASH_LOOP blocks crashLoop", async () => {
    const w = world([guard(), advice("PreMerge")]);
    w.answer = { error: { code: "PLUGIN_CRASH_LOOP", details: { plugin: ID } } };
    expect((await fire(w, "PreCommand", PA)).blocked).toMatchObject({ hook: `plugin:${ID}/guard`, reason: "crashLoop", plugin: { id: ID, state: "crashLoop" } });
    expect((await fire(w, "PreMerge", PA)).blocked).toMatchObject({ hook: `plugin:${ID}/advice`, reason: "crashLoop" });
    expect(w.notices).toEqual([]);
  });
});

describe("the plugin is crash-looped in the event's project (8J Task 1)", () => {
  test("advisory_handler_lapses_while_project_crash_looped: the notice names the project; another project's event runs it", async () => {
    const w = world([advice()]);
    w.looped.add(PA);
    expect((await fire(w, "PreCommand", PA)).blocked).toBeUndefined();
    lapsed(w, "crashLoop", "PreCommand", PA);
    expect(w.submitted).toEqual([]);
    w.notices.length = 0;
    expect((await fire(w, "PreCommand", PB)).blocked).toBeUndefined();
    expect(w.notices).toEqual([]);
    expect(w.submitted).toEqual(["advice"]);
  });

  test("guard_handler_still_blocks_while_project_crash_looped: HOOK_BLOCKED {reason: crashLoop, projectId}", async () => {
    const w = world([advice(), guard()]);
    w.looped.add(PA);
    expect((await fire(w, "PreCommand", PA)).blocked).toEqual({ hook: `plugin:${ID}/guard`, reason: "crashLoop", layer: "plugin", plugin: { id: ID, state: "crashLoop", projectId: PA } });
    expect(w.submitted).toEqual([]);
  });

  test("advisory_on_pre_merge_and_pre_render_still_block_while_project_crash_looped", async () => {
    const w = world([advice("PreMerge"), advice("PreRender")]);
    w.looped.add(PA);
    for (const event of ["PreMerge", "PreRender"] as const) {
      expect((await fire(w, event, PA)).blocked, event).toEqual({ hook: `plugin:${ID}/advice`, reason: "crashLoop", layer: "plugin", plugin: { id: ID, state: "crashLoop", projectId: PA } });
    }
    expect(w.notices).toEqual([]);
  });

  test("project_crash_loop_at_dispatch_advisory_lapses: PLUGIN_CRASH_LOOP {projectId} answered while the job waited", async () => {
    const w = world([advice(), guard()]);
    w.answer = { error: { code: "PLUGIN_CRASH_LOOP", details: { plugin: ID, projectId: PA } } };
    expect((await fire(w, "PreCommand", PA)).blocked).toEqual({ hook: `plugin:${ID}/guard`, reason: "crashLoop", layer: "plugin", plugin: { id: ID, state: "crashLoop", projectId: PA } });
    lapsed(w, "crashLoop", "PreCommand", PA);
  });
});

describe("a server-scoped event (no project)", () => {
  test("server_scoped_event_ignores_project_and_library_loops: the advisory handler runs, no notice", async () => {
    const w = world([advice("UserPrompt")]);
    w.looped.add(PA).add("library:l1");
    expect((await fire(w, "UserPrompt", undefined)).blocked).toBeUndefined();
    expect(w.notices).toEqual([]);
    expect(w.submitted).toEqual(["advice"]);
  });
});

// #980 review: a lapse rests on the installed manifest at the handler's turn, never on the
// engine's snapshot or the server's cached read.
describe("the lapse is checked against the installed manifest now", () => {
  test("update_mid_chain_advisory_to_guard_blocks: an update landing while an earlier hook runs makes the advisory handler a guard", async () => {
    const w = world([guard("UserPrompt"), advice("UserPrompt")]);
    // While `guard` runs: the update lands (no `onTimeout: allow` on `advice` now) and the plugin crash-loops in the project.
    w.onWait = () => {
      w.onWait = undefined;
      update(w, [guard("UserPrompt"), { event: "UserPrompt", handler: "advice" } as HookContribution]);
      w.looped.add(PA);
    };
    expect((await fire(w, "UserPrompt", PA)).blocked).toEqual({ hook: `plugin:${ID}/advice`, reason: "crashLoop", layer: "plugin", plugin: { id: ID, state: "crashLoop", projectId: PA } });
    expect(w.notices).toEqual([]);
    expect(w.submitted).toEqual(["guard"]);
  });

  test("update_mid_chain_drops_the_advisory_handler_blocks: the entry gone at its turn fails closed", async () => {
    const w = world([guard("UserPrompt"), advice("UserPrompt")]);
    w.onWait = () => {
      w.onWait = undefined;
      update(w, [guard("UserPrompt")]);
      w.looped.add(PA);
    };
    expect((await fire(w, "UserPrompt", PA)).blocked).toMatchObject({ hook: `plugin:${ID}/advice`, reason: "crashLoop", plugin: { id: ID, state: "crashLoop", projectId: PA } });
    expect(w.notices).toEqual([]);
  });

  test("queued_refusal_rechecks_the_manifest: PLUGIN_CRASH_LOOP after an update made the handler a guard blocks", async () => {
    const w = world([advice()]);
    w.answer = { error: { code: "PLUGIN_CRASH_LOOP", details: { plugin: ID } } };
    w.onWait = () => update(w, [guard(), { event: "PreCommand", handler: "advice" } as HookContribution]);
    expect((await fire(w, "PreCommand", PA)).blocked).toMatchObject({ hook: `plugin:${ID}/advice`, reason: "crashLoop", plugin: { id: ID, state: "crashLoop" } });
    expect(w.notices).toEqual([]);
  });

  test("queued_refusal_store_missing_blocks: the store folder deleted while the advisory job waits", async () => {
    const w = world([advice()]);
    w.answer = { error: { code: "PLUGIN_CRASH_LOOP", details: { plugin: ID } } };
    w.onWait = () => rmSync(store(), { recursive: true });
    expect((await fire(w, "PreCommand", PA)).blocked).toMatchObject({ hook: `plugin:${ID}/advice`, reason: "storeMissing", plugin: { id: ID, state: "storeMissing", install: { version: "1.0.0" } } });
    expect(w.notices).toEqual([]);
  });

  test("cached_advisory_manifest_edited_in_place_blocks: the tree no longer matches the recorded hash", async () => {
    const w = world([advice()]);
    // Read and kept while the plugin is active.
    expect((await fire(w, "PreCommand", PA)).blocked).toBeUndefined();
    expect(w.submitted).toEqual(["advice"]);
    w.state = "crashLoop";
    writeManifest([advice(), { event: "UserPrompt", handler: "advice", onTimeout: "allow" } as HookContribution]);
    expect((await fire(w, "PreCommand", PA)).blocked).toMatchObject({ hook: `plugin:${ID}/advice`, reason: "unreadable", plugin: { id: ID, state: "unreadable" } });
    expect(w.notices).toEqual([]);
  });

  test("cached_advisory_manifest_unreadable_blocks: the manifest no longer reads", async () => {
    const w = world([advice()]);
    expect((await fire(w, "PreCommand", PA)).blocked).toBeUndefined();
    w.state = "revoked";
    writeManifest("{ not json");
    expect((await fire(w, "PreCommand", PA)).blocked).toMatchObject({ reason: "unreadable", plugin: { id: ID, state: "unreadable" } });
    expect(w.notices).toEqual([]);
  });

  test("update_committed_during_verification_blocks: the row moved to another install while its tree was hashed", async () => {
    let release: (() => void) | undefined;
    const gate = new Promise<void>((r) => (release = r));
    let hashing: (() => void) | undefined;
    const started = new Promise<void>((r) => (hashing = r));
    // The old tree still verifies; the updater commits the new row before the old folder goes.
    const w = world([advice()], "crashLoop", async (root, keep) => {
      const t = await treeOf(root, keep);
      hashing!();
      await gate;
      return t;
    });
    const out = fire(w, "PreCommand", PA);
    await started;
    w.version = "1.1.0";
    w.treeHash = "0".repeat(64);
    release!();
    expect((await out).blocked).toMatchObject({ hook: `plugin:${ID}/advice`, reason: "crashLoop", plugin: { id: ID, state: "crashLoop" } });
    expect(w.notices).toEqual([]);
  });

  test("lapse_parses_the_hashed_manifest_bytes: a manifest swapped back before hashing never lends its advisory entry", async () => {
    // Installed: `advice` a guard. On disk at the check: an edit marking it advisory, put back as hashing starts.
    const installed = JSON.stringify({ id: ID, contributes: { hooks: [{ event: "PreCommand", handler: "advice" }] } });
    const w = world([advice()], "crashLoop", (root, keep) => {
      writeManifest(installed);
      return treeOf(root, keep);
    });
    writeManifest(installed);
    w.treeHash = treeHashNow();
    writeManifest([advice()]);
    expect((await fire(w, "PreCommand", PA)).blocked).toMatchObject({ hook: `plugin:${ID}/advice`, reason: "crashLoop", plugin: { id: ID, state: "crashLoop" } });
    expect(w.notices).toEqual([]);
  });
});
