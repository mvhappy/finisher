// Codex crash, resume and rollback (plan 7E Task 13; Decisions 17, 18; Review Focus 5; the
// auto-modes plan §3.4): the run → Codex turn map (`run_provider_turns`) on its own, then the real
// runtime, store and `control.db` over `fake-codex` (direct mode): a `finisherd` SIGKILLed in a
// child process (`support/claude-crash-child.ts`, run for Codex) and rebooted here, and 7B's
// `agent.session.rollback` reverting the thread (`thread/revert`) after undoing the transactions.
import { type ChildProcess, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import type { Node, Session } from "@finisher/contracts";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { openControlStore } from "../src/control/db.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { revertTarget } from "../src/agent/codex/rollback.ts";
import { invalidateCodexDetection } from "../src/agent/codex/detect.ts";
import { lastEnd, PROVIDER_PID } from "../src/agent/provider-pid.ts";
import { AgentStore } from "../src/agent/store.ts";
import { processStart } from "../src/sandbox/process-start.ts";
import { setSandboxStatusSource } from "../src/sandbox/status.ts";
import { AgentServer } from "./support/agent-server.ts";
import { codexHomeOf, type Ctx, codexServer, errors, FIN, installFake, MODEL, NOT_READY, nodesOf, notices, type Running, sent, sessions, settle, texts, until } from "./support/codex-session.ts";
import { FAKE_CODEX } from "./support/fake-codex.ts";
import { ok } from "./support/ndjson-client.ts";

const WIN = process.platform === "win32";
const LINUX = process.platform === "linux";
const REQUIRE = process.env.FIN_REQUIRE_SERVER === "1";
const withFake = test.skipIf(WIN || (!existsSync(FAKE_CODEX) && !REQUIRE));
const CHILD = fileURLToPath(new URL("./support/claude-crash-child.ts", import.meta.url));

const saved = { hooks: process.env.FIN_TEST_HOOKS, ready: process.env.FIN_TEST_SANDBOX_READY, bin: process.env.FIN_CODEX_BIN, home: process.env.HOME, codex: process.env.CODEX_HOME };
beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
  process.env.FIN_TEST_SANDBOX_READY = "agent";
});
afterAll(() => {
  for (const [k, v] of [["FIN_TEST_HOOKS", saved.hooks], ["FIN_TEST_SANDBOX_READY", saved.ready], ["FIN_CODEX_BIN", saved.bin], ["HOME", saved.home], ["CODEX_HOME", saved.codex]] as const) {
    if (v === undefined) delete process.env[k];
    else process.env[k] = v;
  }
});

const ctx: Ctx = { tmp: "", server: undefined, restore: undefined, cleanups: [] };
const children: ChildProcess[] = [];
beforeEach(() => {
  ctx.tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-codex-resume-")));
});
afterEach(async () => {
  for (const c of children.splice(0)) if (c.exitCode === null && c.signalCode === null) c.kill("SIGKILL");
  for (const c of ctx.cleanups.splice(0).reverse()) await c();
  await ctx.server?.stop();
  ctx.server = undefined;
  if (ctx.restore !== undefined) setSandboxStatusSource(ctx.restore);
  ctx.restore = undefined;
  invalidateCodexDetection();
  for (const [k, v] of [["FIN_CODEX_BIN", saved.bin], ["HOME", saved.home], ["CODEX_HOME", saved.codex]] as const) {
    if (v === undefined) delete process.env[k];
    else process.env[k] = v;
  }
  rmSync(ctx.tmp, { recursive: true, force: true });
});

