// No approval answers from an agent's process (plan 7D/7E auto modes, Task AM-Q6; AM-16, owner
// 2026-11-18), end to end on a real server: a stand-in for a session's CLI process is recorded in
// the session's `provider.pid`; its grandchild (through a shell) reads the server's
// `console.key`, proves `console` over the local socket (the pipe on Windows), and asks for a
// confirmation code, answers the session's approval with it and mints a WebSocket ticket. Each
// is `HUMAN_ONLY {reason: agentProcess}` and the approval stays open. Control: the same three
// calls with the same key from the test's own process (the stand-in's parent, so not its
// descendant) go through.
import { type ChildProcess, spawn } from "node:child_process";
import { mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { forgetProcess, recordProcess } from "../src/agent/provider-pid.ts";
import { ulid } from "../src/control/ulid.ts";
import { confirmedCalls } from "./support/agent-process-calls.ts";
import { AgentServer, open } from "./support/agent-server.ts";
import { addAsset, commit, type Exit, ok, tx } from "./support/ndjson-client.ts";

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

describe("an agent's process", () => {
  test("cannot answer an approval, ask for a code or mint a ticket with console.key; the person's process can", async () => {
    const local = await server.local();
    const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(dir, "P"), name: "P", rate: "30" })).projectId;
    ok(await commit(local, projectId, tx(ulid(), 0, [addAsset()])));
    const { session } = await open(server.core, local, projectId);
    // A card is open only while its session runs.
    server.core.store.startRun(session.id, { trigger: "prompt" });
    const { approval } = server.core.store.openApproval({ sessionId: session.id, kind: "budget", subject: { kind: "tokens", used: 1, limit: 1 }, argsHash: "budget:tokens", expiresAt: server.time.now() + 60_000 });
    const args = { info: server.info, serverData: server.serverData, approvalId: approval.id };
    expect(approval.status).toBe("open");

    // The stand-in CLI, recorded as the session's process before its command runs.
    const s = spawn(process.execPath, [CHILD, "standin", JSON.stringify(args)], { stdio: ["pipe", "pipe", "inherit"] });
    standin = s;
    await new Promise((r) => s.once("spawn", r));
    const sessionDir = join(server.serverData, "agents", session.id);
    recordProcess(sessionDir, INSTANCE, s.pid!);
    let out = "";
    s.stdout!.on("data", (b: Buffer) => (out += b.toString()));
    const exited = new Promise<number | null>((r) => s.once("exit", r));
    s.stdin!.write("go\n");
    expect(await exited).toBe(0);
    const got = JSON.parse(out.trim()) as { pid: number; exits: Record<"challenge" | "answer" | "ticket", Exit> };
    expect(got.pid).not.toBe(s.pid);
    const agentProcess = { code: "HUMAN_ONLY", reason: "agentProcess", session: session.id };
    expect(refusal(got.exits.challenge)).toMatchObject({ ...agentProcess, tag: "console.challenge" });
    expect(refusal(got.exits.answer)).toMatchObject({ ...agentProcess, tag: "agent.approval.answer" });
    expect(refusal(got.exits.ticket)).toMatchObject({ ...agentProcess, tag: "auth.ticket" });
    expect(server.core.store.approval(approval.id)?.status).toBe("open");

    // Control: the stand-in's parent (this process), with the same key, while the record lives.
    const mine = await confirmedCalls(args);
    expect(refusal(mine.challenge)).toBeUndefined();
    expect(refusal(mine.answer)).toBeUndefined();
    expect(refusal(mine.ticket)).toBeUndefined();
    expect(server.core.store.approval(approval.id)?.status).toBe("answered");
    forgetProcess(sessionDir, s.pid!);
  });
});
