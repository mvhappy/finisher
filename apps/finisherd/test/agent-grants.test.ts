// One-time grants, waits and answers (sub-project 7B Task 5, Decisions 10–12; spec §7.3): an
// `allow` answer lets exactly one identical request of its session through, consumed in
// `control.db` before the handler and given back when the handler fails without committing; a
// crash between the two loses the grant and never doubles a write; `agent.approval.wait` waits at
// most 90 s (exit 0 allow, 7 deny or expiry, 8 still pending); `remember` adds a visible,
// revocable rule; no agent answers or remembers.
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Approval, FinError, ListedRule, Principal, Rule, Session } from "@finisher/contracts";
import { Effect, Exit, Fiber } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { AgentApprovals, agentAsk, MAX_WAITS_PER_SESSION, WAIT_POLL_MS } from "../src/agent/approvals/index.ts";
import { grantPort, idemOf } from "../src/agent/grant-port.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { rememberNow } from "../src/agent/remember.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { commandRules } from "../src/agent/command-rules.ts";
import type { RuleSource } from "../src/agent/rules.ts";
import { hashOf, NO_FILE } from "../src/agent/trust.ts";
import { Audit } from "../src/control/audit.ts";
import { AgentStore, type NewSession } from "../src/agent/store.ts";
import { withChain } from "../src/chain/chain.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { Connections } from "../src/connections.ts";
import { exitCodeOf } from "@finisher/contracts/errors";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { finError } from "../src/errors.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { addAsset, commit, confirmed, type Exit as WireExit, insert, minted, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";
import { symlinkOrSkip } from "./support/link-or-skip.ts";

/** The asset the test project got, as minted (ids carry the device tag). */
let asset = "";
let dir: string;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "agent-grants-"));
});

afterEach(() => {
  rmSync(dir, { recursive: true, force: true });
});

/** A refusal's details. */
const det = (e: FinError | undefined) => (e?.details ?? {}) as Record<string, unknown>;
const details = (e: WireExit) => (e.ok ? undefined : (e.error.details as Record<string, unknown>));

// --- The chain with a real control.db -----------------------------------------------------

