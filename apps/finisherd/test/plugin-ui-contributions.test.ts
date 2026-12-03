// `plugin.ui.contributions` (plan 8K Task 7; first-class spec §5.10, §6.4): the UI contributions
// of the plugins a project offers (8I's enablement), as the asking client shows them, behind one
// digest; answered from the installed manifests, never by starting a plugin.

import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { type ClientUi, type FinError, type Principal, ruleOf } from "@finisher/contracts";
import { KERNEL_KEYS } from "@finisher/contracts/customise-keys";
import { UI_TABLES } from "@finisher/contracts/ui-tables";
import type { PluginUiContributions, UiContributions } from "@finisher/core-types";
import { pluginHostFeatures } from "@finisher/fin-node";
import { Effect, Exit } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import type { ControlStore } from "../src/control/db.ts";
import { plugins0014 } from "../src/control/migrations/plugins/0014.ts";
import { Enablement } from "../src/customise/offered.ts";
import type { Snapshot } from "../src/customise/types.ts";
import { PluginProjects } from "../src/plugins/project-store.ts";
import type { InstalledFull } from "../src/plugins/tables.ts";
import { consoleUi, makeUiContributions, servedUiKinds, storedUi } from "../src/plugins/ui/contributions.ts";
import { contributionsHandlers } from "../src/plugins/ui/rpc.ts";
import { countingReader, placePack, richUi, row } from "./support/ui-contributions.ts";

const P = "01P00000000000000000000001";
const Q = "01P00000000000000000000002";
const SERVED = servedUiKinds(pluginHostFeatures());
const CONSOLE = consoleUi(SERVED, UI_TABLES.gestures);
const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const PERSON = { kind: "console", id: "owner", scopes: ["project.read"], projects: "*", branches: "*" } as unknown as Principal;
const failure = async (e: Effect.Effect<unknown, FinError>): Promise<FinError> => {
  const exit = await Effect.runPromiseExit(e);
  if (Exit.isSuccess(exit)) throw new Error("expected a failure");
  return (exit.cause.reasons.find((r) => r._tag === "Fail") as unknown as { error: FinError }).error;
};

let db: DatabaseSync;
beforeEach(() => {
  db = new DatabaseSync(":memory:");
  plugins0014.up(db);
});
afterEach(() => db.close());

interface Rig {
  rows: InstalledFull[];
  readonly looped: Set<string>;
  readonly people: PluginProjects;
  readonly reads: Map<string, number>;
  readonly ask: (projectId: string, client?: ClientUi) => Promise<PluginUiContributions>;
  /** The call as `principal` makes it. */
  readonly askAs: (principal: Principal | undefined) => Effect.Effect<PluginUiContributions, FinError>;
}

/** The handler over `rows` and their `uis`, offered through a real `Enablement` (the person's switches in `people`). */
function rig(rows: InstalledFull[], uis: ReadonlyMap<string, UiContributions | undefined>): Rig {
  const people = new PluginProjects({ db } as unknown as ControlStore, () => 1);
  const snapshot: Snapshot = { kernel: KERNEL_KEYS, packs: [], server: {}, user: {}, managed: {}, activeProfiles: [] };
  const state = { rows } as { rows: InstalledFull[] };
  const enablement = new Enablement({
    sources: { build: async () => ({ snapshot, problems: [] }) },
    rows: () => state.rows,
    people,
  });
  const looped = new Set<string>();
  const { read, reads } = countingReader(uis);
  const service = makeUiContributions({ rows: () => state.rows, looped: (id, projectId) => looped.has(`${id}|${projectId}`), readUi: read, served: SERVED });
  const h = contributionsHandlers({
    guard: (_tag, self) => self,
    service,
    principalOf: (o) => (o as { principal?: Principal }).principal,
    offered: (projectId) => Effect.map(enablement.offer(projectId, { captured: undefined }), (o) => o.offered),
    clientOf: (o) => (o as { ui?: ClientUi }).ui,
    console: CONSOLE,
    authorizedDir: () => undefined,
  });
  return {
    get rows() {
      return state.rows;
    },
    set rows(r) {
      state.rows = r;
    },
    looped,
    people,
    reads,
    ask: (projectId, client) => run(h["plugin.ui.contributions"]({ projectId }, { principal: PERSON, ...(client === undefined ? {} : { ui: client }) })),
    askAs: (principal) => h["plugin.ui.contributions"]({ projectId: P }, principal === undefined ? {} : { principal }),
  };
}