const nodes = (id: string): Node[] => nodesOf(ctx, id);
const store = () => ctx.server!.core.store;
const threadOf = (id: string): string => (JSON.parse(store().providerRef(id)!) as { id: string }).id;
/** The fake's stored thread (`$CODEX_HOME/sessions/rollout-<id>.json`): its turns' ids, oldest first. */
const threadTurns = (threadId: string): string[] => (JSON.parse(readFileSync(join(ctx.tmp, "home", ".codex", "sessions", `rollout-${threadId}.json`), "utf8")) as { turns: { id: string }[] }).turns.map((t) => t.id);
const reverts = (r: Running) => sessions(r.fake.observed).flatMap((p) => sent(p, "thread/revert").map((m) => (m.params as { beforeTurnId: string }).beforeTurnId));
async function prompt(r: Running, id: string, text: string): Promise<Session> {
  const runs = store().runs(id).length;
  ok(await r.local.call("agent.session.prompt", { sessionId: id, text }));
  await until(() => (store().runs(id).length > runs ? true : undefined));
  return settle(r, id);
}
async function begin(r: Running): Promise<Session> {
  const s = ok<{ sessionInfo: Session }>(await r.local.call("agent.session.start", { projectId: r.projectId, harness: "codex", model: MODEL, prompt: "go" })).sessionInfo;
  expect((await settle(r, s.id)).status, JSON.stringify(errors(nodes(s.id)))).toBe("idle");
  return s;
}
const rollback = async (r: Running, id: string, toRun: number) => ok<{ undone: string[]; conversation: string }>(await r.local.call("agent.session.rollback", { sessionId: id, toRun }));
/** Each run's recorded Codex turns, by run seq. */
const turnsByRun = (id: string) => store().providerTurns.list(id);
const say = (text: string) => ({ steps: [{ say: text }] });
/** A run whose command commits one transaction (`fin bin add`). */
const binRun = (name: string) => ({ steps: [{ command: { command: `'${FIN}' bin add --name ${name} > ${name}.json`, run: true } }, { say: `added ${name}` }] });

describe("the run → turn map (store unit)", () => {
  test("turn_ids_recorded_per_run: in order per run, once each; reverted from a turn on, only when asked", async () => {
    const dir = mkdtempSync(join(ctx.tmp, "store-"));
    const control = openControlStore(dir, { serverId: "sid", checkpoint: false });
    try {
      const clock = manualClock(Date.now());
      const s = new AgentStore(control, dir, clock, systemIds(clock));
      const t = s.providerTurns;
      expect(t.record("S", 1, "a")).toBe(true);
      expect(t.record("S", 2, "b")).toBe(true);
      expect(t.record("S", 2, "b2")).toBe(true);
      expect(t.record("S", 2, "b")).toBe(false);
      expect(t.record("S", 3, "c")).toBe(true);
      expect(t.record("T", 1, "x")).toBe(true);
      expect(t.list("S")).toEqual([
        { runSeq: 1, ord: 0, turnId: "a", reverted: false },
        { runSeq: 2, ord: 0, turnId: "b", reverted: false },
        { runSeq: 2, ord: 1, turnId: "b2", reverted: false },
        { runSeq: 3, ord: 0, turnId: "c", reverted: false },
      ]);
      expect(revertTarget(t.list("S"), 1)).toBe("b");
      expect(revertTarget(t.list("S"), 0)).toBe("a");
      expect(revertTarget(t.list("S"), 3)).toBeNull();
      expect(t.reverted("S", "b2")).toBe(2);
      expect(t.list("S").map((x) => x.reverted)).toEqual([false, false, true, true]);
      // A reverted turn is never a target again.
      expect(revertTarget(t.list("S"), 2)).toBeNull();
      expect(revertTarget(t.list("S"), 1)).toBe("b");
      expect(t.reverted("S", "nope")).toBe(0);
      expect(t.list("T")).toEqual([{ runSeq: 1, ord: 0, turnId: "x", reverted: false }]);
    } finally {
      await control.close();
    }
  });
});

