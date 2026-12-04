// Adoption at trust (#687 P2; owner decisions 2026-11-25 Q3/Q4, design comment 7184 part B): a
// person trusting a project on this server adopts every adoptable allow of its
// `finisher.remembered.json` (an exact allow of either list that this server holds no record of,
// that the person has not declined here, and, in `rules`, one the project-scope write would take:
// no host path, no shell text), bound to the file's hash as listed (`expectedRememberedHash`). An
// adopted allow lifts as this server's own remembered allow does; `agent rules rm <id>` declines it
// here (the line stays for others), `rm --project` takes it out for everyone.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, ListedRule, Rule } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { ruleRef } from "../src/agent/audit-rule.ts";
import { adoptable } from "../src/agent/adopt.ts";
import { manualClock } from "../src/agent/clock.ts";
import { REMEMBERED_FILE } from "../src/agent/remembered-file.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { LayeredRules, NOTHING_RESOLVED, RuleSet } from "../src/agent/rules.ts";
import { encodeRemembered } from "../src/agent/rules-file.ts";
import { rulesHandlers } from "../src/agent/rules-rpc.ts";
import "../src/agent/store.ts";
import { hashOf, NO_FILE, RULES_FILE } from "../src/agent/trust.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { CONTROL_CHAINS } from "../src/control/migrations.ts";
import { AGENT_MIGRATIONS } from "../src/control/migrations/agent/index.ts";

const P = "P1";
const PORTABLE_A = "tool:Read(${project}/docs/a.md)";
const PERSON = { kind: "console", id: "owner", scopes: [], projects: "*", branches: "*", human: true } as const;
const T0 = 1_794_571_200_000;

let base: string;
let proj: string;
let control: ControlStore;
let ruleStore: RuleStore;
let rules: LayeredRules;
let audits: Array<{ kind: string; details: Record<string, unknown> }>;
let clock: ReturnType<typeof manualClock>;

beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), "agent-adopt-"));
  proj = join(base, "proj");
  mkdirSync(join(proj, "docs"), { recursive: true });
  const data = join(base, "B");
  mkdirSync(data);
  control = openControlStore(data, { serverId: "B", checkpoint: false });
  ruleStore = new RuleStore(control.db);
  rules = new LayeredRules({ serverData: data, store: ruleStore, roles: new Map(), dirOf: () => proj });
  audits = [];
  clock = manualClock(T0);
});

afterEach(async () => {
  await control.close();
  rmSync(base, { recursive: true, force: true });
});

const handlers = () =>
  rulesHandlers({
    guard: (_tag: string, self: unknown) => self,
    store: { get: () => undefined },
    rules,
    ruleStore,
    audit: { append: (e: { kind: string; details: Record<string, unknown> }) => void audits.push(e) },
    clock,
    roles: new Map(),
    dirOf: (id: string) => (id === P ? proj : undefined),
    principalOf: () => PERSON,
  } as never);
