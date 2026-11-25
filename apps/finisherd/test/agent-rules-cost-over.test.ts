// `where.costOver` without a per-call cost estimate (#185, decision 2026-11-25): refused on write
// (`agent.rules.add`, `agent rules add --cost-over`) and said on load, never a silent fail-open. A
// loaded rule is kept: a `deny` or `ask` applies as if its cost condition held (fails closed), an
// `allow` never fires; `agent.rules.list` flags it (`unknownWhere`), the console line and the
// `project trust` prompt say so, and the server's start logs each one of its own layers.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Rule, RuleLayer, Session } from "@finisher/contracts";
import { ListedRule } from "@finisher/contracts";
import { Schema } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import "../src/agent/store.ts";
import { ruleLine } from "../src/agent/console-rules.ts";
import { holds, NOTHING_RESOLVED, RuleSet } from "../src/agent/rules.ts";
import { managedLift } from "../src/agent/rules-gc.ts";
import { listed } from "../src/agent/rules-rpc.ts";
import { unknownWhereOf, unknownWhereWarnings } from "../src/agent/rules-unknown-where.ts";
import { REMEMBERED_FILE } from "../src/agent/remembered-file.ts";
import { encodeRemembered } from "../src/agent/rules-file.ts";
import { MANAGED_SETTINGS, RULES_FILE } from "../src/agent/trust.ts";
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

  test("the start warnings name each rule, its layer and source, and what it does", () => {
    const warnings = unknownWhereWarnings([
      rule("managed", "deny", "render", { costOver: 5 }, "m1"),
      rule("user", "allow", "asset.add", { costOver: 5 }, "u1"),
      rule("role", "ask", "render", { minutesOver: 10 }, "r1"),
    ]);
    expect(warnings).toHaveLength(2);
    expect(warnings[0]).toContain('managed rule "m1"');
    expect(warnings[0]).toContain("applies to every call");
    expect(warnings[1]).toContain('user rule "u1"');
    expect(warnings[1]).toContain("never applies");
    for (const w of warnings) expect(w).toContain("no per-call cost estimate");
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
