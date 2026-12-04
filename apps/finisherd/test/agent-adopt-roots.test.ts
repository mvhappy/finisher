// Adopting `${folder:<id>}` and `${library:<id>}` allows (#687 P5; owner questions 1-4 as
// recommended): a root line is adoptable only when its root is mapped on this server, and is then
// recorded with the root's binding; the trust is bound to the roots as listed (`rootsHash`), an
// older client (no `expectedRootsHash`) adopts no root line. A record whose binding no longer
// matches counts as no record: the next trust adopts the line again and replaces it. Old servers
// skip a root entry as `invalid`, keep it on rewrite and remove it by id; agent migration 0020.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, ListedRule } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { manualClock } from "../src/agent/clock.ts";
import { adoptionBlock, ruleLine, skippedLines } from "../src/agent/console-rules.ts";
import { folderRoot, libraryRoot, type MappedRoot, rootBinding, serverRoots } from "../src/agent/portable-roots.ts";
import { REMEMBERED_FILE } from "../src/agent/remembered-file.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { LayeredRules } from "../src/agent/rules.ts";
import { encodeRemembered, parsedRules, withoutEntry, withRemembered } from "../src/agent/rules-file.ts";
import { rulesHandlers } from "../src/agent/rules-rpc.ts";
import "../src/agent/store.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { CONTROL_CHAINS } from "../src/control/migrations.ts";
import { AGENT_MIGRATIONS } from "../src/control/migrations/agent/index.ts";
import { LinkedFolders } from "../src/media/linked-folders.ts";

const P = "P1";
const F1 = "01hzx8k3q9v7m2n4p6r8s0t1w3";
const L1 = "01hzx8k3q9v7m2n4p6r8s0t1w5";
const FA = `tool:Read(\${folder:${F1}}/a.mov)`;
const LX = `tool:Read(\${library:${L1}}/x.mov)`;
const PERSON = { kind: "console", id: "owner", subject: "owner", scopes: [], projects: "*", branches: "*", human: true } as const;
const AGENT = { kind: "agent", id: "S1", scopes: [], projects: "*", branches: "*" } as const;
const T0 = 1_794_571_200_000;

let base: string;
let proj: string;
let control: ControlStore;
let ruleStore: RuleStore;
let mapped: MappedRoot[];
let principal: object;

const F_NAS = () => folderRoot({ id: F1, root: join(base, "nas"), rootKey: join(base, "nas") });
const F_NAS2 = () => folderRoot({ id: F1, root: join(base, "nas2"), rootKey: join(base, "nas2") });
const L_LIB = () => libraryRoot({ id: L1, root: join(base, "lib"), rootKey: join(base, "lib"), volume: { key: "v1" }, state: "online" });

beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), "agent-adopt-roots-"));
  proj = join(base, "proj");
  mkdirSync(proj, { recursive: true });
  const data = join(base, "B");
  mkdirSync(data);
  control = openControlStore(data, { serverId: "B", checkpoint: false });
  ruleStore = new RuleStore(control.db);
  mapped = [F_NAS()];
  principal = PERSON;
});

afterEach(async () => {
  await control.close();
  rmSync(base, { recursive: true, force: true });
});

const rules = () => new LayeredRules({ serverData: join(base, "B"), store: ruleStore, roles: new Map(), dirOf: () => proj, roots: { roots: () => mapped } });
const handlers = () =>
  rulesHandlers({
    guard: (_tag: string, self: unknown) => self,
    store: { get: () => undefined },
    rules: rules(),
    ruleStore,
    audit: { append: () => undefined },
    clock: manualClock(T0),
    roles: new Map(),
    dirOf: (id: string) => (id === P ? proj : undefined),
    principalOf: () => principal,
  } as never);
