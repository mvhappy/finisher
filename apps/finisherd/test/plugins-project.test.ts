// `plugin.project.set` and `plugin.project.list` (8I Task 11a; plugins-first-class §4.6, §4.8): a
// person's own per-project switch, kept in `control.db` and audited; why each plugin is or is not
// offered in a project; pins untouched. And the project file's `recommend` (fc §4.6 part 3): a
// person's trust of the file records `pluginSuggestion` review items labelled as the project
// file's, never for an installed plugin and never a plan, superseded once the file's
// `customiseHash` is no longer trusted. Pure: no server, no native module.

import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import type { FinError, Principal } from "@finisher/contracts";
import { KERNEL_KEYS } from "@finisher/contracts/customise-keys";
import { Effect, Exit } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import type { AuditInput } from "../src/control/audit.ts";
import { customise0001 } from "../src/control/migrations/customise/0001.ts";
import { plugins0013 } from "../src/control/migrations/plugins/0013.ts";
import { reviews0001 } from "../src/control/migrations/reviews/0001.ts";
import { reviews0002 } from "../src/control/migrations/reviews/0002.ts";
import { reviews0003 } from "../src/control/migrations/reviews/0003.ts";
import { reviews0004 } from "../src/control/migrations/reviews/0004.ts";
import { reviews0005 } from "../src/control/migrations/reviews/0005.ts";
import { Enablement } from "../src/customise/offered.ts";
import { PROJECT_CUSTOMISE_FILE, ProjectFiles } from "../src/customise/project-file.ts";
import type { Snapshot } from "../src/customise/types.ts";
import { projectHandlers } from "../src/plugins/project-handlers.ts";
import { PluginProjects } from "../src/plugins/project-store.ts";
import type { ControlStore } from "../src/control/db.ts";
import { ReviewStore } from "../src/reviews/store.ts";
import { projectFileSuggestions } from "../src/reviews/suggestions.ts";

const P = "01P00000000000000000000001";
const OWNER: Principal = { kind: "console", id: "owner", scopes: ["plugin.admin", "plugin.read"], projects: "*", branches: "*", human: true } as unknown as Principal;
const AGENT: Principal = { kind: "agent", id: "01AGENT0000000000000000001", scopes: ["plugin.read"], projects: "*", branches: "*", human: false } as unknown as Principal;

let tmp: string;
let dir: string;
let db: DatabaseSync;
let trust: Map<string, string>;
let audit: AuditInput[];

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "fin-plugin-project-"));
  dir = join(tmp, "P");
  mkdirSync(dir);
  trust = new Map();
  audit = [];
  db = new DatabaseSync(":memory:");
  for (const m of [plugins0013, customise0001, reviews0001, reviews0002, reviews0003, reviews0004, reviews0005]) m.up(db);
});
afterEach(() => {
  db.close();
  rmSync(tmp, { recursive: true, force: true });
});

const control = () => ({ db, tx: <T>(f: () => T) => f() }) as unknown as ControlStore;
const files = () => new ProjectFiles({ dirOf: (id) => (id === P ? dir : undefined), trustOf: (id) => (trust.has(id) ? { customiseHash: trust.get(id)! } : undefined) });
const snapshot = (over: Partial<Snapshot>): Snapshot => ({ kernel: KERNEL_KEYS, packs: [], server: {}, user: {}, managed: {}, activeProfiles: [], ...over });
const ROWS = [
  { id: "@a/tools", enabled: true, state: "active" },
  { id: "@b/pack", enabled: true, state: "active" },
  { id: "@c/off", enabled: false, state: "active" },
];

function harness() {
  const people = new PluginProjects({ db }, () => 1234);
  const enablement = new Enablement({
    sources: { build: async (projectId, at = {}) => ({ snapshot: snapshot({ managed: { forbid: { plugins: ["@b/*"] } }, ...(projectId === undefined ? {} : { project: { trusted: at.dir === undefined ? null : files().layer(projectId, at.dir).trusted([]) } }) }), problems: [] }) },
    rows: () => ROWS,
    people,
  });
  const h = projectHandlers({
    guard: (_tag, self) => self,
    enablement,
    people,
    installed: (id) => ROWS.some((r) => r.id === id),
    principalOf: (o) => (o as { principal: Principal }).principal,
    presentOf: (o) => (o as { present?: boolean }).present === true,
    authorizedDir: (_o, id) => (id === P ? dir : undefined),
    audit: { append: (r) => void audit.push(r) },
  });
  return { h, people, enablement };
}
const person = { principal: OWNER, present: true };
const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const failure = async (e: Effect.Effect<unknown, FinError>): Promise<FinError> => {
  const exit = await Effect.runPromiseExit(e);
  if (Exit.isSuccess(exit)) throw new Error("expected a failure");
  return (exit.cause.reasons.find((r) => r._tag === "Fail") as unknown as { error: FinError }).error;
};

