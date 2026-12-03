// A remembered allow lifts a matching ask (sub-project 7B Decisions 4 and 12, owner decision
// 2026-11-08): an exact `allow` a person's `remember` wrote lifts an `ask` from the local,
// project, user and role layers for the call it covers; never a `deny`, never a managed `ask`.
// The lift needs the server's own record of the remember (`agent_remembered`): a rule that only
// claims `approval:<id>` (a file, a hand-added rule) lifts nothing. A project remember writes
// `finisher.remembered.json` (#678), which applies with any trust row of the project.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Approval, ListedRule, Principal, Session } from "@finisher/contracts";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test, vi } from "vitest";
import { manualClock } from "../src/agent/clock.ts";
import { commandNaming } from "../src/agent/command-of.ts";
import { ruleLine } from "../src/agent/console-rules.ts";
import { rememberNow, removeRemembered } from "../src/agent/remember.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { LayeredRules, NOTHING_RESOLVED, RuleSet } from "../src/agent/rules.ts";
import { listed } from "../src/agent/rules-rpc.ts";
import "../src/agent/store.ts";
import { NO_FILE } from "../src/agent/trust.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { ChainRegistry, CONTROL_CHAINS } from "../src/control/migrations.ts";
import { AGENT_MIGRATIONS } from "../src/control/migrations/agent/index.ts";
import { DatabaseSync } from "node:sqlite";
import { ALIAS_REGISTRY, aliasTx } from "./support/alias-registry.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { addAsset, commit, confirmed, type Exit, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";
import { BUNDLED_ROLES } from "./support/agents-pack.ts";

// One server for the file (#1059: a server per test crossed vitest's 5 s under load). Every test
// makes its own projects and sessions, so local rules, approvals and remembered records are its
// own; what a test changes server-wide is put back after it: the user and managed settings files
// and the editor role's rules (read live through `roleRules`).
let dir: string;
let server: AgentServer;
let n = 0;
const id = () => `01T${String(++n).padStart(23, "0")}`;
const EDITOR = BUNDLED_ROLES.get("editor")!;
let roleRules = EDITOR.rules;
const SERVER_FILES = ["settings.json", "managed-settings.json"];
let atStart: Map<string, Buffer | undefined>;

beforeAll(async () => {
  dir = mkdtempSync(join(tmpdir(), "agent-lift-"));
  const serverData = join(dir, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  server = new AgentServer(serverData);
  server.agentOptions = { ...server.agentOptions, roles: new Map([...BUNDLED_ROLES, ["editor", { ...EDITOR, get rules() { return roleRules; } }]]) };
  await server.start();
  atStart = new Map(SERVER_FILES.map((f) => [f, readIf(join(serverData, f))]));
});

afterEach(async () => {
  // A spy on the shared server's store never outlives its test, whatever its assertions did.
  vi.restoreAllMocks();
  roleRules = EDITOR.rules;
  for (const [f, bytes] of atStart) {
    const path = join(server.serverData, f);
    if (bytes === undefined) rmSync(path, { force: true });
    else writeFileSync(path, bytes);
  }
  for (const c of server.clients.splice(0)) await c.close();
});

afterAll(async () => {
  await server?.stop();
  if (dir !== undefined) rmSync(dir, { recursive: true, force: true });
});

function readIf(path: string): Buffer | undefined {
  try {
    return readFileSync(path);
  } catch {
    return undefined;
  }
}

const details = (e: Exit) => (e.ok ? undefined : (e.error.details as Record<string, unknown>));
const checkpoint = (c: NdjsonClient, projectId: string, branch: string, name = "c1") => c.call("history.checkpoint", { projectId, branch, name, txId: id(), author: "x" });
const answer = (owner: NdjsonClient, approvalId: string, decision: "allow" | "deny", remember?: string) =>
  confirmed(owner, "agent.approval.answer", { id: approvalId, decision, ...(remember === undefined ? {} : { remember }) });
const settings = (file: string, rules: unknown[]) => writeFileSync(join(server.serverData, file), JSON.stringify({ agents: { rules } }));

/** A project and a running session; `ask` adds a local `ask checkpoint` for the session. */
async function setUp(o: { ask?: boolean; projectDir?: string } = {}) {
  const local = await server.local();
  const projectDir = o.projectDir ?? join(dir, `P${++n}`);
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: projectDir, name: "P", rate: "30" })).projectId;
  ok(await commit(local, projectId, tx(id(), 0, [addAsset()])));
  const owner = await server.console();
  const s = await session(local, owner, projectId, o.ask ?? true);
  return { local, owner, projectId, projectDir, ...s };
}

async function session(local: NdjsonClient, owner: NdjsonClient, projectId: string, ask = true) {
  const opened = await open(server.core, local, projectId);
  if (ask) ok(await confirmed(owner, "agent.rules.add", { effect: "ask", command: "checkpoint", sessionId: opened.session.id }));
  server.core.store.startRun(opened.session.id, { trigger: "prompt" });
  const a = await server.agent(opened.credentialPath);
  return { session: opened.session, a, root: opened.session.rootBranch! };
}

/** The layer and rule of the card an ask opened. */
const asked = (e: Exit) => {
  const subject = server.core.store.approval(String(details(e)?.approval))?.subject as { layer?: string; rule?: string; command?: string } | undefined;
  return { code: code(e), layer: subject?.layer, rule: subject?.rule, command: subject?.command };
};

/** A project folder holding `rules` as its `finisher.rules.json`. */
function projectFolder(rules: unknown[]): string {
  const d = join(dir, `F${++n}`);
  mkdirSync(d);
  writeFileSync(join(d, "finisher.rules.json"), JSON.stringify({ rules }));
  return d;
}

/** Trusts a project's rules file as it is now. */
async function trust(owner: NdjsonClient, projectId: string) {
  const { rulesHash } = ok<{ rulesHash: string }>(await owner.call("agent.rules.list", { projectId }));
  ok(await confirmed(owner, "agent.project.trust", { projectId, expectedHash: rulesHash }));
}

