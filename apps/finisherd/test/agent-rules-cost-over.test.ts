// `where.costOver` without a per-call cost estimate (#185, decision 2026-11-25): refused on write
// (`agent.rules.add` before any challenge, `agent rules add --cost-over`, a role file) and said on
// load, never a silent fail-open. A loaded rule is kept: a `deny` or `ask` applies as if its cost
// condition held (fails closed), an `allow` never fires; `agent.rules.list` flags it
// (`unknownWhere`, open names), the console line and the `project trust` prompt say so, and the
// server logs each one once per load (at start, and after an edit), never once per call.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Rule, RuleLayer, Session } from "@finisher/contracts";
import { ListedRule } from "@finisher/contracts";
import { Effect, Schema } from "effect";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import "../src/agent/store.ts";
import { ruleLine } from "../src/agent/console-rules.ts";
import { providerPermissions } from "../src/agent/permissions.ts";
import { LayeredRules, holds, NOTHING_RESOLVED, RuleSet, type RuleSource } from "../src/agent/rules.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { managedLift } from "../src/agent/rules-gc.ts";
import { listed } from "../src/agent/rules-rpc.ts";
import { UnknownWhereLog, unknownWhereOf } from "../src/agent/rules-unknown-where.ts";
import { REMEMBERED_FILE } from "../src/agent/remembered-file.ts";
import { encodeRemembered } from "../src/agent/rules-file.ts";
import { MANAGED_SETTINGS, RULES_FILE } from "../src/agent/trust.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { holdProbeClock } from "./support/probe-clock.ts";
import { runConsole } from "../src/console/main.ts";
import type { Prompt } from "../src/console/prompt.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { confirmed, ok } from "./support/ndjson-client.ts";

const rule = (layer: RuleLayer, effect: Rule["effect"], command: string, where?: Rule["where"], id = `${layer}.${effect}.${command}`): Rule => ({
  id,
  effect,
  command,
  ...(where === undefined ? {} : { where }),
  layer,
  source: layer,
  createdAt: 0,
});
const SESSION = { id: "01S0000000000000000000000S", projectId: "01P", role: "editor", mode: "draft", provider: "openrouter", rootBranch: "br1" } as unknown as Session;
const decide = (rules: readonly Rule[], command: string) => new RuleSet(rules).decide([command], SESSION, NOTHING_RESOLVED);

// The path probes' clock stands still (#741): a decision never fails closed for a probe missing its wait under load.
holdProbeClock();

/** The server's log lines from now (the agent runtime logs a warning to the console's error stream, `StderrLogger`). */
function stderrLines(): { readonly lines: () => string; readonly restore: () => void } {
  let logged = "";
  const write = process.stderr.write.bind(process.stderr);
  const stream = vi.spyOn(process.stderr, "write").mockImplementation(((chunk: unknown, ...rest: unknown[]) => {
    logged += String(chunk);
    return (write as (...a: unknown[]) => boolean)(chunk, ...rest);
  }) as typeof process.stderr.write);
  const error = vi.spyOn(console, "error").mockImplementation((...args: unknown[]) => void (logged += `${args.map(String).join(" ")}\n`));
  // The logger quotes its message: its quotes come escaped.
  return { lines: () => logged.replaceAll('\\"', '"'), restore: () => (stream.mockRestore(), error.mockRestore()) };
}
const count = (text: string, needle: string) => text.split(needle).length - 1;