type Listing = { rules: ListedRule[]; rulesHash?: string; rememberedHash?: string; rootsHash?: string };
const run = <A>(e: unknown) => Effect.runSync(e as Effect.Effect<A, FinError>);
const fail = (e: unknown) => Effect.runSync(Effect.flip(e as Effect.Effect<unknown, FinError>));
const list = () => run<Listing>(handlers()["agent.rules.list"]({ projectId: P }, {}));
const listedOf = (id: string) => list().rules.find((r) => r.id === id);
const shown = (l: Listing, roots = true) => ({
  expectedRememberedHash: l.rememberedHash!,
  expectedAdopt: l.rules.filter((r) => r.adoptable === true).map((r) => r.id),
  ...(roots && l.rootsHash !== undefined ? { expectedRootsHash: l.rootsHash } : {}),
});
const trustCall = (o: object) => handlers()["agent.project.trust"]({ projectId: P, expectedHash: list().rulesHash!, ...o }, {});
const trust = (roots = true) => run<{ adoptedTotal?: number }>(trustCall(shown(list(), roots)));
const allow = (id: string, command: string) => ({ id, effect: "allow", command });
const write = (portable: unknown[], entries: unknown[] = []) => writeFileSync(join(proj, REMEMBERED_FILE), encodeRemembered({ version: 1, rules: entries, portable }));
const records = () => control.db.prepare("SELECT ruleId, command, origin, rootBinding FROM agent_remembered WHERE layer = 'project' ORDER BY ruleId").all();
const remove = (id: string) => run<{ removed: boolean; declined?: true }>(handlers()["agent.rules.remove"]({ id }, {}));

describe("what is adoptable", () => {
  test("a root allow only when its root is mapped here; an unmapped one is listed so and counted by the trust prompt", () => {
    write([allow("f", FA), allow("l", LX), allow("p", "tool:Read(${project}/a.md)")]);
    const l = list();
    expect(Object.fromEntries(l.rules.filter((r) => r.source === REMEMBERED_FILE).map((r) => [r.id, [r.adoptable === true, r.rootState]]))).toEqual({ f: [true, undefined], l: [false, "unmapped"], p: [true, undefined] });
    // The root's path on this server, for people only.
    expect(listedOf("f")?.rootPath).toBe(join(base, "nas"));
    principal = AGENT;
    expect(listedOf("f")?.rootPath).toBeUndefined();
    principal = PERSON;
    const block = adoptionBlock(l.rules, l.rootsHash).text!;
    expect(block).toContain("1 name a folder or library not mapped here (`finisherd folder map <id> <dir>`, or a `library.add` request with that `id`)");
    // Root lines in their own block, each with its root's path here.
    expect(block).toContain(`folder ${F1} (${join(base, "nas")} on this server)`);
    expect(ruleLine(listedOf("l")!)).toContain(`[library ${L1}: not mapped here, applies to nothing]`);
  });
  test("the listing hashes the roots its root lines name; none without one", () => {
    write([allow("p", "tool:Read(${project}/a.md)")]);
    expect(list().rootsHash).toBe("none");
    write([allow("f", FA)]);
    const h = list().rootsHash!;
    expect(h).toMatch(/^sha256:[0-9a-f]{64}$/);
    mapped = [F_NAS2()];
    expect(list().rootsHash).not.toBe(h);
  });
});

