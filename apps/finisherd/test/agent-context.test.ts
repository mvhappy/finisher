// `agent.context` (plan 7G Task 6, Decision 15): one server view of where the caller is. A
// session sees its project, its default branch and head, itself, its budget per kind (the
// ledger's three and the run's two call caps; no render minutes, OD10), its own open cards, its
// own children and its notes (`agent-note.test.ts`); a person sees the project and `main`. Against
// a real server, each session calling with its own credential.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type AgentContextSuccess, CONTEXT_BUDGET_KINDS, type Session } from "@finisher/contracts";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { credentialPath } from "../src/agent/credentials.ts";
import { DEFAULT_BUDGET } from "../src/agent/budget.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { addAsset, commit, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

let tmp: string;
let server: AgentServer;
let local: NdjsonClient;
let projectId: string;

beforeEach(async () => {
  tmp = mkdtempSync(join(tmpdir(), "fin-ctx-"));
  const serverData = join(tmp, "sd");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  writeFileSync(join(serverData, "settings.json"), "{}");
  server = new AgentServer(serverData);
  await server.start();
  local = await server.local();
  projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "Film", rate: "30" })).projectId;
  ok(await commit(local, projectId, tx("01CTX00000000000000000000A", 0, [addAsset()])));
});
afterEach(async () => {
  await server.stop();
  rmSync(tmp, { recursive: true, force: true });
});

let n = 0;
const store = () => server.core.store;
const clientOf = (s: Session) => server.agent(credentialPath(store().root, s.id));

/** A child of `parent` recorded in the store (what `agent.session.start` from a session records). */
async function child(parent: Session, role = "fixer"): Promise<Session> {
  const id = `01CTXCHILD${String(++n).padStart(16, "0")}`;
  return store().createSession({
    id,
    projectId: parent.projectId,
    harness: "builtin",
    provider: "openrouter",
    model: "anthropic/claude-sonnet-5.5",
    weights: "closed",
    role,
    mode: "draft",
    rootBranch: `${parent.rootBranch}-child-${n}`,
    base: { branch: parent.rootBranch!, seq: 0 },
    parent: parent.id,
    rootSession: parent.id,
    depth: 1,
    budget: {},
    createdBy: { principal: { kind: "agent", id: parent.id } },
  });
}

/** An open rule card on `s` asking about `command` (`expiresAt`: an hour from now by default). */
function card(s: Session, command: string, expiresAt = Date.now() + 3_600_000) {
  if (store().activeRun(s.id) === null) store().startRun(s.id, { trigger: "prompt" });
  return store().openApproval({ sessionId: s.id, kind: "rule", subject: { command, rule: "r", layer: "local" }, argsHash: `h-${++n}`, expiresAt }).approval;
}

/** The answer as sent: the budget lines are `budgets` on the wire (#571). */
type ContextWire = typeof AgentContextSuccess.Encoded;
const context = async (c: NdjsonClient, payload: Record<string, unknown> = {}) => ok<ContextWire>(await c.call("agent.context", { projectId, ...payload }));

const line = (budget: NonNullable<ContextWire["budgets"]>, kind: string) => budget.find((l) => l.kind === kind)!;