/** Asks, has a person allow with `remember`, and answers the approval id. */
async function rememberAllow(owner: NdjsonClient, a: NdjsonClient, projectId: string, root: string, scope: string) {
  const first = await checkpoint(a, projectId, root, "c1");
  expect(code(first)).toBe("APPROVAL_PENDING");
  const approvalId = String(details(first)!.approval);
  const r = ok<{ rule: ListedRule; notice?: string }>(await answer(owner, approvalId, "allow", scope));
  return { approvalId, rule: r.rule, notice: r.notice };
}

describe("a remembered allow lifts a matching ask", () => {
  test("session: the second identical call goes through without a card, and so do others of the command; no notice", async () => {
    const { owner, projectId, a, root } = await setUp();
    const { approvalId, notice } = await rememberAllow(owner, a, projectId, root, "session");
    expect(notice).toBeUndefined();
    // The identical request (a checkpoint name is used once: the rest are others of the command).
    for (const name of ["c1", "c2", "c3"]) expect(code(await checkpoint(a, projectId, root, name)), name).toBeUndefined();
    // The lift let them through: the answer's one-time grant was never needed.
    expect(server.core.store.approval(approvalId)!.consumedAt).toBeUndefined();
  });

  test("it lifts asks from the local, project (trusted), user and role layers together, for each scope", async () => {
    const roleAsk = { id: "role.ask", effect: "ask" as const, command: "checkpoint", layer: "role" as const, source: "role:editor", createdAt: 0 };
    roleRules = [...EDITOR.rules, roleAsk];
    settings("settings.json", [{ id: "u.ask", effect: "ask", command: "checkpoint" }]);
    for (const scope of ["session", "projectLocal", "project"]) {
      const { owner, projectId, a, root } = await setUp({ projectDir: projectFolder([{ id: "p.ask", effect: "ask", command: "checkpoint" }]) });
      await trust(owner, projectId);
      // Each layer asks on its own (the session's local ask is the first named).
      const { rule } = await rememberAllow(owner, a, projectId, root, scope);
      expect(rule.applies, scope).toBe(true);
      expect(code(await checkpoint(a, projectId, root, "c1")), scope).toBeUndefined();
      expect(code(await checkpoint(a, projectId, root, "again")), scope).toBeUndefined();
    }
  });

  test("each layer's ask alone is lifted (project, user, role)", async () => {
    // Project only.
    const p = await setUp({ ask: false, projectDir: projectFolder([{ id: "p.ask", effect: "ask", command: "checkpoint" }]) });
    await trust(p.owner, p.projectId);
    await rememberAllow(p.owner, p.a, p.projectId, p.root, "session");
    expect(code(await checkpoint(p.a, p.projectId, p.root, "x"))).toBeUndefined();
    // User only.
    settings("settings.json", [{ id: "u.ask", effect: "ask", command: "checkpoint" }]);
    const u = await setUp({ ask: false });
    await rememberAllow(u.owner, u.a, u.projectId, u.root, "session");
    expect(code(await checkpoint(u.a, u.projectId, u.root, "x"))).toBeUndefined();
    writeFileSync(join(server.serverData, "settings.json"), "{}");
    // Role only.
    roleRules = [...EDITOR.rules, { id: "role.ask", effect: "ask", command: "checkpoint", layer: "role", source: "role:editor", createdAt: 0 }];
    const r = await setUp({ ask: false });
    expect(asked(await checkpoint(r.a, r.projectId, r.root, "y"))).toMatchObject({ code: "APPROVAL_PENDING", layer: "role" });
    await rememberAllow(r.owner, r.a, r.projectId, r.root, "session");
    expect(code(await checkpoint(r.a, r.projectId, r.root, "x"))).toBeUndefined();
  });

  test("a managed ask stands; a deny is never lifted", async () => {
    const { owner, projectId, a, root, local } = await setUp();
    await rememberAllow(owner, a, projectId, root, "session");
    settings("managed-settings.json", [{ id: "m.ask", effect: "ask", command: "checkpoint" }]);
    expect(asked(await checkpoint(a, projectId, root, "m"))).toMatchObject({ code: "APPROVAL_PENDING", layer: "managed", rule: "m.ask" });
    writeFileSync(join(server.serverData, "managed-settings.json"), "{}");
    expect(code(await checkpoint(a, projectId, root, "free"))).toBeUndefined();
    // A deny from any layer refuses it.
    settings("settings.json", [{ id: "u.deny", effect: "deny", command: "checkpoint" }]);
    expect(details(await checkpoint(a, projectId, root, "u"))).toMatchObject({ rule: "u.deny", layer: "user" });
    writeFileSync(join(server.serverData, "settings.json"), "{}");
    const b = await session(local, owner, projectId);
    await rememberAllow(owner, b.a, projectId, b.root, "projectLocal");
    ok(await confirmed(owner, "agent.rules.add", { effect: "deny", command: "checkpoint", sessionId: b.session.id }));
    expect(code(await checkpoint(b.a, projectId, b.root, "d"))).toBe("RULE_DENIED");
  });

  test("a hand-added allow lifts nothing; a remembered one covers only its command, session and project", async () => {
    const { owner, projectId, a, root, local, session: s } = await setUp();
    // A person's own allows (`agent.rules.add`) for the session and the project: the ask stands.
    ok(await confirmed(owner, "agent.rules.add", { effect: "allow", command: "checkpoint", sessionId: s.id }));
    ok(await confirmed(owner, "agent.rules.add", { effect: "allow", command: "checkpoint", projectId }));
    expect(code(await checkpoint(a, projectId, root, "h"))).toBe("APPROVAL_PENDING");
    // Another name of the same call (`rpc:history.checkpoint`) keeps its own ask.
    ok(await confirmed(owner, "agent.rules.add", { effect: "ask", command: "rpc:history.checkpoint", sessionId: s.id }));
    await rememberAllow(owner, a, projectId, root, "session");
    expect(asked(await checkpoint(a, projectId, root, "rpc"))).toMatchObject({ code: "APPROVAL_PENDING", command: "rpc:history.checkpoint" });
    // Another session of the project: remembered for session A only.
    const other = await session(local, owner, projectId);
    expect(code(await checkpoint(other.a, projectId, other.root, "o"))).toBe("APPROVAL_PENDING");
    // projectLocal covers the project's sessions, and no other project's.
    await rememberAllow(owner, other.a, projectId, other.root, "projectLocal");
    expect(code(await checkpoint(other.a, projectId, other.root, "o2"))).toBeUndefined();
    const third = await session(local, owner, projectId);
    expect(code(await checkpoint(third.a, projectId, third.root, "t"))).toBeUndefined();
    const elsewhere = await setUp();
    expect(code(await checkpoint(elsewhere.a, elsewhere.projectId, elsewhere.root, "e"))).toBe("APPROVAL_PENDING");
  });

  test("a forged approval source lifts nothing: a settings or project rule claiming one, or reusing a remembered rule's id", async () => {
    const { owner, projectId, projectDir, a, root, local } = await setUp();
    const { approvalId, rule } = await rememberAllow(owner, a, projectId, root, "session");
    // Session B of the same project, with its own ask.
    const b = await session(local, owner, projectId);
    const forged = [
      { id: rule.id, effect: "allow", command: "checkpoint", source: `approval:${approvalId}` },
      { id: `approval:${approvalId}`, effect: "allow", command: "checkpoint" },
    ];
    settings("settings.json", forged);
    const file = join(projectDir, "finisher.rules.json");
    writeFileSync(file, JSON.stringify({ rules: forged }));
    await trust(owner, projectId);
    // The files' rules are read with their own source, whatever they claim.
    const now = ok<{ rules: ListedRule[] }>(await owner.call("agent.rules.list", { sessionId: b.session.id })).rules;
    expect(now.filter((r) => (r.layer === "user" || r.layer === "project") && r.effect === "allow").map((r) => r.source).sort()).toEqual(["finisher.rules.json", "finisher.rules.json", "settings.json", "settings.json"]);
    expect(code(await checkpoint(b.a, projectId, b.root, "f"))).toBe("APPROVAL_PENDING");
    // Nor does a local row that only claims the source (written by anything but `remember`).
    const claimed = server.agents.ruleStore.add({ id: "01FORGED000000000000000000", effect: "allow", command: "checkpoint", projectId, sessionId: b.session.id, source: `approval:${approvalId}`, createdAt: 1 });
    expect(claimed.source).toBe(`approval:${approvalId}`);
    expect(code(await checkpoint(b.a, projectId, b.root, "g"))).toBe("APPROVAL_PENDING");
    expect(JSON.parse(readFileSync(file, "utf8"))).toEqual({ rules: forged });
  });

  test("a remembered project allow lifts while it is in the remembered file of a trusted project, and stops once a person takes it out", async () => {
    const { owner, projectId, projectDir, a, root } = await setUp({ projectDir: projectFolder([]) });
    await trust(owner, projectId);
    const { rule } = await rememberAllow(owner, a, projectId, root, "project");
    expect(rule).toMatchObject({ layer: "project", source: "finisher.remembered.json", applies: true });
    expect(code(await checkpoint(a, projectId, root, "p"))).toBeUndefined();
    // The same rule copied into another (trusted) project's files proves nothing there.
    const q = await setUp({ projectDir: projectFolder([{ id: rule.id, effect: "allow", command: "checkpoint" }]) });
    writeFileSync(join(q.projectDir, "finisher.remembered.json"), JSON.stringify({ version: 1, rules: [{ id: rule.id, effect: "allow", command: "checkpoint" }] }));
    await trust(q.owner, q.projectId);
    expect(code(await checkpoint(q.a, q.projectId, q.root, "q"))).toBe("APPROVAL_PENDING");
    // Taken out of the remembered file: no trust needed for it to stop.
    writeFileSync(join(projectDir, "finisher.remembered.json"), JSON.stringify({ version: 1, rules: [] }));
    expect(code(await checkpoint(a, projectId, root, "p2"))).toBe("APPROVAL_PENDING");
  });

  test("a remembered deny proves nothing: flipped to allow in the remembered file, it lifts no ask", async () => {
    const { owner, projectId, projectDir, a, root } = await setUp({ projectDir: projectFolder([]) });
    await trust(owner, projectId);
    const first = await checkpoint(a, projectId, root, "c1");
    expect(code(first)).toBe("APPROVAL_PENDING");
    const recorded = vi.spyOn(server.agents.ruleStore, "remembered");
    const { rule } = ok<{ rule: ListedRule }>(await answer(owner, String(details(first)!.approval), "deny", "project"));
    // Only an allow is recorded.
    expect(recorded).not.toHaveBeenCalled();
    expect(rule).toMatchObject({ layer: "project", effect: "deny" });
    expect(code(await checkpoint(a, projectId, root, "d"))).toBe("RULE_DENIED");
    // A person (or anything that can write the folder) edits the remembered deny into an allow.
    const file = join(projectDir, "finisher.remembered.json");
    const j = JSON.parse(readFileSync(file, "utf8")) as { version: number; rules: Array<Record<string, unknown>> };
    writeFileSync(file, JSON.stringify({ ...j, rules: j.rules.map((r) => (r.id === rule.id ? { ...r, effect: "allow" } : r)) }));
    expect(code(await checkpoint(a, projectId, root, "flipped"))).toBe("APPROVAL_PENDING");
    const listed = ok<{ rules: ListedRule[] }>(await owner.call("agent.rules.list", { projectId })).rules.find((r) => r.id === rule.id);
    expect(listed).toMatchObject({ effect: "allow", applies: true });
    expect(listed?.remembered).toBeUndefined();
  });

  test("only an allow record proves: a deny is never recorded, and a record of one proves no allow", async () => {
    const { owner, projectId, a, root } = await setUp();
    const store = server.agents.ruleStore;
    // A projectLocal deny is remembered (a rule like any other) without a record.
    const first = await checkpoint(a, projectId, root, "c1");
    const { rule: deny } = ok<{ rule: ListedRule }>(await answer(owner, String(details(first)!.approval), "deny", "projectLocal"));
    expect(deny).toMatchObject({ layer: "local", effect: "deny", source: `approval:${String(details(first)!.approval)}` });
    expect(store.proves({ ...deny, effect: "allow" }, undefined)).toBe(false);
    expect(() => store.add({ id: "01REMEMBEREDDENY0000000000", effect: "deny", command: "checkpoint", projectId, source: "approval:01D", createdAt: 1 }, "01D")).toThrow();
    expect(store.get("01REMEMBEREDDENY0000000000")).toBeUndefined();
    const fileRule = { id: "01FILERULE0000000000000000", effect: "allow" as const, command: "checkpoint", layer: "project" as const, source: "finisher.rules.json", createdAt: 0 };
    store.remembered({ ruleId: fileRule.id, layer: "project", projectId, effect: "deny" as "allow", command: "checkpoint", approvalId: "01D", createdAt: 1 });
    expect(store.proves(fileRule, projectId)).toBe(false);
    store.forget(projectId, fileRule.id);
    store.remembered({ ruleId: fileRule.id, layer: "project", projectId, effect: "allow", command: "checkpoint", approvalId: "01D", createdAt: 1 });
    expect(store.proves(fileRule, projectId)).toBe(true);
  });

  test("trusting without a remembered rule in either file drops its record: written back by hand, it lifts nothing", async () => {
    const { owner, projectId, projectDir, a, root } = await setUp({ projectDir: projectFolder([]) });
    await trust(owner, projectId);
    const { rule } = await rememberAllow(owner, a, projectId, root, "project");
    expect(code(await checkpoint(a, projectId, root, "p"))).toBeUndefined();
    // The listing a person trusts from says which allows are remembered (they lift asks).
    const listed = () => owner.call("agent.rules.list", { projectId }).then((e) => ok<{ rules: ListedRule[] }>(e));
    expect((await listed()).rules.find((r) => r.id === rule.id)).toMatchObject({ remembered: true, applies: true });
    const file = join(projectDir, "finisher.remembered.json");
    const bytes = readFileSync(file);
    writeFileSync(file, JSON.stringify({ version: 1, rules: [] }));
    await trust(owner, projectId);
    writeFileSync(file, bytes);
    expect((await listed()).rules.find((r) => r.id === rule.id)).toMatchObject({ applies: true });
    expect((await listed()).rules.find((r) => r.id === rule.id)?.remembered).toBeUndefined();
    expect(code(await checkpoint(a, projectId, root, "back"))).toBe("APPROVAL_PENDING");
  });

  test("trusting keeps the record of a remembered rule still in the remembered file; listings mark remembered allows", async () => {
    const { owner, projectId, projectDir, a, root } = await setUp({ projectDir: projectFolder([]) });
    await trust(owner, projectId);
    const { rule } = await rememberAllow(owner, a, projectId, root, "project");
    // The rules file changes and is trusted again: the remembered rule keeps its record.
    writeFileSync(join(projectDir, "finisher.rules.json"), JSON.stringify({ rules: [{ id: "other", effect: "ask", command: "render" }] }));
    expect(code(await checkpoint(a, projectId, root, "changed"))).toBeUndefined();
    await trust(owner, projectId);
    expect(code(await checkpoint(a, projectId, root, "kept"))).toBeUndefined();
    const rules = ok<{ rules: ListedRule[] }>(await owner.call("agent.rules.list", { projectId })).rules;
    const kept = rules.find((r) => r.id === rule.id)!;
    expect(kept).toMatchObject({ remembered: true });
    // The console's listing says so; other rules do not.
    expect(ruleLine(kept)).toContain("[remembered: lifts a matching ask]");
    expect(ruleLine(rules.find((r) => r.id === "other")!)).not.toContain("remembered");
    // So does the listing of every local rule and the server's (a remembered local allow).
    const e = await setUp();
    const { rule: localRule } = await rememberAllow(e.owner, e.a, e.projectId, e.root, "projectLocal");
    expect(ok<{ rules: ListedRule[] }>(await owner.call("agent.rules.list", {})).rules.find((r) => r.id === localRule.id)).toMatchObject({ remembered: true });
  });

  test("a remembered allow of project A lifts no ask of project B when a call names both (the server's layers)", async () => {
    // No RPC names two projects for an agent today (a session's credential reaches its own; a
    // session-less one's call names one, its other keys stripped at decode), so the server's own
    // layers are asked for a call naming both, as stage 5 would.
    const A = await setUp({ ask: false });
    const B = await setUp({ ask: false, projectDir: projectFolder([{ id: "p.ask", effect: "ask", command: "render" }]) });
    await trust(B.owner, B.projectId);
    const store = server.agents.ruleStore;
    store.add({ id: "01REMEMBEREDA0000000000000", effect: "allow", command: "render", projectId: A.projectId, source: "approval:01APPROVALA", createdAt: 1 }, "01APPROVALA");
    ok(await confirmed(A.owner, "agent.rules.add", { effect: "ask", command: "render", projectId: A.projectId }));
    const decide = (projectIds: string[], session?: Session) => {
      const layered = server.agents.rules.layers({ projectIds, ...(session === undefined ? {} : { session }) });
      return new RuleSet(layered.rules, layered.lifts).decide(["render"], session, NOTHING_RESOLVED);
    };
    expect(decide([A.projectId]).effect).toBe("allow");
    // B's project-file ask stands, and so does a local ask bound to B.
    expect(decide([A.projectId, B.projectId])).toMatchObject({ effect: "ask", rule: { id: "p.ask" } });
    writeFileSync(join(B.projectDir, "finisher.rules.json"), JSON.stringify({ rules: [] }));
    await trust(B.owner, B.projectId);
    expect(decide([A.projectId, B.projectId]).effect).toBe("allow");
    ok(await confirmed(A.owner, "agent.rules.add", { effect: "ask", command: "render", projectId: B.projectId }));
    expect(decide([A.projectId, B.projectId])).toMatchObject({ effect: "ask", layer: "local" });
    // An ask of every project (user layer) stands while B has no remembered allow of its own.
    settings("settings.json", [{ id: "u.ask", effect: "ask", command: "render" }]);
    expect(decide([A.projectId])).toMatchObject({ effect: "allow" });
    store.add({ id: "01REMEMBEREDB0000000000000", effect: "allow", command: "render", projectId: B.projectId, source: "approval:01APPROVALB", createdAt: 1 }, "01APPROVALB");
    expect(decide([A.projectId, B.projectId]).effect).toBe("allow");
    // A session's remembered allow lifts for that session only.
    store.add({ id: "01REMEMBEREDS0000000000000", effect: "allow", command: "export", projectId: A.projectId, sessionId: A.session.id, source: "approval:01APPROVALS", createdAt: 1 }, "01APPROVALS");
    ok(await confirmed(A.owner, "agent.rules.add", { effect: "ask", command: "export", projectId: A.projectId }));
    const exportIn = (session: Session) => {
      const layered = server.agents.rules.layers({ session, projectIds: [A.projectId] });
      return new RuleSet(layered.rules, layered.lifts).decide(["export"], session, NOTHING_RESOLVED).effect;
    };
    expect(exportIn(A.session)).toBe("allow");
    const other = await session(A.local, A.owner, A.projectId, false);
    expect(exportIn(other.session)).toBe("ask");
  });
});