describe("adoption at trust", () => {
  test("adopted with the root's binding; it then lifts (listed remembered)", () => {
    write([allow("f", FA), allow("p", "tool:Read(${project}/a.md)")]);
    expect(trust().adoptedTotal).toBe(2);
    expect(records()).toEqual([
      { ruleId: "f", command: FA, origin: "adopt", rootBinding: rootBinding(F_NAS()) },
      { ruleId: "p", command: "tool:Read(${project}/a.md)", origin: "adopt", rootBinding: null },
    ]);
    expect(listedOf("f")).toMatchObject({ remembered: true, origin: "adopt" });
  });
  test("a roots hash changed since the listing is refused and nothing changes", () => {
    write([allow("f", FA)]);
    const l = list();
    mapped = [F_NAS2()];
    const e = fail(trustCall(shown(l)));
    expect([e.code, e.details]).toEqual(["INVALID_REQUEST", expect.objectContaining({ field: "expectedRootsHash", reason: "changed" })]);
    expect(ruleStore.trustOf(P)).toBeUndefined();
    expect(records()).toEqual([]);
  });
  test("an older client (no expectedRootsHash) adopts no root line, the others still", () => {
    write([allow("f", FA), allow("p", "tool:Read(${project}/a.md)")]);
    expect(trust(false).adoptedTotal).toBe(1);
    expect(records()).toEqual([{ ruleId: "p", command: "tool:Read(${project}/a.md)", origin: "adopt", rootBinding: null }]);
    expect(listedOf("f")).toMatchObject({ adoptable: true });
  });
  test("a record voided by a remap is adoptable again; the trust replaces it with the new binding", () => {
    write([allow("f", FA)]);
    ruleStore.trust(P, "none", "console:owner", 1);
    ruleStore.remembered({ ruleId: "f", layer: "project", projectId: P, effect: "allow", command: FA, approvalId: "01APPROVAL", createdAt: 1, file: "remembered", rootBinding: rootBinding(F_NAS()) });
    expect(listedOf("f")).toMatchObject({ remembered: true });
    mapped = [F_NAS2()];
    expect(listedOf("f")).toMatchObject({ adoptable: true, rootState: "changed" });
    expect(trust().adoptedTotal).toBe(1);
    expect(records()).toEqual([{ ruleId: "f", command: FA, origin: "adopt", rootBinding: rootBinding(F_NAS2()) }]);
    expect(listedOf("f")).toMatchObject({ remembered: true, origin: "adopt" });
    expect(listedOf("f")?.rootState).toBeUndefined();
  });
  test("a declined root line stays declined", () => {
    write([allow("f", FA)]);
    trust();
    expect(remove("f")).toEqual({ removed: false, declined: true });
    expect(listedOf("f")).toMatchObject({ declined: true });
    expect(trust().adoptedTotal).toBe(0);
    expect(records()).toEqual([]);
  });
  test("an unmapped root line is never adopted, even shown by id", () => {
    write([allow("l", LX)]);
    const l = list();
    expect(run<{ adoptedTotal?: number }>(trustCall({ ...shown(l), expectedAdopt: ["l"] })).adoptedTotal).toBe(0);
    mapped = [F_NAS(), L_LIB()];
    expect(trust().adoptedTotal).toBe(1);
  });
});

