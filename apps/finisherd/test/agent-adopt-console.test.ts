// Adoption at trust through the server and the console (#687 P2): `finisherd project trust` lists
// every remembered allow it will adopt, line by line, with the counts of those it will not, and
// binds the trust to the remembered file as shown; an agent can never trust, so never adopt.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import "../src/agent/store.ts";
import { ruleRef } from "../src/agent/audit-rule.ts";
import { REMEMBERED_FILE } from "../src/agent/remembered-file.ts";
import { encodeRemembered } from "../src/agent/rules-file.ts";
import { RULES_FILE } from "../src/agent/trust.ts";
import { runConsole } from "../src/console/main.ts";
import type { Prompt } from "../src/console/prompt.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { person } from "./support/person.ts";
import { addAsset, commit, confirmed, ok, tx } from "./support/ndjson-client.ts";

let tmp: string;
let server: AgentServer;

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-agent-adopt-"));
  const serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  server = new AgentServer(serverData);
});

afterEach(async () => {
  await server.stop();
  rmSync(tmp, { recursive: true, force: true });
});

let n = 0;
const id = () => `01T${String(++n).padStart(23, "0")}`;

async function setUp() {
  await server.start();
  const local = await server.local();
  const dir = join(tmp, "P");
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir, name: "P", rate: "30" })).projectId;
  ok(await commit(local, projectId, tx(id(), 0, [addAsset()])));
  const opened = await open(server.core, local, projectId);
  const a = await server.agent(opened.credentialPath);
  const owner = await server.console();
  return { local, owner, projectId, dir, session: opened.session, a };
}

const NOT_A_TERMINAL: Prompt = { isInteractive: () => false, show: () => undefined, ask: async () => "" };
async function run(argv: string[], prompt: Prompt = NOT_A_TERMINAL) {
  let out = "";
  let err = "";
  const exit = await runConsole([...argv, "--server-data", server.serverData], { prompt, output: { out: (t) => void (out += `${t}\n`), err: (t) => void (err += `${t}\n`) } });
  return { exit, out, err };
}
const allow = (ruleId: string, command: string) => ({ id: ruleId, effect: "allow", command });
const writeRemembered = (dir: string, rules: unknown[], portable: unknown[] = []) => writeFileSync(join(dir, REMEMBERED_FILE), encodeRemembered({ version: 1, rules, portable }));