describe("evaluation: no estimate fails closed for deny and ask, an allow never fires", () => {
  test("a deny or an ask with costOver applies to every call it names", () => {
    expect(decide([rule("user", "deny", "render", { costOver: 5 })], "render")).toMatchObject({ effect: "deny" });
    expect(decide([rule("managed", "ask", "render", { costOver: 5 })], "render")).toMatchObject({ effect: "ask" });
    // Its other conditions still decide: a plan-mode rule does not hold in draft.
    expect(decide([rule("user", "deny", "render", { costOver: 5, mode: "plan" })], "render").effect).toBe("allow");
    expect(decide([rule("user", "deny", "render", { costOver: 5, mode: "draft" })], "render").effect).toBe("deny");
    // A command it does not name is untouched.
    expect(decide([rule("user", "deny", "render", { costOver: 5 })], "asset.add").effect).toBe("allow");
  });

  test("a file-tool path rule (pathRuleHit) and a tool:* rule with costOver fail closed too", async () => {
    const root = realpathSync(mkdtempSync(join(tmpdir(), "fin-costover-path-")));
    try {
      const proj = join(root, "proj");
      mkdirSync(join(proj, "workspace", "S1"), { recursive: true });
      mkdirSync(join(root, "dir"));
      writeFileSync(join(root, "dir", "x.txt"), "x");
      const source = (rules: Rule[]): RuleSource => ({ layers: () => ({ rules, projects: new Map() }) });
      const session = { id: "S1", projectId: "P1", mode: "draft", role: "editor", provider: "openrouter" } as unknown as Session;
      const run = (rules: Rule[], tool: string, input: unknown) =>
        Effect.runPromise(providerPermissions({ rules: source(rules), dirOf: () => proj, home: join(root, "home") }).decideProviderRequest(session, { tool, input }));
      const read = { file_path: join(root, "dir", "x.txt") };
      expect(await run([rule("local", "deny", `tool:Read(${root}/dir/*)`, { costOver: 5 })], "Read", read)).toBe("deny");
      // Its other conditions still decide: a plan-mode path rule does not hold in draft.
      expect(await run([rule("local", "deny", `tool:Read(${root}/dir/*)`, { costOver: 5, mode: "plan" })], "Read", read)).not.toBe("deny");
      expect(await run([rule("local", "deny", "tool:*", { costOver: 5 })], "Read", read)).toBe("deny");
      expect(await run([rule("local", "ask", "tool:*", { costOver: 5 })], "Bash", { command: "ls" })).toEqual({ ask: "local.ask.tool:*" });
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  test("an explicit managed allow with costOver never lifts the built-in gc ask", () => {
    const lift = (where: Rule["where"]) => managedLift([rule("managed", "allow", "workspace.gc", where)], (w) => holds(w, SESSION, NOTHING_RESOLVED));
    expect(lift(undefined)).toBe(true);
    expect(lift({ costOver: 1 })).toBe(false);
    expect(lift({ costOver: 1, mode: "draft" })).toBe(false);
  });
});

describe("what is said of a loaded rule", () => {
  test("unknownWhereOf names costOver alone", () => {
    expect(unknownWhereOf(undefined)).toBeUndefined();
    expect(unknownWhereOf({ mode: "draft", bytesOver: 3 })).toBeUndefined();
    expect(unknownWhereOf({ mode: "draft", costOver: 3 })).toEqual(["costOver"]);
  });

  test("a listed rule carries unknownWhere, which the contract keeps", () => {
    const l = listed(rule("user", "deny", "render", { costOver: 5 }), true);
    expect(l.unknownWhere).toEqual(["costOver"]);
    expect(listed(rule("user", "deny", "render", { mode: "draft" }), true).unknownWhere).toBeUndefined();
    const wire = Schema.encodeSync(ListedRule)(l);
    expect(Schema.decodeUnknownSync(ListedRule)(wire).unknownWhere).toEqual(["costOver"]);
  });

  test("the console line says what the rule does without an estimate", () => {
    const deny = Schema.encodeSync(ListedRule)(listed(rule("user", "deny", "render", { costOver: 5 }), true));
    expect(ruleLine(deny)).toContain("[costOver: no per-call cost estimate yet, applies to every call]");
    const allow = Schema.encodeSync(ListedRule)(listed(rule("managed", "allow", "workspace.gc", { costOver: 5 }), true));
    expect(ruleLine(allow)).toContain("[costOver: no per-call cost estimate yet, never applies]");
    expect(ruleLine(Schema.encodeSync(ListedRule)(listed(rule("user", "deny", "render"), true)))).not.toContain("costOver");
  });

  test("unknownWhere is open: a later server's condition decodes, said generically; the list is bounded", () => {
    const l = Schema.encodeSync(ListedRule)({ ...listed(rule("user", "deny", "render", { costOver: 5 }), true), unknownWhere: ["costOver", "carbonOver"] });
    const back = Schema.decodeUnknownSync(ListedRule)(l);
    expect(back.unknownWhere).toEqual(["costOver", "carbonOver"]);
    const line = ruleLine(l);
    expect(line).toContain("[costOver: no per-call cost estimate yet, applies to every call; carbonOver: the server cannot evaluate it yet]");
    // A flag without a `where` the console knows is still said.
    expect(ruleLine({ ...Schema.encodeSync(ListedRule)(listed(rule("user", "ask", "render"), true)), unknownWhere: ["carbonOver"] })).toContain("[carbonOver: the server cannot evaluate it yet]");
    expect(() => Schema.decodeUnknownSync(ListedRule)({ ...l, unknownWhere: Array.from({ length: 17 }, (_, i) => `c${i}`) })).toThrow();
    expect(() => Schema.decodeUnknownSync(ListedRule)({ ...l, unknownWhere: ["x".repeat(65)] })).toThrow();
  });

  test("the log says each rule once per form: its layer, source, project, and what it does", () => {
    const lines: string[] = [];
    const log = new UnknownWhereLog((m) => lines.push(m));
    const m1 = rule("managed", "deny", "render", { costOver: 5 }, "m1");
    const p1 = rule("project", "ask", "render", { costOver: 5 }, "p1");
    log.note([m1, rule("user", "allow", "asset.add", { costOver: 5 }, "u1"), rule("role", "ask", "render", { minutesOver: 10 }, "r1"), p1], new Map([[p1, "01P"]]));
    expect(lines).toHaveLength(3);
    expect(lines[0]).toContain('managed rule "m1"');
    expect(lines[0]).toContain("applies to every call");
    expect(lines[1]).toContain('user rule "u1"');
    expect(lines[1]).toContain("never applies");
    expect(lines[2]).toContain('project rule "p1" (project of project 01P)');
    for (const w of lines) expect(w).toContain("no per-call cost estimate");
    // The same rules read again (another call, a re-read file) are not said again; a changed one is.
    const again = { ...p1 };
    log.note([{ ...m1 }, again], new Map([[again, "01P"]]));
    expect(lines).toHaveLength(3);
    log.note([{ ...m1, where: { costOver: 9 } }]);
    expect(lines).toHaveLength(4);
    // The same id in another project's file is another rule.
    const p2 = { ...p1 };
    log.note([p2], new Map([[p2, "02P"]]));
    expect(lines).toHaveLength(5);
  });
});

describe("a stored row naming costOver (written before #185)", () => {
  let dir: string;
  let control: ControlStore;
  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "fin-costover-store-"));
    control = openControlStore(dir, { serverId: "sid", checkpoint: false });
  });
  afterEach(async () => {
    await control.close();
    rmSync(dir, { recursive: true, force: true });
  });

  test("is read back, flagged and applies (fails closed); said once by the layers", () => {
    new RuleStore(control.db).add({ id: "old-cost", effect: "deny", command: "render", where: { costOver: 5 }, projectId: "01P", source: "agent.rules.add", createdAt: 1 });
    // A fresh store over the same database: what a restarted server reads.
    const store = new RuleStore(control.db);
    const row = store.all().find((r) => r.id === "old-cost");
    expect(row?.where).toEqual({ costOver: 5 });
    expect(listed(row!, true).unknownWhere).toEqual(["costOver"]);
    const lines: string[] = [];
    const layered = new LayeredRules({ serverData: dir, store, roles: new Map(), dirOf: () => undefined, log: (m) => lines.push(m) });
    const session = { ...SESSION, projectId: "01P" } as Session;
    const at = layered.layers({ session });
    expect(new RuleSet(at.rules, at.lifts).decide(["render"], session, NOTHING_RESOLVED)).toMatchObject({ effect: "deny" });
    layered.layers({ session });
    layered.sayUnknownWhere();
    expect(lines).toEqual([expect.stringContaining('local rule "old-cost"')]);
  });
});

