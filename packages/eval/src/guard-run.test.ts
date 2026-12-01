// The subscription guard on real runs (plan 7H Task 8): a real `finisherd` with the fake harness,
// `pnpm eval run|resume` in this process or as a child, and the ledger under the test checkout's
// `archive/evals/`. No test leaves loopback; no test uses a subscription.
import { spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, linkSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { delimiter, join, sep } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";
import { afterAll, describe, expect, it, vi } from "vitest";
import { main } from "./cli.ts";
import { FIN, FIN_EVAL, FORMAT, killedItself, loaded, makeRoot, sessionCount } from "./drive.fixtures.ts";
import { drive, type Harness } from "./drive.ts";
import type { EvalTask } from "./generated/eval-types.ts";
import { capsOf, SubscriptionGuard } from "./guard.ts";
import { type FakeScriptJson, fakeHarness, finCallSteps } from "./harness/fake.ts";
import { countSession, readLedger } from "./ledger.ts";
import { readResults } from "./results.ts";
import { berlinDate, runDirOf, startServer, stopServer } from "./server.ts";

// `child_session_stops_run` takes the deny away for good: the driver's re-arming writes `{}`.
const lift = vi.hoisted(() => ({ on: false }));
vi.mock("./server.ts", async (orig) => {
  const real = await orig<typeof import("./server.ts")>();
  return { ...real, armNoChildren: (dataDir: string) => (lift.on ? writeFileSync(join(dataDir, "managed-settings.json"), "{}\n") : real.armNoChildren(dataDir)) };
});

const CAPS_DEFAULT = capsOf({});
const CLI = fileURLToPath(new URL("./cli.ts", import.meta.url));
const roots: string[] = [];
afterAll(() => {
  for (const r of roots) {
    for (const f of readdirSync(r, { recursive: true, encoding: "utf8" }).filter((p) => p.endsWith(`server${sep}server.json`))) {
      try {
        process.kill((JSON.parse(readFileSync(join(r, f), "utf8")) as { pid: number }).pid, "SIGKILL");
      } catch {
        // gone
      }
    }
    rmSync(r, { recursive: true, force: true });
  }
});

function rootOf(tasks: readonly EvalTask[]) {
  const r = makeRoot(tasks);
  roots.push(r.root);
  return r;
}

/** `fn` with `vars` set in this process's environment (restored after). */
async function withEnv<T>(vars: Record<string, string>, fn: () => T | Promise<T>): Promise<T> {
  const prev = Object.fromEntries(Object.keys(vars).map((k) => [k, process.env[k]]));
  Object.assign(process.env, vars);
  try {
    return await fn();
  } finally {
    for (const [k, v] of Object.entries(prev)) {
      if (v === undefined) delete process.env[k];
      else process.env[k] = v;
    }
  }
}

const out = () => {
  const lines: string[] = [];
  const errs: string[] = [];
  return { lines, errs, o: { log: (s: string) => lines.push(s), error: (s: string) => errs.push(s) } };
};

const usage = { type: "usage", input: 10, output: 5, cacheRead: 0, cacheWrite: 0, reasoning: 0 };
const failed = (code: string) => ({ name: `fail:${code}`, turns: [[{ emit: [usage, { type: "turnFailed", error: { code, message: "scripted", details: {} } }] }]] });

/** A run of `tasks` on the fake with `scripts`, behind a guard on the checkout's ledger. */
async function guardedRun(tasks: readonly EvalTask[], scripts: Record<string, FakeScriptJson>, harness: Harness = fakeHarness({ scripts })) {
  const { root, cache, tasksDir } = rootOf(tasks);
  const runDir = runDirOf(root, "2026-11-19", "g");
  mkdirSync(runDir, { recursive: true });
  const lines: string[] = [];
  const guard = new SubscriptionGuard({ ledgerDir: join(root, "archive", "evals"), runId: "g", runDir, caps: CAPS_DEFAULT, log: (l) => lines.push(l) }).open();
  try {
    const r = await drive({ root, runId: "g", runDir, tasks: loaded(tasksDir, tasks), harnesses: [harness], fin: FIN, finEval: FIN_EVAL, env: { FIN_MEDIA_FIXTURES: cache }, guard, log: (l) => lines.push(l) });
    return { root, runDir, results: r.results, guard, lines };
  } finally {
    guard.close();
  }
}

const TWO: EvalTask = { ...FORMAT, id: "tiny-format-two" };

/** A session that asks for a child (`fin agent spawn`, as an agent's own command), then ends its turn. */
const spawner: FakeScriptJson = {
  name: "spawner",
  turns: [[...finCallSteps(FIN, ["agent", "spawn", "--role", "critic", "--brief", "review the cut"], "s1"), { emit: [{ type: "message", role: "assistant", blocks: [{ type: "text", text: "done" }] }] }]],
};

/** What the server ran for a session's child step (the fake's `child` notice): its exit and output. */
function childNotices(runDir: string): string[] {
  const db = new DatabaseSync(join(runDir, "server", "control.db"), { readOnly: true });
  try {
    return (db.prepare("SELECT payload FROM nodes WHERE kind = 'notice' AND payload LIKE '%child%'").all() as Array<{ payload: string }>).map((r) => r.payload);
  } finally {
    db.close();
  }
}

describe("no child sessions (Decision 17, #464)", () => {
  it("spawn_refused_ledger_exact: an eval session's fin agent spawn is refused; one session, counted once", async () => {
    const { results, runDir, root } = await guardedRun([FORMAT], { [FORMAT.id]: spawner });
    expect(results.map((r) => [r.key, r.score.status])).toEqual([["fake:tiny-format:1", "ok"]]);
    expect(sessionCount(runDir)).toBe(1);
    expect(childNotices(runDir).join("\n")).toContain("RULE_DENIED");
    expect(readLedger(join(root, "archive", "evals")).sessions.map((e) => e.key)).toEqual(["fake:tiny-format:1"]);
  }, 120_000);

  it("deny_rearmed_before_each_start (#464 review): a deny taken away after the boot is back before the session starts", async () => {
    const harness: Harness = { ...fakeHarness({ scripts: { [FORMAT.id]: spawner } }), afterStart: async (server) => writeFileSync(join(server.dataDir, "managed-settings.json"), "{}\n") };
    const { results, runDir } = await guardedRun([FORMAT], {}, harness);
    expect(results.map((r) => [r.key, r.score.status])).toEqual([["fake:tiny-format:1", "ok"]]);
    expect(sessionCount(runDir)).toBe(1);
    expect(childNotices(runDir).join("\n")).toContain("RULE_DENIED");
  }, 120_000);

  it("child_session_stops_run: a child the server still reports stops the run with EVAL_CHILD_SESSION", async () => {
    // The deny taken away for good (the re-arming writes `{}`), so the spawn goes through: the runner's own check is what is left.
    lift.on = true;
    const harness: Harness = { ...fakeHarness({ scripts: { [FORMAT.id]: spawner } }), afterStart: async (server) => writeFileSync(join(server.dataDir, "managed-settings.json"), "{}\n") };
    const run = guardedRun([FORMAT, TWO], {}, harness).finally(() => {
      lift.on = false;
    });
    await expect(run).rejects.toMatchObject({ code: "EVAL_CHILD_SESSION" });
    await expect(run).rejects.toThrow(/fake:tiny-format:1.*child session/);
    const runDir = runDirOf(roots.at(-1)!, "2026-11-19", "g");
    expect(sessionCount(runDir)).toBe(2);
    expect(readResults(join(runDir, "runs.jsonl"))).toEqual([]);
    expect(readLedger(join(roots.at(-1)!, "archive", "evals")).sessions.map((e) => e.key)).toEqual(["fake:tiny-format:1"]);
  }, 120_000);
});

describe("the guard on a run", () => {
  it("first_session_infra_stops_cli: the fake's first session fails, nothing is retried and nothing more runs", async () => {
    const { results, guard, root } = await guardedRun([FORMAT, TWO], { [FORMAT.id]: failed("PROVIDER_UNAVAILABLE") });
    expect(results.map((r) => [r.key, r.score.status])).toEqual([["fake:tiny-format:1", "infra"]]);
    expect(guard.stopped.get("fake")).toBe("firstSessionInfra");
    expect(readLedger(join(root, "archive", "evals")).sessions.map((e) => e.key)).toEqual(["fake:tiny-format:1"]);
  }, 120_000);

  it("plan_limit_stops_cli: PROVIDER_RATE_LIMITED, and Claude Code's refusing rateLimit notice, are infra and stop the CLI", async () => {
    // The second task passes; the third is limited, so the CLI stops there (not the smoke-test rule).
    const THREE: EvalTask = { ...FORMAT, id: "tiny-format-three" };
    const a = await guardedRun([FORMAT, TWO, THREE], { [TWO.id]: failed("PROVIDER_RATE_LIMITED") });
    expect(a.results.map((r) => [r.key, r.score.status, r.score.process.planLimit ?? false])).toEqual([
      ["fake:tiny-format:1", "ok", false],
      ["fake:tiny-format-two:1", "infra", true],
    ]);
    expect(a.guard.stopped.get("fake")).toBe("planLimit");
    expect(JSON.parse(readFileSync(join(a.runDir, "guard.json"), "utf8")).stopped).toEqual({ fake: "planLimit" });
    // The notice only (the turn itself ends well): still a plan limit.
    const notice = { name: "limited", turns: [[{ emit: [usage, { type: "notice", name: "rateLimit", details: { harness: "claudeCode", status: "rejected", window: "five_hour" } }, { type: "message", role: "assistant", blocks: [{ type: "text", text: "done" }] }] }]] };
    const allowed = { name: "warned", turns: [[{ emit: [usage, { type: "notice", name: "rateLimit", details: { harness: "claudeCode", status: "allowed_warning" } }, { type: "message", role: "assistant", blocks: [{ type: "text", text: "done" }] }] }]] };
    const b = await guardedRun([FORMAT, TWO], { [FORMAT.id]: allowed as FakeScriptJson, [TWO.id]: notice as FakeScriptJson });
    expect(b.results.map((r) => [r.key, r.score.status, r.score.process.planLimit ?? false])).toEqual([
      ["fake:tiny-format:1", "ok", false],
      ["fake:tiny-format-two:1", "infra", true],
    ]);
    expect(b.results[1]!.record?.nodes.filter((n) => n.kind === "notice")).toEqual([expect.objectContaining({ kind: "notice", code: "rateLimit" })]);
    expect(b.guard.stopped.get("fake")).toBe("planLimit");
  }, 240_000);

  it("api_key_vars_scrubbed_from_children: the server, setup's fin and the agent's fin never see a key; names listed, values never printed", async () => {
    const { root, cache, tasksDir } = rootOf([FORMAT]);
    const planted = `sk-eval-planted-${process.pid}-${Date.now()}`;
    const vars = {
      ANTHROPIC_API_KEY: planted,
      ANTHROPIC_AUTH_TOKEN: planted,
      OPENAI_API_KEY: planted,
      CODEX_API_KEY: planted,
      OPENROUTER_API_KEY: planted,
      FIN_PLANTED_KEY: planted,
      ANTHROPIC_BASE_URL: planted,
      OPENAI_BASE_URL: planted,
      CLAUDE_CODE_USE_BEDROCK: planted,
      CLAUDE_CODE_USE_VERTEX: planted,
      AWS_BEARER_TOKEN_BEDROCK: planted,
      AZURE_OPENAI_API_KEY: planted,
      GEMINI_API_KEY: planted,
    };
    // A candidate `fin` that writes its environment, then runs the real one. The agent's `fin` runs
    // in its session's sandbox where that confines (Linux, #551), which reads `agents.finPath` (this
    // script), its toolchain base (`/bin/sh`) and the session's `PATH` entries, and nothing of
    // the build's target dir: the real `fin` is linked (or copied) into a folder put on the run's
    // `PATH`, so it starts there wherever cargo built it (#849). A dump the sandbox may not write
    // is skipped. Windows runs only an `.exe` as a program, so there the run uses `fin` itself and
    // the listed names and the run's files are what is checked.
    const dumps = join(root, "dumps");
    mkdirSync(dumps);
    const wrapper = process.platform === "win32" ? undefined : join(root, "fin-wrap");
    const bin = join(root, "bin");
    if (wrapper !== undefined) {
      mkdirSync(bin);
      const fin = join(bin, "fin");
      try {
        linkSync(FIN, fin);
      } catch {
        copyFileSync(FIN, fin);
      }
      const sh = (s: string) => `'${s.replaceAll("'", `'\\''`)}'`;
      writeFileSync(wrapper, `#!/bin/sh\nenv > ${sh(dumps)}/env-$$ 2>/dev/null\nexec ${sh(fin)} "$@"\n`);
      chmodSync(wrapper, 0o755);
    }
    const serverEnvs: string[] = [];
    const { lines, errs, o } = out();
    const path = wrapper === undefined ? {} : { PATH: [bin, process.env.PATH].filter(Boolean).join(delimiter) };
    const code = await withEnv({ ...vars, ...path, FIN_MEDIA_FIXTURES: cache }, () =>
      main(["run", "--cli", "fake", ...(wrapper === undefined ? [] : ["--fin", wrapper]), "--root", root, "--tasks", tasksDir, "--run-id", "scrub", "--yes"], {
        log: (s) => {
          o.log(s);
          const pid = /server pid (\d+)/.exec(s)?.[1];
          if (pid !== undefined && process.platform === "linux") serverEnvs.push(readFileSync(`/proc/${pid}/environ`, "latin1"));
        },
        error: o.error,
      }),
    );
    expect(code, errs.join("\n")).toBe(0);
    // Every planted name is listed (the runner's own shell may add more, such as `CLAUDECODE`).
    const listed = /removed from the environment: (.*)/.exec(lines.join("\n"))?.[1]?.split(", ") ?? [];
    expect(listed).toEqual(expect.arrayContaining(Object.keys(vars)));
    const runDir = runDirOf(root, berlinDate(), "scrub");
    expect(readResults(join(runDir, "runs.jsonl")).map((r) => [r.score.status, r.score.success])).toEqual([["ok", true]]);
    // Every `fin` the run started (setup's at least) had none of them.
    const envs = readdirSync(dumps).map((f) => readFileSync(join(dumps, f), "utf8"));
    if (wrapper !== undefined) expect(envs.length).toBeGreaterThan(0);
    for (const e of [...envs, ...serverEnvs]) {
      expect(e).not.toContain(planted);
      for (const k of Object.keys(vars)) expect(e).not.toMatch(new RegExp(`(^|[\\n\\0])${k}=`));
    }
    if (process.platform === "linux") expect(serverEnvs.length).toBeGreaterThan(0);
    // The server's own start drops a key a harness would hand it too.
    const server = await startServer({ dataDir: join(runDirOf(root, "2026-11-19", "direct"), "server"), settings: { finPath: FIN }, env: { OPENAI_API_KEY: planted, FIN_OTHER_KEY: planted } });
    try {
      if (process.platform === "linux") expect(readFileSync(`/proc/${server.pid}/environ`, "latin1")).not.toContain(planted);
    } finally {
      await stopServer(server);
    }
    // No output and no file under the run's archive holds a value.
    expect([...lines, ...errs].join("\n")).not.toContain(planted);
    const archive = join(root, "archive");
    for (const f of readdirSync(archive, { recursive: true, encoding: "utf8" })) {
      const p = join(archive, f);
      if (statSync(p).isFile()) expect(readFileSync(p, "latin1").includes(planted), f).toBe(false);
    }
  }, 240_000);

  it("counted_before_start: a runner killed after counting leaves the session counted, and its resume counts it once", async () => {
    const { root, cache, tasksDir } = rootOf([FORMAT]);
    const env = { ...process.env, FIN_MEDIA_FIXTURES: cache, FIN_TEST_HOOKS: "1", FIN_EVAL_TEST_CRASH: "beforeStart" };
    const r = spawnSync(process.execPath, [CLI, "run", "--cli", "fake", "--root", root, "--tasks", tasksDir, "--run-id", "cb", "--yes"], { encoding: "utf8", env, timeout: 150_000 });
    expect(killedItself(r), `${r.stdout}${r.stderr}`).toBe(true);
    const ledger = join(root, "archive", "evals");
    expect(readLedger(ledger).sessions.map((e) => [e.runId, e.key])).toEqual([["cb", "fake:tiny-format:1"]]);
    // The dead runner's lock is taken over; the key is not counted again; the session runs once.
    const { lines, errs, o } = out();
    const code = await withEnv({ FIN_MEDIA_FIXTURES: cache }, () => main(["resume", "cb", "--root", root], o));
    expect(code, errs.join("\n")).toBe(0);
    expect(lines.join("\n")).toContain("took over the ledger lock of run cb");
    expect(readLedger(ledger).sessions).toHaveLength(1);
    expect(readResults(join(runDirOf(root, berlinDate(), "cb"), "runs.jsonl")).map((x) => [x.key, x.score.success])).toEqual([["fake:tiny-format:1", true]]);
    expect(existsSync(join(ledger, "ledger.lock"))).toBe(false);
  }, 240_000);

  it("run_id_reused_on_later_days: a run id the ledger or a run folder has from an earlier day starts nothing", async () => {
    const { root, cache, tasksDir } = rootOf([FORMAT]);
    const ledger = join(root, "archive", "evals");
    const dayAgo = (n: number) => new Date(Date.now() - n * 86_400_000);
    // Day 1: run x counted a session; its folder is on that date. Run y left only a ledger entry
    // (its folder was removed), run z only a folder (it was stopped before its first session).
    countSession(ledger, { cli: "fake", runId: "x", key: "fake:tiny-format:1" }, dayAgo(2));
    mkdirSync(runDirOf(root, berlinDate(dayAgo(2)), "x"), { recursive: true });
    countSession(ledger, { cli: "fake", runId: "y", key: "fake:tiny-format:1" }, dayAgo(2));
    mkdirSync(runDirOf(root, berlinDate(dayAgo(1)), "z"), { recursive: true });
    const before = readLedger(ledger).sessions;
    // Days 2 and 3: each reuse is refused before anything starts.
    for (const id of ["x", "y", "z", "x"]) {
      const { errs, o } = out();
      const code = await withEnv({ FIN_MEDIA_FIXTURES: cache }, () => main(["run", "--cli", "fake", "--root", root, "--tasks", tasksDir, "--run-id", id, "--yes"], o));
      expect(code, id).toBe(2);
      expect(errs.join("\n")).toContain(`run id ${id} is used already`);
      expect(existsSync(runDirOf(root, berlinDate(), id)), id).toBe(false);
    }
    expect(readLedger(ledger).sessions).toEqual(before);
    // A fresh id still runs, and is counted.
    const { errs, o } = out();
    expect(await withEnv({ FIN_MEDIA_FIXTURES: cache }, () => main(["run", "--cli", "fake", "--root", root, "--tasks", tasksDir, "--run-id", "w", "--yes"], o)), errs.join("\n")).toBe(0);
    expect(readLedger(ledger).sessions.filter((e) => e.runId === "w")).toHaveLength(1);
  }, 120_000);

  it("stale_lock_stops_dead_runs_server: run B starts no session until killed run A's server is down", async () => {
    const { root, cache, tasksDir } = rootOf([FORMAT]);
    const env = { ...process.env, FIN_MEDIA_FIXTURES: cache, FIN_TEST_HOOKS: "1", FIN_EVAL_TEST_CRASH: "beforeStart" };
    const a = spawnSync(process.execPath, [CLI, "run", "--cli", "fake", "--root", root, "--tasks", tasksDir, "--run-id", "a", "--yes"], { encoding: "utf8", env, timeout: 150_000 });
    expect(killedItself(a), `${a.stdout}${a.stderr}`).toBe(true);
    const aPid = (JSON.parse(readFileSync(join(runDirOf(root, berlinDate(), "a"), "server", "server.json"), "utf8")) as { pid: number }).pid;
    const alive = (pid: number) => {
      try {
        process.kill(pid, 0);
        return true;
      } catch {
        return false;
      }
    };
    expect(alive(aPid), "run A's server outlives its runner").toBe(true);
    // Run B: when it boots its own server, A's must be gone.
    const aliveAtB: boolean[] = [];
    const { lines, errs, o } = out();
    const code = await withEnv({ FIN_MEDIA_FIXTURES: cache }, () =>
      main(["run", "--cli", "fake", "--root", root, "--tasks", tasksDir, "--run-id", "b", "--yes"], {
        log: (s) => {
          if (/^eval: server pid \d+ on b$/.test(s)) aliveAtB.push(alive(aPid));
          o.log(s);
        },
        error: o.error,
      }),
    );
    expect(code, errs.join("\n")).toBe(0);
    expect(lines.join("\n")).toContain(`run a's runner is gone but its eval server (pid ${aPid}) still runs: stopping it before this run starts`);
    expect(lines.join("\n")).toContain("took over the ledger lock of run a");
    expect(aliveAtB.length).toBeGreaterThan(0);
    expect(aliveAtB.every((x) => !x)).toBe(true);
    expect(alive(aPid)).toBe(false);
  }, 240_000);

  it("resume_after_cost_crash_stops: a runner killed after a costly session's result; its resume starts nothing", async () => {
    const { root, cache, tasksDir } = rootOf([FORMAT, TWO]);
    const env = { ...process.env, FIN_MEDIA_FIXTURES: cache, FIN_TEST_HOOKS: "1", FIN_EVAL_TEST_CRASH: "afterResult" };
    const r = spawnSync(process.execPath, [CLI, "run", "--cli", "fake", "--root", root, "--tasks", tasksDir, "--run-id", "cost", "--yes"], { encoding: "utf8", env, timeout: 150_000 });
    expect(killedItself(r), `${r.stdout}${r.stderr}`).toBe(true);
    // The fake is free; the result is made to read as an API-billed session, as one of a CLI would.
    const runDir = runDirOf(root, berlinDate(), "cost");
    const file = join(runDir, "runs.jsonl");
    const [entry] = readFileSync(file, "utf8").trim().split("\n").map((l) => JSON.parse(l) as { record: { session: { harness: string; provider?: string; usage: Record<string, unknown> } } });
    entry!.record.session.harness = "claudeCode";
    entry!.record.session.provider = "anthropic";
    Object.assign(entry!.record.session.usage, { costBasis: "api", moneyMicros: 1200 });
    writeFileSync(file, `${JSON.stringify(entry)}\n`);
    const { errs, o } = out();
    const code = await withEnv({ FIN_MEDIA_FIXTURES: cache }, () => main(["resume", "cost", "--root", root], o));
    expect(code).toBe(1);
    expect(errs.join("\n")).toMatch(/the guard stopped run cost: .*cost basis api.*; it is not resumed/);
    expect(JSON.parse(readFileSync(join(runDir, "guard.json"), "utf8")).runStopped).toMatch(/cost basis api/);
    expect(readResults(file)).toHaveLength(1);
    expect(readLedger(join(root, "archive", "evals")).sessions.map((e) => e.key)).toEqual(["fake:tiny-format:1"]);
  }, 240_000);

  it("generate_needs_test_build: a task generating media is refused without fin-node's test-hooks build", async () => {
    const GEN: EvalTask = { ...FORMAT, id: "tiny-generate", setup: [["--generate", "png", "media/x.png"], ...FORMAT.setup] };
    const { root, cache, tasksDir } = rootOf([FORMAT, GEN]);
    const missing = join(root, "no-test-build");
    const a = out();
    expect(await withEnv({ FIN_MEDIA_FIXTURES: cache, FIN_NODE_BINARY_DIR: missing }, () => main(["plan", "--cli", "fake", "--root", root, "--tasks", tasksDir], a.o))).toBe(1);
    expect(a.errs.join("\n")).toContain("EVAL_NO_TEST_BUILD: tiny-generate generate media in setup, which needs fin-node's test-hooks build: run pnpm --filter @finisher/fin-node build:test");
    const b = out();
    expect(await withEnv({ FIN_MEDIA_FIXTURES: cache, FIN_NODE_BINARY_DIR: missing }, () => main(["run", "--cli", "fake", "--root", root, "--tasks", tasksDir, "--run-id", "gen", "--yes"], b.o))).toBe(1);
    expect(b.errs.join("\n")).toContain("EVAL_NO_TEST_BUILD");
    expect(readLedger(join(root, "archive", "evals")).sessions).toEqual([]);
    // Without the generating task, or with the build, nothing is refused.
    const c = out();
    expect(await withEnv({ FIN_MEDIA_FIXTURES: cache, FIN_NODE_BINARY_DIR: missing }, () => main(["plan", "--cli", "fake", "--root", root, "--tasks", tasksDir, "--only", FORMAT.id], c.o)), c.errs.join("\n")).toBe(0);
    const d = out();
    expect(await withEnv({ FIN_MEDIA_FIXTURES: cache }, () => main(["plan", "--cli", "fake", "--root", root, "--tasks", tasksDir], d.o)), d.errs.join("\n")).toBe(0);
  }, 60_000);

  it("second_run_refused_while_locked: a run started while another holds the ledger starts nothing", async () => {
    const { root, cache, tasksDir } = rootOf([FORMAT]);
    const ledger = join(root, "archive", "evals");
    mkdirSync(ledger, { recursive: true });
    writeFileSync(join(ledger, "ledger.lock"), JSON.stringify({ runId: "other", pid: process.pid }));
    const { errs, o } = out();
    const code = await withEnv({ FIN_MEDIA_FIXTURES: cache }, () => main(["run", "--cli", "fake", "--root", root, "--tasks", tasksDir, "--run-id", "second", "--yes"], o));
    expect(code).toBe(1);
    expect(errs.join("\n")).toContain("EVAL_LEDGER_LOCKED");
    expect(errs.join("\n")).toContain("run other");
    expect(readLedger(ledger).sessions).toEqual([]);
    expect(existsSync(join(runDirOf(root, berlinDate(), "second"), "run.json"))).toBe(false);
  }, 60_000);

  it("non_tty_needs_yes: with no terminal a run needs --yes; a terminal is asked, and no stops it", async () => {
    const { root, cache, tasksDir } = rootOf([FORMAT]);
    const args = ["run", "--cli", "fake", "--root", root, "--tasks", tasksDir, "--run-id", "ask"];
    const a = out();
    expect(await withEnv({ FIN_MEDIA_FIXTURES: cache }, () => main(args, a.o, { terminal: { stdinIsTTY: false } }))).toBe(2);
    expect(a.errs.join("\n")).toContain("EVAL_NEEDS_YES");
    expect(a.lines.join("\n")).toContain("eval plan: 1 tasks x 1 CLIs"); // the plan is shown first
    const asked: string[] = [];
    const b = out();
    expect(await withEnv({ FIN_MEDIA_FIXTURES: cache }, () => main(args, b.o, { terminal: { stdinIsTTY: true, ask: async (q) => (asked.push(q), "n") } }))).toBe(1);
    expect(asked).toEqual(["Proceed? [y/N] "]);
    expect(b.errs.join("\n")).toContain("not started");
    expect(readLedger(join(root, "archive", "evals")).sessions).toEqual([]);
    expect(existsSync(runDirOf(root, berlinDate(), "ask"))).toBe(false);
  }, 60_000);

  it("plan prints the preflight: tasks x CLIs, skipped tasks, sign-ins, removed names, sessions left today", async () => {
    const SKIP: EvalTask = { ...FORMAT, id: "tiny-fixture", fixtures: [{ ref: "absent", as: "media/absent.wav" }] };
    // `8C` is met (Task 12), so a task that needs it is planned; one the server cannot meet is skipped.
    const NEEDS: EvalTask = { ...FORMAT, id: "tiny-needs", needs: ["9Z"] };
    const MET: EvalTask = { ...FORMAT, id: "tiny-met", catches: "a task whose need is met", needs: ["8C"] };
    const { root, cache, tasksDir } = rootOf([FORMAT, SKIP, NEEDS, MET]);
    const { lines, errs, o } = out();
    const code = await withEnv({ FIN_MEDIA_FIXTURES: cache, OPENAI_API_KEY: "planted-value" }, () => main(["plan", "--cli", "fake", "--cli", "fake:null", "--root", root, "--tasks", tasksDir], o));
    expect(code, errs.join("\n")).toBe(0);
    const text = lines.join("\n");
    process.stdout.write(`\n--- preflight of a fake run ---\n${text}\n---\n`);
    expect(text).toContain("eval plan: 2 tasks x 2 CLIs (fake=fake:oracle, fake-null=fake:null)");
    expect(text).toContain("skipped: tiny-fixture (fixture absent), tiny-needs (needs 9Z)");
    expect(text).toContain("sign-in fake: none needed (fake, free)");
    expect(text).toContain("removed from the environment: OPENAI_API_KEY");
    expect(text).toMatch(/sessions fake: 2 planned \(up to 4 with infra retries\); this run may use 4 \(cap 20 per run; 0 of 40 used on \d{4}-\d{2}-\d{2}, Europe\/Berlin\)/);
    expect(text).not.toContain("planted-value");
    // Either separator: Windows prints its own (#228).
    expect(text).toMatch(/server data: archive[\\/]evals[\\/]\d{4}-\d{2}-\d{2}[\\/][^\\/]+[\\/]server|server data: .*[\\/]archive[\\/]evals[\\/]/);
    expect(existsSync(join(root, "archive", "evals", "ledger.lock"))).toBe(false);
  }, 60_000);
});