type Listing = { rules: ListedRule[]; rulesHash?: string; rememberedHash?: string };
type Trusted = { rulesHash: string; rulesTotal: number; adoptedTotal?: number; rememberedHash?: string; trustedAt: number };
const run = <A>(e: unknown) => Effect.runSync(e as Effect.Effect<A, FinError>);
const fail = (e: unknown) => Effect.runSync(Effect.flip(e as Effect.Effect<unknown, FinError>));
const list = () => run<Listing>(handlers()["agent.rules.list"]({ projectId: P }, {}));
const trustCall = (o: { expectedRememberedHash?: string; expectedAdopt?: readonly string[] } = {}) => handlers()["agent.project.trust"]({ projectId: P, expectedHash: list().rulesHash!, ...o }, {});
/** What the console sends after showing listing `l`: its hash and the ids it showed as adoptable. */
const shownOf = (l: ReturnType<typeof list>) => ({ expectedRememberedHash: l.rememberedHash!, expectedAdopt: l.rules.filter((r) => r.adoptable === true).map((r) => r.id) });
/** A trust bound to the remembered file as listed now (what the console sends when it showed it). */
const trust = () => run<Trusted>(trustCall(shownOf(list())));
const remove = (id: string, projectId?: string) => run<{ removed: boolean; declined?: true; forgotten?: true }>(handlers()["agent.rules.remove"]({ id, ...(projectId === undefined ? {} : { projectId }) }, {}));
const decide = (command: string) => {
  const l = rules.layers({ projectIds: [P] });
  return new RuleSet(l.rules, l.lifts).decide([command], undefined, NOTHING_RESOLVED).effect;
};
const ask = (command: string) => ruleStore.add({ id: `ask-${command}`, effect: "ask", command, projectId: P, source: "agent.rules.add", createdAt: 1 });
const allow = (id: string, command: string) => ({ id, effect: "allow", command });
const rememberedFile = () => join(proj, REMEMBERED_FILE);
const write = (entries: unknown[], portable: unknown[] = []) => writeFileSync(rememberedFile(), encodeRemembered({ version: 1, rules: entries, portable }));
const listedOf = (id: string) => list().rules.find((r) => r.id === id);
const records = () => control.db.prepare("SELECT ruleId, command, file, origin, adoptedBy, approvalId FROM agent_remembered WHERE layer = 'project' ORDER BY ruleId").all();
const declinedRows = () => control.db.prepare("SELECT projectId, ruleId, command, by FROM agent_adoption_declined ORDER BY ruleId").all();
const remembered = (r: Partial<Rule> & Pick<Rule, "command">): Rule => ({ id: "x", effect: "allow", layer: "project", source: REMEMBERED_FILE, createdAt: 0, ...r });

describe("what is adoptable", () => {
  test("the predicate: exact allows of the remembered file the project-scope write would take, and every portable allow", () => {
    const cases: Array<[Partial<Rule> & Pick<Rule, "command">, boolean]> = [
      [{ command: PORTABLE_A }, true],
      [{ command: "tool:Read(${workspace}/notes/a.md)" }, true],
      [{ command: "tool:Read(${workspace}/notes/*.md)" }, false],
      [{ command: "tool:Read(${workspace}/notes/a.md)", effect: "deny" }, false],
      [{ command: "checkpoint" }, true],
      [{ command: "fin:render.start" }, true],
      [{ command: "plugin:@acme/tool" }, true],
      [{ command: "rpc:history.checkpoint" }, true],
      [{ command: "tool:Read(/etc/hosts)" }, false],
      [{ command: "tool:Read(C:/Users/me/a.txt)" }, false],
      [{ command: "tool:Bash(ls)" }, false],
      [{ command: "tool:shell(make test)" }, false],
      [{ command: "tool:Bash(${project}/usr/bin/curl x)" }, false],
      [{ command: "tool:shell(${project}/a)" }, false],
      [{ command: "tool:mcp__fs__read(docs/a.md)" }, false],
      [{ command: "tool:mcp__notes__list(all)" }, true],
      [{ command: "checkpoint", effect: "deny" }, false],
      [{ command: "checkpoint", effect: "ask" }, false],
      [{ command: "checkpoint.*" }, false],
      [{ command: "tool:Read" }, false],
      [{ command: "checkpoint", where: { mode: "draft" } }, false],
      [{ command: "checkpoint", source: RULES_FILE }, false],
      [{ command: "checkpoint", layer: "local" }, false],
    ];
    for (const [r, want] of cases) expect(adoptable(remembered(r)), JSON.stringify(r)).toBe(want);
  });

  test("listed: adoptable lines say so, the rest do not; the listing gives the file's hash, none without one", () => {
    expect(list().rememberedHash).toBe(NO_FILE);
    write([allow("a", "checkpoint"), allow("h", "tool:Read(/etc/hosts)"), allow("s", "tool:Bash(ls)"), { id: "d", effect: "deny", command: "export" }], [allow("p", PORTABLE_A), allow("w", "tool:Read(${workspace}/notes/a.md)")]);
    const l = list();
    expect(l.rememberedHash).toBe(hashOf(readFileSync(rememberedFile())));
    const flags = Object.fromEntries(l.rules.filter((r) => r.source === REMEMBERED_FILE).map((r) => [r.id, r.adoptable === true]));
    expect(flags).toEqual({ a: true, h: false, s: false, d: false, p: true, w: true });
  });
});