describe("grants in the chain", () => {
  let control: ControlStore;
  let clock: ReturnType<typeof manualClock>;
  let store: AgentStore;
  let approvals: AgentApprovals;
  const KEY = Buffer.alloc(32, 9);
  const projects: ChainProjects = { isOpen: () => true, dirOf: () => undefined, resolveBranch: (_p, ref) => Effect.succeed(ref), branches: () => Effect.succeed([]) };
  const rule: Rule = { id: "r1", effect: "ask", command: "checkpoint", layer: "local", source: "test", createdAt: 0 };
  const rules: RuleSource = { layers: () => ({ rules: [rule], projects: new Map() }) };

  beforeEach(() => {
    clock = manualClock(Date.now());
    control = openControlStore(dir, { serverId: "sid", checkpoint: false });
    store = new AgentStore(control, dir, clock, systemIds(clock));
    approvals = new AgentApprovals({ control, store, clock, approve: (id, decision, by) => Effect.sync(() => ({ approval: store.answerApproval(id, decision, `${by.kind}:${by.id}`).approval })) });
  });

  afterEach(async () => {
    await control.close();
  });

  const newSession = (): NewSession => ({
    id: systemIds(clock).ulid(),
    projectId: "01P",
    harness: "builtin",
    provider: "openrouter",
    model: "anthropic/claude-sonnet-5.5",
    weights: "closed",
    role: "editor",
    mode: "draft",
    rootBranch: `agent/editor-${systemIds(clock).ulid()}`,
    base: { branch: "main", seq: 3 },
    budget: {},
    createdBy: { principal: { kind: "local", id: "local" } },
  });

  async function running(): Promise<Session> {
    const s = await store.createSession(newSession());
    store.apply(s.id, { kind: "ready" });
    store.startRun(s.id, { trigger: "prompt", headAtStart: 3 });
    return store.get(s.id)!;
  }

  /** `history.checkpoint` behind the chain as session `s`; `handler` is the engine's answer. */
  function chainAs(s: Session, handler: (p: unknown) => Effect.Effect<unknown, FinError>) {
    const connections = new Connections("socket", () => "/sd/run/fin.sock");
    connections.attach(1, { close() {}, closeAfterReply() {}, terminate() {} });
    const principal: Principal = { kind: "agent", id: s.id, scopes: ["project.read", "project.write"], projects: ["01P"], branches: "*", human: false };
    connections.get(1)!.principal = principal;
    const chained = withChain({ "history.checkpoint": handler }, {
      connections,
      projects,
      policies: [commandRules(rules, store, { grants: grantPort(approvals, store, KEY) })],
      agentAsk: agentAsk(approvals, store, KEY),
    }) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<unknown, FinError>>;
    return async (name: string, txId = systemIds(clock).ulid()) => {
      const e = await Effect.runPromiseExit(chained["history.checkpoint"]!({ projectId: "01P", branch: "br1", name, txId }, { client: { id: 1 }, headers: { "fin-actor-call": "01CALL0000000000000000000C" } }));
      return Exit.isFailure(e) ? (Exit.findErrorOption(e) as { value: FinError }).value : undefined;
    };
  }

  const PERSON: Principal = { kind: "console", id: "owner", scopes: [], projects: "*", branches: "*", human: true };
  const allow = (id: string) => Effect.runPromise(approvals.answer(id, "allow", PERSON));
  const row = (id: string) => control.db.prepare("SELECT consumedAt, grantIdem FROM approvals WHERE id = ?").get(id) as { consumedAt: number | null; grantIdem: string | null };

  test("failed_handler_restores_grant: a typed failure gives the grant back; the retry goes through once", async () => {
    const s = await running();
    let fail: FinError | null = finError("CONFLICT", "the base moved", {});
    let ran = 0;
    const call = chainAs(s, () => {
      ran++;
      return fail === null ? Effect.succeed({ ok: true }) : Effect.fail(fail);
    });
    const pending = await call("c1");
    expect(pending?.code).toBe("APPROVAL_PENDING");
    const id = String(det(pending).approval);
    await allow(id);
    // The grant is consumed before the handler; the handler fails: it is back, unconsumed.
    expect((await call("c1", "01TX00000000000000000000T1"))?.code).toBe("CONFLICT");
    expect(ran).toBe(1);
    expect(row(id)).toEqual({ consumedAt: null, grantIdem: null });
    fail = null;
    expect(await call("c1", "01TX00000000000000000000T2")).toBeUndefined();
    expect(row(id)).toMatchObject({ grantIdem: "01TX00000000000000000000T2" });
    expect(row(id).consumedAt).not.toBeNull();
    // Used once: the same request asks again.
    expect((await call("c1"))?.code).toBe("APPROVAL_PENDING");
    expect(ran).toBe(2);
  });

  test("a failure that may have committed (INTERNAL, a closed engine) keeps the grant consumed", async () => {
    const s = await running();
    let next: FinError = finError("INTERNAL", "panicked", {});
    const call = chainAs(s, () => Effect.fail(next));
    const id = String(det(await call("c1")).approval);
    await allow(id);
    expect((await call("c1"))?.code).toBe("INTERNAL");
    expect(row(id).consumedAt).not.toBeNull();
    expect((await call("c1"))?.code).toBe("APPROVAL_PENDING");
    const id2 = String(det(await call("c1")).approval);
    await allow(id2);
    next = finError("ENGINE_CLOSED", "closed", { reason: "panicked" });
    expect((await call("c1"))?.code).toBe("ENGINE_CLOSED");
    expect(row(id2).consumedAt).not.toBeNull();
  });

  test("the idempotency key recorded is the write's txId, else the call's FIN_CALL", async () => {
    const s = await running();
    const call = chainAs(s, () => Effect.succeed({ ok: true }));
    const id = String(det(await call("c1")).approval);
    await allow(id);
    expect(await call("c1", "01TXIDEM000000000000000001")).toBeUndefined();
    expect(row(id).grantIdem).toBe("01TXIDEM000000000000000001");
    // Directly through the port: no txId, the FIN_CALL header.
    const hash = (store.approval(id)!.argsHash);
    const id2 = String(det(await call("c1")).approval);
    await allow(id2);
    expect(await Effect.runPromise(approvals.consumeGrant(s.id, "checkpoint", hash, "01CALL0000000000000000000C"))).toBe(true);
    expect(row(id2).grantIdem).toBe("01CALL0000000000000000000C");
    await Effect.runPromise(approvals.restoreGrant(s.id, "01CALL0000000000000000000C"));
    expect(row(id2)).toEqual({ consumedAt: null, grantIdem: null });
  });

  test("a grant expires with its approval", async () => {
    const s = await running();
    const call = chainAs(s, () => Effect.succeed({ ok: true }));
    const first = await call("c1");
    const id = String(det(first).approval);
    await allow(id);
    clock.advance(Number(det(first).expiresAt) - clock.now());
    expect((await call("c1"))?.code).toBe("APPROVAL_PENDING");
    expect(row(id).consumedAt).toBeNull();
  });

  test("wait_caps_at_90s (in process): a wait answers pending at its deadline by the injected clock, at most 90 s", async () => {
    const s = await running();
    const call = chainAs(s, () => Effect.succeed({ ok: true }));
    const id = String(det(await call("c1")).approval);
    const t0 = clock.now();
    const waiting = Effect.runPromise(approvals.wait(id, 10 * 60_000));
    // The wait's own clock is the injected one: past 90 s it is pending, though 10 min were asked.
    await new Promise((r) => setTimeout(r, WAIT_POLL_MS / 5));
    clock.advance(90_000);
    expect(await waiting).toBe("pending");
    expect(clock.now() - t0).toBe(90_000);
    // An answer wakes a wait at once.
    const woken = Effect.runPromise(approvals.wait(id, 90_000));
    await allow(id);
    expect(await woken).toBe("allow");
    // A deny, and an expired card.
    const id2 = String(det(await call("c2")).approval);
    await Effect.runPromise(approvals.answer(id2, "deny", PERSON));
    expect(await Effect.runPromise(approvals.wait(id2, 1000))).toBe("deny");
    const third = await call("c3");
    clock.advance(Number(det(third).expiresAt) - clock.now());
    expect(await Effect.runPromise(approvals.wait(String(det(third).approval), 1000))).toBe("expired");
  });

  test("idemOf prefers the payload's idemKey (jobs.submit, --idem-key) over txId and FIN_CALL", async () => {
    const principal = { kind: "agent", id: "S", scopes: [], projects: "*", branches: "*", human: false } as Principal;
    const headers = { "fin-actor-call": "01CALL0000000000000000000C" };
    expect(idemOf({ payload: { idemKey: "k1", txId: "t1" }, principal, headers })).toBe("k1");
    expect(idemOf({ payload: { idemKey: "k1" }, principal, headers })).toBe("k1");
    expect(idemOf({ payload: { txId: "t1" }, principal, headers })).toBe("t1");
    expect(idemOf({ payload: {}, principal, headers })).toBe("01CALL0000000000000000000C");
  });

  test("an interrupted wait stops polling; at most MAX_WAITS_PER_SESSION waits of one session at a time", async () => {
    const s = await running();
    const call = chainAs(s, () => Effect.succeed({ ok: true }));
    const id = String(det(await call("c1")).approval);
    let reads = 0;
    const counted = new Proxy(store, { get: (t, k) => (k === "approval" ? (x: string) => (reads++, t.approval(x)) : Reflect.get(t, k)) });
    const watched = new AgentApprovals({ control, store: counted, clock });
    // Interruption (a client that went away: the RPC fiber is interrupted) ends the wait at once.
    const fiber = Effect.runFork(watched.wait(id, 90_000));
    await new Promise((r) => setTimeout(r, WAIT_POLL_MS / 5));
    expect(watched.waiting).toBe(1);
    await Effect.runPromise(Fiber.interrupt(fiber));
    await new Promise((r) => setTimeout(r, 0));
    expect(watched.waiting).toBe(0);
    const after = reads;
    await new Promise((r) => setTimeout(r, WAIT_POLL_MS * 2));
    expect(reads).toBe(after);
    // The cap: past MAX_WAITS_PER_SESSION concurrent waits, APPROVAL_LIMIT; the others keep waiting.
    const fibers = Array.from({ length: MAX_WAITS_PER_SESSION }, () => Effect.runFork(watched.wait(id, 90_000)));
    await new Promise((r) => setTimeout(r, 0));
    const over = await Effect.runPromiseExit(watched.wait(id, 90_000));
    expect(Exit.isFailure(over) && (Exit.findErrorOption(over) as { value: FinError }).value).toMatchObject({ code: "APPROVAL_LIMIT", details: { waits: MAX_WAITS_PER_SESSION, limit: MAX_WAITS_PER_SESSION, scope: "session" } });
    expect(watched.waiting).toBe(MAX_WAITS_PER_SESSION);
    for (const f of fibers) await Effect.runPromise(Fiber.interrupt(f));
    expect(watched.waiting).toBe(0);
  });
});