// #678 review: removing a project remembered allow sticks. The record goes with the entry at the
// next decision (not only at trust), so writing the line back (a sync conflict, a backup, another
// person) lifts nothing; `agent.rules.remove` takes one out of the remembered file with its record.
describe("removing a project remembered rule (#678 review)", () => {
  const remembered = (projectDir: string) => join(projectDir, "finisher.remembered.json");
  const entries = (projectDir: string) => (JSON.parse(readFileSync(remembered(projectDir), "utf8")) as { rules: Array<{ id: string }> }).rules.map((r) => r.id);

  test("an allow deleted from the remembered file by hand loses its record at the next decision: written back, it lifts nothing", async () => {
    const { owner, projectId, projectDir, a, root } = await setUp({ projectDir: projectFolder([]) });
    await trust(owner, projectId);
    const { rule } = await rememberAllow(owner, a, projectId, root, "project");
    expect(code(await checkpoint(a, projectId, root, "p"))).toBeUndefined();
    const bytes = readFileSync(remembered(projectDir));
    writeFileSync(remembered(projectDir), JSON.stringify({ version: 1, rules: [] }));
    expect(code(await checkpoint(a, projectId, root, "gone"))).toBe("APPROVAL_PENDING");
    // Put back, with no trust step: the record is gone, so it lifts nothing.
    writeFileSync(remembered(projectDir), bytes);
    expect(code(await checkpoint(a, projectId, root, "back"))).toBe("APPROVAL_PENDING");
    expect(server.agents.ruleStore.proves({ ...rule, createdAt: 0 }, projectId)).toBe(false);
  });

  test("a remembered file this server cannot read whole drops no record: a newer version, invalid JSON, a link", async () => {
    const { owner, projectId, projectDir, a, root } = await setUp({ projectDir: projectFolder([]) });
    await trust(owner, projectId);
    await rememberAllow(owner, a, projectId, root, "project");
    const bytes = readFileSync(remembered(projectDir));
    const target = join(dir, "elsewhere.json");
    writeFileSync(target, JSON.stringify({ version: 1, rules: [] }));
    const cases: Array<[string, () => void]> = [
      ["newer", () => writeFileSync(remembered(projectDir), JSON.stringify({ version: 2, rules: [] }))],
      ["invalid", () => writeFileSync(remembered(projectDir), "{ not json")],
    ];
    if (process.platform !== "win32") cases.push(["link", () => symlinkSync(target, remembered(projectDir))]);
    for (const [name, make] of cases) {
      rmSync(remembered(projectDir), { force: true });
      make();
      expect(code(await checkpoint(a, projectId, root, `${name}1`)), name).toBe("APPROVAL_PENDING");
      rmSync(remembered(projectDir), { force: true });
      writeFileSync(remembered(projectDir), bytes);
      expect(code(await checkpoint(a, projectId, root, `${name}2`)), name).toBeUndefined();
    }
  });

  test("rm without a project of a rules-file remembered allow is refused with the hint (inRulesFile)", async () => {
    const { owner, projectId, projectDir } = await setUp({ ask: false, projectDir: projectFolder([]) });
    const legacy = { id: "01LEGACY0000000000000000000", effect: "allow", command: "export" };
    writeFileSync(join(projectDir, "finisher.rules.json"), JSON.stringify({ rules: [legacy] }));
    server.agents.ruleStore.remembered({ ruleId: legacy.id, layer: "project", projectId, effect: "allow", command: "export", approvalId: "01APPROVAL", createdAt: 1 });
    const e = await confirmed(owner, "agent.rules.remove", { id: legacy.id });
    expect(e.ok ? undefined : [e.error.code, (e.error.details as { reason?: string }).reason]).toEqual(["INVALID_REQUEST", "inRulesFile"]);
  });

  test("agent.rules.remove takes a remembered allow out of the remembered file with its record; a deny by its project", async () => {
    const { owner, local, projectId, projectDir, a, root } = await setUp({ projectDir: projectFolder([]) });
    await trust(owner, projectId);
    const { rule } = await rememberAllow(owner, a, projectId, root, "project");
    // Not a person: refused.
    expect(code(await local.call("agent.rules.remove", { id: rule.id }))).toBe("SCOPE_DENIED");
    expect(ok<{ removed: boolean }>(await confirmed(owner, "agent.rules.remove", { id: rule.id }))).toEqual({ removed: true });
    expect(entries(projectDir)).toEqual([]);
    expect(server.agents.ruleStore.proves({ ...rule, createdAt: 0 }, projectId)).toBe(false);
    expect(code(await checkpoint(a, projectId, root, "removed"))).toBe("APPROVAL_PENDING");
    // Again: nothing to remove.
    expect(ok<{ removed: boolean }>(await confirmed(owner, "agent.rules.remove", { id: rule.id }))).toEqual({ removed: false });
    // A remembered deny has no record: it is named with its project.
    writeFileSync(remembered(projectDir), JSON.stringify({ version: 1, rules: [{ id: "01DENY0000000000000000000A", effect: "deny", command: "checkpoint" }] }));
    expect(code(await checkpoint(a, projectId, root, "denied"))).toBe("RULE_DENIED");
    expect(ok<{ removed: boolean }>(await confirmed(owner, "agent.rules.remove", { id: "01DENY0000000000000000000A" }))).toEqual({ removed: false });
    expect(ok<{ removed: boolean }>(await confirmed(owner, "agent.rules.remove", { id: "01DENY0000000000000000000A", projectId }))).toEqual({ removed: true });
    expect(entries(projectDir)).toEqual([]);
    expect(code(await checkpoint(a, projectId, root, "free"))).toBe("APPROVAL_PENDING");
  });
});