describe("adoption at trust", () => {
  test("a trust without the remembered hash (an older client) adopts nothing", () => {
    ask("checkpoint");
    write([allow("a", "checkpoint")]);
    const r = run<Trusted>(trustCall());
    expect(r.adoptedTotal).toBe(0);
    expect(records()).toEqual([]);
    expect(decide("checkpoint")).toBe("ask");
    expect(listedOf("a")).toMatchObject({ adoptable: true, applies: true });
  });

  test("with the hash it adopts every adoptable allow, which then lifts a matching ask; audited", () => {
    ask("checkpoint");
    ask("render");
    write([allow("a", "checkpoint"), allow("h", "tool:Read(/etc/hosts)"), allow("s", "tool:Bash(ls)"), { id: "d", effect: "deny", command: "export" }], [allow("p", PORTABLE_A)]);
    const hash = list().rememberedHash!;
    const r = trust();
    expect(r).toMatchObject({ adoptedTotal: 2, rememberedHash: hash, rulesTotal: 0, rulesHash: NO_FILE });
    expect(records()).toEqual([
      { ruleId: "a", command: "checkpoint", file: "remembered", origin: "adopt", adoptedBy: "console:owner", approvalId: `adopt:${T0}` },
      { ruleId: "p", command: PORTABLE_A, file: "remembered", origin: "adopt", adoptedBy: "console:owner", approvalId: `adopt:${T0}` },
    ]);
    expect([decide("checkpoint"), decide("render"), decide("export")]).toEqual(["allow", "ask", "deny"]);
    expect(listedOf("a")).toMatchObject({ remembered: true, origin: "adopt", applies: true });
    expect(listedOf("a")?.adoptable).toBeUndefined();
    expect(listedOf("h")?.adoptable).toBeUndefined();
    expect(audits.find((a) => a.kind === "agent.project.trust")?.details).toEqual({ rpc: "agent.project.trust", projectId: P, rulesHash: NO_FILE, rememberedHash: hash, adopted: 2 });
    expect(audits.filter((a) => a.kind === "agent.rule.add").map((a) => a.details)).toEqual([
      { rpc: "agent.project.trust", ruleRef: ruleRef("a"), layer: "project", value: "allow", projectId: P, from: "adopt" },
      { rpc: "agent.project.trust", ruleRef: ruleRef("p"), layer: "project", value: "allow", projectId: P, from: "adopt" },
    ]);
  });

  test("a remembered file changed since it was listed is refused, and nothing changes: no trust, no record", () => {
    write([allow("a", "checkpoint")]);
    const seen = list().rememberedHash!;
    write([allow("a", "checkpoint"), allow("b", "render")]);
    const e = fail(trustCall({ expectedRememberedHash: seen }));
    expect([e.code, e.details]).toEqual(["INVALID_REQUEST", expect.objectContaining({ field: "expectedRememberedHash", reason: "changed", rememberedHash: hashOf(readFileSync(rememberedFile())) })]);
    expect(ruleStore.trustOf(P)).toBeUndefined();
    expect(records()).toEqual([]);
    expect(audits).toEqual([]);
  });

  test("the trust is atomic: a record that fails to insert leaves no trust and no record", () => {
    write([allow("a", "checkpoint"), allow("b", "render")]);
    const real = ruleStore.adopt.bind(ruleStore);
    let calls = 0;
    const spy = vi.spyOn(ruleStore, "adopt").mockImplementation((...args) => {
      if (++calls === 2) throw new Error("disk full");
      return real(...args);
    });
    expect(() => trust()).toThrow();
    spy.mockRestore();
    expect(ruleStore.trustOf(P)).toBeUndefined();
    expect(records()).toEqual([]);
    expect(audits).toEqual([]);
  });

  test("a line this server already proves is not recorded again; an id this server holds a rules-file record of is skipped", () => {
    ask("checkpoint");
    ask("export");
    // This server's own remember of `a`, and a legacy rules-file record of the id `c`.
    ruleStore.remembered({ ruleId: "a", layer: "project", projectId: P, effect: "allow", command: "checkpoint", approvalId: "01APPROVAL", createdAt: 1, file: "remembered" });
    writeFileSync(join(proj, RULES_FILE), JSON.stringify({ rules: [{ id: "c", effect: "allow", command: "render" }] }));
    ruleStore.remembered({ ruleId: "c", layer: "project", projectId: P, effect: "allow", command: "render", approvalId: "01LEGACY", createdAt: 1 });
    write([allow("a", "checkpoint"), allow("c", "export")]);
    expect(listedOf("a")?.adoptable).toBeUndefined();
    expect(list().rules.find((r) => r.id === "c" && r.source === REMEMBERED_FILE)?.adoptable).toBeUndefined();
    expect(trust().adoptedTotal).toBe(0);
    expect(listedOf("a")).toMatchObject({ remembered: true });
    expect(listedOf("a")?.origin).toBeUndefined();
    expect(records()).toEqual([
      { ruleId: "a", command: "checkpoint", file: "remembered", origin: "remember", adoptedBy: null, approvalId: "01APPROVAL" },
      { ruleId: "c", command: "render", file: "rules", origin: "remember", adoptedBy: null, approvalId: "01LEGACY" },
    ]);
    // The remembered file's `c` lifts nothing: the record is the rules file's.
    expect(decide("export")).toBe("ask");
  });

  test("a trust adopts only what the listing showed adoptable: an id whose stale rules-file record the trust prunes is not adopted until the next trust (review B1)", () => {
    ask("export");
    // This server's own legacy remember of `x` in the rules file, trusted.
    writeFileSync(join(proj, RULES_FILE), JSON.stringify({ rules: [{ id: "x", effect: "allow", command: "render" }] }));
    ruleStore.remembered({ ruleId: "x", layer: "project", projectId: P, effect: "allow", command: "render", approvalId: "01LEGACY", createdAt: 1, file: "rules" });
    trust();
    // Someone takes `x` out of the rules file and writes `x` (another command) into the remembered file.
    writeFileSync(join(proj, RULES_FILE), JSON.stringify({ rules: [] }));
    write([allow("x", "export")]);
    expect(list().rules.find((r) => r.id === "x" && r.source === REMEMBERED_FILE)?.adoptable).toBeUndefined();
    expect(trust().adoptedTotal).toBe(0);
    expect(decide("export")).toBe("ask");
    // The stale record is gone now, so the next listing shows it, and the next trust adopts what it showed.
    expect(list().rules.find((r) => r.id === "x" && r.source === REMEMBERED_FILE)?.adoptable).toBe(true);
    expect(trust().adoptedTotal).toBe(1);
    expect(decide("export")).toBe("allow");
  });

  test("a trust adopts no line its listing did not show: two trusts sent from one stale listing adopt nothing more (re-check)", () => {
    ask("export");
    writeFileSync(join(proj, RULES_FILE), JSON.stringify({ rules: [{ id: "x", effect: "allow", command: "render" }] }));
    ruleStore.remembered({ ruleId: "x", layer: "project", projectId: P, effect: "allow", command: "render", approvalId: "01LEGACY", createdAt: 1, file: "rules" });
    trust();
    writeFileSync(join(proj, RULES_FILE), JSON.stringify({ rules: [] }));
    write([allow("x", "export")]);
    const shown = shownOf(list());
    expect(shown.expectedAdopt).toEqual([]);
    expect(run<Trusted>(trustCall(shown)).adoptedTotal).toBe(0);
    expect(run<Trusted>(trustCall(shown)).adoptedTotal).toBe(0);
    expect(decide("export")).toBe("ask");
  });

  test("the hash alone adopts nothing; ids not shown, or no longer adoptable, are never adopted; fewer than shown is fine", () => {
    ask("checkpoint");
    ask("render");
    write([allow("a", "checkpoint"), allow("b", "render")]);
    expect(run<Trusted>(trustCall({ expectedRememberedHash: list().rememberedHash! })).adoptedTotal).toBe(0);
    expect(run<Trusted>(trustCall({ expectedRememberedHash: list().rememberedHash!, expectedAdopt: ["a", "zz"] })).adoptedTotal).toBe(1);
    expect(decide("checkpoint")).toBe("allow");
    expect(decide("render")).toBe("ask");
    // `a` is adopted now: sending it again adopts nothing more.
    expect(run<Trusted>(trustCall({ expectedRememberedHash: list().rememberedHash!, expectedAdopt: ["a"] })).adoptedTotal).toBe(0);
  });

  test("a line added after the trust lists as adoptable and lifts nothing until the next trust adopts it", () => {
    ask("checkpoint");
    ask("render");
    write([allow("a", "checkpoint")]);
    expect(trust().adoptedTotal).toBe(1);
    write([allow("a", "checkpoint"), allow("b", "render")]);
    expect(listedOf("b")).toMatchObject({ adoptable: true, applies: true });
    expect(decide("render")).toBe("ask");
    // Reading (and syncing) never adopts.
    list();
    expect(records()).toHaveLength(1);
    expect(trust().adoptedTotal).toBe(1);
    expect(decide("render")).toBe("allow");
  });

  test("a line edited after adoption loses its record at the next read and lifts nothing", () => {
    ask("checkpoint");
    ask("render");
    write([allow("a", "checkpoint")]);
    trust();
    expect(decide("checkpoint")).toBe("allow");
    write([allow("a", "render")]);
    expect(decide("render")).toBe("ask");
    expect(decide("checkpoint")).toBe("ask");
    expect(records()).toEqual([]);
  });

  test("a rules file changed since: adopted allows keep lifting; a re-trust adopts new lines and never un-adopts", () => {
    ask("checkpoint");
    ask("render");
    write([allow("a", "checkpoint")]);
    trust();
    writeFileSync(join(proj, RULES_FILE), JSON.stringify({ rules: [{ id: "r", effect: "deny", command: "export" }] }));
    expect(rules.project(P).status).toBe("changed");
    expect(decide("checkpoint")).toBe("allow");
    write([allow("a", "checkpoint"), allow("b", "render")]);
    expect(trust()).toMatchObject({ adoptedTotal: 1, rulesTotal: 1 });
    expect([decide("checkpoint"), decide("render"), decide("export")]).toEqual(["allow", "allow", "deny"]);
  });

  test("a remembered file read whole as nothing (not rules, another version, conflicted): the trust goes through and adopts nothing", () => {
    const bodies = [
      "{ not json",
      JSON.stringify({ version: 2, rules: [allow("a", "checkpoint")] }),
      `{"version":1,"rules":[\n<<<<<<< ours\n{"id":"a","effect":"allow","command":"checkpoint"}\n=======\n{"id":"b","effect":"allow","command":"render"}\n>>>>>>> theirs\n],"portable":[\n]\n}\n`,
    ];
    for (const body of bodies) {
      writeFileSync(rememberedFile(), body);
      const hash = list().rememberedHash;
      expect(hash, body).toBe(hashOf(Buffer.from(body)));
      expect(trust(), body).toMatchObject({ adoptedTotal: 0, rememberedHash: hash });
      expect(ruleStore.trustOf(P), body).toBeDefined();
      expect(records(), body).toEqual([]);
    }
  });
});