// --- remember: project, in process ---------------------------------------------------------

describe("remember into finisher.remembered.json (#678)", () => {
  let control: ControlStore;
  let ruleStore: RuleStore;
  let projectDir: string;
  const clock = manualClock(1_794_571_200_000);
  const PERSON: Principal = { kind: "console", id: "owner", scopes: [], projects: "*", branches: "*", human: true };
  const session = { id: "S1", projectId: "P1" } as Session;

  beforeEach(() => {
    control = openControlStore(dir, { serverId: "sid", checkpoint: false });
    ruleStore = new RuleStore(control.db);
    projectDir = join(dir, "P");
    mkdirSync(projectDir);
  });

  afterEach(async () => {
    await control.close();
  });

  const deps = () => ({ ruleStore, sessions: { get: () => session }, dirOf: () => projectDir, audit: new Audit(control, () => clock.now()), clock });
  const card = (id: string, command: string) => ({ id, sessionId: "S1", kind: "rule", status: "open", subject: { command }, argsHash: "h", requestedAt: 0, expiresAt: 1 }) as unknown as Approval;
  const file = () => join(projectDir, "finisher.remembered.json");
  const rulesFile = () => join(projectDir, "finisher.rules.json");
  const ids = () => (JSON.parse(readFileSync(file(), "utf8")) as { rules: Array<{ id: string }> }).rules.map((r) => r.id);

  test("a project remember appends to the remembered file (version 1) and never touches finisher.rules.json or the trust", async () => {
    const shared = `${JSON.stringify({ rules: [{ id: "base", effect: "deny", command: "render" }] })}\n`;
    writeFileSync(rulesFile(), shared);
    const trust = ruleStore.trust("P1", hashOf(Buffer.from(shared)), "console:owner", 5);
    const a = await rememberNow(deps(), card("A", "checkpoint"), "deny", "project", PERSON);
    expect(a.rule).toMatchObject({ layer: "project", source: "finisher.remembered.json", applies: true });
    expect(a.notice).toBeUndefined();
    expect(JSON.parse(readFileSync(file(), "utf8"))).toEqual({ version: 1, rules: [{ id: a.rule.id, effect: "deny", command: "checkpoint" }], portable: [] });
    expect(readFileSync(rulesFile(), "utf8")).toBe(shared);
    expect(ruleStore.trustOf("P1")).toEqual(trust);
  });

  test("a failed answer's undo takes out only its own rule: A writes, B writes, A's approve fails, B's rule stays", async () => {
    writeFileSync(file(), `${JSON.stringify({ version: 1, rules: [{ id: "base", effect: "deny", command: "render" }] })}\n`);
    ruleStore.trust("P1", NO_FILE, "console:owner", 5);
    const a = await rememberNow(deps(), card("A", "checkpoint"), "deny", "project", PERSON);
    const b = await rememberNow(deps(), card("B", "export"), "deny", "project", PERSON);
    // Ordered by sha256(id) (#687 Q9), so compared as sets.
    expect(ids().sort()).toEqual(["base", a.rule.id, b.rule.id].sort());
    await a.undo();
    expect(ids().sort()).toEqual(["base", b.rule.id].sort());
    expect(ruleStore.trustOf("P1")).toMatchObject({ rulesHash: NO_FILE, trustedAt: 5 });
    expect(existsSync(rulesFile())).toBe(false);
    expect(readdirSync(projectDir).filter((x) => x.endsWith(".tmp"))).toEqual([]);
  });

  test("an undo with nothing in between restores the file exactly; edited by hand since, the hand edit stays; no file before, none after", async () => {
    const original = `${JSON.stringify({ version: 1, rules: [], note: "kept" })}\n`;
    writeFileSync(file(), original);
    await (await rememberNow(deps(), card("A", "checkpoint"), "allow", "project", PERSON)).undo();
    expect(readFileSync(file(), "utf8")).toBe(original);
    // The undone allow's record went with it.
    const c = await rememberNow(deps(), card("C", "checkpoint"), "deny", "project", PERSON);
    const edited = JSON.parse(readFileSync(file(), "utf8")) as { rules: unknown[] };
    writeFileSync(file(), JSON.stringify({ ...edited, rules: [...edited.rules, { id: "hand", effect: "deny", command: "render" }] }));
    await c.undo();
    expect(ids()).toEqual(["hand"]);
    rmSync(file());
    const d = await rememberNow(deps(), card("D", "checkpoint"), "allow", "project", PERSON);
    expect(ruleStore.proves({ ...d.rule, createdAt: 0 }, "P1")).toBe(true);
    await d.undo();
    expect(existsSync(file())).toBe(false);
    expect(ruleStore.proves({ ...d.rule, createdAt: 0 }, "P1")).toBe(false);
  });

  test("a symlink, a folder or a FIFO at the name is refused, untouched; another version or not rules is not touched; a replace keeps the file's mode", async () => {
    const refused = (reason: string) => expect(rememberNow(deps(), card("A", "checkpoint"), "deny", "project", PERSON)).rejects.toThrow(expect.objectContaining({ code: "INVALID_REQUEST", details: expect.objectContaining({ field: "remember", reason }) }));
    const target = join(dir, "elsewhere.json");
    writeFileSync(target, JSON.stringify({ version: 1, rules: [] }));
    symlinkOrSkip(target, file(), false);
    await refused("notRegular");
    expect(readFileSync(target, "utf8")).toBe(JSON.stringify({ version: 1, rules: [] }));
    rmSync(file());
    mkdirSync(file());
    await refused("notRegular");
    rmSync(file(), { recursive: true });
    if (process.platform !== "win32") {
      execFileSync("mkfifo", [file()]);
      await refused("notRegular");
      rmSync(file());
    }
    for (const [bytes, reason] of [[JSON.stringify({ version: 2, rules: [] }), "unknownVersion"], [JSON.stringify({ rules: [] }), "unknownVersion"], ["not json", "invalidRules"]] as const) {
      writeFileSync(file(), bytes);
      await refused(reason);
      expect(readFileSync(file(), "utf8")).toBe(bytes);
    }
    writeFileSync(file(), JSON.stringify({ version: 1, rules: [] }));
    chmodSync(file(), 0o600);
    await rememberNow(deps(), card("A", "checkpoint"), "deny", "project", PERSON);
    // Windows has no mode bits to keep (Node reports 0o666 for any writable file).
    if (process.platform !== "win32") expect(statSync(file()).mode & 0o777).toBe(0o600);
  });
});