describe("plugin.project.set and list", () => {
  test("list_explains_why", async () => {
    const { h } = harness();
    writeFileSync(join(dir, PROJECT_CUSTOMISE_FILE), JSON.stringify({ plugins: { disable: ["@a/tools"] } }));
    trust.set(P, files().state(P, []).customiseHash!);
    await run(h["plugin.project.set"]({ projectId: P, id: "@a/tools", enabled: false }, person));
    const { plugins } = await run(h["plugin.project.list"]({ projectId: P }, person));
    expect(plugins).toEqual([
      { id: "@a/tools", offered: false, narrowedBy: [{ by: "projectFile" }, { by: "person" }], person: { enabled: false, setBy: "console:owner", setAt: 1234 } },
      { id: "@b/pack", offered: false, narrowedBy: [{ by: "managed" }] },
      { id: "@c/off", offered: false, narrowedBy: [{ by: "server" }] },
    ]);
  });

  test("set records the person's switch, audited, and answers the entry", async () => {
    const { h, people } = harness();
    const off = await run(h["plugin.project.set"]({ projectId: P, id: "@a/tools", enabled: false }, person));
    expect(off).toEqual({ projectId: P, pluginProject: { id: "@a/tools", offered: false, narrowedBy: [{ by: "person" }], person: { enabled: false, setBy: "console:owner", setAt: 1234 } } });
    const on = await run(h["plugin.project.set"]({ projectId: P, id: "@a/tools", enabled: true }, person));
    expect(on.pluginProject.offered).toBe(true);
    expect(people.rows(P)).toEqual([{ pluginId: "@a/tools", enabled: true, by: "console:owner", at: 1234 }]);
    expect(audit.map((a) => [a.kind, a.outcome, a.details])).toEqual([
      ["plugin.disable", "ok", { rpc: "plugin.project.set", pluginId: "@a/tools", projectId: P }],
      ["plugin.enable", "ok", { rpc: "plugin.project.set", pluginId: "@a/tools", projectId: P }],
    ]);
  });

  test("set is a person's, of an installed plugin", async () => {
    const { h, people } = harness();
    const agent = await failure(h["plugin.project.set"]({ projectId: P, id: "@a/tools", enabled: false }, { principal: AGENT }));
    expect(agent.code).toBe("SCOPE_DENIED");
    expect(agent.details).toMatchObject({ reason: "humanOnly" });
    const missing = await failure(h["plugin.project.set"]({ projectId: P, id: "@z/none", enabled: false }, person));
    expect(missing.code).toBe("PLUGIN_NOT_INSTALLED");
    expect(people.rows(P)).toEqual([]);
    expect(audit).toEqual([]);
  });

  test("pins_untouched_by_disable", async () => {
    const { h } = harness();
    // A pin of the `customise` chain and every other table: the switch writes `plugin_project` alone.
    db.prepare("INSERT INTO customise_pins (layer, projectId, kind, id, sha256, pinnedBy, pinnedAt) VALUES ('user', ?, 'profile', '@a/tools:p', 'sha256:x', 'console:owner', 1)").run(P);
    const tables = (db.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name != 'plugin_project'").all() as Array<{ name: string }>).map((t) => t.name);
    const dump = () => Object.fromEntries(tables.map((t) => [t, db.prepare(`SELECT * FROM "${t}"`).all()]));
    const before = dump();
    await run(h["plugin.project.set"]({ projectId: P, id: "@a/tools", enabled: false }, person));
    expect(dump()).toEqual(before);
  });
});

describe("the project file's recommendations", () => {
  const ids = (store: ReviewStore) =>
    store
      .list(P, { kind: "pluginSuggestion" })
      .map((i) => [(i.subject as { pluginId: string }).pluginId, i.state, i.requestedBy.principal])
      .sort();

  test("project_file_recommend_becomes_plugin_suggestion", () => {
    const store = new ReviewStore(control(), () => 1000);
    const s = projectFileSuggestions(store);
    s.record(P, ["@x/new", "@a/tools", "@x/new"], "sha256:aaa", (id) => id === "@a/tools");
    expect(ids(store)).toEqual([["@x/new", "open", "system:projectFile"]]);
    const item = store.list(P, { kind: "pluginSuggestion" })[0]!;
    expect(item.summary).toContain(PROJECT_CUSTOMISE_FILE);
    // A second trust of the same file adds nothing.
    s.record(P, ["@x/new"], "sha256:aaa", () => false);
    expect(ids(store)).toHaveLength(1);
  });

  test("stale_project_file_recommendations_superseded", () => {
    const store = new ReviewStore(control(), () => 1000);
    const s = projectFileSuggestions(store);
    s.record(P, ["@x/one", "@x/two"], "sha256:aaa", () => false);
    // Trusted as before: nothing changes.
    s.stale(P, "sha256:aaa");
    expect(ids(store).map((r) => r[1])).toEqual(["open", "open"]);
    // The file (or its profile) changed, or the trust went: every item it made is superseded.
    s.stale(P, undefined);
    expect(ids(store).map((r) => r[1])).toEqual(["superseded", "superseded"]);
    // A new trust records the new file's, and supersedes the older file's still open.
    s.record(P, ["@x/one"], "sha256:bbb", () => false);
    s.record(P, ["@x/three"], "sha256:ccc", () => false);
    expect(ids(store).filter((r) => r[1] === "open")).toEqual([["@x/three", "open", "system:projectFile"]]);
  });
});
