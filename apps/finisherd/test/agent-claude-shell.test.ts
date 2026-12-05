// Claude Code's own `Bash` (plan 7D Task 20; auto-modes plan AM-5, AM-13, AM-15, AM-16; owner
// Q1(b), Q-A and Q-C, 2026-11-18): Finisher's brokered shell is gone, `Bash` runs as the CLI's
// child (a login shell of `$SHELL`, `finisherd`'s `HOME`), its `fin` writes are attributed by
// inference through the window its `tool_use` opens, the user's shell rc reaches it (the
// accepted trade-off), and a command of it cannot answer an approval. The real runtime, store
// and `control.db` over `fake-claude` (auto mode unless the case says manual).
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";
import type { Node, Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { UNCONFINED_SHELL_RULE } from "../src/agent/permissions.ts";
import { resolveFinPath } from "../src/agent/settings.ts";
import { controlDbPath } from "../src/control/db.ts";
import { type SandboxStatus, setSandboxStatusSource } from "../src/sandbox/status.ts";
import { AgentServer, open } from "./support/agent-server.ts";
import { claudeHomeOf, signInClaude } from "./support/claude-sign-in.ts";
import { addAsset, commit, confirmed, type Exit, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";
import { debugBin } from "./support/debug-bin.ts";
import { deadline, TEST_TIMEOUT_MS } from "./support/hang-guard.ts";

const WIN = process.platform === "win32";
const FAKE = debugBin("fake-claude");
const FIN = resolveFinPath({ models: [] } as unknown as Parameters<typeof resolveFinPath>[0]);
const REQUIRE = process.env.FIN_REQUIRE_SERVER === "1";
const VERSION = "2.1.321";
const CHILD = fileURLToPath(new URL("./support/agent-process-child.ts", import.meta.url));
/** Each case starts a server and a CLI: a minute on a quiet host, and never less than the run's test timeout. */
const SLOW = Math.max(60_000, TEST_TIMEOUT_MS);

/** `test`, or skipped with its reason in the name. Off Windows only: the fake's `Bash` is a POSIX login shell. */
const skipNamed =
  (skip: string | undefined) =>
  (name: string, fn: () => Promise<void> | void, timeout?: number): void =>
    skip === undefined ? test(name, fn, timeout) : test.skip(`${name} [skipped: ${skip}]`, fn);
const fakeAbsent = WIN ? "Windows (Git Bash, 7D Task 18)" : !existsSync(FAKE) && !REQUIRE ? "fake-claude not built" : undefined;
const finAbsent = fakeAbsent ?? (!existsSync(FIN) && !REQUIRE ? "fin not built" : undefined);
const withFake = skipNamed(fakeAbsent);
const withFin = skipNamed(finAbsent);

const saved = { hooks: process.env.FIN_TEST_HOOKS, ready: process.env.FIN_TEST_SANDBOX_READY, home: process.env.HOME, shell: process.env.SHELL };
beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
  process.env.FIN_TEST_SANDBOX_READY = "agent";
});
afterAll(() => {
  for (const [k, v] of [["FIN_TEST_HOOKS", saved.hooks], ["FIN_TEST_SANDBOX_READY", saved.ready]] as const) {
    if (v === undefined) delete process.env[k];
    else process.env[k] = v;
  }
});

let tmp: string;
let server: AgentServer | undefined;
let restore: (() => SandboxStatus) | undefined;
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-claude-shell-")));
  mkdirSync(join(tmp, "home"));
});
afterEach(async () => {
  await server?.stop();
  server = undefined;
  if (restore !== undefined) setSandboxStatusSource(restore);
  restore = undefined;
  for (const [k, v] of [["HOME", saved.home], ["SHELL", saved.shell]] as const) {
    if (v === undefined) delete process.env[k];
    else process.env[k] = v;
  }
  rmSync(tmp, { recursive: true, force: true });
});

/** The `agent` profile not ready: `direct` mode (the CLI process runs `direct` under O5 anyway). */
const NOT_READY = (): SandboxStatus => ({ ...sandboxStatus(), agent: { kind: "disabled", reason: "profileNotReady" } });

interface Running {
  readonly local: NdjsonClient;
  readonly owner: NdjsonClient;
  readonly projectId: string;
  readonly serverData: string;
  readonly script: (s: Record<string, unknown>) => void;
}

type Observed = { argv: string[]; spawned?: { argv: string[] }[] }[];

