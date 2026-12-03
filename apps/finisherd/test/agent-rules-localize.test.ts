// Host-path rules in the shared rules file (owner decision 2026-11-24, #672): `agent.rules.list`
// flags a host-absolute path rule of `finisher.rules.json` `own` (a `remember` on this server wrote
// it: its record proves it) or `foreign`; `agent.rules.localize` (a person's, confirmed unless a
// dry run) moves this server's own ones to the project's `local` layer, with their proof, in one
// rewrite of the file, refreshing a trust that covered the file as it was, and relocates its other
// own remembered allows to `finisher.remembered.json` (#678). Foreign ones stay.
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { ListedRule, Principal } from "@finisher/contracts";
import { REGISTRY } from "@finisher/contracts/registry";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { ruleRef } from "../src/agent/audit-rule.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { commandNaming } from "../src/agent/command-of.ts";
import { ruleLine } from "../src/agent/console-rules.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { LayeredRules, NOTHING_RESOLVED, RuleSet } from "../src/agent/rules.ts";
import { rulesHandlers } from "../src/agent/rules-rpc.ts";
import { AgentStore } from "../src/agent/store.ts";
import { REMEMBERED_FILE } from "../src/agent/remembered-file.ts";
import { hashOf, RULES_FILE } from "../src/agent/trust.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { commandNamesOf, pluginNames } from "../src/plugins/command-names.ts";
import "../src/plugins/tables.ts";
import { runConsole } from "../src/console/main.ts";
import type { Prompt } from "../src/console/prompt.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { addAsset, commit, confirmed, ok, tx } from "./support/ndjson-client.ts";
import { person } from "./support/person.ts";

const P = "P1";
const OWNER: Principal = { kind: "console", id: "owner", scopes: [], projects: "*", branches: "*", human: true };
type Entry = { id: string; effect: string; command: string; where?: unknown; note?: string };
type Localized = { moved: ListedRule[]; untrusted: ListedRule[]; foreign: ListedRule[]; relocated: ListedRule[]; conflicted?: ListedRule[]; rulesHash: string; rememberedHash?: string };
/** The RPC's answer as sent (#571: `moved` is `movedRules` on the wire). */
type WireLocalized = Omit<Localized, "moved"> & { movedRules: ListedRule[] };

