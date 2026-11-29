// The Claude Code runner (plan 7H Task 9) on a real `finisherd` with `fake-claude` as the CLI
// (`agents.claudeCode.path` at a fake install, its `fake-claude.json` beside it), on a temporary
// home of its own (`CLAUDE_CONFIG_DIR`, never the user's). No test leaves loopback; no test uses
// a subscription; no test reaches a real `claude` (a real-binary start is refused before any
// process, and the "real" binary of `real_cli_needs_explicit_run` is a fake without its sidecar).
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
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
import { checkCliSwitches, type EvalServer, evalSettings, runDirOf, ServerError, shownPath, startServer, stopServer } from "../server.ts";
import { claudeCodeHarness } from "./claude-code.ts";

const FAKE_CLAUDE = findBinary("fake-claude", REPO);
const VERSION = "2.1.321";
const TWO: EvalTask = { ...FORMAT, id: "tiny-format-two" };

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

// The sessions' login PATH, as the plan's fin check reads it (`fin-reach.ts`): none by default, so
// no test here depends on (or spawns) the developer's own login shell.
const login = { path: undefined as string | undefined };
let restoreLogin: (() => void) | undefined;
beforeAll(() => {
  restoreLogin = setLoginPathRead(async () => login.path);
});

const roots: string[] = [];
afterAll(async () => {
  restoreLogin?.();
  // Only a server a test here started, by the pid it started, while its own child handle says it
  // still runs: also one hung past proving its console key, and never a reused pid.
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
/** A `Bash` call the fake's auto-mode classifier allows, run as the CLI runs it. */
const bash = (command: string, id: string) => ({ ask: { tool: "Bash", bash: true, input: { command, description: "edit" }, classifier: "allow", toolUseId: id } });
const result = { cumulativeUsage: { inputTokens: 10, outputTokens: 5 } };
const rateLimit = (status: string) => ({ type: "rate_limit_event", rate_limit_info: { status, resetsAt: 1795093200, rateLimitType: "five_hour", utilization: status.startsWith("allowed") ? 0.5 : 1 } });

/** FORMAT's oracle through the CLI's `Bash`, after a rate-limit line that still allows (no limit). */
const ORACLE = { steps: [{ expect: "user", emit: [rateLimit("allowed_warning")] }, bash(`${q(FIN)} timeline add --name Vertical --resolution 1080x1920`, "toolu_o1"), result] };

interface Fake {
  readonly binary: string;
  readonly home: string;
  /** Every CLI process so far: its argv. */
  invocations(): string[][];
}

/**
 * Installs `fake-claude` as Claude Code's native build lays itself out (`<dir>/claude/versions/
 * <version>`, its sidecar and script beside it) and signs it in on a home of its own (what the
 * user's own `claude auth login` leaves: `.credentials.json` and the profile in `.claude.json`).
 * `sidecar: false` leaves the sidecar out: to the eval server that binary is a real CLI.
 */
function installFake(root: string, script: unknown, o: { signedIn?: boolean; sidecar?: boolean } = {}): Fake {
  const dir = join(root, o.sidecar === false ? "real-cli" : "cli", "claude", "versions");
  mkdirSync(dir, { recursive: true });
  // Windows detection runs only a native `.exe` (`detect.ts` `checkNative`).
  const binary = join(dir, process.platform === "win32" ? `${VERSION}.exe` : VERSION);
  copyFileSync(FAKE_CLAUDE, binary);
  const home = join(root, "claude-home");
  mkdirSync(home, { recursive: true, mode: 0o700 });
  const log = join(home, "invocations.jsonl");
  writeFileSync(join(dir, "script.json"), JSON.stringify(script));
  if (o.sidecar !== false) writeFileSync(join(dir, "fake-claude.json"), JSON.stringify({ script: "script.json", version: VERSION, invocations: [log] }));
  if (o.signedIn !== false) {
    writeFileSync(join(home, ".credentials.json"), JSON.stringify({ claudeAiOauth: { accessToken: "test-only" } }), { mode: 0o600 });
    writeFileSync(join(home, ".claude.json"), JSON.stringify({ oauthAccount: { emailAddress: "eval@example.invalid", organizationUuid: "org-eval" } }), { mode: 0o600 });
  }
  const invocations = () =>
    existsSync(log)
      ? readFileSync(log, "utf8")
          .split("\n")
          .filter(Boolean)
          .map((l) => (JSON.parse(l) as { argv: string[] }).argv)
      : [];
  return { binary, home, invocations };
}

/** A CLI process that ran a model (a session or the capability probe; not detection's `--version` or `auth status`). */
const sessionProcess = (argv: readonly string[]) => argv.includes("--model");

function rootOf(tasks: readonly EvalTask[]) {
  const r = makeRoot(tasks);
  roots.push(r.root);
  return r;
}

/** `pnpm eval <cmd> --cli claude --claude-path <fake>` on a checkout of `tasks`, the fake's home as the CLI's. */
async function evalCli(cmd: "plan" | "run", tasks: readonly EvalTask[], script: unknown, o: { signedIn?: boolean; sidecar?: boolean; args?: string[]; at?: ReturnType<typeof rootOf> } = {}) {
  const at = o.at ?? rootOf(tasks);
  const { root, cache, tasksDir } = at;
  const fake = installFake(root, script, o);
  const r = out();
  const args = [cmd, "--cli", "claude", "--claude-path", fake.binary, "--root", root, "--tasks", tasksDir, ...(cmd === "run" ? ["--run-id", "c", "--yes"] : []), ...(o.args ?? [])];
  const code = await withEnv({ CLAUDE_CONFIG_DIR: fake.home, FIN_MEDIA_FIXTURES: cache }, () => main(args, r.o));
  const dir = join(root, "archive", "evals");
  const runDir = (existsSync(dir) ? readdirSync(dir) : [])
    .filter((d) => /^\d{4}-\d{2}-\d{2}$/.test(d))
    .map((d) => join(dir, d, "c"))
    .find((d) => existsSync(d));
  const results: ResultEntry[] = runDir === undefined ? [] : readResults(join(runDir, "runs.jsonl"));
  const guard = runDir === undefined ? undefined : (JSON.parse(readFileSync(join(runDir, "guard.json"), "utf8")) as { stopped: Record<string, string>; runStopped?: string });
  return { code, ...r, root, at, runDir, fake, results, guard, ledger: readLedger(dir).sessions.map((e) => e.key) };
}

let happy: ReturnType<typeof evalCli> | undefined;
/** One run of FORMAT on a plan sign-in, shared by the tests that read it. */
const happyRun = () => (happy ??= evalCli("run", [FORMAT], ORACLE));

// ---- tests -------------------------------------------------------------------------------------

describe("the claude variant", () => {
  it("claude_variant_runs: --cli claude runs FORMAT through the CLI's Bash on its plan sign-in, model default, and passes", async () => {
    const r = await happyRun();
    expect(r.code, r.errs.join("\n")).toBe(0);
    expect(r.lines).toContainEqual(expect.stringMatching(/^eval plan: 1 tasks x 1 CLIs \(claude=claudeCode:default\)$/));
    expect(r.lines).toContainEqual(expect.stringMatching(/^ {2}sign-in claude: authMethod claude\.ai, accountHash [0-9a-f]{8}: plan sign-in$/));
    expect(r.results.map((e) => [e.key, e.cli, e.variant, e.score.status, e.score.success])).toEqual([["claude:tiny-format:1", "claude", "claudeCode:default", "ok", true]]);
    expect(r.results[0]!.record?.session.harness).toBe("claudeCode");
    // The edit was a `fin` call of the CLI's own `Bash`; the allowed rate-limit line is no limit.
    expect(r.results[0]!.score.process.planLimit).toBeUndefined();
    expect(r.results[0]!.record?.nodes.filter((n) => n.kind === "notice")).toEqual([]);
    expect(r.guard?.stopped).toEqual({});
    expect(r.ledger).toEqual(["claude:tiny-format:1"]);
    // The CLI ran on the default model (the session, and 7D's capability probe with its flags);
    // the rest is detection (`--version`, `auth status`).
    const models = r.fake.invocations().filter(sessionProcess).map((argv) => argv[argv.indexOf("--model") + 1]);
    expect(models.length).toBeGreaterThan(0);
    expect(new Set(models)).toEqual(new Set(["default"]));
    // Claude Code was turned on in the eval server's own settings, at the fake, and nothing else.
    const settings = JSON.parse(readFileSync(join(r.root, "archive", "evals", readdirSync(join(r.root, "archive", "evals")).find((d) => /^\d{4}/.test(d))!, "c", "server", "settings.json"), "utf8")) as { agents: Record<string, unknown> };
    expect(settings.agents.claudeCode).toEqual({ enabled: true, path: r.fake.binary });
    expect(settings.agents.codex).toEqual({ enabled: false });
  }, 300_000);

  it("claude_variant_runs: --model names the model (the variant, and what run.json keeps)", async () => {
    const r = await evalCli("plan", [FORMAT], ORACLE, { args: ["--model", "sonnet"] });
    expect(r.code, r.errs.join("\n")).toBe(0);
    expect(r.lines[0]).toBe("eval plan: 1 tasks x 1 CLIs (claude=claudeCode:sonnet)");
    expect(r.fake.invocations().filter(sessionProcess)).toEqual([]);
    expect(claudeCodeHarness({ model: "opus" }).startFields(FORMAT)).toEqual({ harness: "claudeCode", model: "opus" });
  }, 120_000);

  it("plans a model the eval tag takes but the old stored pattern refused (#621)", async () => {
    const r = await evalCli("plan", [FORMAT], ORACLE, { args: ["--model", "sonnet[1m]"] });
    expect(r.code, r.errs.join("\n")).toBe(0);
    expect(r.lines[0]).toBe("eval plan: 1 tasks x 1 CLIs (claude=claudeCode:sonnet[1m])");
  }, 120_000);

  it("cost_basis_subscription_recorded: a plan sign-in's session records costBasis subscription, and the run goes on", async () => {
    const r = await happyRun();
    expect(r.code, r.errs.join("\n")).toBe(0);
    expect(r.results[0]!.record?.session.usage.costBasis).toBe("subscription");
    expect(r.results[0]!.score.process.costBasis).toBe("subscription");
    expect(r.guard?.runStopped).toBeUndefined();
  }, 300_000);

  it("paid_sign_in_after_preflight_never_starts: a sign-in that turned into an API key after preflight starts no session", async () => {
    // No preflight here (the driver alone, as after a sign-in changed mid-run): the run's own
    // server reports `console` right before the start, so the guard stops the CLI before anything
    // is counted or started; no session runs on the API.
    const { root, cache, tasksDir } = rootOf([FORMAT, TWO]);
    const fake = installFake(root, { ...ORACLE, auth: { authMethod: "console" } });
    const runDir = runDirOf(root, "2026-11-21", "k");
    mkdirSync(runDir, { recursive: true });
    const guard = new SubscriptionGuard({ ledgerDir: join(root, "archive", "evals"), runId: "k", runDir, caps: capsOf({}) }).open();
    try {
      const r = await withEnv({ CLAUDE_CONFIG_DIR: fake.home }, () =>
        drive({ root, runId: "k", runDir, tasks: loaded(tasksDir, [FORMAT, TWO]), harnesses: [claudeCodeHarness({ path: fake.binary })], fin: FIN, finEval: FIN_EVAL, env: { FIN_MEDIA_FIXTURES: cache }, guard }),
      );
      expect(r.results).toEqual([]);
      expect(guard.stopped.get("claude")).toMatch(/^notSubscription \(claudeCode is signed in with console, not a plan/);
      expect(guard.runStopped).toBeUndefined();
      expect(readLedger(join(root, "archive", "evals")).sessions).toEqual([]);
      expect(fake.invocations().length).toBeGreaterThan(0); // detection ran …
      expect(fake.invocations().filter(sessionProcess)).toEqual([]); // … and no session (nor its probe)
    } finally {
      guard.close();
    }
  }, 300_000);

  it("api_key_sign_in_refused: a CLI signed in with console (an API key) is refused before anything is counted", async () => {
    const plan = await evalCli("plan", [FORMAT], { ...ORACLE, auth: { authMethod: "console" } });
    expect(plan.code).toBe(1);
    expect(plan.lines).toContainEqual(expect.stringMatching(/^ {2}sign-in claude: authMethod console, accountHash [0-9a-f]{8}: refused, claudeCode is signed in with console, not a plan \(claude\.ai\)$/));
    expect(plan.errs).toEqual(["eval: EVAL_NOT_SUBSCRIPTION: claudeCode is signed in with console, not a plan (claude.ai)"]);
    const run = await evalCli("run", [FORMAT], { ...ORACLE, auth: { authMethod: "console" } });
    expect(run.code).toBe(1);
    expect(run.errs.join("\n")).toContain("EVAL_NOT_SUBSCRIPTION");
    expect(run.results).toEqual([]);
    expect(run.ledger).toEqual([]);
    expect(run.fake.invocations().length).toBeGreaterThan(0); // detection ran …
    expect(run.fake.invocations().filter(sessionProcess)).toEqual([]); // … and no session
  }, 240_000);

  it("signed_out_is_infra_and_stops: signed out at preflight is refused; signed out mid-run is infra and stops the CLI", async () => {
    const plan = await evalCli("plan", [FORMAT], ORACLE, { signedIn: false });
    expect(plan.code).toBe(1);
    expect(plan.errs).toEqual(["eval: EVAL_NOT_SUBSCRIPTION: claudeCode is not signed in"]);
    // Signed in at preflight, but the sign-in is gone when the session's turn runs ("Not logged in").
    const r = await evalCli("run", [FORMAT, TWO], { steps: [{ expect: "user", notLoggedIn: true }] });
    expect(r.code, r.errs.join("\n")).toBe(0);
    expect(r.results.map((e) => [e.key, e.score.status])).toEqual([["claude:tiny-format:1", "infra"]]);
    expect(r.results[0]!.record?.nodes.some((n) => n.kind === "error" && n.code === "PROVIDER_AUTH")).toBe(true);
    expect(r.guard?.stopped).toEqual({ claude: "firstSessionInfra" });
    expect(r.errs).toContain("eval: claude stopped: firstSessionInfra");
    expect(r.ledger).toEqual(["claude:tiny-format:1"]); // no retry, no second task
  }, 300_000);

  it("plan_limit_stops_cli: the CLI's refusing rate_limit_event is a plan limit: infra, and the CLI stops", async () => {
    const r = await evalCli("run", [FORMAT, TWO], { steps: [{ expect: "user", emit: [rateLimit("rejected")] }, result] });
    expect(r.code, r.errs.join("\n")).toBe(0);
    expect(r.results.map((e) => [e.key, e.score.status, e.score.process.planLimit])).toEqual([["claude:tiny-format:1", "infra", true]]);
    expect(r.results[0]!.record?.nodes.filter((n) => n.kind === "notice")).toEqual([expect.objectContaining({ kind: "notice", code: "rateLimit" })]);
    expect(r.guard?.stopped).toEqual({ claude: "planLimit" });
    expect(r.ledger).toEqual(["claude:tiny-format:1"]);
  }, 300_000);

  it("plan_limit_stops_cli: a turn the API fails with 429 (api_error_status) is a plan limit: infra, and the CLI stops", async () => {
    const r = await evalCli("run", [FORMAT, TWO], { steps: [{ expect: "user", apiErrorStatus: 429 }] });
    expect(r.code, r.errs.join("\n")).toBe(0);
    expect(r.results.map((e) => [e.key, e.score.status, e.score.process.stopReason, e.score.process.planLimit])).toEqual([["claude:tiny-format:1", "infra", "PROVIDER_RATE_LIMITED", true]]);
    expect(r.guard?.stopped).toEqual({ claude: "planLimit" });
    expect(r.ledger).toEqual(["claude:tiny-format:1"]); // no retry, no second task
  }, 300_000);

  it("generate_needs_test_build: --cli claude goes through the test-hooks build preflight, and no CLI runs when it refuses", async () => {
    const GEN: EvalTask = { ...FORMAT, id: "tiny-generate", setup: [["--generate", "png", "media/x.png"], ...FORMAT.setup] };
    const missing = join(REPO, "archive", "no-such-test-build");
    const r = await withEnv({ FIN_NODE_BINARY_DIR: missing }, () => evalCli("plan", [GEN], ORACLE));
    expect(r.code).toBe(1);
    expect(r.errs.join("\n")).toContain("EVAL_NO_TEST_BUILD: tiny-generate generate media in setup");
    expect(r.lines).toContain("  sign-in claude: not checked (the test-hooks build is missing)");
    expect(r.fake.invocations()).toEqual([]);
  }, 120_000);
});

describe("fin and the CLI's home in the plan and run.json (#831)", () => {
  const hashOf = (lines: readonly string[]) => lines.map((l) => /^ {2}sign-in claude: .*accountHash ([0-9a-f]{8})/.exec(l)?.[1]).find((h) => h !== undefined);

  it("fin_line_planned: the plan says the sessions' PATH finds the configured fin", async () => {
    const r = await happyRun();
    expect(r.code, r.errs.join("\n")).toBe(0);
    expect(r.lines).toContain(`  fin: on the sessions' PATH (${FIN})`);
  }, 300_000);

  it.skipIf(process.platform === "win32")("fin_shadowed_refused: a fin earlier on the login PATH refuses the plan and the run, and no session starts", async () => {
    const other = join(rootOf([FORMAT]).root, "other-bin");
    mkdirSync(other, { recursive: true });
    writeFileSync(join(other, "fin"), "#!/bin/sh\n", { mode: 0o755 });
    login.path = other;
    try {
      const plan = await evalCli("plan", [FORMAT], ORACLE);
      expect(plan.code).toBe(1);
      expect(plan.lines).toContain(`  fin: not on the sessions' PATH (${FIN})`);
      expect(plan.errs.join("\n")).toContain(`EVAL_NO_FIN: a session's PATH (the login PATH, then the server's) finds ${join(other, "fin")} first`);
      const run = await evalCli("run", [FORMAT], ORACLE);
      expect(run.code).toBe(1);
      expect(run.errs.join("\n")).toContain("EVAL_NO_FIN");
      expect(run.results).toEqual([]);
      expect(run.fake.invocations().filter(sessionProcess)).toEqual([]);
    } finally {
      login.path = undefined;
    }
  }, 240_000);

  it("homes_recorded: run.json records the CLI's home and account, and the account hash is the same in a later plan", async () => {
    const r = await happyRun();
    expect(r.code, r.errs.join("\n")).toBe(0);
    const hash = hashOf(r.lines);
    expect(hash).toMatch(/^[0-9a-f]{8}$/);
    const plan = JSON.parse(readFileSync(join(r.runDir!, "run.json"), "utf8")) as { homes?: unknown };
    expect(plan.homes).toEqual([{ cli: "claude", harness: "claudeCode", home: shownPath(r.fake.home), authMethod: "claude.ai", accountHash: hash }]);
    // Another preflight server of the same ledger hashes the account alike: the hash names it.
    const again = await evalCli("plan", [FORMAT], ORACLE, { at: r.at });
    expect(again.code, again.errs.join("\n")).toBe(0);
    expect(hashOf(again.lines)).toBe(hash);
  }, 300_000);
});

describe("the eval server's CLI switches (#403)", () => {
  it("real_cli_needs_explicit_run: a non-fake Claude binary runs only when the run selected --cli claude", async () => {
    const { root, cache, tasksDir } = rootOf([FORMAT]);
    const real = installFake(root, ORACLE, { sidecar: false }); // a binary with no fake-claude.json beside it
    const fake = installFake(join(root, "f"), ORACLE);
    const settings = (claudeCode: Record<string, unknown>, codex = false) => evalSettings({ finPath: FIN, agents: { claudeCode, codex: { enabled: codex } } });
    const refused = (f: () => unknown) => {
      try {
        f();
      } catch (e) {
        expect(e).toBeInstanceOf(ServerError);
        return (e as ServerError).code;
      }
      return "allowed";
    };
    // The rule: off is always fine; a fake-claude needs no permit; anything else needs the run's.
    expect(refused(() => checkCliSwitches(settings({ enabled: false })))).toBe("allowed");
    expect(refused(() => checkCliSwitches(settings({ enabled: true, path: fake.binary })))).toBe("allowed");
    expect(refused(() => checkCliSwitches(settings({ enabled: true, path: real.binary })))).toBe("EVAL_CLI_SWITCH");
    expect(refused(() => checkCliSwitches(settings({ enabled: true })))).toBe("EVAL_CLI_SWITCH"); // `claude` on PATH
    expect(refused(() => checkCliSwitches(settings({ enabled: false }, true)))).toBe("EVAL_CLI_SWITCH"); // the bundled Codex
    expect(refused(() => checkCliSwitches(settings({ enabled: true, path: real.binary }), ["claudeCode"]))).toBe("allowed");
    expect(refused(() => checkCliSwitches(settings({ enabled: true }), ["codex"]))).toBe("EVAL_CLI_SWITCH"); // the permit names the CLI
    expect(refused(() => checkCliSwitches({ agents: { claudeCode: {}, codex: { enabled: false } } }))).toBe("EVAL_CLI_SWITCH"); // explicit only

    // A server, or a run's driver, without the permit refuses before any process starts.
    const dataDir = join(runDirOf(root, "2026-11-21", "sw"), "server");
    await expect(startServer({ dataDir, settings: { finPath: FIN, agents: claudeCodeHarness({ path: real.binary }).agents!() }, env: {} })).rejects.toMatchObject({ code: "EVAL_CLI_SWITCH" });
    expect(existsSync(join(dataDir, "finisherd.json"))).toBe(false);
    const runDir = runDirOf(root, "2026-11-21", "dr");
    await expect(
      withEnv({ CLAUDE_CONFIG_DIR: real.home }, () => drive({ root, runId: "dr", runDir, tasks: loaded(tasksDir, [FORMAT]), harnesses: [claudeCodeHarness({ path: real.binary })], fin: FIN, finEval: FIN_EVAL, env: { FIN_MEDIA_FIXTURES: cache } })),
    ).rejects.toMatchObject({ code: "EVAL_CLI_SWITCH" });
    expect(real.invocations()).toEqual([]);
    expect(existsSync(join(runDir, "server", "finisherd.json"))).toBe(false);

    // `pnpm eval plan --cli claude` names it: detection runs that binary (`--version`, `auth status`).
    const r = out();
    const code = await withEnv({ CLAUDE_CONFIG_DIR: real.home, FIN_MEDIA_FIXTURES: cache }, () =>
      main(["plan", "--cli", "claude", "--claude-path", real.binary, "--root", root, "--tasks", tasksDir], r.o),
    );
    expect(code, r.errs.join("\n")).toBe(0);
    expect(r.lines).toContainEqual(expect.stringMatching(/^ {2}sign-in claude: authMethod claude\.ai, accountHash [0-9a-f]{8}: plan sign-in$/));
  }, 240_000);
});