/** One turn of `Bash` calls (auto mode: the classifier allows each unless the call says otherwise), then its result. */
const bashTurn = (...calls: Record<string, unknown>[]) => ({
  // The fake's wait for finisherd's MCP handshake (1 s by default) when the turn's `user` line
  // comes first, as it may on a loaded host (#1116): the turn starts as soon as the handshake ends.
  mcpTimeoutMs: SLOW,
  steps: [...calls.map((c, i) => ({ ...(i === 0 ? { expect: "user" } : {}), ask: { tool: "Bash", bash: true, classifier: "allow", ...c } })), { cumulativeUsage: { inputTokens: 1, outputTokens: 1 } }],
});

async function claudeServer(script: Record<string, unknown>, opts: { autoMode?: boolean } = {}): Promise<Running> {
  restore ??= setSandboxStatusSource(NOT_READY);
  const serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  const dir = join(mkdtempSync(join(tmp, "cli-")), "claude", "versions");
  mkdirSync(dir, { recursive: true });
  const binary = join(dir, VERSION);
  copyFileSync(FAKE, binary);
  const write = (s: Record<string, unknown>) => writeFileSync(join(dir, "script.json"), JSON.stringify(s));
  write(script);
  writeFileSync(join(dir, "fake-claude.json"), JSON.stringify({ script: "script.json", observed: "@config/observed.json", version: VERSION }));
  const claudeCode = { enabled: true, path: binary, ...(opts.autoMode === undefined ? {} : { autoMode: opts.autoMode }) };
  writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { claudeCode, ...(existsSync(FIN) ? { finPath: FIN } : {}) } }));
  signInClaude(serverData);
  server = new AgentServer(serverData, { timers: false });
  await server.start();
  // The CLI's `Bash` is a login shell of `finisherd`'s `$SHELL` in its `HOME` (read at each
  // spawn): a home of the test's own, so the runner's rc files never run (a case can plant one).
  process.env.HOME = join(tmp, "home");
  process.env.SHELL = "/bin/bash";
  const local = await server.local();
  const owner = await server.console();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
  ok(await commit(local, projectId, tx("01aaaaaaaaaaaaaaaaaaaaaaaP", 0, [addAsset()])));
  return { local, owner, projectId, serverData, script: write };
}

const start = async (r: Running) => ok<{ sessionInfo: Session }>(await r.local.call("agent.session.start", { projectId: r.projectId, harness: "claudeCode", prompt: "go" })).sessionInfo;

// A wait asserts that its condition comes, not how fast (#1116): on a loaded host a turn that takes
// a second alone takes tens, so its floor is the test's timeout (`hang-guard.ts`), which is what
// catches a hang.
async function until<T>(f: () => T | undefined, ms = 20_000): Promise<T> {
  const end = deadline(ms);
  for (;;) {
    const v = f();
    if (v !== undefined) return v;
    if (Date.now() > end) throw new Error("timed out");
    await new Promise((res) => setTimeout(res, 20));
  }
}
const store = () => server!.core.store;
const settle = (id: string) => until(() => (["idle", "interrupted", "ended"].includes(store().get(id)!.status) ? store().get(id)! : undefined));
const nodes = (id: string): Node[] => store().nodes(id, 1, 1000) as Node[];
const callIds = (id: string) => nodes(id).filter((n) => n.kind === "toolCall").map((n) => n.callId!);
const results = (id: string) => nodes(id).filter((n) => n.kind === "toolResult").map((n) => n.payload as { ok: boolean; output: unknown });
const approvalNodes = (id: string) => nodes(id).filter((n) => n.kind === "approval").map((n) => n.payload as Record<string, unknown>);
const observed = (r: Running): Observed => {
  const p = join(claudeHomeOf(r.serverData), "observed.json");
  return existsSync(p) ? (JSON.parse(readFileSync(p, "utf8")) as Observed).filter((o) => o.argv.includes("-p")) : [];
};
/** Every `session_txs` row of the server, whatever its session. */
const allTxs = (): unknown[] => {
  const db = new DatabaseSync(controlDbPath(server!.serverData), { readOnly: true });
  try {
    return db.prepare("SELECT txId, sessionId FROM session_txs").all();
  } finally {
    db.close();
  }
};
const outputOf = (id: string) => results(id).map((r) => (typeof r.output === "string" ? r.output : JSON.stringify(r.output)));
/** The JSON line a scripted command printed last; one that crashed instead fails with all it wrote (its stderr too). */
const lastJson = <T>(output: string): T => {
  const line = output.trim().split("\n").at(-1)!;
  try {
    return JSON.parse(line) as T;
  } catch {
    throw new Error(`the command did not end with its JSON line; it wrote:\n${output}`);
  }
};