describe("project trust adopts what it lists", () => {
  test("N > 0: every allow it adopts is listed, then the counts it does not; the confirmation and the result say so", async () => {
    const { owner, projectId, dir } = await setUp();
    writeFileSync(join(dir, RULES_FILE), JSON.stringify({ rules: [{ id: "p1", effect: "deny", command: "export" }] }));
    // First trust adopts a1, x1 and p2; then x1 is declined here (rm without --project), a1 and p2 too.
    writeRemembered(dir, [allow("a1", "checkpoint"), allow("h1", "tool:Read(/etc/hosts)"), allow("s1", "tool:Bash(ls)"), allow("x1", "history.undo"), { id: "d1", effect: "deny", command: "render" }], [allow("p2", "tool:Read(${project}/docs/a.md)")]);
    const listed = ok<{ rulesHash: string; rememberedHash: string; rules: Array<{ id: string; adoptable?: boolean }> }>(await owner.call("agent.rules.list", { projectId }));
    ok(await confirmed(owner, "agent.project.trust", { projectId, expectedHash: listed.rulesHash, expectedRememberedHash: listed.rememberedHash, expectedAdopt: listed.rules.filter((r: { adoptable?: boolean }) => r.adoptable === true).map((r: { id: string }) => r.id) }));
    expect(ok<{ removed: boolean; declined?: boolean }>(await confirmed(owner, "agent.rules.remove", { id: "x1" }))).toEqual({ removed: false, declined: true });
    expect(ok<{ removed: boolean }>(await confirmed(owner, "agent.rules.remove", { id: "a1" }))).toMatchObject({ declined: true });
    expect(ok<{ removed: boolean }>(await confirmed(owner, "agent.rules.remove", { id: "p2" }))).toMatchObject({ declined: true });
    // Re-trusting would not adopt them again; write the two back as new lines (other ids).
    writeRemembered(dir, [allow("a2", "checkpoint"), allow("h1", "tool:Read(/etc/hosts)"), allow("s1", "tool:Bash(ls)"), allow("x1", "history.undo"), { id: "d1", effect: "deny", command: "render" }], [allow("p3", "tool:Read(${project}/docs/a.md)")]);
    const p = person();
    const trusted = await run(["project", "trust", projectId], p);
    expect(trusted.exit).toBe(0);
    const block = p.shown.find((t) => t.startsWith("Adopted with this trust"));
    expect(block).toBe(
      [
        "Adopted with this trust: 2 allows other people remembered (finisher.remembered.json).",
        "Agents of this project then run exactly these without asking:",
        "  a2  project  allow checkpoint  (finisher.remembered.json)",
        "  p3  project  allow tool:Read(${project}/docs/a.md)  (finisher.remembered.json)",
        "Not adopted: 2 name host paths or shell text, 1 you removed earlier.",
      ].join("\n"),
    );
    // The project's own rules come first, the adopted ones are not listed twice.
    const at = p.shown.indexOf(block!);
    expect(p.shown.slice(0, at).some((t) => t.startsWith("p1  project  deny export"))).toBe(true);
    expect(p.shown.slice(0, at).some((t) => t.startsWith("a2 "))).toBe(false);
    expect(p.shown.some((t) => t.includes("they apply until a file changes, and this adopts the 2 remembered allows above; remove one later with `finisherd agent rules rm <id>`."))).toBe(true);
    expect(trusted.out).toContain(`Trusted project ${projectId}: 1 rules (`);
    expect(trusted.out).toContain(", adopted 2.");
    // Listed afterwards: adopted, declined, and not adoptable.
    const ls = (await run(["agent", "rules", "ls", "--project", projectId])).out;
    expect(ls).toContain("a2  project  allow checkpoint  (finisher.remembered.json)  [adopted: lifts a matching ask]");
    expect(ls).toContain("x1  project  allow history.undo  (finisher.remembered.json)  [declined on this server]");
    // Audited with their details though the ids are hand-written (#744): named by reference, never by text.
    const { entries } = ok<{ entries: Array<{ kind: string; details: Record<string, unknown> }> }>(await owner.call("auth.audit.list", {}));
    expect(entries.map((e) => e.details)).toContainEqual({ rpc: "agent.project.trust", ruleRef: ruleRef("a2"), layer: "project", value: "allow", projectId, from: "adopt" });
    expect(entries.map((e) => e.details)).toContainEqual({ rpc: "agent.rules.remove", ruleRef: ruleRef("x1"), layer: "project", projectId, declined: true });
    for (const id of ["a2", "x1", "p3"]) expect(entries.every((e) => !JSON.stringify(e.details).includes(`"${id}"`)), id).toBe(true);
  });

  test("a ${workspace} line (#687 P4) is listed adoptable with its note, said to hold in every session's workspace, adopted only when shown, and a decline sticks", async () => {
    const { owner, projectId, dir } = await setUp();
    writeRemembered(dir, [], [allow("w1", "tool:Read(${workspace}/notes/a.md)")]);
    const listed = ok<{ rulesHash: string; rememberedHash: string; rules: Array<{ id: string; adoptable?: boolean }> }>(await owner.call("agent.rules.list", { projectId }));
    expect(listed.rules.find((r) => r.id === "w1")).toMatchObject({ adoptable: true });
    // Not shown, not adopted: a trust whose prompt listed nothing adopts nothing.
    expect(ok<{ adoptedTotal: number }>(await confirmed(owner, "agent.project.trust", { projectId, expectedHash: listed.rulesHash, expectedRememberedHash: listed.rememberedHash, expectedAdopt: [] })).adoptedTotal).toBe(0);
    const p = person();
    expect((await run(["project", "trust", projectId], p)).exit).toBe(0);
    expect(p.shown.find((t) => t.startsWith("Adopted with this trust"))).toBe(
      [
        "Adopted with this trust: 1 allows other people remembered (finisher.remembered.json).",
        "Agents of this project then run exactly these without asking:",
        "A ${workspace} line holds in every session's own workspace of this project.",
        "  w1  project  allow tool:Read(${workspace}/notes/a.md)  (finisher.remembered.json)  [each session's own workspace]",
      ].join("\n"),
    );
    expect((await run(["agent", "rules", "ls", "--project", projectId])).out).toContain("w1  project  allow tool:Read(${workspace}/notes/a.md)  (finisher.remembered.json)  [each session's own workspace]  [adopted: lifts a matching ask]");
    expect(ok<{ removed: boolean; declined?: boolean }>(await confirmed(owner, "agent.rules.remove", { id: "w1" }))).toEqual({ removed: false, declined: true });
    const q = person();
    await run(["project", "trust", projectId], q);
    expect(q.shown).toContain("Adopted with this trust: none.\nNot adopted: 0 name host paths or shell text, 1 you removed earlier.");
    expect((await run(["agent", "rules", "ls", "--project", projectId])).out).toContain("w1  project  allow tool:Read(${workspace}/notes/a.md)  (finisher.remembered.json)  [each session's own workspace]  [declined on this server]");
  });

  test("N = 0: no adoption block without anything to say; the hash is sent all the same, so a line written meanwhile is refused", async () => {
    const { owner, projectId, dir } = await setUp();
    writeFileSync(join(dir, RULES_FILE), JSON.stringify({ rules: [{ id: "p1", effect: "deny", command: "export" }] }));
    const p = person();
    const trusted = await run(["project", "trust", projectId], p);
    expect(trusted.exit).toBe(0);
    expect(p.shown).toEqual([
      "p1  project  deny export  (finisher.rules.json)  [ignored: project not trusted]",
      `This trusts project ${projectId}'s finisher.rules.json as it is now (1 rules above): they apply until a file changes.`,
      `To confirm, type the project id's first 8 characters: ${projectId.slice(0, 8)}`,
    ]);
    expect(trusted.out).toBe(`Trusted project ${projectId}: 1 rules (${ok<{ rulesHash: string }>(await owner.call("agent.rules.list", { projectId })).rulesHash}), adopted 0.\n`);
    // Host-path and shell allows only: the counts, nothing adopted.
    writeRemembered(dir, [allow("h1", "tool:Read(/etc/hosts)"), allow("s1", "tool:Bash(ls)")]);
    const q = person();
    await run(["project", "trust", projectId], q);
    expect(q.shown).toContain("Adopted with this trust: none.\nNot adopted: 2 name host paths or shell text, 0 you removed earlier.");
    expect(q.shown.some((t) => t.includes("and this adopts"))).toBe(false);
  });

  test("a line written between the listing and the confirmation is refused, and nothing changes", async () => {
    const { owner, projectId, dir } = await setUp();
    writeRemembered(dir, [allow("a1", "checkpoint")]);
    const listed = ok<{ rulesHash: string; rememberedHash: string; rules: Array<{ id: string; adoptable?: boolean }> }>(await owner.call("agent.rules.list", { projectId }));
    writeRemembered(dir, [allow("a1", "checkpoint"), allow("b1", "render")]);
    const e = await confirmed(owner, "agent.project.trust", { projectId, expectedHash: listed.rulesHash, expectedRememberedHash: listed.rememberedHash, expectedAdopt: listed.rules.filter((r: { adoptable?: boolean }) => r.adoptable === true).map((r: { id: string }) => r.id) });
    expect(e.ok ? undefined : [e.error.code, (e.error.details as { field?: string }).field]).toEqual(["INVALID_REQUEST", "expectedRememberedHash"]);
    expect(ok<{ projectRules: string }>(await owner.call("agent.rules.list", { projectId })).projectRules).toBe("none");
    expect(ok<{ rules: Array<{ id: string; remembered?: true }> }>(await owner.call("agent.rules.list", { projectId })).rules.filter((r) => r.remembered === true)).toEqual([]);
  });

  test("audited: the trust with the remembered hash and the count, one agent.rule.add per adopted rule, a decline", async () => {
    const { owner, projectId, dir } = await setUp();
    const ruleId = "01KA0000000000000000000000";
    writeRemembered(dir, [allow(ruleId, "checkpoint")]);
    const listed = ok<{ rulesHash: string; rememberedHash: string; rules: Array<{ id: string; adoptable?: boolean }> }>(await owner.call("agent.rules.list", { projectId }));
    expect(ok<{ adoptedTotal: number }>(await confirmed(owner, "agent.project.trust", { projectId, expectedHash: listed.rulesHash, expectedRememberedHash: listed.rememberedHash, expectedAdopt: listed.rules.filter((r: { adoptable?: boolean }) => r.adoptable === true).map((r: { id: string }) => r.id) })).adoptedTotal).toBe(1);
    ok(await confirmed(owner, "agent.rules.remove", { id: ruleId }));
    const { entries } = ok<{ entries: Array<{ kind: string; details: Record<string, unknown> }> }>(await owner.call("auth.audit.list", {}));
    const of = (kind: string) => entries.find((x) => x.kind === kind)?.details;
    expect(of("agent.project.trust")).toEqual({ rpc: "agent.project.trust", projectId, rulesHash: "none", rememberedHash: listed.rememberedHash, adopted: 1 });
    expect(of("agent.rule.add")).toEqual({ rpc: "agent.project.trust", ruleId, layer: "project", value: "allow", projectId, from: "adopt" });
    expect(of("agent.rule.remove")).toEqual({ rpc: "agent.rules.remove", ruleId, layer: "project", projectId, declined: true });
  });

  test("an agent (and a local principal) can never trust, so never adopt", async () => {
    const { local, projectId, dir, a } = await setUp();
    writeRemembered(dir, [allow("a1", "checkpoint")]);
    const listed = ok<{ rulesHash: string; rememberedHash: string; rules: Array<{ id: string; adoptable?: boolean }> }>(await local.call("agent.rules.list", { projectId }));
    for (const c of [a, local]) {
      const e = await c.call("agent.project.trust", { projectId, expectedHash: listed.rulesHash, expectedRememberedHash: listed.rememberedHash, expectedAdopt: listed.rules.filter((r: { adoptable?: boolean }) => r.adoptable === true).map((r: { id: string }) => r.id) });
      expect(e.ok ? undefined : [e.error.code, (e.error.details as { reason?: string }).reason]).toEqual(["SCOPE_DENIED", "principalKind"]);
    }
    expect(code(await a.call("agent.rules.remove", { id: "a1" }))).toBe("SCOPE_DENIED");
    expect(ok<{ rules: Array<{ id: string; adoptable?: true }> }>(await local.call("agent.rules.list", { projectId })).rules.find((r) => r.id === "a1")).toMatchObject({ adoptable: true });
  });
});