const ids = (a: PluginUiContributions) => a.plugins.map((p) => p.id);
const uisOf = (...list: string[]) => new Map(list.map((id) => [id, richUi(id)]));

describe("plugin.ui.contributions", () => {
  test("contributions_filtered_by_project_enablement", async () => {
    const r = rig([row("@a/look"), row("@b/look"), row("@c/off", { enabled: false })], uisOf("@a/look", "@b/look", "@c/off"));
    expect(ids(await r.ask(P))).toEqual(["@a/look", "@b/look"]);
    // A person switches `@b/look` off in P: P's answer leaves it out, Q's keeps it.
    r.people.set(P, "@b/look", false, "console:owner");
    expect(ids(await r.ask(P))).toEqual(["@a/look"]);
    expect(ids(await r.ask(Q))).toEqual(["@a/look", "@b/look"]);
    // Every kind it contributes is served as its manifest wrote it.
    const a = (await r.ask(P)).plugins[0]!;
    expect(a.kinds).toEqual(["ui.surfaces", "ui.inspectors", "ui.menus", "ui.themes", "ui.layouts", "ui.tools"]);
    expect(a.ui).toEqual(richUi("@a/look"));
    expect(a.version).toBe("1.0.0");
  });

  test("client_without_kind_skips_it_and_says_so", async () => {
    const r = rig([row("@a/look")], uisOf("@a/look"));
    // The console's set (a hello without `ui`): everything, nothing skipped.
    const all = await r.ask(P);
    expect(all.skipped).toEqual([]);
    // A client without inspectors and without the `rect` gesture.
    const client: ClientUi = { surfaces: SERVED.filter((k) => k !== "ui.inspectors"), gestures: UI_TABLES.gestures.filter((g) => g !== "rect") };
    const some = await r.ask(P, client);
    expect(some.skipped).toEqual([
      { plugin: "@a/look", surface: "ui.inspectors", reason: "kindUnsupported", kind: "ui.inspectors" },
      { plugin: "@a/look", surface: "@a/look:crop-tool", reason: "UI_TOOL_GESTURE_UNSUPPORTED", tool: "crop-tool", gesture: "rect" },
    ]);
    const a = some.plugins[0]!;
    expect(a.kinds).not.toContain("ui.inspectors");
    expect(a.ui.inspectors).toBeUndefined();
    expect(a.ui.tools?.map((t) => t.id)).toEqual(["spot-tool"]);
    // A name this server does not know (a newer client's) is ignored; a client naming no kind gets no plugin.
    const none = await r.ask(P, { surfaces: ["ui.hologram"], gestures: [] });
    expect(none.plugins).toEqual([]);
    expect(none.skipped.map((s) => s.surface)).toEqual(["ui.surfaces", "ui.inspectors", "ui.menus", "ui.themes", "ui.layouts", "ui.tools"]);
  });

  test("a sub-kind is cut apart from its parent", async () => {
    const ui = { surfaces: { panes: [{ id: "p", title: "t", body: [] }], cards: [{ for: "apply", title: "card.apply", body: [] }] }, overlays: { clip: [{ id: "c", title: "o", marks: [] }] } } as unknown as UiContributions;
    const r = rig([row("@a/look")], new Map([["@a/look", ui]]));
    const a = await r.ask(P, { surfaces: SERVED.filter((k) => k !== "ui.surfaces.cards" && k !== "ui.overlays.clip"), gestures: [] });
    expect(a.plugins[0]!.kinds).toEqual(["ui.surfaces"]);
    expect(a.plugins[0]!.ui).toEqual({ surfaces: { panes: ui.surfaces!.panes } });
    expect(a.skipped.map((s) => s.kind)).toEqual(["ui.overlays.clip", "ui.surfaces.cards"]);
  });

  test("digest_stable_and_changes_on_enable", async () => {
    const r = rig([row("@a/look"), row("@b/look", { enabled: false })], uisOf("@a/look", "@b/look"));
    const first = await r.ask(P);
    expect(first.digest).toMatch(/^[0-9a-f]{64}$/);
    expect((await r.ask(P)).digest).toBe(first.digest);
    // The same contributions written with their keys in another order: the same digest.
    const reordered = Object.fromEntries(Object.entries(richUi("@a/look")).reverse()) as UiContributions;
    const other = rig([row("@a/look")], new Map([["@a/look", reordered]]));
    expect((await other.ask(P)).digest).toBe(first.digest);
    // Enabling `@b/look` changes it, and so does another client.
    r.rows = [row("@a/look"), row("@b/look")];
    const enabled = await r.ask(P);
    expect(ids(enabled)).toEqual(["@a/look", "@b/look"]);
    expect(enabled.digest).not.toBe(first.digest);
    expect((await r.ask(P, { surfaces: ["ui.themes"], gestures: [] })).digest).not.toBe(enabled.digest);
    // An update (a new version) changes it too.
    r.rows = [row("@a/look", { version: "1.1.0", treeHash: "b".repeat(64) }), row("@b/look")];
    const updated = await r.ask(P);
    expect(updated.plugins[0]!.version).toBe("1.1.0");
    expect(updated.digest).not.toBe(enabled.digest);
  });

  test("revoked_or_crash_loop_hidden", async () => {
    const r = rig([row("@a/look"), row("@r/revoked", { state: "revoked" }), row("@s/looped", { state: "crashLoop" }), row("@p/looped")], uisOf("@a/look", "@r/revoked", "@s/looped", "@p/looped"));
    // Revoked, or in the server-wide crash loop: hidden everywhere.
    expect(ids(await r.ask(P))).toEqual(["@a/look", "@p/looped"]);
    // In a crash loop in P: hidden in P only.
    r.looped.add(`@p/looped|${P}`);
    expect(ids(await r.ask(P))).toEqual(["@a/look"]);
    expect(ids(await r.ask(Q))).toEqual(["@a/look", "@p/looped"]);
  });

  test("a manifest that no longer reads is left out and read again", async () => {
    const r = rig([row("@a/look"), row("@x/gone")], uisOf("@a/look"));
    expect(ids(await r.ask(P))).toEqual(["@a/look"]);
    await r.ask(Q);
    expect(r.reads.get("@x/gone@1.0.0")).toBe(2);
    expect(r.reads.get("@a/look@1.0.0")).toBe(1);
  });

  test("fifty_plugins_start_no_process", async () => {
    // fc §6.4: 50 enabled plugins add at most 50 ms (the reference machines' bench,
    // `bench/plugin-ui-contributions.bench.ts`); here only a generous bound. The service has no
    // plugin host to start: each version's manifest is read once, and a repeated ask is answered
    // from the kept answer behind its digest.
    const names = Array.from({ length: 50 }, (_, i) => `@pub/plugin-${String(i).padStart(2, "0")}`);
    const r = rig(names.map((n) => row(n)), uisOf(...names));
    const t0 = performance.now();
    const first = await r.ask(P);
    const firstMs = performance.now() - t0;
    expect(first.plugins).toHaveLength(50);
    expect([...r.reads.values()].every((n) => n === 1)).toBe(true);
    const t1 = performance.now();
    const again = await r.ask(P);
    const againMs = performance.now() - t1;
    expect(again).toBe(first);
    expect(r.reads.size).toBe(50);
    expect([...r.reads.values()].every((n) => n === 1)).toBe(true);
    expect(firstMs).toBeLessThanOrEqual(500);
    expect(againMs).toBeLessThanOrEqual(500);
  });

  test("only_people_read_ui_contributions", async () => {
    // fc §5.10 U5 (D16): `fin` and agents get no UI surface; a person's console or device does.
    const r = rig([row("@a/look")], uisOf("@a/look"));
    for (const kind of ["console", "device"]) {
      expect(ids(await run(r.askAs({ ...PERSON, kind } as unknown as Principal)))).toEqual(["@a/look"]);
    }
    for (const kind of ["agent", "mcp", "local", "plugin", "anonymous"]) {
      const e = await failure(r.askAs({ ...PERSON, kind } as unknown as Principal));
      expect([e.code, e.details]).toEqual(["SCOPE_DENIED", { tag: "plugin.ui.contributions", scopes: [], principal: kind, allowed: ["console", "device"], reason: "principalKind" }]);
    }
    expect((await failure(r.askAs(undefined))).details).toMatchObject({ principal: "anonymous", reason: "principalKind" });
    // The rule says so too: the chain refuses them before the handler (arch D53).
    expect(ruleOf("plugin.ui.contributions").only).toBe("people");
    // Nothing was read for a refused caller.
    expect(r.reads.get("@a/look@1.0.0")).toBe(1);
  });

  test("ui_kinds_consumable_but_panels", () => {
    // The kinds this host serves are its `kind:ui.*` feature ids: every one but `ui.panels`.
    expect([...SERVED].sort()).toEqual(
      ["ui.surfaces", "ui.inspectors", "ui.overlays", "ui.railItems", "ui.menus", "ui.keybindings", "ui.keymaps", "ui.themes", "ui.layouts", "ui.handles", "ui.tools", "ui.overlays.clip", "ui.editors", "ui.surfaces.cards"].sort(),
    );
    expect(CONSOLE).toEqual({ surfaces: SERVED, gestures: ["point", "drag", "rect", "path", "range", "pick"] });
  });

  test("layout_naming_absent_surface_skipped", async () => {
    const own = {
      surfaces: { panes: [{ id: "mine", title: "pane.mine", body: [] }] },
      inspectors: [{ id: "grade", title: "inspector.grade", for: "item:clip", entries: [] }],
      layouts: [
        {
          name: "edit",
          docks: [
            { zone: "left", surfaces: ["@a/look:looks", "@gone/pack:ghost", "@b/look:looks", "inspector"], sizeFraction: 0.25 },
            { zone: "right", surfaces: ["mine", "grade", "@l/lay:grade"] },
          ],
        },
      ],
    } as unknown as UiContributions;
    const r = rig([row("@a/look"), row("@b/look"), row("@l/lay")], new Map([...uisOf("@a/look", "@b/look"), ["@l/lay", own]]));
    r.people.set(P, "@b/look", false, "console:owner");
    // A client without inspectors: the qualified ref to the layout's own inspector `grade` goes
    // (an inspector is never docked: only panes, panels and editors are); bare `grade` names no
    // dockable surface of the pack, so it is a kernel surface and stays.
    const a = await r.ask(P, { surfaces: SERVED.filter((k) => k !== "ui.inspectors"), gestures: UI_TABLES.gestures });
    const lay = a.plugins.find((p) => p.id === "@l/lay")!;
    expect(lay.ui.layouts).toEqual([
      {
        name: "edit",
        docks: [
          { zone: "left", surfaces: ["@a/look:looks", "inspector"], sizeFraction: 0.25 },
          { zone: "right", surfaces: ["mine", "grade"] },
        ],
      },
    ]);
    expect(a.skipped.filter((s) => s.reason === "surfaceAbsent")).toEqual([
      { plugin: "@l/lay", surface: "@gone/pack:ghost", reason: "surfaceAbsent", layout: "edit" },
      { plugin: "@l/lay", surface: "@b/look:looks", reason: "surfaceAbsent", layout: "edit" },
      { plugin: "@l/lay", surface: "@l/lay:grade", reason: "surfaceAbsent", layout: "edit" },
    ]);
  });

  test("a layout docks only panes, panels and editors", async () => {
    // The pack's own inspector is named `inspector`, as the kernel's dock target is.
    const lay = {
      inspectors: [{ id: "inspector", title: "inspector.own", for: "item:clip", entries: [] }],
      layouts: [{ name: "edit", docks: [{ zone: "left", surfaces: ["@a/look:looks", "@a/look:crop-tool", "@a/look:grade", "@a/look:status", "inspector", "@l/lay:inspector"] }] }],
    } as unknown as UiContributions;
    const r = rig([row("@a/look"), row("@l/lay")], new Map([...uisOf("@a/look"), ["@l/lay", lay]]));
    // The console's set: the tool, the inspectors and the status item are all served, yet none
    // docks; bare `inspector` is still the kernel's.
    const a = await r.ask(P);
    expect(a.plugins.find((p) => p.id === "@l/lay")!.ui.layouts![0]!.docks[0]!.surfaces).toEqual(["@a/look:looks", "inspector"]);
    expect(a.skipped.map((s) => [s.surface, s.reason])).toEqual([
      ["@a/look:crop-tool", "surfaceAbsent"],
      ["@a/look:grade", "surfaceAbsent"],
      ["@a/look:status", "surfaceAbsent"],
      ["@l/lay:inspector", "surfaceAbsent"],
    ]);
  });

  test("a --plugin-dir row is read live: a same-version edit is served", async () => {
    const uis = new Map([["@d/dev", richUi("@d/dev")]]);
    const r = rig([row("@d/dev", { source: "dev", treeHash: "dev" } as Partial<InstalledFull>)], uis);
    const before = await r.ask(P);
    uis.set("@d/dev", { themes: [{ name: "edited", base: "dark", tokens: {} }] } as unknown as UiContributions);
    const after = await r.ask(P);
    expect(after.plugins[0]!.kinds).toEqual(["ui.themes"]);
    expect(after.digest).not.toBe(before.digest);
    expect(r.reads.get("@d/dev@1.0.0")).toBe(2);
  });

  test("clients that show the same share one kept answer", async () => {
    const r = rig([row("@a/look")], uisOf("@a/look"));
    const console = await r.ask(P);
    // Repeats and names this server does not know change nothing: the kept answer itself.
    const noisy: ClientUi = { surfaces: [...[...SERVED].reverse(), "ui.hologram", SERVED[0]!], gestures: [...UI_TABLES.gestures, "wave", "rect"] };
    expect(await r.ask(P, noisy)).toBe(console);
  });
});