// Arch D54 (#325): a remembered allow names a command by the spelling it was given in; the rows
// are never rewritten. Over a synthetic registry: `item.insert` was `clip.put` (live) and
// `clip.place` (retired); `item.place` shares its RPC.
describe("remembered allows through command aliases", () => {
  const naming = commandNaming(ALIAS_REGISTRY);

  test("a remembered allow of a live alias lifts its command's ask, of a retired one nothing (the server's layers)", async () => {
    const A = await setUp({ ask: false });
    ok(await confirmed(A.owner, "agent.rules.add", { effect: "ask", command: "item.insert", projectId: A.projectId }));
    const store = server.agents.ruleStore;
    const decide = () => {
      const layered = server.agents.rules.layers({ session: A.session, projectIds: [A.projectId] });
      return new RuleSet(layered.rules, layered.lifts, naming).decide(naming.candidatesOf("tx.commit", aliasTx({ op: "item.insert" })), A.session, NOTHING_RESOLVED);
    };
    expect(decide()).toMatchObject({ effect: "ask", command: "item.insert" });
    store.add({ id: "01REMEMBEREDR0000000000000", effect: "allow", command: "clip.place", projectId: A.projectId, source: "approval:01APPROVALR", createdAt: 1 }, "01APPROVALR");
    expect(decide()).toMatchObject({ effect: "ask", command: "item.insert", retiredRemembered: "clip.place" });
    store.add({ id: "01REMEMBEREDL0000000000000", effect: "allow", command: "clip.put", projectId: A.projectId, source: "approval:01APPROVALL", createdAt: 1 }, "01APPROVALL");
    expect(decide().effect).toBe("allow");
    // The row keeps the spelling it was given.
    expect(store.get("01REMEMBEREDL0000000000000")?.command).toBe("clip.put");
  });

  test("a listed rule says when its command is an old name, and the console shows it", async () => {
    const at = (command: string) => listed({ id: command, effect: "deny", command, layer: "user", source: "settings.json", createdAt: 0 }, true, false, naming);
    expect(at("clip.put")).toMatchObject({ renamed: { to: "item.insert", state: "live" }, oldNamesOnly: true });
    expect(at("clip.place")).toMatchObject({ renamed: { to: "item.insert", state: "retired" } });
    expect(at("clip.*")).toMatchObject({ oldNamesOnly: true });
    expect(at("clip.*")).not.toHaveProperty("renamed");
    expect(at("item.*")).not.toHaveProperty("oldNamesOnly");
    expect(ruleLine(at("clip.place"))).toContain("[renamed: now item.insert, old name retired]");
    expect(ruleLine(at("clip.put"))).toContain("[renamed: now item.insert]");
    expect(ruleLine(at("clip.*"))).toContain("[matches old names only]");
    expect(ruleLine(at("item.*"))).not.toContain("renamed");
  });
});