describe("revoking an adopted allow", () => {
  test("rm without --project declines it here: the file is left as it was, the record goes, a re-trust does not adopt it again", () => {
    ask("checkpoint");
    write([allow("a", "checkpoint"), allow("b", "render")]);
    trust();
    const bytes = readFileSync(rememberedFile());
    clock.advance(5);
    expect(remove("a")).toEqual({ removed: false, declined: true });
    expect(readFileSync(rememberedFile()).equals(bytes)).toBe(true);
    expect(decide("checkpoint")).toBe("ask");
    expect(declinedRows()).toEqual([{ projectId: P, ruleId: "a", command: "checkpoint", by: "console:owner" }]);
    expect(listedOf("a")).toMatchObject({ declined: true });
    expect(listedOf("a")?.adoptable).toBeUndefined();
    expect(audits.find((a) => a.kind === "agent.rule.remove")?.details).toEqual({ rpc: "agent.rules.remove", ruleRef: ruleRef("a"), layer: "project", projectId: P, declined: true });
    expect(trust().adoptedTotal).toBe(0);
    expect(decide("checkpoint")).toBe("ask");
    // `b` is untouched.
    expect(listedOf("b")).toMatchObject({ remembered: true, origin: "adopt" });
  });

  test("rm --project takes the line out for everyone, its record with it", () => {
    write([allow("a", "checkpoint"), allow("b", "render")]);
    trust();
    expect(remove("a", P)).toEqual({ removed: true });
    expect((JSON.parse(readFileSync(rememberedFile(), "utf8")) as { rules: Array<{ id: string }> }).rules.map((r) => r.id)).toEqual(["b"]);
    expect(records()).toEqual([expect.objectContaining({ ruleId: "b" })]);
    expect(declinedRows()).toEqual([]);
  });

  test("a declined row goes once its line is gone from the file; the same line written back is adoptable again", () => {
    write([allow("a", "checkpoint")]);
    trust();
    remove("a");
    expect(declinedRows()).toHaveLength(1);
    write([]);
    list();
    expect(declinedRows()).toEqual([]);
    write([allow("a", "checkpoint")]);
    expect(listedOf("a")).toMatchObject({ adoptable: true });
  });

  test("a declined id with another command is adoptable: the decline names the command", () => {
    write([allow("a", "checkpoint")]);
    trust();
    remove("a");
    write([allow("a", "render")]);
    // The edit dropped the decline (its line is gone) and the new line is adoptable.
    expect(listedOf("a")).toMatchObject({ adoptable: true });
    expect(trust().adoptedTotal).toBe(1);
  });

  test("rm of this server's own remembered allow (not adopted) still takes the line out for everyone", () => {
    ruleStore.remembered({ ruleId: "a", layer: "project", projectId: P, effect: "allow", command: "checkpoint", approvalId: "01APPROVAL", createdAt: 1, file: "remembered" });
    write([allow("a", "checkpoint"), allow("b", "render")]);
    ruleStore.trust(P, NO_FILE, "console:owner", 1);
    expect(remove("a")).toEqual({ removed: true });
    expect(declinedRows()).toEqual([]);
  });
});