// --- On a server --------------------------------------------------------------------------

// One server for the tests that need nothing server-wide of their own (#1059: a server per test
// crossed vitest's 5 s under load). Each test makes its own project, session and rules; a test
// that restarts the server or moves its clock starts its own (`fresh`).
describe("on a server", () => {
  let base: string;
  let shared: AgentServer;
  let server: AgentServer;
  let n = 0;
  const id = () => `01T${String(++n).padStart(23, "0")}`;
  let serverData: string;
  /** The crash point of `grant_survives_no_crash_double`. */
  let crash: { at: (() => void) | null; hang: boolean } = { at: null, hang: false };

  /** A test that starts its own server (two, for the crash test): ~3.5 s alone on a slow host, so 5 s is too close under load. */
  const FRESH_SERVER_MS = 15_000;

  /** A started server over new data. */
  async function fresh(): Promise<AgentServer> {
    serverData = join(base, `server-data-${++n}`);
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    server = new AgentServer(serverData, {
      afterGrantConsumed: () => {
        crash.at?.();
        return crash.hang ? new Promise<void>(() => {}) : Promise.resolve();
      },
    });
    await server.start();
    return server;
  }

  beforeAll(async () => {
    base = mkdtempSync(join(tmpdir(), "agent-grants-server-"));
    shared = await fresh();
  });

  beforeEach(() => {
    crash = { at: null, hang: false };
    server = shared;
  });

  afterEach(async () => {
    if (server === shared) for (const c of shared.clients.splice(0)) await c.close();
    else await server.stop();
  });

  afterAll(async () => {
    await shared?.stop();
    if (base !== undefined) rmSync(base, { recursive: true, force: true });
  });

  /** A project, a session in a run, and an `ask checkpoint` rule for it. */
  async function setUp() {
    const local = await server.local();
    const projectDir = join(base, `P${++n}`);
    const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: projectDir, name: "P", rate: "30" })).projectId;
    asset = minted(await commit(local, projectId, tx(id(), 0, [addAsset()])));
    const opened = await open(server.core, local, projectId);
    const owner = await server.console();
    const { rule } = ok<{ rule: Rule }>(await confirmed(owner, "agent.rules.add", { effect: "ask", command: "checkpoint", sessionId: opened.session.id }));
    const { run } = server.core.store.startRun(opened.session.id, { trigger: "prompt" });
    const a = await server.agent(opened.credentialPath);
    return { local, owner, projectId, projectDir, session: opened.session, credentialPath: opened.credentialPath, a, rule, run };
  }

  const checkpoint = (c: NdjsonClient, projectId: string, branch: string, name = "c1", txId = id()) => c.call("history.checkpoint", { projectId, branch, name, txId, author: "x" });
  const answer = (owner: NdjsonClient, approvalId: string, decision: "allow" | "deny", remember?: string) =>
    confirmed(owner, "agent.approval.answer", { id: approvalId, decision, ...(remember === undefined ? {} : { remember }) });
  const head = async (c: NdjsonClient, projectId: string, branch: string) =>
    ok<{ branches: Array<{ id: string; head: number }> }>(await c.call("branch.list", { projectId, all: true })).branches.find((b) => b.id === branch)!.head;

  test("grant_is_once_and_exact: one identical request goes through; a second, other arguments or another session ask again", async () => {
    const { local, owner, projectId, session, a } = await setUp();
    const root = session.rootBranch!;
    const first = await checkpoint(a, projectId, root, "c1");
    const approvalId = String(details(first)!.approval);
    ok(await answer(owner, approvalId, "allow"));
    // Other arguments are another card, and do not use the grant.
    expect(code(await checkpoint(a, projectId, root, "c2"))).toBe("APPROVAL_PENDING");
    expect(server.core.store.approval(approvalId)!.consumedAt).toBeUndefined();
    // Another session never inherits it (its own rule, the same command and arguments).
    const other = await open(server.core, local, projectId);
    ok(await confirmed(owner, "agent.rules.add", { effect: "ask", command: "checkpoint", sessionId: other.session.id }));
    server.core.store.startRun(other.session.id, { trigger: "prompt" });
    const b = await server.agent(other.credentialPath);
    expect(code(await checkpoint(b, projectId, other.session.rootBranch!, "c1"))).toBe("APPROVAL_PENDING");
    expect(server.core.store.approval(approvalId)!.consumedAt).toBeUndefined();
    // The identical request goes through once, under a new id: the grant is the card's arguments.
    const before = await head(local, projectId, root);
    const txId = id();
    const done = await checkpoint(a, projectId, root, "c1", txId);
    expect(code(done)).toBeUndefined();
    expect(await head(local, projectId, root)).toBe(before + 1);
    expect(server.core.store.approval(approvalId)!.consumedAt).toBeTypeOf("number");
    // The second identical request asks again, with a new card.
    const again = await checkpoint(a, projectId, root, "c1");
    expect(code(again)).toBe("APPROVAL_PENDING");
    expect(details(again)!.approval).not.toBe(approvalId);
    expect(await head(local, projectId, root)).toBe(before + 1);
  });

  test("a grant survives a moved base (arch D41, #304): a co-writer commits between the ask and the retry; the retry at the new head answers the open card, then uses the grant once", async () => {
    const { local, owner, projectId, session, a } = await setUp();
    const root = session.rootBranch!;
    ok(await confirmed(owner, "agent.rules.add", { effect: "ask", command: "rpc:tx.commit", sessionId: session.id }));
    const at = async (base: number) => commit(a, projectId, { ...tx(id(), base, [insert(0, 1, asset)]), branch: root });
    const base = await head(local, projectId, root);
    const first = await at(base);
    expect(code(first)).toBe("APPROVAL_PENDING");
    const approvalId = String(details(first)!.approval);
    // Another writer commits on the branch: the head moves past the agent's base.
    ok(await commit(local, projectId, { ...tx(id(), base, [addAsset("$b")]), branch: root }));
    const moved = await head(local, projectId, root);
    expect(moved).toBe(base + 1);
    // Retried at the new head while the card is open: the same card, not a second one.
    const waiting = await at(moved);
    expect(code(waiting)).toBe("APPROVAL_PENDING");
    expect(details(waiting)!.approval).toBe(approvalId);
    expect(server.core.store.approvals(session.id).filter((x) => x.decision === undefined)).toHaveLength(1);
    ok(await answer(owner, approvalId, "allow"));
    // Allowed, and retried at the head again: the grant covers it, once.
    const done = await at(moved);
    expect(code(done)).toBeUndefined();
    expect(await head(local, projectId, root)).toBe(moved + 1);
    expect(server.core.store.approval(approvalId)!.consumedAt).toBeTypeOf("number");
    expect(code(await at(moved + 1))).toBe("APPROVAL_PENDING");
  });

  // #350 (arch D41, plan Task 6; owner decision: option 1): an approval covers the ops as the card
  // showed them. A retry whose base is behind the head commits only when the store's rebase
  // leaves its ops unchanged (Task 3's identity rule); otherwise it is refused MOVED_SINCE_SEEN,
  // whoever wrote the records between, nothing is committed and the grant is given back.
  describe("an approval never covers a remapped write (#350)", () => {
    const item = (mode: "overwrite" | "ripple", at: number, duration: number, ph = "$x") => ({ op: "item.insert", id: ph, track: "t1", at: String(at), duration: String(duration), mode, kind: "clip", asset, sourceIn: "0" });
    /** A session asked on every `tx.commit`, and a person's clips of `lengths` seconds on its root. */
    async function asked(lengths: number[]) {
      const s = await setUp();
      const root = s.session.rootBranch!;
      for (const [i, len] of lengths.entries()) ok(await commit(s.local, s.projectId, { ...tx(id(), await head(s.local, s.projectId, root), [item("ripple", lengths.slice(0, i).reduce((a, b) => a + b, 0), len, `$c${i}`)]), branch: root }));
      ok(await confirmed(s.owner, "agent.rules.add", { effect: "ask", command: "rpc:tx.commit", sessionId: s.session.id }));
      const send = (base: number, ops: unknown[], txId = id()) => commit(s.a, s.projectId, { ...tx(txId, base, ops), branch: root });
      /** The card for `ops` at the head, allowed: its id. */
      const allowed = async (ops: unknown[]) => {
        const first = await send(await head(s.local, s.projectId, root), ops);
        expect(code(first)).toBe("APPROVAL_PENDING");
        const approvalId = String(details(first)!.approval);
        ok(await answer(s.owner, approvalId, "allow"));
        return approvalId;
      };
      /** The items of the root's first track: id and start. */
      const clips = async () => ok<{ project: { timelines: Array<{ tracks: Array<{ items: Array<{ id: string; start: string }> }> }> } }>(await s.local.call("snapshot.get", { projectId: s.projectId, branch: root })).project.timelines[0]!.tracks[0]!.items;
      return { ...s, root, send, allowed, clips, headNow: () => head(s.local, s.projectId, root) };
    }
    const refusedMoved = (e: WireExit) => {
      expect(code(e)).toBe("CONFLICT");
      expect(details(e)!.reason).toBe("MOVED_SINCE_SEEN");
    };

    test("card_at_the_new_head_retry_at_the_old_base_is_refused", async () => {
      const s = await asked([10]);
      const n = await s.headNow();
      // Another author's ripple at N+1: everything after 0 s moves 3 s later.
      ok(await commit(s.local, s.projectId, { ...tx(id(), n, [item("ripple", 0, 3, "$r")]), branch: s.root }));
      // The card is asked at N+1 and shows the overwrite at 20 s; allowed.
      const ops = [item("overwrite", 20, 5)];
      const approvalId = await s.allowed(ops);
      // The same ops (the same hash) sent again with the older base N: once remapped to 23 s, now refused.
      const retry = id();
      const sent = await s.send(n, ops, retry);
      refusedMoved(sent);
      expect(await s.headNow()).toBe(n + 1);
      expect(ok(await s.local.call("tx.get", { projectId: s.projectId, txId: retry }))).toEqual({ kind: "unseen" });
      expect(server.core.store.approval(approvalId)!.consumedAt).toBeUndefined();
    });

    test("a_read_past_the_ripple_does_not_let_the_old_base_through", async () => {
      // #350 review: the agent has read (and acked) past another author's ripple, so its
      // `seenRev` is above the retry's base; the window starts at `min(seenRev, baseRev)`, so the
      // retry at the old base is still refused, not remapped.
      const s = await asked([10]);
      const n = await s.headNow();
      ok(await commit(s.local, s.projectId, { ...tx(id(), n, [item("ripple", 0, 3, "$r")]), branch: s.root }));
      const read = ok<{ through: number; receipt: string }>(await s.a.call("branch.seen", { projectId: s.projectId, branch: s.root, upTo: n + 1 }));
      expect(read.through).toBe(n + 1);
      expect(ok<{ moved: boolean; rev?: number }>(await s.a.call("branch.seen.ack", { projectId: s.projectId, branch: s.root, receipt: read.receipt }))).toEqual({ moved: true, rev: n + 1 });
      const ops = [item("overwrite", 20, 5)];
      const approvalId = await s.allowed(ops);
      const sent = await s.send(n, ops);
      refusedMoved(sent);
      expect(details(sent)!.seen).toMatchObject({ seenRev: n + 1, baseRev: n, head: n + 1 });
      expect(await s.headNow()).toBe(n + 1);
      expect(server.core.store.approval(approvalId)!.consumedAt).toBeUndefined();
    });

    test("shiftless_slide_does_not_remap_granted_ops", async () => {
      // Three 10 s clips; another author slides the last one back 2 s: the track ends at 28 s.
      const s = await asked([10, 10, 10]);
      const n = await s.headNow();
      const last = (await s.clips()).find((v) => v.start === "20")!.id;
      ok(await commit(s.local, s.projectId, { ...tx(id(), n, [{ op: "item.slide", item: last, delta: "-2" }]), branch: s.root }));
      // The card shows an append at 30 s; sent at the old base it would land at 28 s.
      const ops = [item("overwrite", 30, 1)];
      const approvalId = await s.allowed(ops);
      refusedMoved(await s.send(n, ops));
      expect(await s.headNow()).toBe(n + 1);
      expect(server.core.store.approval(approvalId)!.consumedAt).toBeUndefined();
    });

    test("the_refused_retry_keeps_its_grant_and_a_fresh_base_uses_it", async () => {
      const s = await asked([10]);
      const n = await s.headNow();
      ok(await commit(s.local, s.projectId, { ...tx(id(), n, [item("ripple", 0, 3, "$r")]), branch: s.root }));
      const ops = [item("overwrite", 20, 5)];
      const approvalId = await s.allowed(ops);
      refusedMoved(await s.send(n, ops));
      // The same ops at the head: the grant covers them, no new card, at 20 s as the card showed.
      const done = await s.send(n + 1, ops);
      expect(code(done)).toBeUndefined();
      expect(await s.headNow()).toBe(n + 2);
      expect(server.core.store.approval(approvalId)!.consumedAt).toBeTypeOf("number");
      expect(server.core.store.approvals(s.session.id)).toHaveLength(1);
      const x = ok<{ bindings: Record<string, string> }>(done).bindings.$x!;
      expect((await s.clips()).find((v) => v.id === x)).toMatchObject({ start: "20" });
    });

    test("own_ripple_between_refuses_too", async () => {
      // The agent's own ripple after the card's base remaps its later write: refused all the same
      // (#304 decision 2: re-planned ops that differ are other arguments, and ask again).
      const s = await asked([10]);
      const n = await s.headNow();
      const ops = [item("overwrite", 20, 5)];
      const approvalId = await s.allowed(ops);
      const own = [item("ripple", 0, 3, "$r")];
      ok(await answer(s.owner, String(details(await s.send(n, own))!.approval), "allow"));
      ok(await s.send(n, own));
      expect(await s.headNow()).toBe(n + 1);
      refusedMoved(await s.send(n, ops));
      expect(await s.headNow()).toBe(n + 1);
      expect(server.core.store.approval(approvalId)!.consumedAt).toBeUndefined();
    });

    test("second_identical_retry_asks_again", async () => {
      const s = await asked([10]);
      const ops = [item("overwrite", 20, 5)];
      const approvalId = await s.allowed(ops);
      const h = await s.headNow();
      expect(code(await s.send(h, ops))).toBeUndefined();
      // The grant was once: the identical ops at the new head ask again, with a new card.
      const again = await s.send(h + 1, ops);
      expect(code(again)).toBe("APPROVAL_PENDING");
      expect(details(again)!.approval).not.toBe(approvalId);
      expect(await s.headNow()).toBe(h + 1);
    });
  });

  test("grant_survives_no_crash_double: a crash between consume and commit loses the grant; the retry asks again, one commit in all", async () => {
    // Its own server: it stops it and starts another on the same data.
    await fresh();
    const { owner, projectId, session, a, credentialPath } = await setUp();
    const root = session.rootBranch!;
    const approvalId = String(details(await checkpoint(a, projectId, root, "c1"))!.approval);
    ok(await answer(owner, approvalId, "allow"));
    const local = await server.local();
    const before = await head(local, projectId, root);
    // The server dies after the grant was consumed, before the handler ran.
    let consumed!: () => void;
    const atCrash = new Promise<void>((r) => (consumed = r));
    crash = { at: () => consumed(), hang: true };
    const crashedTx = id();
    void checkpoint(a, projectId, root, "c1", crashedTx).catch(() => undefined);
    await atCrash;
    expect(server.core.store.approval(approvalId)!.consumedAt).toBeTypeOf("number");
    await server.stop();
    crash = { at: null, hang: false };
    // Restarted on the same data: the write is absent; the grant stays used.
    server = new AgentServer(serverData);
    await server.start();
    const local2 = await server.local();
    expect(await head(local2, projectId, root)).toBe(before);
    expect(ok(await local2.call("tx.get", { projectId, txId: crashedTx }))).toEqual({ kind: "unseen" });
    expect(server.core.store.approval(approvalId)).toMatchObject({ status: "answered", decision: "allow" });
    expect(server.core.store.approval(approvalId)!.consumedAt).toBeTypeOf("number");
    // The session (interrupted by the restart) runs again; the agent's retry asks again.
    server.core.store.apply(session.id, { kind: "resumed" });
    server.core.store.startRun(session.id, { trigger: "prompt" });
    const a2 = await server.agent(credentialPath);
    const retry = await checkpoint(a2, projectId, root, "c1", crashedTx);
    expect(code(retry)).toBe("APPROVAL_PENDING");
    const second = String(details(retry)!.approval);
    expect(second).not.toBe(approvalId);
    const owner2 = await server.console();
    ok(await answer(owner2, second, "allow"));
    expect(code(await checkpoint(a2, projectId, root, "c1", crashedTx))).toBeUndefined();
    expect(await head(local2, projectId, root)).toBe(before + 1);
    void owner;
  }, FRESH_SERVER_MS);

  test("wait_timeout_is_pending_exit_8: the RPC answers allow, APPROVAL_DENIED on deny or expiry, APPROVAL_PENDING on timeout (repeatable)", async () => {
    // Its own server: it moves the server's clock 31 minutes on.
    await fresh();
    const { owner, projectId, session, a } = await setUp();
    const root = session.rootBranch!;
    const id1 = String(details(await checkpoint(a, projectId, root, "c1"))!.approval);
    for (let i = 0; i < 2; i++) {
      const timedOut = await a.call("agent.approval.wait", { id: id1, timeoutMs: 20 });
      expect(code(timedOut)).toBe("APPROVAL_PENDING");
      expect(details(timedOut)).toMatchObject({ approval: id1, command: "checkpoint" });
    }
    expect(exitCodeOf("APPROVAL_PENDING")).toBe(8);
    // An answer while waiting ends the wait at once.
    const waiting = a.call("agent.approval.wait", { id: id1, timeoutMs: 90_000 });
    await new Promise((r) => setTimeout(r, 50));
    ok(await answer(owner, id1, "allow"));
    expect(ok<{ approval: Approval }>(await waiting).approval).toMatchObject({ id: id1, status: "answered", decision: "allow" });
    // Deny.
    const id2 = String(details(await checkpoint(a, projectId, root, "c2"))!.approval);
    ok(await answer(owner, id2, "deny"));
    const denied = await a.call("agent.approval.wait", { id: id2, timeoutMs: 0 });
    expect(code(denied)).toBe("APPROVAL_DENIED");
    expect(details(denied)).toMatchObject({ approval: id2, decision: "deny" });
    expect(exitCodeOf("APPROVAL_DENIED")).toBe(7);
    // Expiry, by the server's (injected) clock.
    const id3 = String(details(await checkpoint(a, projectId, root, "c3"))!.approval);
    server.time.advance(31 * 60_000);
    expect(details(await a.call("agent.approval.wait", { id: id3, timeoutMs: 0 }))).toMatchObject({ approval: id3, decision: "expired" });
    // Past 90 s is refused by the schema.
    expect(code(await a.call("agent.approval.wait", { id: id3, timeoutMs: 90_001 }))).toBe("INVALID_REQUEST");
  }, FRESH_SERVER_MS);

  test("a session waits on and lists its own cards only; other agent reads stay people's", async () => {
    const { local, owner, projectId, session, a } = await setUp();
    const mine = String(details(await checkpoint(a, projectId, session.rootBranch!, "c1"))!.approval);
    const other = await open(server.core, local, projectId);
    ok(await confirmed(owner, "agent.rules.add", { effect: "ask", command: "checkpoint", sessionId: other.session.id }));
    server.core.store.startRun(other.session.id, { trigger: "prompt" });
    const b = await server.agent(other.credentialPath);
    const theirs = String(details(await checkpoint(b, projectId, other.session.rootBranch!, "c1"))!.approval);
    expect(code(await a.call("agent.approval.wait", { id: theirs, timeoutMs: 0 }))).toBe("APPROVAL_NOT_FOUND");
    const listed = ok<{ approvals: Approval[] }>(await a.call("agent.approval.list", { sessionId: other.session.id }));
    expect(listed.approvals.map((x) => x.id)).toEqual([mine]);
    expect(ok<{ approvals: Approval[] }>(await a.call("agent.approval.list", {})).approvals.map((x) => x.id)).toEqual([mine]);
    for (const [tag, payload] of [["agent.session.get", { sessionId: other.session.id }], ["agent.rules.list", {}]] as const) {
      expect(code(await a.call(tag, payload)), tag).toBe("SCOPE_DENIED");
    }
    // A session lists its own children only (7B Task 6): none here.
    expect(ok<{ sessions: unknown[] }>(await a.call("agent.session.list", {})).sessions).toEqual([]);
    // A person waits on any card in reach.
    expect(code(await local.call("agent.approval.wait", { id: theirs, timeoutMs: 0 }))).toBe("APPROVAL_PENDING");
  });

  test("agent_cannot_answer_or_remember: every agent answer is refused, with or without remember", async () => {
    // The server's allows before the set-up too (other tests on this server remember some): neither
    // the set-up nor the agent adds one.
    const allows = () => server.agents.ruleStore.all().filter((r) => r.effect === "allow");
    const before = allows();
    const { projectId, session, a, credentialPath } = await setUp();
    const approvalId = String(details(await checkpoint(a, projectId, session.rootBranch!))!.approval);
    for (const remember of [undefined, "session", "project", "projectLocal"]) {
      const e = await a.call("agent.approval.answer", { id: approvalId, decision: "allow", challenge: "x", ...(remember === undefined ? {} : { remember }) });
      expect(code(e), String(remember)).toMatch(/^(SCOPE_DENIED|HUMAN_ONLY)$/);
    }
    // Another agent credential (a second proof of the same file) is refused the same.
    const again = await server.agent(credentialPath);
    expect(code(await again.call("agent.approval.answer", { id: approvalId, decision: "deny", challenge: "x" }))).toMatch(/^(SCOPE_DENIED|HUMAN_ONLY)$/);
    expect(server.core.store.approval(approvalId)!.status).toBe("open");
    expect(code(await a.call("agent.rules.add", { effect: "allow", command: "checkpoint", challenge: "x" }))).toMatch(/^(SCOPE_DENIED|HUMAN_ONLY)$/);
    expect(allows()).toEqual(before);
  });

  test("remember on a budget approval is INVALID_REQUEST", async () => {
    const { owner, session } = await setUp();
    const { approval } = server.core.store.openApproval({ sessionId: session.id, kind: "budget", subject: { kind: "tokens", used: 1, limit: 1 }, argsHash: "budget:tokens", expiresAt: server.time.now() + 60_000 });
    const e = await answer(owner, approval.id, "allow", "session");
    expect(code(e)).toBe("INVALID_REQUEST");
    expect(details(e)).toMatchObject({ field: "remember" });
    expect(server.core.store.approval(approval.id)!.status).toBe("open");
  });

  describe("remember_adds_a_rule", () => {
    const listRules = async (owner: NdjsonClient, q: Record<string, unknown>) => ok<{ rules: ListedRule[]; projectRules?: string; rulesHash?: string }>(await owner.call("agent.rules.list", q));
    const allAudits = async (owner: NdjsonClient) =>
      ok<{ entries: Array<{ seq: number; kind: string; details: Record<string, unknown> }> }>(await owner.call("auth.audit.list", { kind: "agent.rule.add", limit: 1000 })).entries;
    /** The `agent.rule.add` entries written since the test began (the server is shared). */
    /** The wire `seq` of the newest entry when the test began. */
    let lastId = 0;
    beforeEach(async () => {
      lastId = Math.max(0, ...(await allAudits(await server.console())).map((e) => e.seq));
    });
    const audits = async (owner: NdjsonClient) => (await allAudits(owner)).filter((e) => e.seq > lastId);

    test("session: a local rule for the session; projectLocal: for the project; listed with source, removable, audited", async () => {
      const { owner, projectId, session, a } = await setUp();
      const root = session.rootBranch!;
      const id1 = String(details(await checkpoint(a, projectId, root, "c1"))!.approval);
      // On the wire a listed rule's session is `session` (#571).
      const r1 = ok<{ approval: Approval; rule: ListedRule; notice?: string }>(await answer(owner, id1, "deny", "session"));
      expect(r1.rule).toMatchObject({ effect: "deny", command: "checkpoint", layer: "local", source: `approval:${id1}`, session: session.id, projectId });
      expect(r1.approval).toMatchObject({ status: "answered", decision: "deny" });
      // The remembered deny applies: the same command is now refused, with any arguments.
      expect(code(await checkpoint(a, projectId, root, "other"))).toBe("RULE_DENIED");
      const listed = await listRules(owner, { sessionId: session.id });
      expect(listed.rules.find((r) => r.id === r1.rule.id)).toMatchObject({ layer: "local", source: `approval:${id1}`, applies: true });
      ok(await confirmed(owner, "agent.rules.remove", { id: r1.rule.id }));
      expect(code(await checkpoint(a, projectId, root, "other"))).toBe("APPROVAL_PENDING");
      // projectLocal: the project's local rule (no session), never in the project folder.
      const id2 = String(details(await checkpoint(a, projectId, root, "c2"))!.approval);
      const r2 = ok<{ rule: ListedRule; notice?: string }>(await answer(owner, id2, "allow", "projectLocal"));
      expect(r2.rule).toMatchObject({ effect: "allow", command: "checkpoint", layer: "local", projectId });
      expect(r2.rule).not.toHaveProperty("session");
      expect(r2.rule).not.toHaveProperty("sessionId");
      // A remembered allow lifts the ask that asked (owner decision 2026-11-08): no notice.
      expect(r2.notice).toBeUndefined();
      const entries = await audits(owner);
      expect(entries.filter((e) => e.details.from !== undefined).map((e) => [e.details.from, e.details.layer]).sort()).toEqual([[id1, "local"], [id2, "local"]].sort());
      // The same request, and any other of the command, goes through (the lift, not the grant).
      expect(code(await checkpoint(a, projectId, root, "c2"))).toBeUndefined();
      expect(code(await checkpoint(a, projectId, root, "c3"))).toBeUndefined();
      expect(server.core.store.approval(id2)!.consumedAt).toBeUndefined();
    });

    test("project: the shared finisher.remembered.json, atomically; it applies with any trust row, and the rules file is never touched (#678)", async () => {
      const { owner, projectId, projectDir, session, a } = await setUp();
      const root = session.rootBranch!;
      const file = join(projectDir, "finisher.remembered.json");
      const rulesFile = join(projectDir, "finisher.rules.json");
      // No trust row: the rule is written, does not apply, and the answer's grant still does.
      const id1 = String(details(await checkpoint(a, projectId, root, "c1"))!.approval);
      const r1 = ok<{ rule: ListedRule; notice?: string }>(await answer(owner, id1, "deny", "project"));
      expect(r1.rule).toMatchObject({ effect: "deny", command: "checkpoint", layer: "project", source: "finisher.remembered.json", applies: false });
      expect(r1.notice).toContain("does not apply until a person trusts");
      expect(JSON.parse(readFileSync(file, "utf8"))).toEqual({ version: 1, rules: [{ id: r1.rule.id, effect: "deny", command: "checkpoint" }], portable: [] });
      expect(readdirTmp(projectDir)).toEqual([]);
      expect(existsSync(rulesFile)).toBe(false);
      expect(code(await checkpoint(a, projectId, root, "other"))).toBe("APPROVAL_PENDING");
      // A second card, answered later.
      const id2 = String(details(await checkpoint(a, projectId, root, "c2"))!.approval);
      const listed = await listRules(owner, { projectId });
      expect(listed.projectRules).toBe("none");
      expect(listed.rules.find((r) => r.id === r1.rule.id)).toMatchObject({ source: "finisher.remembered.json", applies: false });
      // Trusted (no rules file): the remembered deny applies.
      ok(await confirmed(owner, "agent.project.trust", { projectId, expectedHash: listed.rulesHash }));
      expect(code(await checkpoint(a, projectId, root, "other"))).toBe("RULE_DENIED");
      // A rules file changed since it was trusted: its rules stop, the remembered ones still apply, and a remember applies at once.
      writeFileSync(rulesFile, JSON.stringify({ rules: [], note: "kept" }));
      expect(code(await checkpoint(a, projectId, root, "other"))).toBe("RULE_DENIED");
      const r2 = ok<{ rule: ListedRule; notice?: string }>(await answer(owner, id2, "deny", "project"));
      expect(r2.rule).toMatchObject({ layer: "project", applies: true });
      expect(r2.notice).toBeUndefined();
      expect(readFileSync(rulesFile, "utf8")).toBe(JSON.stringify({ rules: [], note: "kept" }));
      const after = await listRules(owner, { projectId });
      expect(after.projectRules).toBe("changed");
      expect(after.rules.find((r) => r.id === r2.rule.id)).toMatchObject({ layer: "project", source: "finisher.remembered.json", applies: true });
      const entries = await audits(owner);
      expect(entries.filter((e) => e.details.layer === "project").map((e) => e.details.from).sort()).toEqual([id1, id2].sort());
    });

    test("a remembered file that is not a rules file is not touched; the card stays open", async () => {
      const { owner, projectId, projectDir, session, a } = await setUp();
      const file = join(projectDir, "finisher.remembered.json");
      writeFileSync(file, "not json");
      const id1 = String(details(await checkpoint(a, projectId, session.rootBranch!, "c1"))!.approval);
      expect(code(await answer(owner, id1, "deny", "project"))).toBe("INVALID_REQUEST");
      expect(readFileSync(file, "utf8")).toBe("not json");
      expect(server.core.store.approval(id1)!.status).toBe("open");
    });
  });
});

/** Temporary files left beside the rules file (an atomic replace leaves none). */
function readdirTmp(d: string): string[] {
  return readdirSync(d).filter((x) => x.endsWith(".tmp"));
}
