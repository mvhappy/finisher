// No approval answers from an agent's process (plan 7D/7E auto modes, Task AM-Q6; AM-16, owner
// 2026-11-18), end to end on a real server: a stand-in for a session's CLI process is recorded in
// the session's `provider.pid`; its grandchild (through a shell) reads the server's
// `console.key`, proves `console` over the local socket (the pipe on Windows), and asks for a
// confirmation code, answers the session's approval with it and mints a WebSocket ticket. Each
// is `HUMAN_ONLY {reason: agentProcess}` and the approval stays open. Control: the same three
// calls with the same key from the test's own process (the stand-in's parent, so not its
// descendant) go through.
import { type ChildProcess, spawn } from "node:child_process";
import { DatabaseSync } from "node:sqlite";
import { mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { forgetProcess, recordProcess } from "../src/agent/provider-pid.ts";
import { controlDbPath } from "../src/control/db.ts";
import { ulid } from "../src/control/ulid.ts";
import { confirmedCalls, type ProcessArgs } from "./support/agent-process-calls.ts";
import { AgentServer, open } from "./support/agent-server.ts";
import { addAsset, commit, type Exit, ok, tx } from "./support/ndjson-client.ts";
import { readAll } from "./support/child-output.ts";

const CHILD = fileURLToPath(new URL("./support/agent-process-child.ts", import.meta.url));
const INSTANCE = "01instance0000000000000000";

let dir: string;
let server: AgentServer;
let standin: ChildProcess | undefined;

beforeEach(async () => {
  dir = realpathSync(mkdtempSync(join(tmpdir(), "fin-agent-process-")));
  server = new AgentServer(join(dir, "data"));
  await server.start();
});

afterEach(async () => {
  standin?.kill();
  standin = undefined;
  await server.stop();
  rmSync(dir, { recursive: true, force: true });
});

const refusal = (e: Exit) => (e.ok ? undefined : { code: e.error.code, ...(e.error.details as Record<string, unknown>) });
type Exits = Record<"challenge" | "answer" | "ticket", Exit>;

/** A session with an open approval card. */
async function setUp() {
  const local = await server.local();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(dir, "P"), name: "P", rate: "30" })).projectId;
  ok(await commit(local, projectId, tx(ulid(), 0, [addAsset()])));
  const { session } = await open(server.core, local, projectId);
  // A card is open only while its session runs.
  server.core.store.startRun(session.id, { trigger: "prompt" });
  const { approval } = server.core.store.openApproval({ sessionId: session.id, kind: "budget", subject: { kind: "tokens", used: 1, limit: 1 }, argsHash: "budget:tokens", expiresAt: server.time.now() + 60_000 });
  expect(approval.status).toBe("open");
  return { session, approval, sessionDir: join(server.serverData, "agents", session.id), args: { info: server.info, serverData: server.serverData, approvalId: approval.id } };
}

/** The stand-in CLI, recorded as the session's process before its command runs; what the command printed. */
async function standIn(sessionDir: string, args: ProcessArgs): Promise<{ pid: number; standin: number; exits: Exits }> {
  const s = spawn(process.execPath, [CHILD, "standin", JSON.stringify(args)], { stdio: ["pipe", "pipe", "inherit"] });
  standin = s;
  await new Promise((r) => s.once("spawn", r));
  recordProcess(sessionDir, INSTANCE, s.pid!);
  const exited = new Promise<number | null>((r) => s.once("exit", r));
  s.stdin!.write("go\n");
  // Its stdout read to its end: the `exit` event can come before the pipe has been read (#1021).
  const [out, code] = await Promise.all([readAll(s.stdout), exited]);
  expect(code).toBe(0);
  return { ...(JSON.parse(out.trim()) as { pid: number; exits: Exits }), standin: s.pid! };
}

/** The audit's `auth.denied` rows of the ticket mint (review should-fix 4). */
function ticketDenials(): Array<{ code: string; details: Record<string, unknown> }> {
  const db = new DatabaseSync(controlDbPath(server.serverData), { readOnly: true });
  try {
    const rows = db.prepare("SELECT code, details FROM audit WHERE kind = 'auth.denied' ORDER BY id").all() as Array<{ code: string; details: string }>;
    return rows.map((r) => ({ code: r.code, details: JSON.parse(r.details) as Record<string, unknown> })).filter((r) => r.details.rpc === "auth.ticket");
  } finally {
    db.close();
  }
}

describe("an agent's process", () => {
  test("cannot answer an approval, ask for a code or mint a ticket with console.key; the person's process can", async () => {
    const { session, approval, sessionDir, args } = await setUp();
    const got = await standIn(sessionDir, args);
    expect(got.pid).not.toBe(got.standin);
    const agentProcess = { code: "HUMAN_ONLY", reason: "agentProcess", session: session.id };
    expect(refusal(got.exits.challenge)).toMatchObject({ ...agentProcess, tag: "console.challenge" });
    expect(refusal(got.exits.answer)).toMatchObject({ ...agentProcess, tag: "agent.approval.answer" });
    expect(refusal(got.exits.ticket)).toMatchObject({ ...agentProcess, tag: "auth.ticket" });
    expect(server.core.store.approval(approval.id)?.status).toBe("open");
    // The refused mint is audited like the chain's refusals (review should-fix 4).
    expect(ticketDenials()).toEqual([{ code: "HUMAN_ONLY", details: expect.objectContaining({ rpc: "auth.ticket", rule: "humanOnly", reason: "agentProcess" }) }]);

    // Control: the stand-in's parent (this process), with the same key, while the record lives.
    const mine = await confirmedCalls(args);
    expect(refusal(mine.challenge)).toBeUndefined();
    expect(refusal(mine.answer)).toBeUndefined();
    expect(refusal(mine.ticket)).toBeUndefined();
    expect(server.core.store.approval(approval.id)?.status).toBe("answered");
    forgetProcess(sessionDir, got.standin);
  });

  // Review B1: a child connects, has one reply (the server has pinned it: on macOS a later read
  // would name the parent, `transport.ts` `withUnixPeer`), hands the socket to its parent over IPC
  // and exits; the parent, having reaped it, makes the calls. The pinned peer is gone.
  // (Windows: a pipe handle is not passed this way between Node processes; TODO(#241).)
  test.runIf(process.platform !== "win32")("cannot clear itself through a socket its exited child connected", async () => {
    const { approval, sessionDir, args } = await setUp();
    const got = await standIn(sessionDir, { ...args, mode: "handoff" });
    const unverified = { code: "HUMAN_ONLY", reason: "agentProcess", cause: "peerGone" };
    expect(refusal(got.exits.challenge)).toMatchObject({ ...unverified, tag: "console.challenge" });
    expect(refusal(got.exits.answer)).toMatchObject({ ...unverified, tag: "agent.approval.answer" });
    expect(refusal(got.exits.ticket)).toMatchObject({ ...unverified, tag: "auth.ticket" });
    expect(server.core.store.approval(approval.id)?.status).toBe("open");
    forgetProcess(sessionDir, got.standin);
  });
});