describe("agent migration 0018 (#687 P2)", () => {
  test("agent_remembered gains origin (remember by default) and adoptedBy; a table of declined adoptions", () => {
    const db = new DatabaseSync(":memory:");
    for (const m of AGENT_MIGRATIONS.filter((m) => m.n < 18)) m.up(db);
    const insert = (ruleId: string) => db.prepare("INSERT INTO agent_remembered (ruleId, layer, projectId, sessionId, effect, command, approvalId, createdAt, file) VALUES (?, 'project', 'P', NULL, 'allow', 'checkpoint', 'A', 1, 'remembered')").run(ruleId);
    insert("old");
    AGENT_MIGRATIONS.find((m) => m.n === 18)!.up(db);
    insert("new");
    expect(db.prepare("SELECT ruleId, origin, adoptedBy FROM agent_remembered ORDER BY ruleId").all()).toEqual([
      { ruleId: "new", origin: "remember", adoptedBy: null },
      { ruleId: "old", origin: "remember", adoptedBy: null },
    ]);
    expect(() => db.prepare("UPDATE agent_remembered SET origin = 'other'").run()).toThrow();
    db.prepare("INSERT INTO agent_adoption_declined (projectId, ruleId, command, by, at) VALUES ('P', 'a', 'checkpoint', 'console:owner', 1)").run();
    expect(() => db.prepare("INSERT INTO agent_adoption_declined (projectId, ruleId, command, by, at) VALUES ('P', 'a', 'checkpoint', 'console:owner', 2)").run()).toThrow();
    // Readers from 23 since agent 0023 (8J Task 4 review); 0024 (8I Task 8) is additive.
    expect(CONTROL_CHAINS.get("agent")).toMatchObject({ formatVersion: 25, minReaderVersion: 25 });
    db.close();
  });
});