describe("localize over a real control.db", () => {
  let dir: string;
  let proj: string;
  let control: ControlStore;
  let ruleStore: RuleStore;
  let audits: Array<{ kind: string; details: Record<string, string> }>;
  let handlers: ReturnType<typeof rulesHandlers>;
  const clock = manualClock(1_794_571_200_000);

  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "rules-localize-"));
    proj = join(dir, "proj");
    mkdirSync(proj);
    control = openControlStore(dir, { serverId: "sid", checkpoint: false });
    const store = new AgentStore(control, dir, clock, systemIds(clock));
    ruleStore = new RuleStore(control.db);
    audits = [];
    const dirOf = (id: string) => (id === P ? proj : undefined);
    handlers = rulesHandlers({
      guard: (_tag, self) => self,
      store,
      rules: new LayeredRules({ serverData: dir, store: ruleStore, roles: new Map(), dirOf }),
      ruleStore,
      audit: { append: (e: { kind: string; details: Record<string, string> }) => void audits.push(e) } as never,
      clock,
      roleOf: () => undefined,
      dirOf,
      principalOf: () => OWNER,
      // The server's naming: plugin commands' old spellings too (#550, #748).
      naming: commandNaming(REGISTRY, pluginNames(commandNamesOf(control))),
    });
  });
  afterEach(async () => {
    await control.close();
    rmSync(dir, { recursive: true, force: true });
  });

  const file = () => join(proj, RULES_FILE);
  /** The file as `remember` writes it (two-space JSON and a newline), with `extra` top-level keys. */
  const write = (rules: Entry[], extra: Record<string, unknown> = {}) => writeFileSync(file(), `${JSON.stringify({ ...extra, rules }, null, 2)}\n`);
  const bytes = () => readFileSync(file());
  /** A rule a `remember` on this server wrote into the file: its record. */
  const recorded = (e: Entry, approvalId = `A-${e.id}`) => ruleStore.remembered({ ruleId: e.id, layer: "project", projectId: P, effect: "allow", command: e.command, approvalId, createdAt: 1 });
  const trustNow = () => ruleStore.trust(P, hashOf(bytes()), "console:owner", 1);
  const list = () => Effect.runSync(handlers["agent.rules.list"]({ projectId: P }, {})) as { rules: ListedRule[]; rulesHash?: string };
  const localize = (dryRun?: boolean, expectedHash?: string) =>
    Effect.runSync(handlers["agent.rules.localize"]({ projectId: P, ...(dryRun === undefined ? {} : { dryRun }), ...(expectedHash === undefined ? {} : { expectedHash }) }, {})) as Localized;

  const own: Entry = { id: "own1", effect: "allow", command: "tool:Read(/data/notes.md)" };
  const ownWin: Entry = { id: "own2", effect: "allow", command: "tool:Write(C:/Users/me/a.txt)" };
  const ownUnc: Entry = { id: "own3", effect: "allow", command: "tool:Read(//host/share/a.txt)" };
  const foreignAllow: Entry = { id: "far1", effect: "allow", command: "tool:Read(/home/other/x.md)" };
  const ownDeny: Entry = { id: "den1", effect: "deny", command: "tool:Read(/etc/shadow)" };
  const relative: Entry = { id: "rel1", effect: "allow", command: "tool:Read(a.txt)", note: "kept as written" };
  const plain: Entry = { id: "ask1", effect: "ask", command: "checkpoint" };

  test("the listing flags host-path rules of the file own (recorded) or foreign (no record: another machine's, or a deny)", () => {
    // A hand-written pattern with a host-absolute prefix is a host path too, never own (no record proves a pattern).
    const pattern: Entry = { id: "pat1", effect: "allow", command: "tool:Read(/home/u/*.key)" };
    const relPattern: Entry = { id: "pat2", effect: "allow", command: "tool:Read(src/*.ts)" };
    write([own, ownWin, ownUnc, foreignAllow, ownDeny, relative, plain, pattern, relPattern]);
    for (const e of [own, ownWin, ownUnc, relative, pattern]) recorded(e);
    const flags = (rs: ListedRule[]) => Object.fromEntries(rs.filter((r) => r.layer === "project").map((r) => [r.id, r.hostPath]));
    const want = { own1: "own", own2: "own", own3: "own", far1: "foreign", den1: "foreign", rel1: undefined, ask1: undefined, pat1: "foreign", pat2: undefined };
    // Untrusted (ignored rules) and trusted alike.
    expect(flags(list().rules)).toEqual(want);
    trustNow();
    expect(flags(list().rules)).toEqual(want);
    // Local rules are never flagged (they never leave the server).
    ruleStore.add({ id: "loc1", effect: "allow", command: "tool:Read(/data/x)", projectId: P, source: "agent.rules.add", createdAt: 1 });
    expect(list().rules.find((r) => r.id === "loc1")!.hostPath).toBeUndefined();
  });

  test("a dry run changes nothing and answers what it would do", () => {
    write([own, foreignAllow, plain]);
    recorded(own);
    trustNow();
    const before = bytes();
    const r = localize(true);
    expect(r.moved.map((m) => [m.id, m.layer, m.hostPath])).toEqual([["own1", "project", "own"]]);
    expect(r.foreign.map((m) => [m.id, m.hostPath])).toEqual([["far1", "foreign"]]);
    expect(r.untrusted).toEqual([]);
    expect(r.rulesHash).toBe(hashOf(before));
    expect(bytes().equals(before)).toBe(true);
    expect(ruleStore.all()).toEqual([]);
    expect(ruleStore.trustOf(P)!.rulesHash).toBe(hashOf(before));
    expect(ruleStore.proves({ id: "own1", effect: "allow", command: own.command, layer: "project", source: RULES_FILE, createdAt: 0 }, P)).toBe(true);
    expect(audits).toEqual([]);
  });

  test("own rules move to the project's local layer with their proof, still lift, and list as local and remembered; other rules' bytes are kept", () => {
    write([relative, own, plain, ownWin, foreignAllow, ownUnc, ownDeny], { version: 1, comment: "team rules" });
    for (const e of [own, ownWin, ownUnc]) recorded(e);
    // A local ask of the project: the file's remembered allow lifts it while the file is trusted.
    ruleStore.add({ id: "ask-local", effect: "ask", command: "tool:Read(/data/notes.md)", projectId: P, source: "agent.rules.add", createdAt: 1 });
    trustNow();
    const decide = () => {
      const layered = new LayeredRules({ serverData: dir, store: ruleStore, roles: new Map(), dirOf: () => proj }).layers({ projectIds: [P] });
      return new RuleSet(layered.rules, layered.lifts).decide([own.command], undefined, NOTHING_RESOLVED).effect;
    };
    expect(decide()).toBe("allow");
    const r = localize();
    expect(r.moved.map((m) => m.id)).toEqual(["own1", "own2", "own3"]);
    expect(r.foreign.map((m) => m.id)).toEqual(["far1", "den1"]);
    // The file keeps everything else as written: its other keys, its other rules (and their unknown keys), in order.
    const kept = `${JSON.stringify({ version: 1, comment: "team rules", rules: [relative, plain, foreignAllow, ownDeny] }, null, 2)}\n`;
    expect(bytes().toString("utf8")).toBe(kept);
    expect(r.rulesHash).toBe(hashOf(bytes()));
    // Each moved rule is a local rule of the project, proven, lifting as before.
    const local = ruleStore.all().filter((x) => x.id !== "ask-local").sort((x, y) => x.source.localeCompare(y.source));
    expect(local.map((x) => [x.command, x.effect, x.projectId, x.sessionId, x.source])).toEqual([
      [own.command, "allow", P, undefined, "approval:A-own1"],
      [ownWin.command, "allow", P, undefined, "approval:A-own2"],
      [ownUnc.command, "allow", P, undefined, "approval:A-own3"],
    ]);
    for (const x of local) expect(ruleStore.proves(x, undefined), x.command).toBe(true);
    expect(decide()).toBe("allow");
    const listed = list().rules;
    for (const x of local) expect(listed.find((l) => l.id === x.id), x.command).toMatchObject({ layer: "local", remembered: true, applies: true });
    expect(listed.filter((l) => l.layer === "project").map((l) => l.id)).toEqual(["rel1", "ask1", "far1", "den1"]);
    // The project records are gone: the file no longer holds the rules.
    expect(ruleStore.proves({ id: "own1", effect: "allow", command: own.command, layer: "project", source: RULES_FILE, createdAt: 0 }, P)).toBe(false);
    // Audited: each add, each removal, and the trust moved to the new hash.
    const kinds = audits.map((a) => a.kind);
    expect(kinds.filter((k) => k === "agent.rule.add")).toHaveLength(3);
    expect(kinds.filter((k) => k === "agent.rule.remove")).toHaveLength(3);
    expect(audits.find((a) => a.kind === "agent.project.trust")!.details).toMatchObject({ rpc: "agent.rules.localize", projectId: P, rulesHash: r.rulesHash });
    expect(audits.find((a) => a.kind === "agent.rule.remove")!.details).toMatchObject({ rpc: "agent.rules.localize", ruleRef: ruleRef("own1"), layer: "project", projectId: P });
    expect(JSON.stringify(audits)).not.toContain("/data/notes.md");
  });

  test("a trust that covered the old file moves to the new one", () => {
    write([own, plain]);
    recorded(own);
    trustNow();
    const { rulesHash } = localize();
    expect(ruleStore.trustOf(P)!.rulesHash).toBe(rulesHash);
    expect(audits.filter((a) => a.kind === "agent.project.trust")).toHaveLength(1);
  });

  test("own rules of a file that does not apply here (untrusted, or changed since trusted) are reported, never moved", () => {
    const lifts = () => {
      ruleStore.add({ id: `ask-${++asks}`, effect: "ask", command: own.command, projectId: P, source: "agent.rules.add", createdAt: 1 });
      const layered = new LayeredRules({ serverData: dir, store: ruleStore, roles: new Map(), dirOf: () => proj }).layers({ projectIds: [P] });
      return new RuleSet(layered.rules, layered.lifts).decide([own.command], undefined, NOTHING_RESOLVED).effect;
    };
    let asks = 0;
    write([own, plain, foreignAllow]);
    recorded(own);
    const before = bytes();
    for (const trust of [undefined, `sha256:${"1".repeat(64)}`]) {
      if (trust !== undefined) ruleStore.trust(P, trust, "console:owner", 1);
      // It lifts nothing now, and after a run it still lifts nothing.
      expect(lifts(), String(trust)).toBe("ask");
      for (const dryRun of [true, false]) {
        const r = localize(dryRun);
        expect(r.moved, `${trust} ${dryRun}`).toEqual([]);
        expect(r.untrusted.map((u) => [u.id, u.hostPath, u.applies])).toEqual([["own1", "own", false]]);
        expect(r.foreign.map((f) => f.id)).toEqual(["far1"]);
        expect(r.rulesHash).toBe(hashOf(before));
      }
      expect(lifts(), String(trust)).toBe("ask");
      expect(bytes().equals(before)).toBe(true);
      expect(ruleStore.all().filter((x) => x.effect === "allow")).toEqual([]);
    }
    expect(ruleStore.trustOf(P)!.rulesHash).toBe(`sha256:${"1".repeat(64)}`);
    expect(audits).toEqual([]);
    // Trusted as it is now, they move.
    trustNow();
    expect(localize().moved.map((m) => m.id)).toEqual(["own1"]);
    expect(lifts()).toBe("allow");
  });

  test("a run bound to the hash its dry run showed is refused when the file changed since; nothing changes", () => {
    write([own, plain]);
    recorded(own);
    trustNow();
    const shown = localize(true).rulesHash;
    write([own, plain, foreignAllow]);
    trustNow();
    const before = bytes();
    expect(() => localize(false, shown)).toThrow(expect.objectContaining({ code: "INVALID_REQUEST", details: expect.objectContaining({ field: "expectedHash", reason: "changed", rulesHash: hashOf(before) }) }));
    expect(bytes().equals(before)).toBe(true);
    expect(ruleStore.all()).toEqual([]);
    expect(localize(false, hashOf(before)).moved.map((m) => m.id)).toEqual(["own1"]);
  });

  test("foreign rules are reported and never touched; a second run is a no-op", () => {
    write([foreignAllow, own, ownDeny]);
    recorded(own);
    trustNow();
    localize();
    const after = bytes();
    const rules = ruleStore.all();
    const n = audits.length;
    const again = localize();
    expect(again.moved).toEqual([]);
    expect(again.foreign.map((f) => f.id)).toEqual(["far1", "den1"]);
    expect(again.rulesHash).toBe(hashOf(after));
    expect(bytes().equals(after)).toBe(true);
    expect(ruleStore.all()).toEqual(rules);
    expect(audits).toHaveLength(n);
  });

  test("a rule with a where, or one whose record names another command, is foreign", () => {
    const withWhere = { ...own, id: "w1", where: { mode: "draft" } };
    const edited = { ...own, id: "e1", command: "tool:Read(/data/other.md)" };
    write([withWhere, edited]);
    recorded({ ...withWhere });
    recorded({ ...edited, command: own.command });
    const r = localize(true);
    expect(r.moved).toEqual([]);
    expect(r.foreign.map((f) => f.id)).toEqual(["w1", "e1"]);
  });

  // A read-only folder stands in for a failed write: POSIX only (Windows has no folder mode bits;
  // `chmod` there only sets a file's read-only flag, #689).
  const failedWrite = test.skipIf(process.platform === "win32" || process.getuid?.() === 0);

  failedWrite("a failed file write changes nothing: the local rules, the records and the trust roll back", () => {
    write([own, plain]);
    recorded(own);
    trustNow();
    const before = bytes();
    const trust = ruleStore.trustOf(P);
    // A read-only folder: the temporary file beside the rules file cannot be made, so the write fails.
    chmodSync(proj, 0o500);
    try {
      expect(() => localize()).toThrow();
    } finally {
      chmodSync(proj, 0o700);
    }
    expect(bytes().equals(before)).toBe(true);
    expect(ruleStore.all()).toEqual([]);
    expect(ruleStore.trustOf(P)).toEqual(trust);
    expect(ruleStore.proves({ id: "own1", effect: "allow", command: own.command, layer: "project", source: RULES_FILE, createdAt: 0 }, P)).toBe(true);
    expect(audits).toEqual([]);
  });

  test("no file is nothing to do; a file that is not rules is refused; an unknown project is PROJECT_NOT_FOUND", () => {
    expect(localize()).toEqual({ moved: [], untrusted: [], foreign: [], relocated: [], rulesHash: "none", rememberedHash: "none" });
    writeFileSync(file(), "{ not json");
    expect(() => localize()).toThrow(expect.objectContaining({ code: "INVALID_REQUEST", details: expect.objectContaining({ reason: "invalidRules" }) }));
    expect(() => Effect.runSync(handlers["agent.rules.localize"]({ projectId: "nope" }, {}))).toThrow();
  });

  // #678: a remember before it wrote this server's own allows into the rules file; localize moves
  // them to the remembered file (id and record kept), in the same one rewrite.
  const sibling = () => join(proj, REMEMBERED_FILE);
  const siblingRules = () => (JSON.parse(readFileSync(sibling(), "utf8")) as { version: number; rules: Entry[] });
  const hand: Entry = { id: "hand1", effect: "allow", command: "export" };

  test("own remembered allows that name no host path are relocated to finisher.remembered.json, id and record kept, still lifting; host-path ones go to projectLocal", () => {
    write([relative, own, plain, foreignAllow, hand]);
    recorded(relative);
    recorded(own);
    ruleStore.add({ id: "ask-rel", effect: "ask", command: relative.command, projectId: P, source: "agent.rules.add", createdAt: 1 });
    trustNow();
    const decide = () => {
      const layered = new LayeredRules({ serverData: dir, store: ruleStore, roles: new Map(), dirOf: () => proj }).layers({ projectIds: [P] });
      return new RuleSet(layered.rules, layered.lifts).decide([relative.command], undefined, NOTHING_RESOLVED).effect;
    };
    expect(decide()).toBe("allow");
    // A dry run says so and writes nothing.
    const dry = localize(true);
    expect([dry.moved.map((m) => m.id), dry.relocated.map((m) => m.id), dry.foreign.map((m) => m.id)]).toEqual([["own1"], ["rel1"], ["far1"]]);
    expect(dry.relocated[0]).toMatchObject({ layer: "project", source: RULES_FILE, applies: true, remembered: true });
    expect(existsSync(sibling())).toBe(false);
    const r = localize();
    expect([r.moved.map((m) => m.id), r.relocated.map((m) => m.id)]).toEqual([["own1"], ["rel1"]]);
    // The rules file lost both, once; the remembered file holds the relocated rule exactly (no unknown keys).
    expect(JSON.parse(bytes().toString("utf8"))).toEqual({ rules: [plain, foreignAllow, hand] });
    expect(r.rulesHash).toBe(hashOf(bytes()));
    expect(siblingRules()).toEqual({ version: 1, rules: [{ id: "rel1", effect: "allow", command: relative.command }], portable: [] });
    expect(ruleStore.proves({ id: "rel1", effect: "allow", command: relative.command, layer: "project", source: REMEMBERED_FILE, createdAt: 0 }, P)).toBe(true);
    // Its record now names the remembered file: the same line back in the rules file proves nothing (#678 review).
    expect(ruleStore.proves({ id: "rel1", effect: "allow", command: relative.command, layer: "project", source: RULES_FILE, createdAt: 0 }, P)).toBe(false);
    expect(decide()).toBe("allow");
    const listed = list().rules;
    expect(listed.find((l) => l.id === "rel1")).toMatchObject({ layer: "project", source: REMEMBERED_FILE, applies: true, remembered: true });
    expect(listed.find((l) => l.command === own.command)).toMatchObject({ layer: "local", remembered: true });
    // Audited without the command text: the relocated rule's removal and its add (from its approval).
    const forRel = audits.filter((a) => a.details.ruleRef === ruleRef("rel1"));
    expect(forRel.map((a) => [a.kind, a.details.layer, a.details.from])).toEqual([["agent.rule.remove", "project", undefined], ["agent.rule.add", "project", "A-rel1"]]);
    expect(JSON.stringify(audits)).not.toContain("a.txt");
    // A second run has nothing to move.
    const again = localize();
    expect([again.moved, again.relocated]).toEqual([[], []]);
  });

  test("relocation appends to an existing remembered file, never writing an id it holds twice; another version is refused and nothing changes", () => {
    const other: Entry = { id: "kept", effect: "deny", command: "render" };
    writeFileSync(sibling(), JSON.stringify({ version: 1, note: "team", rules: [other, { id: "rel1", effect: "allow", command: relative.command }] }));
    write([relative, plain]);
    recorded(relative);
    trustNow();
    localize();
    // Rewritten in sha256(id) order (#687 Q9): rel1 (4ee7…) before kept (79f0…).
    expect(siblingRules()).toEqual({ version: 1, note: "team", rules: [{ id: "rel1", effect: "allow", command: relative.command }, other], portable: [] });
    expect(JSON.parse(bytes().toString("utf8"))).toEqual({ rules: [plain] });
    // A newer server's remembered file: refused before anything is written (a rules-file record
    // of its own: the first one's now names the remembered file).
    const rel2: Entry = { id: "rel2", effect: "allow", command: "tool:Read(b.txt)" };
    write([rel2, plain]);
    recorded(rel2);
    trustNow();
    writeFileSync(sibling(), JSON.stringify({ version: 2, rules: [] }));
    const before = bytes();
    expect(() => localize()).toThrow(expect.objectContaining({ code: "INVALID_REQUEST", details: expect.objectContaining({ reason: "unknownVersion" }) }));
    expect(bytes().equals(before)).toBe(true);
    expect(readFileSync(sibling(), "utf8")).toBe(JSON.stringify({ version: 2, rules: [] }));
  });

  test("an id the remembered file holds with another command is a conflict: not moved, reported (#678 review)", () => {
    writeFileSync(sibling(), JSON.stringify({ version: 1, rules: [{ id: "rel1", effect: "deny", command: "render" }] }));
    write([relative, plain]);
    recorded(relative);
    trustNow();
    const r = localize();
    expect([r.relocated, (r.conflicted ?? []).map((c) => c.id)]).toEqual([[], ["rel1"]]);
    expect(JSON.parse(bytes().toString("utf8"))).toEqual({ rules: [relative, plain] });
    expect(siblingRules().rules).toEqual([{ id: "rel1", effect: "deny", command: "render" }]);
    expect(ruleStore.proves({ id: "rel1", effect: "allow", command: relative.command, layer: "project", source: RULES_FILE, createdAt: 0 }, P)).toBe(true);
  });

  test("a run binds the remembered file as shown too: changed since the dry run, it is refused (expectedRememberedHash)", () => {
    write([relative, plain]);
    recorded(relative);
    trustNow();
    const shown = localize(true);
    expect(shown.rememberedHash).toBe("none");
    writeFileSync(sibling(), JSON.stringify({ version: 1, rules: [{ id: "rel1", effect: "deny", command: "render" }] }));
    const run = (h: string) => Effect.runSync(handlers["agent.rules.localize"]({ projectId: P, expectedHash: shown.rulesHash, expectedRememberedHash: h }, {})) as Localized;
    expect(() => run(shown.rememberedHash!)).toThrow(expect.objectContaining({ code: "INVALID_REQUEST", details: expect.objectContaining({ field: "expectedRememberedHash", reason: "changed", rememberedHash: hashOf(readFileSync(sibling())) }) }));
    expect(JSON.parse(bytes().toString("utf8"))).toEqual({ rules: [relative, plain] });
    expect(run(hashOf(readFileSync(sibling()))).conflicted?.map((c) => c.id)).toEqual(["rel1"]);
  });

  test("a file not trusted as it is relocates nothing: its own allows are reported untrusted", () => {
    write([relative, plain]);
    recorded(relative);
    const r = localize();
    expect([r.relocated, r.untrusted.map((u) => [u.id, u.applies])]).toEqual([[], [["rel1", false]]]);
    expect(existsSync(sibling())).toBe(false);
    expect(JSON.parse(bytes().toString("utf8"))).toEqual({ rules: [relative, plain] });
  });

  failedWrite("a failed write relocates nothing: the remembered file is left as it was", () => {
    write([relative, own]);
    recorded(relative);
    recorded(own);
    trustNow();
    const before = bytes();
    chmodSync(proj, 0o500);
    try {
      expect(() => localize()).toThrow();
    } finally {
      chmodSync(proj, 0o700);
    }
    expect(bytes().equals(before)).toBe(true);
    expect(existsSync(sibling())).toBe(false);
    expect(ruleStore.all()).toEqual([]);
  });

  test("the console line marks own and foreign host paths", () => {
    const base: ListedRule = { id: "r", effect: "allow", command: "tool:Read(/a)", layer: "project", source: RULES_FILE, createdAt: 0, applies: true };
    expect(ruleLine({ ...base, hostPath: "own" })).toContain("[host path: this server's, agent rules localize moves it]");
    expect(ruleLine({ ...base, hostPath: "foreign" })).toContain("[host path: not this server's]");
    expect(ruleLine(base)).not.toContain("host path");
  });
  test("a plugin command's old spelling is reported renamed, as agent.rules.list reports it (#748)", () => {
    // The server's naming knows the plugin host's record: `clean` is a live alias of `tidy`, `neat` a retired one.
    control.tx(() => commandNamesOf(control).record("@acme/tool", [{ name: "tidy", aliases: [{ name: "clean", state: "live" }, { name: "neat", state: "retired" }] }]));
    const clean: Entry = { id: "plg1", effect: "allow", command: "plugin:@acme/tool/clean" };
    const neat: Entry = { id: "plg2", effect: "allow", command: "plugin:@acme/tool/neat" };
    write([clean, neat]);
    recorded(clean);
    recorded(neat);
    const renamed = (rs: ListedRule[]) => rs.map((r) => [r.id, r.renamed]);
    const want = [
      ["plg1", { to: "plugin:@acme/tool/tidy", state: "live" }],
      ["plg2", { to: "plugin:@acme/tool/tidy", state: "retired" }],
    ];
    // Untrusted: reported, not moved.
    expect(renamed(localize(true).untrusted)).toEqual(want);
    trustNow();
    expect(renamed(list().rules.filter((r) => r.layer === "project"))).toEqual(want);
    expect(renamed(localize(true).relocated)).toEqual(want);
    expect(renamed(localize().relocated)).toEqual(want);
  });
});