describe("on a server", () => {
  let tmp: string;
  let server: AgentServer;
  beforeEach(() => {
    tmp = mkdtempSync(join(tmpdir(), "fin-costover-"));
    mkdirSync(join(tmp, "sd"), { recursive: true, mode: 0o700 });
    server = new AgentServer(join(tmp, "sd"));
  });
  afterEach(async () => {
    await server.stop();
    rmSync(tmp, { recursive: true, force: true });
  });

  const NOT_A_TERMINAL: Prompt = { isInteractive: () => false, show: () => undefined, ask: async () => "" };
  async function run(argv: string[]) {
    let out = "";
    let err = "";
    const exit = await runConsole([...argv, "--server-data", server.serverData], { prompt: NOT_A_TERMINAL, output: { out: (t) => void (out += `${t}\n`), err: (t) => void (err += `${t}\n`) } });
    return { exit, out, err };
  }

  test("agent.rules.add with costOver is refused with its field and fix; nothing is stored", async () => {
    await server.start();
    const local = await server.local();
    const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
    await open(server.core, local, projectId);
    const owner = await server.console();
    const before = ok<{ rules: Rule[] }>(await owner.call("agent.rules.list", { projectId })).rules.length;
    for (const where of [{ costOver: 1 }, { mode: "draft", costOver: 1 }]) {
      const added = await confirmed(owner, "agent.rules.add", { effect: "deny", command: "render", where, projectId });
      expect(code(added)).toBe("INVALID_REQUEST");
      const error = (added as { error: { details?: unknown; fix?: string } }).error;
      expect(error.details).toMatchObject({ field: "where.costOver", reason: "notSupported" });
      expect(error.fix).toContain("no per-call cost estimate");
    }
    expect(ok<{ rules: Rule[] }>(await owner.call("agent.rules.list", { projectId })).rules).toHaveLength(before);
    // The console refuses the flag by name, before asking anything.
    const r = await run(["agent", "rules", "add", "deny", "render", "--project", projectId, "--cost-over", "5"]);
    expect(r.exit).not.toBe(0);
    expect(r.err).toContain("--cost-over");
    expect(r.err).toContain("no per-call cost estimate");
  });

  test("a costOver add is refused before the challenge: none asked for, none used up", async () => {
    await server.start();
    const local = await server.local();
    const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
    await open(server.core, local, projectId);
    const owner = await server.console();
    const add = { effect: "deny", command: "render", where: { costOver: 1 }, projectId };
    // Without a code: the refusal, not CONFIRMATION_REQUIRED (a client never asks the person first).
    const bare = await owner.call("agent.rules.add", add);
    expect(code(bare)).toBe("INVALID_REQUEST");
    expect((bare as { error: { details?: unknown } }).error.details).toMatchObject({ field: "where.costOver", reason: "notSupported" });
    // With one: refused all the same, and the code is still live for the next call.
    const { code: challenge } = ok<{ code: string }>(await owner.call("console.challenge", {}));
    expect(code(await owner.call("agent.rules.add", { ...add, challenge }))).toBe("INVALID_REQUEST");
    const next = await owner.call("agent.rules.add", { effect: "deny", command: "render", projectId, challenge });
    expect(ok<{ rule: Rule }>(next).rule).toMatchObject({ effect: "deny", command: "render" });
  });

  test("the start logs the server's own layers' costOver rules; a later edit is logged once, not per call", async () => {
    writeFileSync(join(server.serverData, MANAGED_SETTINGS), JSON.stringify({ agents: { rules: [{ id: "m-cost", effect: "deny", command: "render", where: { costOver: 1000 } }] } }));
    const err = stderrLines();
    try {
      await server.start();
      // Said by the start itself (`wiring.ts`), before any call reads the layers.
      await vi.waitFor(() => expect(err.lines()).toContain('managed rule "m-cost" (managed-settings.json) names where.costOver'), { timeout: 10_000 });
      const local = await server.local();
      const dir = join(tmp, "P");
      const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir, name: "P", rate: "30" })).projectId;
      await open(server.core, local, projectId);
      const owner = await server.console();
      const user = (costOver: number) => writeFileSync(join(server.serverData, "settings.json"), JSON.stringify({ agents: { rules: [{ id: "u-cost", effect: "ask", command: "asset.add", where: { costOver } }] } }));
      user(5);
      for (let i = 0; i < 3; i++) ok(await owner.call("agent.rules.list", { projectId }));
      await vi.waitFor(() => expect(count(err.lines(), 'user rule "u-cost"')).toBe(1), { timeout: 10_000 });
      user(7);
      for (let i = 0; i < 3; i++) ok(await owner.call("agent.rules.list", { projectId }));
      await vi.waitFor(() => expect(count(err.lines(), 'user rule "u-cost"')).toBe(2), { timeout: 10_000 });
      expect(count(err.lines(), 'managed rule "m-cost"')).toBe(1);
    } finally {
      err.restore();
    }
  });

  test("a managed or project-file rule with costOver is listed flagged; the remembered file skips one", async () => {
    writeFileSync(join(server.serverData, MANAGED_SETTINGS), JSON.stringify({ agents: { rules: [{ id: "m-cost", effect: "deny", command: "render", where: { costOver: 1000 } }] } }));
    await server.start();
    const local = await server.local();
    const dir = join(tmp, "P");
    const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir, name: "P", rate: "30" })).projectId;
    await open(server.core, local, projectId);
    writeFileSync(join(dir, RULES_FILE), JSON.stringify({ rules: [{ id: "p-cost", effect: "ask", command: "asset.add", where: { costOver: 5 } }] }));
    writeFileSync(join(dir, REMEMBERED_FILE), encodeRemembered({ version: 1, rules: [{ id: "r-cost", effect: "deny", command: "render", where: { costOver: 5 } }] }));
    const owner = await server.console();
    const list = ok<{ rules: Array<Rule & { unknownWhere?: string[] }>; rememberedSkipped?: unknown[] }>(await owner.call("agent.rules.list", { projectId }));
    expect(list.rules.find((r) => r.id === "m-cost")).toMatchObject({ layer: "managed", unknownWhere: ["costOver"] });
    // Untrusted, so it does not apply yet; flagged all the same, so the trust prompt says it.
    expect(list.rules.find((r) => r.id === "p-cost")).toMatchObject({ layer: "project", applies: false, unknownWhere: ["costOver"] });
    expect(list.rememberedSkipped).toEqual(expect.arrayContaining([{ id: "r-cost", reason: "notExact" }]));
    const ls = await run(["agent", "rules", "ls", "--project", projectId]);
    expect(ls.exit).toBe(0);
    expect(ls.out).toContain("[costOver: no per-call cost estimate yet, applies to every call]");
  });
});