// A project remember writes `finisher.remembered.json`, never `finisher.rules.json` (owner decision
// 2026-11-24, #678): the rules file's hash, and every server's trust of it, stays put. Two servers
// (two control.db) over one project folder, as two machines sharing it by sync.
describe("the remembered file across servers (#678)", () => {
  const P = "P1";
  const clock = manualClock(1_794_571_200_000);
  const PERSON: Principal = { kind: "console", id: "owner", scopes: [], projects: "*", branches: "*", human: true };
  let base: string;
  let proj: string;
  let opened: ControlStore[];
  beforeEach(() => {
    base = mkdtempSync(join(tmpdir(), "remembered-servers-"));
    proj = join(base, "proj");
    mkdirSync(proj);
    opened = [];
  });
  afterEach(async () => {
    for (const c of opened) await c.close();
    rmSync(base, { recursive: true, force: true });
  });

  /** A server over the shared project folder: its own control.db, rule store and layers. */
  function serverAt(name: string) {
    const d = join(base, name);
    mkdirSync(d);
    const control = openControlStore(d, { serverId: name, checkpoint: false });
    opened.push(control);
    const ruleStore = new RuleStore(control.db);
    const rules = new LayeredRules({ serverData: d, store: ruleStore, roles: new Map(), dirOf: () => proj });
    const deps = { ruleStore, sessions: { get: () => ({ id: "S1", projectId: P }) as Session }, dirOf: () => proj, audit: { append: () => {} } as never, clock };
    let n = 0;
    const card = (command: string) => ({ id: `${name}-A${++n}`, sessionId: "S1", kind: "rule", status: "open", subject: { command }, argsHash: "h", requestedAt: 0, expiresAt: 1 }) as unknown as Approval;
    return {
      ruleStore,
      rules,
      remember: async (command: string, decision: "allow" | "deny") => (await rememberNow(deps, card(command), decision, "project", PERSON)).rule,
      decide: (command: string) => {
        const l = rules.layers({ projectIds: [P] });
        return new RuleSet(l.rules, l.lifts).decide([command], undefined, NOTHING_RESOLVED).effect;
      },
      trustNow: () => ruleStore.trust(P, rules.project(P).rulesHash ?? NO_FILE, "console:owner", 1),
      ask: (command: string) => ruleStore.add({ id: `${name}-ask-${command}`, effect: "ask", command, projectId: P, source: "agent.rules.add", createdAt: 1 }),
    };
  }
  const rulesFile = () => join(proj, "finisher.rules.json");
  const rememberedFile = () => join(proj, "finisher.remembered.json");

  test("a project remember leaves finisher.rules.json's bytes and rulesHash as they were; the trust still holds", async () => {
    const A = serverAt("A");
    writeFileSync(rulesFile(), JSON.stringify({ rules: [{ id: "p.deny", effect: "deny", command: "render" }] }));
    const bytes = readFileSync(rulesFile());
    A.trustNow();
    const hash = A.rules.project(P).rulesHash;
    A.ask("checkpoint");
    const allow = await A.remember("checkpoint", "allow");
    await A.remember("export", "deny");
    expect(readFileSync(rulesFile()).equals(bytes)).toBe(true);
    expect(A.rules.project(P)).toMatchObject({ status: "trusted", rulesHash: hash });
    expect(A.ruleStore.trustOf(P)!.rulesHash).toBe(hash);
    expect(JSON.parse(readFileSync(rememberedFile(), "utf8"))).toMatchObject({ version: 1, rules: expect.arrayContaining([{ id: allow.id, effect: "allow", command: "checkpoint" }, expect.objectContaining({ effect: "deny", command: "export" })]) });
    // On this server: the allow lifts the ask, the deny applies, the rules file's deny still does.
    expect([A.decide("checkpoint"), A.decide("export"), A.decide("render")]).toEqual(["allow", "deny", "deny"]);
  });

  test("another server with a trust row applies the remembered deny without re-trusting; without one nothing applies; the allow lifts nothing there", async () => {
    const A = serverAt("A");
    const B = serverAt("B");
    writeFileSync(rulesFile(), JSON.stringify({ rules: [{ id: "p.deny", effect: "deny", command: "render" }] }));
    A.trustNow();
    B.trustNow();
    const bTrust = B.ruleStore.trustOf(P);
    await A.remember("export", "deny");
    await A.remember("checkpoint", "allow");
    // B: trusted before the remember, still trusted (same hash), and the deny applies.
    expect(B.ruleStore.trustOf(P)).toEqual(bTrust);
    expect(B.rules.project(P).status).toBe("trusted");
    expect(B.decide("export")).toBe("deny");
    // A's remembered allow has no record on B: it lifts no ask there.
    B.ask("checkpoint");
    expect(B.decide("checkpoint")).toBe("ask");
    // A trust of another version of the rules file (changed) still lets the remembered rules apply.
    B.ruleStore.trust(P, `sha256:${"1".repeat(64)}`, "console:owner", 2);
    expect(B.rules.project(P).status).toBe("changed");
    expect([B.decide("export"), B.decide("render")]).toEqual(["deny", "allow"]);
    // A third server with no trust row: nothing of the folder applies.
    const C = serverAt("C");
    expect([C.decide("export"), C.decide("render")]).toEqual(["allow", "allow"]);
    expect(C.rules.project(P).remembered).toMatchObject({ applies: false });
  });

  test("a record names its file: a legacy allow's proves nothing in the remembered file, a remembered one's nothing in the rules file", async () => {
    const A = serverAt("A");
    A.ask("export");
    A.ask("checkpoint");
    const legacy = { id: "01LEGACY0000000000000000000", effect: "allow", command: "export" };
    writeFileSync(rulesFile(), JSON.stringify({ rules: [legacy] }));
    A.ruleStore.remembered({ ruleId: legacy.id, layer: "project", projectId: P, effect: "allow", command: "export", approvalId: "01APPROVAL", createdAt: 1 });
    A.trustNow();
    expect(A.decide("export")).toBe("allow");
    // Copied into the remembered file (and out of the rules file): it lifts nothing there.
    writeFileSync(rememberedFile(), JSON.stringify({ version: 1, rules: [legacy] }));
    writeFileSync(rulesFile(), JSON.stringify({ rules: [] }));
    A.trustNow();
    expect(A.decide("export")).toBe("ask");
    // A remembered allow copied into the trusted rules file lifts nothing there either.
    const rule = await A.remember("checkpoint", "allow");
    writeFileSync(rulesFile(), JSON.stringify({ rules: [{ id: rule.id, effect: "allow", command: "checkpoint" }] }));
    writeFileSync(rememberedFile(), JSON.stringify({ version: 1, rules: [] }));
    A.trustNow();
    expect(A.decide("checkpoint")).toBe("ask");
  });

  test("a hand revocation of a remembered allow sticks at this server's next read, whatever the rules file holds", async () => {
    const A = serverAt("A");
    A.ask("checkpoint");
    writeFileSync(rulesFile(), JSON.stringify({ rules: [] }));
    A.trustNow();
    const rule = await A.remember("checkpoint", "allow");
    const line = { id: rule.id, effect: "allow", command: "checkpoint" };
    const bytes = readFileSync(rememberedFile());
    // (b) A rules file that is not JSON does not stop the revocation.
    writeFileSync(rulesFile(), "{ not json");
    writeFileSync(rememberedFile(), JSON.stringify({ version: 1, rules: [] }));
    expect(A.decide("checkpoint")).toBe("ask");
    writeFileSync(rememberedFile(), bytes);
    expect(A.decide("checkpoint")).toBe("ask");
    // (c) Nor does a copy of the line in the rules file (changed, so ignored).
    const B = serverAt("B");
    B.ask("checkpoint");
    writeFileSync(rulesFile(), JSON.stringify({ rules: [] }));
    B.trustNow();
    const r2 = await B.remember("checkpoint", "allow");
    const bytes2 = readFileSync(rememberedFile());
    writeFileSync(rulesFile(), JSON.stringify({ rules: [{ id: r2.id, effect: "allow", command: "checkpoint" }] }));
    expect(B.rules.project(P).status).toBe("changed");
    expect(B.decide("checkpoint")).toBe("allow");
    writeFileSync(rememberedFile(), JSON.stringify({ version: 1, rules: [] }));
    expect(B.decide("checkpoint")).toBe("ask");
    writeFileSync(rememberedFile(), bytes2);
    expect(B.decide("checkpoint")).toBe("ask");
    expect(line.id).toBe(rule.id);
  });

  test("removing a rules-file allow by id through the remembered file is refused and changes nothing; a newer remembered file too", async () => {
    const A = serverAt("A");
    A.ask("export");
    const legacy = { id: "01LEGACY0000000000000000000", effect: "allow", command: "export" };
    writeFileSync(rulesFile(), JSON.stringify({ rules: [legacy] }));
    A.ruleStore.remembered({ ruleId: legacy.id, layer: "project", projectId: P, effect: "allow", command: "export", approvalId: "01APPROVAL", createdAt: 1 });
    A.trustNow();
    const deps = { dirOf: () => proj, ruleStore: A.ruleStore };
    expect(() => removeRemembered(deps, P, legacy.id)).toThrow(expect.objectContaining({ code: "INVALID_REQUEST", details: expect.objectContaining({ reason: "inRulesFile" }) }));
    expect(A.decide("export")).toBe("allow");
    // A remembered allow, with a file this server cannot read whole (a newer version, a link): the
    // file is left alone, the record is forgotten all the same (the revocation sticks).
    A.ask("checkpoint");
    const target = join(base, "elsewhere.json");
    const broken: Array<() => void> = [() => writeFileSync(rememberedFile(), JSON.stringify({ version: 2, rules: [] }))];
    if (process.platform !== "win32") broken.push(() => symlinkSync(target, rememberedFile()));
    for (const make of broken) {
      const rule = await A.remember("checkpoint", "allow");
      const bytes = readFileSync(rememberedFile());
      writeFileSync(target, bytes);
      rmSync(rememberedFile());
      make();
      const shown = readFileSync(rememberedFile());
      expect(removeRemembered(deps, P, rule.id)).toEqual({ removed: false, forgotten: true });
      expect(readFileSync(rememberedFile()).equals(shown)).toBe(true);
      rmSync(rememberedFile());
      writeFileSync(rememberedFile(), bytes);
      expect(A.decide("checkpoint")).toBe("ask");
      rmSync(rememberedFile());
    }
    // Unknown anywhere: nothing removed, nothing forgotten.
    expect(removeRemembered(deps, P, "01NOPE")).toEqual({ removed: false });
    const rule = await A.remember("checkpoint", "allow");
    expect(A.decide("checkpoint")).toBe("allow");
    expect(removeRemembered(deps, P, rule.id)).toEqual({ removed: true });
    expect(A.decide("checkpoint")).toBe("ask");
  });

  test("a hand-written allow in the remembered file lifts nothing; a legacy remembered allow in finisher.rules.json still lifts", async () => {
    const A = serverAt("A");
    A.ask("checkpoint");
    A.ask("export");
    // A remember before #678 wrote the rules file: its record proves it while the file is trusted.
    writeFileSync(rulesFile(), JSON.stringify({ rules: [{ id: "01LEGACY0000000000000000000", effect: "allow", command: "export" }] }));
    A.ruleStore.remembered({ ruleId: "01LEGACY0000000000000000000", layer: "project", projectId: P, effect: "allow", command: "export", approvalId: "01APPROVAL", createdAt: 1 });
    writeFileSync(rememberedFile(), JSON.stringify({ version: 1, rules: [{ id: "hand", effect: "allow", command: "checkpoint" }] }));
    A.trustNow();
    expect(A.decide("checkpoint")).toBe("ask");
    expect(A.decide("export")).toBe("allow");
    // Trusting again keeps the legacy record (the rules file holds it) and a remembered file's (#678).
    const rule = await A.remember("checkpoint", "allow");
    A.trustNow();
    expect([A.decide("checkpoint"), A.decide("export")]).toEqual(["allow", "allow"]);
    expect(A.ruleStore.proves({ ...rule, createdAt: 0 }, P)).toBe(true);
    // A remembered file this server cannot read whole (a newer version) drops no record when trusting.
    const bytes = readFileSync(rememberedFile());
    writeFileSync(rememberedFile(), JSON.stringify({ version: 2, rules: [] }));
    A.trustNow();
    writeFileSync(rememberedFile(), bytes);
    expect(A.decide("checkpoint")).toBe("allow");
  });
});