describe("old servers and the store", () => {
  test("an old server (P4's decoder) reads a root entry as invalid, keeps it on rewrite, removes it by id", () => {
    // Copied verbatim from the P4 merge (458245c27): `PortableShape`'s pattern, which the decoder of its `portable` list applies.
    const SHAPE_P4 = /^tool:[A-Za-z0-9_.:@-]+\(\$\{(?:project|workspace)\}(?:\/(?![. ]*(?:\/|\)$))[A-Za-z0-9_.:@*() -]*[A-Za-z0-9_:@*()-])+\)$/;
    for (const c of [FA, LX]) expect(SHAPE_P4.test(c), c).toBe(false);
    write([allow("f", FA), { id: "d", effect: "deny", command: LX }]);
    const bytes = encodeRemembered({ version: 1, rules: [], portable: [allow("f", FA), { id: "d", effect: "deny", command: LX }] });
    // A rewrite (another remember) keeps the lines it does not read; `rm <id> --project` takes one out.
    const next = parsedRules(withRemembered(bytes, [], { field: "remember", instead: "", file: REMEMBERED_FILE }, [allow("n", "tool:Read(${project}/n.md)")]))!;
    const portable = (j: unknown) => (j as { portable: unknown[] }).portable;
    expect(portable(next)).toHaveLength(3);
    expect(portable(next)).toEqual(expect.arrayContaining([allow("f", FA), { id: "d", effect: "deny", command: LX }, allow("n", "tool:Read(${project}/n.md)")]));
    expect(portable(withoutEntry(next as never, "d"))).toEqual(expect.arrayContaining([allow("f", FA), allow("n", "tool:Read(${project}/n.md)")]));
    expect(portable(withoutEntry(next as never, "d"))).toHaveLength(2);
    expect(skippedLines([{ id: "x", reason: "refusedSegment", effect: "deny", command: `tool:Read(\${folder:${F1}}/a:b)` }])[0]).toContain(`<absolute path of folder ${F1}>/a:b`);
  });
  test("agent migration 0020 adds a nullable rootBinding; format 20 or later, readers from 15", () => {
    const db = new DatabaseSync(":memory:");
    for (const m of AGENT_MIGRATIONS.filter((m) => m.n < 20)) m.up(db);
    db.prepare("INSERT INTO agent_remembered (ruleId, layer, projectId, sessionId, effect, command, approvalId, createdAt, file) VALUES ('old', 'project', 'P', NULL, 'allow', 'checkpoint', 'A', 1, 'remembered')").run();
    AGENT_MIGRATIONS.find((m) => m.n === 20)!.up(db);
    db.prepare("INSERT INTO agent_remembered (ruleId, layer, projectId, sessionId, effect, command, approvalId, createdAt, file, rootBinding) VALUES ('new', 'project', 'P', NULL, 'allow', ?, 'A', 1, 'remembered', 'b')").run(FA);
    expect(db.prepare("SELECT ruleId, rootBinding FROM agent_remembered ORDER BY ruleId").all()).toEqual([
      { ruleId: "new", rootBinding: "b" },
      { ruleId: "old", rootBinding: null },
    ]);
    // Additive, so 0020 left readers from 15; agent 0022 (8J Task 5) raised them to 22, agent 0023 (8J Task 4) to 23, agent 0025 (8J Task 12) to 25.
    expect(CONTROL_CHAINS.get("agent")).toMatchObject({ minReaderVersion: 25 });
    expect(CONTROL_CHAINS.get("agent")!.formatVersion).toBeGreaterThanOrEqual(20);
    db.close();
  });
  test("over the server's registry: a registered folder maps the id, a remap through media.folder.map changes its binding", async () => {
    const folders = new LinkedFolders(control.db);
    const libs = [{ id: L1, root: "/lib", rootKey: "/lib", volume: { key: "v1" }, state: "offline" }];
    const registry = serverRoots(() => folders.list(), () => libs);
    const [a, b] = ["fa", "fb"].map((d) => (mkdirSync(join(base, d)), realpathSync.native(join(base, d))));
    await Effect.runPromise(folders.map({ id: F1, root: a }, { kind: "console", id: "owner" }));
    const first = registry.roots();
    expect(first.map((r) => [r.kind, r.id, r.names])).toEqual([["library", L1, false], ["folder", F1, true]]);
    await Effect.runPromise(folders.map({ id: F1.toUpperCase(), root: b }, { kind: "console", id: "owner" }));
    expect(rootBinding(registry.roots()[1]!)).not.toBe(rootBinding(first[1]!));
    await Effect.runPromise(folders.map({ id: F1, root: a }, { kind: "console", id: "owner" }));
    expect(rootBinding(registry.roots()[1]!)).toBe(rootBinding(first[1]!));
  });
  test("the binding is a digest of kind, id, root, root key and a library's volume, never a path", () => {
    const b = rootBinding(F_NAS());
    expect(b).toMatch(/^[0-9a-f]{64}$/);
    expect(b).not.toContain("nas");
    expect(rootBinding(F_NAS2())).not.toBe(b);
    // Another root under the same key is another mapping (P5 review: keys are normalised).
    expect(rootBinding(folderRoot({ id: F1, root: "/elsewhere", rootKey: join(base, "nas") }))).not.toBe(b);
    expect(rootBinding(L_LIB())).not.toBe(rootBinding(libraryRoot({ id: L1, root: join(base, "lib"), rootKey: join(base, "lib"), volume: { key: "v2" }, state: "online" })));
    expect(rootBinding(L_LIB())).toBe(rootBinding(libraryRoot({ id: L1, root: join(base, "lib"), rootKey: join(base, "lib"), volume: { key: "v1" }, state: "offline" })));
  });
});