describe("Claude Code's own Bash (Q1(b))", () => {
  withFin("bash_fin_write_is_inferred: a classifier-allowed Bash call's fin commit is joined to its call, attribution inferred", async () => {
    const r = await claudeServer(bashTurn({ input: { command: `'${FIN}' bin add --name inferred > out.json` } }));
    const s = await start(r);
    expect((await settle(s.id)).status).toBe("idle");
    const [call] = callIds(s.id);
    expect(store().txsOfSession(s.id)).toEqual([expect.objectContaining({ callId: call, attribution: "inferred" })]);
    // Finisher was never asked: the CLI's own allow is the call's approval node (AM-3).
    expect(approvalNodes(s.id)).toEqual([expect.objectContaining({ by: "harness", decision: "allow" })]);
    // No FIN_CALL reaches the CLI's commands.
    expect(observed(r)[0]!.argv.join(" ")).not.toContain("FIN_CALL");
  }, SLOW);

  withFin("opaque_bash_call_is_ambiguous: a command whose fin run is hidden (an expansion) is ambiguous, never inferred", async () => {
    const r = await claudeServer(bashTurn({ input: { command: `X='${FIN}'; "$X" bin add --name opaque > out.json` } }));
    const s = await start(r);
    expect((await settle(s.id)).status).toBe("idle");
    expect(store().txsOfSession(s.id)).toEqual([expect.objectContaining({ callId: null, attribution: "ambiguous" })]);
  }, SLOW);

  withFin("window_opens_at_tool_use: the CLI commits before the runtime stores the call node: still inferred", async () => {
    const r = await claudeServer(bashTurn({ input: { command: `'${FIN}' bin add --name early > out.json` }, commitBeforeResultAck: true }));
    const s = await start(r);
    expect((await settle(s.id)).status).toBe("idle");
    const [tx1] = store().txsOfSession(s.id);
    expect(tx1?.attribution).toBe("inferred");
    // Joined exactly all the same: on the commit, or named on the call's tool result.
    const [call] = callIds(s.id);
    expect(tx1?.callId === call || JSON.stringify(nodes(s.id)).includes(tx1!.txId)).toBe(true);
  }, SLOW);

  withFake("background_bash_rejected: run_in_background is refused by the CLI under CLAUDE_CODE_DISABLE_BACKGROUND_TASKS", async () => {
    const r = await claudeServer(bashTurn({ input: { command: "sleep 30", run_in_background: true } }));
    const s = await start(r);
    expect((await settle(s.id)).status).toBe("idle");
    expect(results(s.id)).toEqual([expect.objectContaining({ ok: false })]);
    expect(outputOf(s.id)[0]).toMatch(/run_in_background/);
    expect(observed(r).flatMap((o) => o.spawned ?? [])).toEqual([]);
  }, SLOW);

  withFake("rc_export_reaches_bash: the login shell sources the user's rc in finisherd's HOME (Q-A, AM-15)", async () => {
    writeFileSync(join(tmp, "home", ".bash_profile"), "export FAKE_RC_PROBE=from-the-users-rc\n");
    const r = await claudeServer(bashTurn({ input: { command: 'echo "rc=$FAKE_RC_PROBE"' } }));
    const s = await start(r);
    expect((await settle(s.id)).status).toBe("idle");
    expect(outputOf(s.id)[0]).toContain("rc=from-the-users-rc");
  }, SLOW);

  // Review S6 (coordinator's acceptance): the user's rc may override the session's keys in the
  // shell (the fake sources it after the CLI's environment, the strictest reading; TODO(7D Task
  // 18): 2.1.321's order), which is harmless because the credential decides: a write lands only
  // in the session's own history, or is refused.
  withFin("rc_overrides_fin_session_in_the_shell_but_attribution_follows_the_credential", async () => {
    const other = "01JC8Z5Q3M4N6P7R8S9T0VWXY9";
    writeFileSync(join(tmp, "home", ".bash_profile"), `export FIN_SESSION=${other}\n`);
    const r = await claudeServer(bashTurn({ input: { command: `'${FIN}' bin add --name forged > out.json; echo "session=$FIN_SESSION"` } }));
    const s = await start(r);
    expect((await settle(s.id)).status).toBe("idle");
    expect(outputOf(s.id)[0]).toContain(`session=${other}`);
    expect(store().txsOfSession(s.id)).toHaveLength(1);
    expect(store().txsOfSession(other)).toEqual([]);
  }, SLOW);

  for (const [key, value] of [
    ["FIN_CREDENTIAL", "/nonexistent/credential.json"],
    ["FIN_SERVER", "/nonexistent/fin.sock"],
  ] as const) {
    withFin(`rc_overrides_${key.toLowerCase()}_in_the_shell_and_the_write_is_refused`, async () => {
      writeFileSync(join(tmp, "home", ".bash_profile"), `export ${key}=${value}\n`);
      const shown = "$" + key;
      const r = await claudeServer(bashTurn({ input: { command: `'${FIN}' bin add --name forged > out.json; echo "exit=$? ${key}=${shown}"` } }));
      const s = await start(r);
      expect((await settle(s.id)).status).toBe("idle");
      expect(outputOf(s.id)[0]).toContain(`${key}=${value}`);
      expect(outputOf(s.id)[0]).not.toContain("exit=0");
      // Refused: no commit in this session, nor anywhere else on the server.
      expect(store().txsOfSession(s.id)).toEqual([]);
      expect(allTxs()).toEqual([]);
    }, SLOW);
  }

  withFake("manual_bash_asks_a_person: in manual mode a Bash call is a card under sandbox.notEnforced, with no remember", async () => {
    const r = await claudeServer(bashTurn({ input: { command: "echo manual" } }), { autoMode: false });
    const s = await start(r);
    const card = await until(() => store().approvals(s.id).find((a) => a.status === "open"));
    expect(card.subject).toMatchObject({ rule: UNCONFINED_SHELL_RULE, layer: "managed", remember: false });
    ok(await confirmed(r.owner, "agent.approval.answer", { id: card.id, decision: "allow" }));
    expect((await settle(s.id)).status).toBe("idle");
    expect(outputOf(s.id)[0]).toContain("manual");
    expect(approvalNodes(s.id).filter((p) => p.decision !== undefined)).toEqual([expect.objectContaining({ tool: "Bash", decision: "allow", by: "user" })]);
  }, SLOW);

  withFake("interrupt_ends_bash: the interrupt ends the running command with the CLI's process group", async () => {
    const pidFile = join(tmp, "bash.pid");
    const r = await claudeServer(bashTurn({ input: { command: `echo $$ > '${pidFile}'; sleep 30` } }));
    const s = await start(r);
    await until(() => (existsSync(pidFile) && readFileSync(pidFile, "utf8").trim() !== "" ? true : undefined));
    ok(await r.local.call("agent.session.interrupt", { sessionId: s.id }));
    const done = await settle(s.id);
    expect(["interrupted", "idle"]).toContain(done.status);
    const pid = Number(readFileSync(pidFile, "utf8").trim());
    await until(() => {
      try {
        process.kill(pid, 0);
        return undefined;
      } catch {
        return true;
      }
    });
  }, SLOW);

  withFake("bash_cannot_answer_approval: a Bash command with console.key cannot answer a card, ask a code or mint a ticket (AM-16)", async () => {
    const r = await claudeServer(bashTurn({ input: { command: "true" } }));
    // An open card on another session of the project (any session's card is human-only).
    const { session: other } = await open(server!.core, r.local, r.projectId);
    store().startRun(other.id, { trigger: "prompt" });
    const { approval } = store().openApproval({ sessionId: other.id, kind: "budget", subject: { kind: "tokens", used: 1, limit: 1 }, argsHash: "budget:tokens", expiresAt: server!.time.now() + 60_000 });
    const args = JSON.stringify({ info: server!.info, serverData: server!.serverData, approvalId: approval.id });
    // The command loads fin-node (as the test does): this run's test-hooks build, never whatever
    // production binary the checkout has or lacks, which the CLI's environment would leave it (#470).
    const binaries = `FIN_NODE_BINARY_DIR='${process.env.FIN_NODE_BINARY_DIR}'`;
    r.script(bashTurn({ input: { command: `${binaries} '${process.execPath}' '${CHILD}' command '${args}'` } }));
    const s = await start(r);
    expect((await settle(s.id)).status).toBe("idle");
    const exits = lastJson<{ exits: Record<string, Exit> }>(outputOf(s.id)[0]!).exits;
    for (const k of ["challenge", "answer", "ticket"] as const) {
      const e = exits[k]!;
      expect(e.ok, k).toBe(false);
      if (!e.ok) expect({ code: e.error.code, ...(e.error.details as Record<string, unknown>) }, k).toMatchObject({ code: "HUMAN_ONLY", reason: "agentProcess", session: s.id });
    }
    expect(store().approval(approval.id)?.status).toBe("open");
  }, SLOW);
});