describe("agent.context", () => {
  test("context_for_session: every field for a draft editor session with a child and an open card", async () => {
    const { session } = await open(server.core, local, projectId, { mode: "draft", role: "editor" });
    const kid = await child(session);
    const asked = card(session, "checkpoint");
    const got = await context(await clientOf(session));

    expect(got.project).toEqual({ id: projectId, name: "Film" });
    const root = (ok<{ branches: Array<{ id: string; display: string; head: number }> }>(await local.call("branch.list", { projectId, all: true })).branches).find((b) => b.id === session.rootBranch)!;
    expect(got.branch).toBe(root.display);
    expect(got.head).toBe(root.head);
    expect(got.session).toBe(session.id);
    expect(got.mode).toBe("draft");
    expect(got.role).toBe("editor");
    expect(got.harness).toBe("builtin");
    expect(got.model).toBe(session.model);
    expect(got.budgets!.map((l) => l.kind)).toEqual([...CONTEXT_BUDGET_KINDS]);
    expect(line(got.budgets!, "tokens")).toEqual({ kind: "tokens", limit: DEFAULT_BUDGET.tokens, used: 0, reserved: 0, left: DEFAULT_BUDGET.tokens });
    expect(line(got.budgets!, "moneyMicros").limit).toBe(DEFAULT_BUDGET.moneyMicros);
    expect(line(got.budgets!, "modelCalls")).toEqual({ kind: "modelCalls", limit: DEFAULT_BUDGET.modelCallsPerRun, used: 0, reserved: 0, left: DEFAULT_BUDGET.modelCallsPerRun });
    expect(line(got.budgets!, "toolCalls").limit).toBe(DEFAULT_BUDGET.toolCallsPerRun);
    expect(got.approvals).toEqual([{ id: asked.id, kind: "rule", command: "checkpoint" }]);
    expect(got.approvalsTotal).toBe(1);
    expect(got.children).toEqual([{ session: kid.id, role: "fixer", status: kid.status }]);
    expect(got.childrenTotal).toBe(1);
    // No note yet (`agent-note.test.ts` has the notes).
    expect(got.notes).toEqual([]);
    expect(got.notesTotal).toBe(0);
    expect(got.tries).toEqual([]);
    expect(got.triesTotal).toBe(0);
  });

  test("context_for_person: the project, main and its tries only", async () => {
    await open(server.core, local, projectId, { mode: "draft" });
    const got = await context(local);
    const main = (ok<{ branches: Array<{ name: string; display: string; head: number }> }>(await local.call("branch.list", { projectId, all: true })).branches).find((b) => b.name === "main")!;
    expect(got).toEqual({ project: { id: projectId, name: "Film" }, branch: "main", head: main.head, tries: [], triesTotal: 0 });
  });

  test("context_reach: another project is not found; a child sees its own session and cards, not its parent's", async () => {
    const other = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "Q"), name: "Other", rate: "30" })).projectId;
    const { session: parent } = await open(server.core, local, projectId, { mode: "draft" });
    const pc = await clientOf(parent);
    expect(code(await pc.call("agent.context", { projectId: other }))).toBe("PROJECT_NOT_FOUND");

    card(parent, "checkpoint");
    card(parent, "merge");
    // A child with its own credential and one card of its own.
    const { session: kid } = await open(server.core, local, projectId, { mode: "draft", role: "fixer", parent: parent.id });
    expect(kid.parent).toBe(parent.id);
    const mine = card(kid, "render");
    const got = await context(await clientOf(kid));
    expect(got).toMatchObject({ session: kid.id, role: "fixer", parent: parent.id });
    expect(got.approvals).toEqual([{ id: mine.id, kind: "rule", command: "render" }]);
    expect(got.approvalsTotal).toBe(1);
    expect(got.children).toEqual([]);
    expect(got.childrenTotal).toBe(0);
    // The parent's view holds its own two cards and its child.
    const theirs = await context(pc);
    expect(theirs.approvalsTotal).toBe(2);
    expect(theirs.approvals!.map((a) => a.command)).not.toContain("render");
    expect(theirs.children!.map((c) => c.session)).toEqual([kid.id]);
  });

  test("context_under_800_tokens (server part): counts are totals, the lists hold the 5 newest", async () => {
    const { session } = await open(server.core, local, projectId, { mode: "draft" });
    const cards = Array.from({ length: 300 }, (_, i) => card(session, `cmd${i}`));
    const kids: Session[] = [];
    for (let i = 0; i < 64; i++) kids.push(await child(session, `role${i}`));
    const got = await context(await clientOf(session));
    expect(got.approvalsTotal).toBe(300);
    expect(got.approvals).toHaveLength(5);
    const seeded = new Set(cards.map((c) => c.id));
    for (const a of got.approvals!) expect(seeded.has(a.id)).toBe(true);
    expect(got.childrenTotal).toBe(64);
    expect(got.children!.map((c) => c.session).sort()).toEqual(kids.slice(-5).map((k) => k.id).sort());
  });

  test("context_lapsed_cards_are_not_open: a card past its expiresAt is not counted, before any sweep", async () => {
    const { session } = await open(server.core, local, projectId, { mode: "draft" });
    const live = card(session, "checkpoint");
    card(session, "merge", 1); // long past on the server's test clock, whatever the load
    expect(store().approvals(session.id).filter((a) => a.status === "open")).toHaveLength(2);
    const got = await context(await clientOf(session));
    expect(got.approvals).toEqual([{ id: live.id, kind: "rule", command: "checkpoint" }]);
    expect(got.approvalsTotal).toBe(1);
  });

  test("context_held_budget_card: an interrupted session's budget card past its expiresAt still counts, as the approvals' own rule", async () => {
    const { session } = await open(server.core, local, projectId, { mode: "draft" });
    store().apply(session.id, { kind: "interrupted", reason: "BUDGET_EXCEEDED" });
    const held = store().openApproval({ sessionId: session.id, kind: "budget", subject: { kind: "tokens", used: 10, limit: 10 }, argsHash: "budget:tokens", expiresAt: Date.now() - 1_000 }).approval;
    expect(store().get(session.id)!.status).toBe("interrupted");
    const got = await context(await clientOf(session));
    expect(got.approvals).toEqual([{ id: held.id, kind: "budget" }]);
    expect(got.approvalsTotal).toBe(1);
  });

  test("context_budget_left: left is limit − used − reserved, never below 0", async () => {
    const { session } = await open(server.core, local, projectId, { mode: "draft" });
    const ledger = store().ledger();
    ledger.add(session.id, "tokens", { used: 1_500, reserved: 500 });
    ledger.add(session.id, "money", { used: DEFAULT_BUDGET.moneyMicros + 7, reserved: 3 });
    const { budgets: budget } = await context(await clientOf(session), { only: "budget" });
    expect(line(budget!, "tokens")).toEqual({ kind: "tokens", limit: DEFAULT_BUDGET.tokens, used: 1_500, reserved: 500, left: DEFAULT_BUDGET.tokens - 2_000 });
    expect(line(budget!, "moneyMicros")).toEqual({ kind: "moneyMicros", limit: DEFAULT_BUDGET.moneyMicros, used: DEFAULT_BUDGET.moneyMicros + 7, reserved: 3, left: 0 });
    // The run's call caps hold nothing in reserve.
    expect(line(budget!, "toolCalls").reserved).toBe(0);
  });

  test("budget_only_answer_is_budget", async () => {
    const { session } = await open(server.core, local, projectId, { mode: "draft" });
    const got = await context(await clientOf(session), { only: "budget" });
    expect(Object.keys(got)).toEqual(["budgets"]);
    expect(got.budgets!.map((l) => l.kind)).toEqual([...CONTEXT_BUDGET_KINDS]);
    // A person has no budget: the part is empty, never another session's.
    expect(await context(local, { only: "budget" })).toEqual({});
  });
});
