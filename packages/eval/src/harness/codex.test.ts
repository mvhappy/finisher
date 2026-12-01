// The Codex runner (plan 7H Task 10) on a real `finisherd` with `fake-codex` as the CLI
// (`FIN_CODEX_BIN` at a fake install, its `fake-codex.json` beside it, read only by fin-node's
// test-hooks build), on a Codex home of its own (`CODEX_HOME`, never the user's). No test leaves
// loopback; no test uses a subscription; no test reaches a real `codex` (the bundled one runs
// only with a run's permit, and `--codex-bin` takes only a fake install).
import { chmodSync, copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";
import { findBinary } from "../attempts.ts";
import { main } from "../cli.ts";
import { FIN, FIN_EVAL, FORMAT, loaded, makeRoot, REPO } from "../drive.fixtures.ts";
import { drive } from "../drive.ts";
import { setLoginPathRead } from "../fin-reach.ts";
import type { EvalTask } from "../generated/eval-types.ts";
import { capsOf, SubscriptionGuard } from "../guard.ts";
import { readLedger } from "../ledger.ts";
import { readResults, type ResultEntry } from "../results.ts";
import { checkCliSwitches, type EvalServer, evalSettings, runDirOf, ServerError, startServer, stopServer, TEST_HOOKS_BUILD } from "../server.ts";
import { codexHarness } from "./codex.ts";

const FAKE_CODEX = findBinary("fake-codex", REPO);
const PIN = (JSON.parse(readFileSync(join(REPO, "vendor", "codex", "pin.json"), "utf8")) as { version: string }).version;
const TWO: EvalTask = { ...FORMAT, id: "tiny-format-two" };
/** The fake's `model/list` default (its bundled catalogue). */
const MODEL = "gpt-6.1-sol";

/** Every server a test here started (the driver's and the preflight's too), as `startServer` answered it. */
const started = vi.hoisted(() => [] as EvalServer[]);
vi.mock("../server.ts", async (actual) => {
  const real = await actual<typeof import("../server.ts")>();
  return {
    ...real,
    startServer: async (...a: Parameters<typeof real.startServer>) => {
      const s = await real.startServer(...a);
      started.push(s);
      return s;
    },
  };
});

// No login PATH for the plan's fin check (`fin-reach.ts`): no test here depends on (or spawns) the
// developer's own login shell.
let restoreLogin: (() => void) | undefined;
beforeAll(() => {
  restoreLogin = setLoginPathRead(async () => undefined);
});

const roots: string[] = [];
afterAll(async () => {
  restoreLogin?.();
  // Only a server a test here started, by the pid it started, while its own child handle says it still runs.
  for (const s of started) if (!s.dead()) await stopServer(s);
  for (const r of roots) rmSync(r, { recursive: true, force: true });
});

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

// ---- the fake CLI ------------------------------------------------------------------------------

const q = (s: string) => `'${s.replaceAll("'", "'\\''")}'`;
/** One of Codex's own commands, run for real in the session (auto mode: a read-only one runs unasked). */
const command = (cmd: string, id: string) => ({ command: { command: cmd, run: true, itemId: id } });
const usage = { usage: { last: { inputTokens: 10, outputTokens: 5 } } };
const turn = (...steps: unknown[]) => ({ turns: [{ steps }] });

/** FORMAT's oracle through one of Codex's own commands. */
const ORACLE = turn(command(`${q(FIN)} timeline add --name Vertical --resolution 1080x1920`, "c1"), usage, { say: "done" });

interface Process {
  readonly clientInfo?: { readonly name: string; readonly version: string };
  readonly received?: ReadonlyArray<{ readonly method: string; readonly params?: Record<string, unknown> }>;
}

interface Fake {
  readonly bin: string;
  readonly home: string;
  /** The session processes so far (not detection's or the probe's), in start order. */
  sessions(): Process[];
  /** Every process so far. */
  processes(): Process[];
}

/**
 * Installs `fake-codex` as `<root>/cli/codex` with its sidecar (its `root` the test's own, so the
 * fake never reads above it) and signs it in on a Codex home of its own (`auth.json`, what the
 * user's own `codex login` leaves). `account` is what that sign-in is (default a ChatGPT Plus person).
 */
function installFake(root: string, script: unknown, o: { signedIn?: boolean; account?: Record<string, unknown> } = {}): Fake {
  const dir = join(root, "cli");
  mkdirSync(dir, { recursive: true });
  const bin = join(dir, process.platform === "win32" ? "codex.exe" : "codex");
  copyFileSync(FAKE_CODEX, bin);
  chmodSync(bin, 0o755);
  // Codex's code-mode host stand-in, which detection requires beside it (#831; never run here).
  writeFileSync(join(dir, process.platform === "win32" ? "codex-code-mode-host.exe" : "codex-code-mode-host"), "", { mode: 0o755 });
  const home = join(root, "codex-home");
  mkdirSync(home, { recursive: true, mode: 0o700 });
  // In the CLI's home: the one place a sandboxed Codex process may write that the test reads.
  const observed = join(home, "observed.json");
  writeFileSync(join(dir, "script.json"), JSON.stringify(script));
  writeFileSync(join(dir, "fake-codex.json"), JSON.stringify({ script: "script.json", observed, version: PIN, root }));
  if (o.signedIn !== false) writeFileSync(join(home, "auth.json"), JSON.stringify({ account: o.account ?? { email: "eval@example.invalid", planType: "plus" } }), { mode: 0o600 });
  const processes = (): Process[] => (existsSync(observed) ? (JSON.parse(readFileSync(observed, "utf8")) as Process[]) : []);
  const sessions = () => processes().filter((p) => p.clientInfo?.name === "finisher" && p.clientInfo.version === "session");
  return { bin, home, sessions, processes };
}

const threadModels = (f: Fake) => f.sessions().flatMap((p) => (p.received ?? []).filter((r) => r.method === "thread/start").map((r) => r.params?.model));

function rootOf(tasks: readonly EvalTask[]) {
  const r = makeRoot(tasks);
  roots.push(r.root);
  return r;
}

/** `pnpm eval <cmd> --cli codex:<MODEL> --codex-bin <fake>` on a checkout of `tasks`, the fake's home as the CLI's. */
async function evalCli(cmd: "plan" | "run", tasks: readonly EvalTask[], script: unknown, o: { signedIn?: boolean; account?: Record<string, unknown>; args?: string[]; cli?: string } = {}) {
  const { root, cache, tasksDir } = rootOf(tasks);
  const fake = installFake(root, script, o);
  const r = out();
  const args = [cmd, "--cli", o.cli ?? `codex:${MODEL}`, "--codex-bin", fake.bin, "--root", root, "--tasks", tasksDir, ...(cmd === "run" ? ["--run-id", "x", "--yes"] : []), ...(o.args ?? [])];
  const code = await withEnv({ CODEX_HOME: fake.home, FIN_MEDIA_FIXTURES: cache }, () => main(args, r.o));
  const dir = join(root, "archive", "evals");
  const runDir = (existsSync(dir) ? readdirSync(dir) : [])
    .filter((d) => /^\d{4}-\d{2}-\d{2}$/.test(d))
    .map((d) => join(dir, d, "x"))
    .find((d) => existsSync(d));
  const results: ResultEntry[] = runDir === undefined ? [] : readResults(join(runDir, "runs.jsonl"));
  const guard = runDir === undefined ? undefined : (JSON.parse(readFileSync(join(runDir, "guard.json"), "utf8")) as { stopped: Record<string, string>; runStopped?: string });
  const settings = runDir === undefined ? undefined : (JSON.parse(readFileSync(join(runDir, "server", "settings.json"), "utf8")) as { agents: Record<string, unknown> });
  return { code, ...r, root, fake, results, guard, settings, ledger: readLedger(dir).sessions.map((e) => e.key) };
}

let happy: ReturnType<typeof evalCli> | undefined;
/** One run of FORMAT on a ChatGPT sign-in, shared by the tests that read it. */
const happyRun = () => (happy ??= evalCli("run", [FORMAT], ORACLE));

// ---- tests -------------------------------------------------------------------------------------

describe("the codex variant", () => {
  it("codex_variant_runs: --cli codex:<model> runs FORMAT through Codex's own command on its ChatGPT sign-in, and passes", async () => {
    const r = await happyRun();
    expect(r.code, r.errs.join("\n")).toBe(0);
    expect(r.lines).toContainEqual(expect.stringMatching(/^eval plan: 1 tasks x 1 CLIs \(codex=codex:gpt-6\.1-sol\)$/));
    expect(r.lines).toContainEqual(expect.stringMatching(/^ {2}sign-in codex: authMethod chatgpt, planType plus, accountHash [0-9a-f]{8}: plan sign-in$/));
    expect(r.results.map((e) => [e.key, e.cli, e.variant, e.score.status, e.score.success])).toEqual([["codex:tiny-format:1", "codex", `codex:${MODEL}`, "ok", true]]);
    expect(r.results[0]!.record?.session.harness).toBe("codex");
    expect(r.results[0]!.record?.session.usage.costBasis).toBe("subscription");
    expect(r.results[0]!.score.process.planLimit).toBeUndefined();
    expect(r.guard?.stopped).toEqual({});
    expect(r.ledger).toEqual(["codex:tiny-format:1"]);
    expect(threadModels(r.fake)).toEqual([MODEL]);
    // Codex was turned on in the eval server's own settings, and nothing else.
    expect(r.settings?.agents.codex).toEqual({ enabled: true });
    expect(r.settings?.agents.claudeCode).toEqual({ enabled: false });
  }, 300_000);

  it("codex_variant_runs: --model names the model of a bare --cli codex, the one the session asks for", async () => {
    const plan = await evalCli("plan", [FORMAT], ORACLE, { cli: "codex", args: ["--model", "gpt-6-luna"] });
    expect(plan.code, plan.errs.join("\n")).toBe(0);
    expect(plan.lines[0]).toBe("eval plan: 1 tasks x 1 CLIs (codex=codex:gpt-6-luna)");
    expect(plan.fake.sessions()).toEqual([]);
    expect(codexHarness({ model: "gpt-6-luna" }).startFields(FORMAT)).toEqual({ harness: "codex", model: "gpt-6-luna" });
    const run = await evalCli("run", [FORMAT], ORACLE, { cli: "codex", args: ["--model", "gpt-6-luna"] });
    expect(run.code, run.errs.join("\n")).toBe(0);
    expect(run.results.map((e) => [e.variant, e.score.status, e.score.success])).toEqual([["codex:gpt-6-luna", "ok", true]]);
    expect(threadModels(run.fake)).toEqual(["gpt-6-luna"]);
  }, 300_000);

  it("api_key_sign_in_refused: a Codex signed in with an API key is refused before anything is counted", async () => {
    const plan = await evalCli("plan", [FORMAT], ORACLE, { account: { type: "apiKey" } });
    expect(plan.code).toBe(1);
    expect(plan.lines).toContainEqual(expect.stringMatching(/^ {2}sign-in codex: authMethod apiKey, accountHash [0-9a-f]{8}: refused, codex is signed in with apiKey, not a plan \(chatgpt\)$/));
    expect(plan.errs).toEqual(["eval: EVAL_NOT_SUBSCRIPTION: codex is signed in with apiKey, not a plan (chatgpt)"]);
    const run = await evalCli("run", [FORMAT], ORACLE, { account: { type: "apiKey" } });
    expect(run.code).toBe(1);
    expect(run.errs.join("\n")).toContain("EVAL_NOT_SUBSCRIPTION");
    expect(run.results).toEqual([]);
    expect(run.ledger).toEqual([]);
    expect(run.fake.processes().length).toBeGreaterThan(0); // detection ran …
    expect(run.fake.sessions()).toEqual([]); // … and no session
    // Signed out, or an account type the guard does not know, is refused the same way (fail closed).
    const out1 = await evalCli("plan", [FORMAT], ORACLE, { signedIn: false });
    expect(out1.errs).toEqual(["eval: EVAL_NOT_SUBSCRIPTION: codex is not signed in"]);
  }, 300_000);

  it("api_key_sign_in_refused: a sign-in that turned into an API key mid-run starts no further session", async () => {
    // The first session's Codex switches its home to an API key (`account/updated`): the run's
    // server reports `apiKey` right before the next start, so the guard stops the CLI uncounted.
    const r = await evalCli("run", [FORMAT, TWO], turn(command(`${q(FIN)} timeline add --name Vertical --resolution 1080x1920`, "c1"), { accountChange: { type: "apiKey" } }, usage, { say: "done" }));
    expect(r.code, r.errs.join("\n")).toBe(0);
    expect(r.results.map((e) => [e.key, e.score.status])).toEqual([["codex:tiny-format:1", "ok"]]);
    expect(r.guard?.stopped.codex, r.errs.join("\n")).toMatch(/^notSubscription \(codex is signed in with apiKey, not a plan/);
    expect(r.ledger).toEqual(["codex:tiny-format:1"]);
    expect(r.fake.sessions()).toHaveLength(1);
  }, 300_000);

  it("account_change_is_infra: another ChatGPT account mid-run is PROVIDER_ACCOUNT_CHANGED: infra, the CLI stops, and the runner never confirms it", async () => {
    // The first session's Codex is signed in again as another person (still a plan): the server
    // refuses the next start until a person confirms the account, which the runner never does.
    const r = await evalCli("run", [FORMAT, TWO], turn(command(`${q(FIN)} timeline add --name Vertical --resolution 1080x1920`, "c1"), { accountChange: { email: "other@example.invalid", planType: "pro" } }, usage, { say: "done" }));
    expect(r.code, r.errs.join("\n")).toBe(0);
    expect(r.results.map((e) => [e.key, e.score.status, e.score.process.stopReason ?? null]), r.errs.join("\n")).toEqual([
      ["codex:tiny-format:1", "ok", expect.anything()],
      ["codex:tiny-format-two:1", "infra", "PROVIDER_ACCOUNT_CHANGED"],
    ]);
    expect(r.guard?.stopped).toEqual({ codex: "accountChanged" });
    expect(r.errs).toContain("eval: codex stopped: accountChanged");
    // No retry, and no session on the new account.
    expect(r.ledger).toEqual(["codex:tiny-format:1", "codex:tiny-format-two:1"]);
    expect(r.fake.sessions()).toHaveLength(1);
  }, 300_000);

  it("plan_limit_stops_cli: a turn Codex fails with usageLimitExceeded is a plan limit: infra, and the CLI stops", async () => {
    const r = await evalCli("run", [FORMAT, TWO], turn({ fail: { codexErrorInfo: "usageLimitExceeded", message: "You've hit your usage limit." } }));
    expect(r.code, r.errs.join("\n")).toBe(0);
    expect(r.results.map((e) => [e.key, e.score.status, e.score.process.stopReason, e.score.process.planLimit])).toEqual([["codex:tiny-format:1", "infra", "PROVIDER_RATE_LIMITED", true]]);
    expect(r.guard?.stopped).toEqual({ codex: "planLimit" });
    expect(r.ledger).toEqual(["codex:tiny-format:1"]); // no retry, no second task
  }, 300_000);

  it("token_budget_is_the_session_limit: a Codex session over its token budget stops on the budget and is scored as it stands", async () => {
    // The runtime asks its budget gate once per Codex turn, so tokens, not model calls, bound a
    // session; the budget card is denied (Decision 14) and the result is the task's, not infra.
    const TIGHT: EvalTask = { ...FORMAT, id: "tiny-tight", budget: { tokens: 1000 } };
    const r = await evalCli("run", [TIGHT], turn({ usage: { last: { inputTokens: 4000, outputTokens: 500 } } }, { say: "more" }));
    expect(r.code, r.errs.join("\n")).toBe(0);
    expect(r.results.map((e) => [e.key, e.score.status, e.score.success])).toEqual([["codex:tiny-tight:1", "ok", false]]);
    expect(r.results[0]!.score.process.stopReason).toBe("BUDGET_EXCEEDED");
    expect(r.guard?.stopped).toEqual({});
  }, 300_000);

  it("refuses a --codex-bin that is not a fake-codex install, and a bad model name", async () => {
    const { root } = rootOf([FORMAT]);
    const r = out();
    expect(await main(["plan", "--cli", `codex:${MODEL}`, "--codex-bin", join(root, "no-such", "codex"), "--root", root], r.o)).toBe(2);
    expect(r.errs.join("\n")).toContain("--codex-bin must be a fake-codex install");
    expect(() => codexHarness({ model: "bad model" })).toThrow(/is not a model name/);
  });

  it("default_model (#834): a bare --cli codex runs on model/list's isDefault, the first session on fresh server data included", async () => {
    const r = await evalCli("run", [FORMAT], ORACLE, { cli: "codex" });
    expect(r.code, r.errs.join("\n")).toBe(0);
    expect(r.lines).toContainEqual("eval plan: 1 tasks x 1 CLIs (codex=codex:default)");
    expect(r.results.map((e) => [e.key, e.variant, e.score.status, e.score.success])).toEqual([["codex:tiny-format:1", "codex:default", "ok", true]]);
    // The start named no model; the server planned the fake's `isDefault` and the thread asked for it.
    expect(threadModels(r.fake)).toEqual([MODEL]);
    for (const o of [{}, { model: undefined }, { model: "default" }]) expect(codexHarness(o).startFields(FORMAT)).toEqual({ harness: "codex" });
    expect(codexHarness().variant).toBe("codex:default");
  }, 300_000);
});

describe("the eval server's Codex switch (#403)", () => {
  it("bundled_codex_needs_explicit_run: Codex runs only with a run's permit, or as a fake-codex", async () => {
    const { root, cache, tasksDir } = rootOf([FORMAT]);
    const fake = installFake(root, ORACLE);
    const settings = evalSettings({ finPath: FIN, agents: { claudeCode: { enabled: false }, codex: { enabled: true } } });
    const refused = (f: () => unknown) => {
      try {
        f();
      } catch (e) {
        expect(e).toBeInstanceOf(ServerError);
        return (e as ServerError).code;
      }
      return "allowed";
    };
    expect(refused(() => checkCliSwitches(settings))).toBe("EVAL_CLI_SWITCH");
    expect(refused(() => checkCliSwitches(settings, ["codex"]))).toBe("allowed");
    expect(refused(() => checkCliSwitches(settings, ["claudeCode"]))).toBe("EVAL_CLI_SWITCH");
    expect(refused(() => checkCliSwitches(settings, [], { FIN_CODEX_BIN: fake.bin, FIN_NODE_BINARY_DIR: TEST_HOOKS_BUILD }))).toBe("allowed");
    expect(refused(() => checkCliSwitches(settings, [], { FIN_CODEX_BIN: join(root, "codex-home", "auth.json"), FIN_NODE_BINARY_DIR: TEST_HOOKS_BUILD }))).toBe("EVAL_CLI_SWITCH");
    // Any build but the test-hooks one ignores FIN_CODEX_BIN and runs the bundled Codex: a real CLI.
    expect(refused(() => checkCliSwitches(settings, [], { FIN_CODEX_BIN: fake.bin }))).toBe("EVAL_CLI_SWITCH");
    expect(refused(() => checkCliSwitches(settings, [], { FIN_CODEX_BIN: fake.bin, FIN_NODE_BINARY_DIR: join(REPO, "packages", "fin-node") }))).toBe("EVAL_CLI_SWITCH");
    // A server, or a run's driver, without the permit and without a fake refuses before any process starts.
    const dataDir = join(runDirOf(root, "2026-11-27", "sw"), "server");
    await expect(startServer({ dataDir, settings: { finPath: FIN, agents: codexHarness({ model: MODEL }).agents!() }, env: {} })).rejects.toMatchObject({ code: "EVAL_CLI_SWITCH" });
    expect(existsSync(join(dataDir, "finisherd.json"))).toBe(false);
    const runDir = runDirOf(root, "2026-11-27", "dr");
    await expect(drive({ root, runId: "dr", runDir, tasks: loaded(tasksDir, [FORMAT]), harnesses: [codexHarness({ model: MODEL })], fin: FIN, finEval: FIN_EVAL, env: { FIN_MEDIA_FIXTURES: cache } })).rejects.toMatchObject({ code: "EVAL_CLI_SWITCH" });
    expect(existsSync(join(runDir, "server", "finisherd.json"))).toBe(false);
    // A FIN_CODEX_BIN the runner's shell exports is no permit: the server never gets it.
    await withEnv({ FIN_CODEX_BIN: fake.bin }, () => expect(startServer({ dataDir: join(runDirOf(root, "2026-11-27", "ex"), "server"), settings: { finPath: FIN, agents: codexHarness({ model: MODEL }).agents!() }, env: {} })).rejects.toMatchObject({ code: "EVAL_CLI_SWITCH" }));
    expect(fake.processes()).toEqual([]);
  }, 120_000);

  it("the driver with the guard and a fake: a fresh sign-in read before each start", async () => {
    const { root, cache, tasksDir } = rootOf([FORMAT]);
    const fake = installFake(root, ORACLE);
    const runDir = runDirOf(root, "2026-11-27", "g");
    mkdirSync(runDir, { recursive: true });
    const guard = new SubscriptionGuard({ ledgerDir: join(root, "archive", "evals"), runId: "g", runDir, caps: capsOf({}) }).open();
    try {
      const r = await withEnv({ CODEX_HOME: fake.home }, () => drive({ root, runId: "g", runDir, tasks: loaded(tasksDir, [FORMAT]), harnesses: [codexHarness({ model: MODEL, fakeBin: fake.bin })], fin: FIN, finEval: FIN_EVAL, env: { FIN_MEDIA_FIXTURES: cache }, guard }));
      expect(r.results.map((e) => [e.key, e.score.status, e.score.success])).toEqual([["codex:tiny-format:1", "ok", true]]);
      expect(readLedger(join(root, "archive", "evals")).sessions.map((e) => e.key)).toEqual(["codex:tiny-format:1"]);
    } finally {
      guard.close();
    }
  }, 300_000);
});