describe("over a running server", () => {
  let tmp: string;
  let server: AgentServer;
  let n = 0;
  const id = () => `01L${String(++n).padStart(23, "0")}`;
  beforeEach(() => {
    tmp = mkdtempSync(join(tmpdir(), "finisherd-localize-"));
    const serverData = join(tmp, "server-data");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    server = new AgentServer(serverData);
  });
  afterEach(async () => {
    await server.stop();
    rmSync(tmp, { recursive: true, force: true });
  });

  const NOT_A_TERMINAL: Prompt = { isInteractive: () => false, show: () => undefined, ask: async () => "" };
  async function run(argv: string[], prompt: Prompt = NOT_A_TERMINAL) {
    let out = "";
    let err = "";
    const exit = await runConsole([...argv, "--server-data", server.serverData], { prompt, output: { out: (t) => void (out += `${t}\n`), err: (t) => void (err += `${t}\n`) } });
    return { exit, out, err };
  }

  test("people only, confirmed unless a dry run; the console's localize lists, asks, and moves", async () => {
    await server.start();
    const local = await server.local();
    const dir = join(tmp, "P");
    const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir, name: "P", rate: "30" })).projectId;
    ok(await commit(local, projectId, tx(id(), 0, [addAsset()])));
    const opened = await open(server.core, local, projectId);
    const a = await server.agent(opened.credentialPath);
    const owner = await server.console();
    const command = "tool:Read(/data/notes.md)";
    // Ids as `remember` writes them (ULIDs: what the audit's details take).
    const OWN = `01${"R".repeat(24)}`;
    const APPROVAL = `01${"A".repeat(24)}`;
    writeFileSync(join(dir, RULES_FILE), `${JSON.stringify({ rules: [{ id: OWN, effect: "allow", command }, { id: "far1", effect: "deny", command: "tool:Read(/x/y)" }] }, null, 2)}\n`);
    server.agents.ruleStore.remembered({ ruleId: OWN, layer: "project", projectId, effect: "allow", command, approvalId: APPROVAL, createdAt: 1 });
    // An agent, and `fin` (local), cannot call it, not even as a dry run.
    for (const c of [a, local]) {
      const e = await c.call("agent.rules.localize", { projectId, dryRun: true });
      expect(e.ok ? undefined : [e.error.code, (e.error.details as { reason?: string }).reason]).toEqual(["SCOPE_DENIED", "principalKind"]);
    }
    // A person's: without the code it is refused, a dry run needs none.
    expect(code(await owner.call("agent.rules.localize", { projectId }))).toBe("CONFIRMATION_REQUIRED");
    // Untrusted: nothing moves; the own rule is reported, and the console says to trust first.
    expect(ok<WireLocalized>(await owner.call("agent.rules.localize", { projectId, dryRun: true })).untrusted.map((m) => m.id)).toEqual([OWN]);
    const first = await run(["agent", "rules", "localize", projectId], person());
    expect(first.exit).toBe(0);
    expect(first.out).toContain("trust the project first, then run localize");
    expect(first.out).toContain("Nothing to move");
    const { rulesHash } = ok<{ rulesHash: string }>(await owner.call("agent.rules.list", { projectId }));
    ok(await confirmed(owner, "agent.project.trust", { projectId, expectedHash: rulesHash }));
    expect(ok<WireLocalized>(await owner.call("agent.rules.localize", { projectId, dryRun: true })).movedRules.map((m) => m.id)).toEqual([OWN]);
    // The console: ls shows the flags; a dry run runs anywhere; the move needs a terminal and the project id typed back.
    const ls = await run(["agent", "rules", "ls", "--project", projectId]);
    expect(ls.out).toContain(`${OWN}  project  allow tool:Read(/data/notes.md)`);
    expect(ls.out).toContain("[host path: this server's");
    const dry = await run(["agent", "rules", "localize", dir, "--dry-run"]);
    expect(dry.exit).toBe(0);
    expect(dry.out).toContain("Would move 1 rule");
    expect(dry.out).toContain("far1");
    expect((await run(["agent", "rules", "localize", projectId])).exit).toBe(7);
    // The run is bound to what the person was shown: a file changed while they confirm is refused.
    const file = join(dir, RULES_FILE);
    const shown = readFileSync(file);
    const racing = person();
    const ask = racing.ask;
    racing.ask = async (q) => {
      writeFileSync(file, Buffer.concat([shown, Buffer.from(" ")]));
      return ask(q);
    };
    const refused = await run(["agent", "rules", "localize", projectId], racing);
    expect(refused.exit).not.toBe(0);
    expect(refused.err).toContain("changed");
    writeFileSync(file, shown);
    const p = person();
    const moved = await run(["agent", "rules", "localize", projectId], p);
    expect(moved.exit).toBe(0);
    expect(moved.out).toContain("Moved 1 rule");
    expect(p.asked).toEqual(["Type the project id's first 8 characters to confirm: "]);
    const after = ok<{ rules: ListedRule[] }>(await owner.call("agent.rules.list", { projectId })).rules;
    expect(after.find((r) => r.command === command)).toMatchObject({ layer: "local", projectId, remembered: true });
    expect(after.filter((r) => r.layer === "project").map((r) => r.id)).toEqual(["far1"]);
    // Nothing left to move: the console says so and asks nothing.
    const none = await run(["agent", "rules", "localize", projectId], person());
    expect(none.out).toContain("Nothing to move");
    expect(ok<WireLocalized>(await confirmed(owner, "agent.rules.localize", { projectId })).movedRules).toEqual([]);
  });
});
