// A `finisherd` for `fin`'s Rust agent-session tests (plan 7A Task 8b, B1/B3/B4): the real
// server (`serve`), plus a way to open, revoke and inspect agent sessions, which the RPCs give
// people only from Task 12 on. Run as
//
//   node apps/finisherd/test/support/agent-session-host.ts --server-data <dir> --requests <dir>
//     [--fake-scripts <file>]
//
// `--fake-scripts`: the `fake` harness's scripts (a JSON list, `agent/fake.ts`), for a
// test-hooks fin-node build run with `FIN_TEST_HOOKS=1` (7B Task 6: children run on it).
//
// The test writes `<n>.req.json` into the requests folder; the host answers with `<n>.res.json`
// (written temp-then-rename) and removes the request. Requests:
//   {op: "open", projectId, mode?, role?, base?, harness?, running?, parent?} → {sessionId, credential, rootBranch?}
//     (`running`: the session is in a run, as a spawning parent is; no provider turn starts;
//     `parent`: recorded as that session's child, 7G Task 6)
//   {op: "revoke", sessionId}                      → {}
//   {op: "txs", sessionId}                         → {txs: [{txId, callId, attribution}]}
//   {op: "state", sessionId}                       → {defaultBranch, tries}
//   {op: "ask", sessionId, command}                → {rule}: a local `ask` rule for the session, and a run
//   {op: "answer", id, decision}                   → {approval}: a person's answer (7B Task 5)
//   {op: "expireAll"}                              → {}: every open approval expired (a clock past them all)
//   {op: "listener"}                               → {endpoint}  (starts the agent listener, 7C Task 6)
//   {op: "interrupt", sessionId, by?}              → {statusReason}: `agent.session.interrupt` by the
//     session `by` (its agent principal) or else a person (7B Decision 16 as amended 2026-11-13)
//   {op: "waitNode", sessionId, kind, count?}      → {}: once the session has `count` (default 1) nodes
//     of `kind` (≤ 10 s)
//   {op: "seed", sessionId, approvals, children, tries, notes?} → {approvals, children, tries, notes}: that
//     many open cards, child sessions, recorded tries and `note` nodes (7G Task 7) on the session,
//     straight into the store (7G Task 6)
// A failure answers {error: {code, message}}.
import { mkdirSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { parseArgs } from "node:util";
import type { Mode } from "@finisher/contracts";
import { Effect } from "effect";
import type { AgentCore } from "../../src/agent/core.ts";
import type { FakeScript } from "../../src/agent/fake.ts";
import type { AgentRuntimeParts } from "../../src/agent/wiring.ts";
import type { AgentListener } from "../../src/agent/listener.ts";
import { toFinError } from "../../src/errors.ts";
import { serve, StderrLogger } from "../../src/server.ts";
import { open, useRegistry } from "./agent-open.ts";
import { connectProved, type NdjsonClient, type ServerInfo } from "./ndjson-client.ts";
import { deadline } from "./hang-guard.ts";

const { values } = parseArgs({ options: { "server-data": { type: "string" }, requests: { type: "string" }, "fake-scripts": { type: "string" } } });
const serverData = values["server-data"];
const requests = values.requests;
if (serverData === undefined || requests === undefined) throw new Error("--server-data and --requests are required");
const fakeScripts = values["fake-scripts"] === undefined ? undefined : (JSON.parse(readFileSync(values["fake-scripts"], "utf8")) as FakeScript[]);

let core: AgentCore | undefined;
let agents: AgentRuntimeParts | undefined;
let listener: AgentListener | undefined;
let info: ServerInfo | undefined;
let starter: NdjsonClient | undefined;

type Request =
  | { op: "open"; projectId: string; mode?: Mode; role?: string; base?: string; harness?: "builtin" | "fake"; running?: boolean; parent?: string }
  | { op: "revoke"; sessionId: string }
  | { op: "txs"; sessionId: string }
  | { op: "state"; sessionId: string }
  | { op: "ask"; sessionId: string; command: string }
  | { op: "answer"; id: string; decision: "allow" | "deny" }
  | { op: "expireAll" }
  | { op: "listener" }
  | { op: "interrupt"; sessionId: string; by?: string }
  | { op: "end"; sessionId: string }
  | { op: "delete"; sessionId: string }
  | { op: "waitNode"; sessionId: string; kind: string; count?: number }
  | { op: "seed"; sessionId: string; approvals: number; children: number; tries: number; notes?: number };

async function handle(r: Request): Promise<unknown> {
  const c = core!;
  switch (r.op) {
    case "open": {
      starter ??= await connectProved({ info: info!, serverData: serverData! });
      const { session, credentialPath } = await open(c, starter, r.projectId, {
        ...(r.mode === undefined ? {} : { mode: r.mode }),
        ...(r.role === undefined ? {} : { role: r.role }),
        ...(r.base === undefined ? {} : { base: r.base }),
        ...(r.harness === undefined ? {} : { harness: r.harness }),
        ...(r.parent === undefined ? {} : { parent: r.parent }),
      });
      if (r.running === true) c.store.startRun(session.id, { trigger: "prompt" });
      return { sessionId: session.id, credential: credentialPath, ...(session.rootBranch === undefined ? {} : { rootBranch: session.rootBranch }) };
    }
    case "revoke":
      await Effect.runPromise(c.credentials.revokeForSession(r.sessionId));
      return {};
    case "txs":
      return { txs: c.store.txsOfSession(r.sessionId).map((t) => ({ txId: t.txId, callId: t.callId, attribution: t.attribution })) };
    case "state":
      return c.store.state(r.sessionId);
    case "ask": {
      const s = c.store.get(r.sessionId)!;
      const rule = agents!.ruleStore.add({ id: c.ids.ulid(), effect: "ask", command: r.command, projectId: s.projectId, sessionId: s.id, source: "test", createdAt: c.clock.now() });
      if (c.store.activeRun(s.id) === null) c.store.startRun(s.id, { trigger: "prompt" });
      return { rule };
    }
    case "answer": {
      const owner = { kind: "console", id: "owner", scopes: [], projects: "*", branches: "*", human: true } as const;
      return Effect.runPromise(Effect.map(agents!.approvals.answer(r.id, r.decision, owner), (a) => ({ approval: a.approval })));
    }
    case "expireAll":
      c.store.expireOverdueApprovals(Number.MAX_SAFE_INTEGER);
      return {};
    case "listener":
      return { endpoint: await listener!.ensure() };
    case "interrupt": {
      const person = { kind: "console", id: "owner", scopes: [], projects: "*", branches: "*", human: true } as const;
      const agent = { kind: "agent", id: r.by ?? "", scopes: ["agent.run"], projects: "*", branches: "*", human: false } as const;
      const s = await Effect.runPromise(agents!.runtime.interrupt(r.sessionId, r.by === undefined ? person : agent));
      return { statusReason: s.statusReason };
    }
    case "end": {
      const person = { kind: "console", id: "owner", scopes: [], projects: "*", branches: "*", human: true } as const;
      const s = await Effect.runPromise(agents!.runtime.end(r.sessionId, person));
      return { status: s.status };
    }
    case "delete": {
      // Removes the session as its owner (`agent.session.delete`; #731: its folder is tombstoned for gc).
      const person = { kind: "console", id: "owner", scopes: [], projects: "*", branches: "*", human: true } as const;
      await Effect.runPromise(agents!.runtime.delete(r.sessionId, person));
      return {};
    }
    case "waitNode": {
      for (const end = deadline(10_000); Date.now() < end; await new Promise((ok) => setTimeout(ok, 20))) {
        if (c.store.nodes(r.sessionId, 1, 1000).filter((n) => n.kind === r.kind).length >= (r.count ?? 1)) return {};
      }
      throw new Error(`no ${r.kind} node in ${r.sessionId}`);
    }
    case "seed":
      return seed(c, r);
  }
}

/** `seed`: cards, children and tries on one session, for `fin context`'s size test. */
async function seed(c: AgentCore, r: { sessionId: string; approvals: number; children: number; tries: number; notes?: number }) {
  const s = c.store.get(r.sessionId)!;
  if (c.store.activeRun(s.id) === null) c.store.startRun(s.id, { trigger: "prompt" });
  const approvals: string[] = [];
  for (let i = 0; i < r.approvals; i++) {
    const subject = { command: `seed.cmd-${i}`, rule: "seed", layer: "local" };
    approvals.push(c.store.openApproval({ sessionId: s.id, kind: "rule", subject, argsHash: `seed-${i}`, expiresAt: c.clock.now() + 3_600_000 }).approval.id);
  }
  const children: string[] = [];
  for (let i = 0; i < r.children; i++) {
    const kid = await c.store.createSession({
      id: c.ids.ulid(), projectId: s.projectId, harness: "builtin", provider: "openrouter", model: s.model, weights: "closed", role: "fixer", mode: "draft",
      rootBranch: `seed-child-${i}`, base: { branch: s.rootBranch ?? "main", seq: 0 }, parent: s.id, rootSession: s.id, depth: 1, budget: {},
      createdBy: { principal: { kind: "agent", id: s.id } },
    });
    children.push(kid.id);
  }
  const tries: string[] = [];
  for (let i = 0; i < r.tries; i++) {
    c.store.recordTry(s.id, `seed-try-${i}`);
    tries.push(`seed-try-${i}`);
  }
  // Notes of 230 characters (over the context's 200), the number first so each is told apart.
  const notes: string[] = [];
  const runId = c.store.activeRun(s.id)!;
  for (let i = 0; i < (r.notes ?? 0); i++) {
    const text = `seed.note-${i} ${"n".repeat(210)}`;
    await c.store.appendNode({ sessionId: s.id, runId, kind: "note", payload: { text } });
    notes.push(`seed.note-${i} `);
  }
  return { approvals, children, tries, notes };
}

let busy = false;
async function poll(): Promise<void> {
  if (busy || core === undefined || agents === undefined || info === undefined) return;
  busy = true;
  try {
    for (const name of readdirSync(requests!).filter((n) => n.endsWith(".req.json")).sort()) {
      const path = join(requests!, name);
      let answer: unknown;
      try {
        answer = await handle(JSON.parse(readFileSync(path, "utf8")) as Request);
      } catch (e) {
        const err = toFinError(e);
        answer = { error: { code: err.code, message: err.message } };
      }
      const out = join(requests!, name.replace(/\.req\.json$/, ".res.json"));
      writeFileSync(`${out}.tmp`, JSON.stringify(answer));
      renameSync(`${out}.tmp`, out);
      rmSync(path, { force: true });
    }
  } finally {
    busy = false;
  }
}

mkdirSync(requests, { recursive: true });
setInterval(() => void poll(), 20);

await Effect.runPromise(
  serve({
    serverData,
    onAgentCore: (c) => (core = c),
    ...(fakeScripts === undefined ? {} : { agents: { fakeScripts } }),
    onAgentRuntime: (a) => {
      agents = a;
      if (core !== undefined) useRegistry(core, a);
    },
    onAgentListener: (l) => (listener = l),
    onReady: (i) => (info = i as ServerInfo),
  }).pipe(Effect.provide(StderrLogger)),
);
process.exit(0);