describe("the stored manifest", () => {
  let tmp: string;
  beforeEach(() => {
    tmp = mkdtempSync(join(tmpdir(), "fin-ui-contributions-"));
  });
  afterEach(() => rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }));

  test("each version's ui is read from its validated manifest, once", async () => {
    const serverData = join(tmp, "server-data");
    const ui = { themes: [{ name: "midnight", base: "dark", tokens: {} }], layouts: [{ name: "edit", docks: [{ zone: "left", surfaces: ["inspector"] }] }] };
    const good = placePack(serverData, "@acme/brand", ui, ["ui.themes", "ui.layouts"]);
    // `ui.panels` is not served here: the manifest does not validate, and the pack is left out.
    const panels = placePack(serverData, "@acme/panel", { panels: [] }, ["ui.panels"]);
    let reads = 0;
    const stored = storedUi(serverData);
    const service = makeUiContributions({
      rows: () => [good, panels],
      looped: () => false,
      readUi: (r) => (reads++, stored(r)),
      served: SERVED,
    });
    const a = await run(service.forProject(P, () => true, CONSOLE));
    expect(a.plugins).toEqual([{ id: "@acme/brand", version: "1.0.0", kinds: ["ui.themes", "ui.layouts"], ui }]);
    expect(reads).toBe(2);
    // An answer missing a version that failed to read is not kept: the next ask reads it again (only it).
    await run(service.forProject(Q, () => true, CONSOLE));
    expect(reads).toBe(3);
  });
});