describe("rollback (Decision 18)", () => {
  withFake("rollback_capability_true and rollback_reverts_thread_after_undo: transactions undone, then thread/revert before run 2's first turn", async () => {
    const r = await codexServer(ctx, { turns: [say("one"), binRun("two"), binRun("three"), say("after")] });
    const s = await begin(r);
    await prompt(r, s.id, "two");
    await prompt(r, s.id, "three");
    expect(store().txsOfSession(s.id)).toHaveLength(2);
    const thread = threadOf(s.id);
    const map = turnsByRun(s.id);
    expect(map.map((t) => t.runSeq)).toEqual([1, 2, 3]);
    expect(threadTurns(thread)).toEqual(map.map((t) => t.turnId));
    // The order (mutant: revert before undo): 7B writes the undo, then marks the runs, then asks
    // Codex; the marks are in place when the revert reads the map.
    const turns = store().providerTurns;
    const list = turns.list.bind(turns);
    let markedAtRevert = -1;
    turns.list = (id: string) => ((markedAtRevert = store().rollbacks.runs(id).size), list(id));
    ctx.cleanups.push(async () => void (turns.list = list));
    const rolled = await rollback(r, s.id, 1);
    expect(rolled.undone).toHaveLength(2);
    expect(markedAtRevert).toBe(2);
    expect(rolled.conversation).toBe("rolledBack");
    expect(reverts(r)).toEqual([map[1]!.turnId]);
    expect(turnsByRun(s.id).map((t) => t.reverted)).toEqual([false, true, true]);
    expect(threadTurns(thread)).toEqual([map[0]!.turnId]);
    // The next prompt sees two runs fewer in the thread.
    expect((await prompt(r, s.id, "after")).status).toBe("idle");
    expect(threadTurns(thread)).toHaveLength(2);
    expect(threadTurns(thread)[0]).toBe(map[0]!.turnId);
  });

  withFake("rollback_to_run_0: beforeTurnId is the thread's first turn", async () => {
    const r = await codexServer(ctx, { turns: [say("one"), say("two")] });
    const s = await begin(r);
    await prompt(r, s.id, "two");
    const first = turnsByRun(s.id)[0]!.turnId;
    expect((await rollback(r, s.id, 0)).conversation).toBe("rolledBack");
    expect(reverts(r)).toEqual([first]);
    expect(threadTurns(threadOf(s.id))).toEqual([]);
  });

  withFake("rollback_multi_turn_run: a run with a held-steer turn reverts to the run's first turn", async () => {
    const r = await codexServer(ctx, { turns: [say("one"), { steer: "refuse", steps: [{ say: "first" }, { sleep: 1500 }, { say: "after" }] }, say("held turn"), say("three")] });
    const s = await begin(r);
    ok(await r.local.call("agent.session.prompt", { sessionId: s.id, text: "two" }));
    await until(() => (nodes(s.id).filter((n) => n.kind === "assistantMessage").length >= 2 ? true : undefined));
    ok(await r.local.call("agent.session.steer", { sessionId: s.id, text: "also this" }));
    await until(() => (JSON.stringify(nodes(s.id)).includes("held turn") ? true : undefined));
    expect((await settle(r, s.id)).status).toBe("idle");
    await prompt(r, s.id, "three");
    const map = turnsByRun(s.id);
    expect(map.map((t) => [t.runSeq, t.ord])).toEqual([[1, 0], [2, 0], [2, 1], [3, 0]]);
    expect((await rollback(r, s.id, 1)).conversation).toBe("rolledBack");
    expect(reverts(r)).toEqual([map[1]!.turnId]);
    expect(threadTurns(threadOf(s.id))).toEqual([map[0]!.turnId]);
  });

  withFake("repeated_rollback_skips_reverted_turns: the second revert names run 2's first turn, never a reverted one", async () => {
    const r = await codexServer(ctx, { turns: [say("one"), say("two"), say("three"), say("four")] });
    const s = await begin(r);
    await prompt(r, s.id, "two");
    await prompt(r, s.id, "three");
    const [one, two, three] = turnsByRun(s.id);
    expect((await rollback(r, s.id, 2)).conversation).toBe("rolledBack");
    await prompt(r, s.id, "four");
    const four = turnsByRun(s.id).find((t) => t.runSeq === 4)!;
    expect(threadTurns(threadOf(s.id))).toEqual([one!.turnId, two!.turnId, four.turnId]);
    expect((await rollback(r, s.id, 1)).conversation).toBe("rolledBack");
    expect(reverts(r)).toEqual([three!.turnId, two!.turnId]);
    expect(threadTurns(threadOf(s.id))).toEqual([one!.turnId]);
    expect(turnsByRun(s.id).map((t) => t.reverted)).toEqual([false, true, true, true]);
  });

  withFake("failed_revert_then_retry and revert_failure_keeps_conversation: nothing marked on a failure; the retry sends the same turn", async () => {
    const r = await codexServer(ctx, { revertFails: 1, turns: [say("one"), say("two"), say("three")] });
    const s = await begin(r);
    await prompt(r, s.id, "two");
    await prompt(r, s.id, "three");
    const map = turnsByRun(s.id);
    const first = await rollback(r, s.id, 1);
    expect(first.conversation).toBe("kept");
    expect(nodes(s.id).at(-1)).toMatchObject({ kind: "notice", payload: { rollback: { toRun: 1, conversation: "kept", reason: "PROVIDER_UNAVAILABLE" } } });
    expect(nodes(s.id).at(-1)!.payload).toMatchObject({ rollback: { message: expect.stringContaining("Codex did not roll its thread back") } });
    // The runtime marked the runs; the map did not.
    expect(store().rollbacks.runs(s.id).size).toBe(2);
    expect(turnsByRun(s.id).map((t) => t.reverted)).toEqual([false, false, false]);
    expect(threadTurns(threadOf(s.id))).toHaveLength(3);
    const second = await rollback(r, s.id, 1);
    expect(second.conversation).toBe("rolledBack");
    expect(reverts(r)).toEqual([map[1]!.turnId, map[1]!.turnId]);
    expect(turnsByRun(s.id).map((t) => t.reverted)).toEqual([false, true, true]);
    expect(threadTurns(threadOf(s.id))).toEqual([map[0]!.turnId]);
  });

  withFake("rollback_after_restart: the map is read back after an in-process restart and after an idle close", async () => {
    const r = await codexServer(ctx, { turns: [say("one"), say("two"), say("three"), say("four")] }, { codex: { idleCloseS: 1 } });
    const s = await begin(r);
    await prompt(r, s.id, "two");
    await prompt(r, s.id, "three");
    const map = turnsByRun(s.id);
    // The server restarts (the same server data): the turn map comes from `run_provider_turns`.
    await ctx.server!.stop();
    ctx.server = new AgentServer(r.serverData, { timers: false });
    await ctx.server.start();
    const local = await ctx.server.local();
    const r2: Running = { ...r, local };
    expect((await rollback(r2, s.id, 2)).conversation).toBe("rolledBack");
    expect(reverts(r2)).toEqual([map[2]!.turnId]);
    // Then the process closes for idleness; a rollback starts one to revert (Q4 ruling).
    const before = sessions(r.fake.observed).length;
    await until(() => (sessions(r.fake.observed).at(-1)?.exit !== undefined ? true : undefined));
    expect((await rollback(r2, s.id, 1)).conversation).toBe("rolledBack");
    expect(sessions(r.fake.observed).length).toBe(before + 1);
    expect(sent(sessions(r.fake.observed).at(-1), "thread/resume")).toHaveLength(1);
    expect(reverts(r2)).toEqual([map[2]!.turnId, map[1]!.turnId]);
    expect(threadTurns(threadOf(s.id))).toEqual([map[0]!.turnId]);
  });
});