describe("agent migration 0017 (#678 review)", () => {
  test("agent_remembered gains the file a project record belongs to; rows before it are the rules file's", async () => {
    const db = new DatabaseSync(":memory:");
    for (const m of AGENT_MIGRATIONS.filter((m) => m.n < 17)) m.up(db);
    const insert = (ruleId: string) => db.prepare("INSERT INTO agent_remembered (ruleId, layer, projectId, sessionId, effect, command, approvalId, createdAt) VALUES (?, 'project', 'P', NULL, 'allow', 'checkpoint', 'A', 1)").run(ruleId);
    insert("old");
    AGENT_MIGRATIONS.find((m) => m.n === 17)!.up(db);
    insert("new");
    expect(db.prepare("SELECT ruleId, file FROM agent_remembered ORDER BY ruleId").all()).toEqual([
      { ruleId: "new", file: "rules" },
      { ruleId: "old", file: "rules" },
    ]);
    // Readers from 23 since agent 0023 (8J Task 4 review); 0024 (8I Task 8) is additive; 25 since agent 0025 (8J Task 12).
    expect(CONTROL_CHAINS.get("agent")).toMatchObject({ formatVersion: 25, minReaderVersion: 25 });
    db.close();
  });
});

describe("agent migration 0023 (8J Task 4 review, rollback)", () => {
  test("a_reader_at_22_is_refused: a server without M5 never opens a database whose agent jobs and remembered egress need it", async () => {
    const agent = CONTROL_CHAINS.get("agent")!;
    const core = CONTROL_CHAINS.get("core")!;
    expect(agent).toMatchObject({ formatVersion: 25, minReaderVersion: 25 });
    const dir = mkdtempSync(join(tmpdir(), "agent-0023-"));
    try {
      await openControlStore(dir, { serverId: "sid-1", checkpoint: false }).close();
      const format22 = new ChainRegistry();
      format22.register("core", core.migrations, core);
      format22.register("agent", agent.migrations.slice(0, 22), { formatVersion: 22, minReaderVersion: 22 });
      let err: unknown;
      try {
        openControlStore(dir, { serverId: "sid-1", checkpoint: false, chains: format22 });
      } catch (e) {
        err = e;
      }
      expect(err).toMatchObject({ code: "CONTROL_DB_TOO_NEW", details: { chains: [{ chain: "agent", minReaderVersion: 25, readerVersion: 22 }] } });
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