// ---- a SIGKILLed finisherd ----

interface Crashed {
  readonly serverData: string;
  readonly projectDir: string;
  readonly fake: ReturnType<typeof installFake>;
  readonly sessionId: string;
}

/** `finisherd` in a child process runs a Codex session to `point`, then is SIGKILLed. */
async function crashAt(script: Record<string, unknown>, point: string): Promise<Crashed> {
  const fake = installFake(ctx, script);
  codexHomeOf(ctx);
  const serverData = join(ctx.tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  writeFileSync(join(serverData, "settings.json"), JSON.stringify({ agents: { codex: { enabled: true }, ...(existsSync(FIN) ? { finPath: FIN } : {}) } }));
  const projectDir = join(ctx.tmp, "P");
  const env: NodeJS.ProcessEnv = { ...process.env, FIN_TEST_HOOKS: "1", FIN_CRASH_HARNESS: "codex", FIN_CRASH_MODEL: MODEL, FIN_CODEX_BIN: fake.bin, HOME: join(ctx.tmp, "home") };
  delete env.CODEX_HOME;
  const child = spawn(process.execPath, [CHILD, serverData, projectDir, point, "0"], { cwd: dirname(CHILD), env, stdio: ["ignore", "pipe", "pipe"] });
  children.push(child);
  let stderr = "";
  child.stderr!.on("data", (b: Buffer) => void (stderr = (stderr + b.toString()).slice(-4000)));
  const line = await new Promise<string>((resolve, reject) => {
    const rl = createInterface({ input: child.stdout! });
    rl.on("line", (l) => (l.startsWith("{") ? resolve(l) : undefined));
    child.once("exit", (code) => reject(new Error(`the child server ended (${code}): ${stderr}`)));
  });
  const { sessionId } = JSON.parse(line) as { sessionId: string };
  const gone = new Promise((res) => child.once("exit", res));
  child.kill("SIGKILL");
  await gone;
  return { serverData, projectDir, fake, sessionId };
}

/** After the crash: a server in this process over the same server data (its boot recovers). */
async function reboot(c: Crashed): Promise<Running> {
  ctx.restore ??= setSandboxStatusSource(NOT_READY);
  process.env.HOME = join(ctx.tmp, "home");
  delete process.env.CODEX_HOME;
  process.env.FIN_CODEX_BIN = c.fake.bin;
  ctx.server = new AgentServer(c.serverData, { timers: false });
  await ctx.server.start();
  const local = await ctx.server.local();
  const projectId = store().get(c.sessionId)!.projectId;
  return { local, owner: local, projectId, serverData: c.serverData, fake: c.fake };
}

const alive = (pid: number, start: string | null): boolean => {
  try {
    process.kill(pid, 0);
  } catch {
    return false;
  }
  return start !== null && processStart(pid) === start;
};
/** A live process of the test's own, recorded in provider.pid with another start time (a recycled pid). */
function sleeper(): number {
  const p = spawn("sleep", ["60"], { stdio: "ignore" });
  children.push(p);
  return p.pid!;
}
const commandPids = (c: Crashed): number[] =>
  existsSync(c.fake.observed) ? (JSON.parse(readFileSync(c.fake.observed, "utf8")) as { commandPids?: number[] }[]).flatMap((p) => p.commandPids ?? []) : [];
// `: > started` signals `claude-crash-child.ts` only once the command has actually started beside
// the stored `toolCall`; `exec` keeps `sleep 600` on the recorded pid (`commandPids`), so cleanup
// kills the sleeper directly on macOS too.
const SLOW = { steps: [{ command: { command: ": > started && exec sleep 600", run: true, itemId: "c1" } }] };

type PidRecord = { v: 1; processes: { instance: string; pid: number; start: string | null }[] };

/** Waits for `fake-codex` to flush the spawned command's pid to `observed.json` and registers its cleanup. */
async function waitOrphan(c: Crashed): Promise<{ readonly pid: number; readonly start: string | null }> {
  const pid = await until(() => commandPids(c)[0]);
  const start = processStart(pid);
  ctx.cleanups.push(async () => {
    if (alive(pid, start)) process.kill(pid, "SIGKILL");
  });
  return { pid, start };
}

/** Reads `provider.pid` (written synchronously before handshake) and waits for the app server to exit on stdin EOF. */
async function waitAppServerExit(c: Crashed): Promise<{ readonly file: string; readonly rec: PidRecord }> {
  const file = join(c.serverData, "agents", c.sessionId, PROVIDER_PID);
  const rec = JSON.parse(readFileSync(file, "utf8")) as PidRecord;
  expect(rec.processes).toHaveLength(1);
  const app = rec.processes[0]!;
  await until(() => (sessions(c.fake.observed)[0]?.exit !== undefined && !alive(app.pid, app.start) ? true : undefined));
  return { file, rec };
}

describe("crash and resume", () => {
  withFake("orphan_killed_at_boot: the command Codex left running is gone after the boot; a recycled pid is left alone; the resume runs one process", async () => {
    const c = await crashAt({ turns: [SLOW, say("continued")] }, "started");
    // The app server exits at stdin's end (Task 0, as the fake); the command it ran outlives it.
    const orphan = await waitOrphan(c);
    expect(orphan.pid).toBeGreaterThan(0);
    const { file, rec } = await waitAppServerExit(c);
    expect(alive(orphan.pid, orphan.start)).toBe(true);
    const recycled = sleeper();
    writeFileSync(file, JSON.stringify({ ...rec, processes: [...rec.processes, { instance: "01OLD", pid: recycled, start: "linux:1" }] }));
    const r = await reboot(c);
    // Recovery and the marker sweep ran in the boot, before the server listened.
    if (LINUX) expect(alive(orphan.pid, orphan.start)).toBe(false);
    expect(alive(recycled, processStart(recycled))).toBe(true);
    expect(lastEnd(join(c.serverData, "agents", c.sessionId))).toBe("unseen");
    expect(store().get(c.sessionId)!.status).toBe("interrupted");
    ok(await r.local.call("agent.session.resume", { sessionId: c.sessionId }));
    expect((await prompt(r, c.sessionId, "continue")).status).toBe("idle");
    expect(sessions(c.fake.observed)).toHaveLength(2);
    expect(sent(sessions(c.fake.observed)[1], "thread/resume")).toHaveLength(1);
  }, 90_000);

  withFake("server_killed_mid_command: the open command gets the synthetic result and the next turn's note; a request for it again is declined", async () => {
    const again = { steps: [{ command: { command: "sleep 600", itemId: "c1", needs: "write" } }, { say: "done" }] };
    const c = await crashAt({ turns: [SLOW, again] }, "started");
    await waitOrphan(c);
    const r = await reboot(c);
    const call = nodes(c.sessionId).find((n) => n.kind === "toolCall")!;
    expect(call.providerId).toBe("c1");
    const results = nodes(c.sessionId).filter((n) => n.kind === "toolResult" && n.callId === call.callId);
    expect(results).toHaveLength(1);
    expect((results[0]!.payload as { synthetic?: boolean }).synthetic).toBe(true);
    // Manual mode for the resumed process, so Codex asks for the command again (auto would run it unasked).
    const settings = join(c.serverData, "settings.json");
    const cur = JSON.parse(readFileSync(settings, "utf8")) as { agents: { codex: Record<string, unknown> } };
    writeFileSync(settings, JSON.stringify({ agents: { ...cur.agents, codex: { ...cur.agents.codex, guardian: false } } }));
    ok(await r.local.call("agent.session.resume", { sessionId: c.sessionId }));
    expect((await prompt(r, c.sessionId, "continue")).status).toBe("idle");
    const resumed = sessions(c.fake.observed)[1]!;
    const first = texts(sent(resumed, "turn/start")[0]!).join("\n");
    expect(first).toContain("c1");
    expect(first).toContain("SESSION_INTERRUPTED");
    expect(notices(nodes(c.sessionId), "rerunRefused")).toEqual([{ harness: "codex", itemId: "c1" }]);
    expect((resumed.answers ?? []).filter((a) => a.method === "item/commandExecution/requestApproval").map((a) => (a.result as { decision?: string }).decision)).toEqual(["decline"]);
  }, 90_000);

  withFake("a SIGKILLed finisherd's last update is the resume's baseline: only the new turn is charged (Q2's ruling)", async () => {
    // The update before the kill is noted in provider.pid (no end a server saw); the resumed
    // thread restores it (the script's explicit total, as the rollout does) and adds 100/10.
    const first = { steps: [{ usage: { last: { inputTokens: 1000, outputTokens: 100 } } }, ...SLOW.steps] };
    const resumed = { steps: [{ usage: { last: { inputTokens: 100, outputTokens: 10 }, total: { inputTokens: 1100, outputTokens: 110 } } }] };
    const c = await crashAt({ turns: [first, resumed] }, "started");
    await waitOrphan(c);
    await waitAppServerExit(c);
    const r = await reboot(c);
    expect(lastEnd(join(c.serverData, "agents", c.sessionId))).toBe("unseen");
    ok(await r.local.call("agent.session.resume", { sessionId: c.sessionId }));
    expect((await prompt(r, c.sessionId, "continue")).status).toBe("idle");
    const usages = nodes(c.sessionId).filter((n) => n.kind === "usage").map((n) => n.payload as { input: number; output: number });
    expect(usages.map((u) => [u.input, u.output])).toEqual([[1000, 100], [100, 10]]);
    expect(store().get(c.sessionId)!.usage).toMatchObject({ input: 1100, output: 110 });
  }, 90_000);

  withFake("transcript_lost_is_distinct: a resume whose rollout is gone is PROVIDER_EXITED {transcriptLost}, not a crash", async () => {
    const r = await codexServer(ctx, { turns: [say("one"), say("two")] }, { codex: { idleCloseS: 1 } });
    const s = await begin(r);
    const thread = threadOf(s.id);
    await until(() => (sessions(r.fake.observed)[0]?.exit !== undefined ? true : undefined));
    rmSync(join(ctx.tmp, "home", ".codex", "sessions", `rollout-${thread}.json`));
    // The prompt's lazy resume is refused as a lost transcript (its fix: a new session), not as an exit.
    const e = await r.local.call("agent.session.prompt", { sessionId: s.id, text: "two" });
    expect(e.ok ? undefined : e.error).toMatchObject({ code: "PROVIDER_EXITED", details: { harness: "codex", reason: "transcriptLost", threadId: thread }, fix: "end this session and start a new one" });
    expect((e.ok ? {} : (e.error.details as Record<string, unknown>)).signal).toBeUndefined();
    expect(sessions(r.fake.observed)).toHaveLength(2);
    expect(sessions(r.fake.observed).flatMap((p) => sent(p, "turn/start"))).toHaveLength(1);
  });
});

