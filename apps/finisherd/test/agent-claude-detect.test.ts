// Claude Code's detection, its `agent.providers` line and the sign-in commands (plan 7D Task 3,
// Decisions 9, 22, 23): the binary from `agents.claudeCode.path` or the absolute `PATH` entries,
// the native build only on Windows, `--version` against the floor, `auth status`'s JSON read
// for `loggedIn` and a one-word method only, `auth status` on the CLI's own home (plan 7D Task
// 19) with nothing opened in it by finisherd, and the plain CLI's sign-in commands printed, never
// run. Everything runs `fake-claude` (no real CLI).
import { spawnSync } from "node:child_process";
import { appendFileSync, renameSync, truncateSync, symlinkSync, chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { homedir, hostname, tmpdir, userInfo } from "node:os";
import { delimiter, join, sep } from "node:path";
import { pathToFileURL } from "node:url";
import { AgentProvidersSuccess, type FinError, type ProviderInfo } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Schema } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test, vi } from "vitest";
import { AgentAdmin } from "../src/agent/admin.ts";
import {
  CLAUDE_FLOOR,
  type ClaudeDetectDeps,
  DETECT_TIMEOUT_MS,
  claudeProviderInfo,
  compareVersions,
  detectClaude,
  invalidateClaudeDetection,
  parseAuthStatus,
  parseVersion,
  resolveClaudePath,
  signinCommands,
  signinLines,
  claudeDetectionKept,
} from "../src/agent/claude/detect.ts";
import { accountCheck, accountKey } from "../src/agent/cli/account.ts";
import { CLAUDE_SPEC, claudeFallbacks, claudeSearch, locateClaude } from "../src/agent/claude/locate.ts";
import { checkProbed, cliIdentity, trustProblem } from "../src/agent/cli/locate.ts";
import { registryPathOf } from "../src/sandbox/registry-path.ts";
import { loginPathResolver } from "../src/sandbox/login-path.ts";
import type { ClaudeCodeResidual } from "../src/agent/claude/residuals.ts";
import { findGitBash, gitBashMissing } from "../src/agent/claude/git-bash.ts";
import { providerLine } from "../src/agent/console.ts";
import type { SessionSandboxDeps } from "../src/agent/sandbox.ts";
import { expandHome, readAgentSettings } from "../src/agent/settings.ts";
import { runConsole } from "../src/console/main.ts";
import { consoleError } from "../src/console/client.ts";
import { parseArgs } from "../src/console/format.ts";
import { provider } from "../src/secrets/console.ts";
import type { SandboxStatus } from "../src/sandbox/status.ts";
import { gitBashEnv } from "./support/git-bash-stub.ts";
import { debugBin } from "./support/debug-bin.ts";

// Every path finisherd's own code hands `node:fs` (first two arguments), for the store spy.
const spy = vi.hoisted(() => {
  const touched: string[] = [];
  const wrap = <T extends object>(m: T): T => {
    const out: Record<string, unknown> = { ...(m as Record<string, unknown>) };
    for (const [k, v] of Object.entries(m)) {
      if (typeof v !== "function" || /^[A-Z]/.test(k)) continue;
      const f = v as (...a: unknown[]) => unknown;
      out[k] = Object.assign((...args: unknown[]) => {
        for (const a of args.slice(0, 2)) if (typeof a === "string" || a instanceof URL) touched.push(String(a));
        return f(...args);
      }, f);
    }
    return out as T;
  };
  return { touched, wrap };
});
vi.mock("node:fs", async (orig) => {
  const m = await orig<typeof import("node:fs")>();
  return { ...spy.wrap(m), default: spy.wrap(m) };
});
vi.mock("node:fs/promises", async (orig) => {
  const m = await orig<typeof import("node:fs/promises")>();
  return { ...spy.wrap(m), default: spy.wrap(m) };
});

const WIN = process.platform === "win32";
const FAKE = debugBin("fake-claude");
/** CI (`FIN_REQUIRE_SERVER=1`, as the other Rust-binary tests): a missing fake fails instead of skipping. */
const REQUIRE_FAKE = process.env.FIN_REQUIRE_SERVER === "1";
const NO_FAKE = !existsSync(FAKE) && !REQUIRE_FAKE;
const needFake = () => {
  if (!existsSync(FAKE)) throw new Error(`FIN_REQUIRE_SERVER=1 but ${FAKE} is missing: run \`cargo build -p fin-agent-fakes\``);
};

const saved = { hooks: process.env.FIN_TEST_HOOKS, ready: process.env.FIN_TEST_SANDBOX_READY };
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
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-claude-detect-")));
});
afterEach(() => {
  invalidateClaudeDetection();
  rmSync(tmp, { recursive: true, force: true });
});

const NOT_READY = (): SandboxStatus => ({ ...sandboxStatus(), agent: { kind: "disabled", reason: "profileNotReady" } });
/** The CLI's own home these tests' finisherd names (`CLAUDE_CONFIG_DIR`): signed in, no profile. */
const cliHome = () => join(tmp, "claude-home");
const parent = () =>
  WIN
    ? { Path: process.env.Path ?? process.env.PATH ?? "", SystemRoot: process.env.SystemRoot ?? "C:\\Windows", CLAUDE_CONFIG_DIR: cliHome() }
    : { PATH: process.env.PATH ?? "/usr/bin:/bin", HOME: "/home/u", LANG: "C.UTF-8", CLAUDE_CONFIG_DIR: cliHome() };

function sandboxDeps(): SessionSandboxDeps {
  const data = join(tmp, "data");
  mkdirSync(data, { recursive: true, mode: 0o700 });
  // Signed in (the sign-in the user's own `claude auth login` makes; `fake-claude` is signed out
  // without it), the home holding no profile unless a test writes one (`signInHome`).
  mkdirSync(cliHome(), { recursive: true, mode: 0o700 });
  writeFileSync(join(cliHome(), ".credentials.json"), "{}");
  mkdirSync(join(tmp, "hosts"), { recursive: true });
  return { serverData: data, projectDirOf: () => undefined, finPath: "/bin/sh", localEndpoint: join(data, "run", "fin.sock"), status: NOT_READY, killGraceMs: 2000, parent: parent(), hostRoot: join(tmp, "hosts") };
}

/** `fake-claude` installed as `<dir>/claude` with its sidecar: a version and an `auth status` override. */
function installFake(name: string, o: { version?: string; auth?: Record<string, unknown>; invocations?: string[] } = {}): string {
  const dir = join(tmp, name);
  mkdirSync(dir, { recursive: true });
  const bin = join(dir, WIN ? "claude.exe" : "claude");
  copyFileSync(FAKE, bin);
  chmodSync(bin, 0o755);
  writeFileSync(join(dir, "script.json"), JSON.stringify(o.auth === undefined ? {} : { auth: o.auth }));
  writeFileSync(
    join(dir, "fake-claude.json"),
    JSON.stringify({
      script: "script.json",
      ...(o.version === undefined ? {} : { version: o.version }),
      ...(o.invocations === undefined ? {} : { invocations: o.invocations }),
    }),
  );
  return dir;
}

/** A `claude` that records it was run (a file next to it) and prints nothing useful. */
function installMarker(name: string): { dir: string; marker: string } {
  const dir = join(tmp, name);
  mkdirSync(dir, { recursive: true });
  const marker = join(dir, "ran");
  writeFileSync(join(dir, "claude"), `#!/bin/sh\necho "$@" >> '${marker}'\n`, { mode: 0o755 });
  return { dir, marker };
}

// On Windows a stand-in Git Bash, which `pathEnv` alone would leave missing (#486).
// No login PATH and no fallback folders: a CLI installed on this machine never answers a test.
const deps = (pathEnv: string, over: Partial<ClaudeDetectDeps> = {}): ClaudeDetectDeps => ({ sandbox: sandboxDeps(), settings: () => ({ enabled: true }), pathEnv, env: { ...process.env, ...gitBashEnv() }, ...over });

async function failure(e: Effect.Effect<unknown, FinError>): Promise<FinError> {
  const exit = await Effect.runPromiseExit(e);
  if (!Exit.isFailure(exit)) throw new Error(`expected a failure, got ${JSON.stringify(exit)}`);
  const err = exit.cause.reasons.map((r) => (r._tag === "Fail" ? r.error : undefined)).find((x) => x !== undefined);
  if (err === undefined) throw new Error(`no failure in ${String(exit.cause)}`);
  return err;
}

const thrown = (f: () => unknown): FinError => {
  try {
    f();
  } catch (e) {
    return e as FinError;
  }
  throw new Error("expected a throw");
};

/** A residual injected for the tests (the shipped list is never edited by a test). */
const RESIDUAL: ClaudeCodeResidual = { id: "codexo-17-A1", class: "A", summary: "a probe still let through", spec: "§8.6.4" };

const hashOf = (d: ClaudeDetectDeps, label: string) => accountCheck({ signedIn: true, authMethod: "claude.ai", label }, accountKey(d.sandbox.serverData), null).hash;

describe("detection", () => {
  test("not_installed_is_unavailable", async () => {
    const empty = join(tmp, "empty");
    mkdirSync(empty);
    const e = await failure(detectClaude(deps(empty)));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "claudeCode", reason: "notOnPath" } });
    expect(e.fix).toMatch(/agents\.claudeCode\.path/);
    // A setting naming a missing file is the same answer; the line says not detected.
    const missing = await failure(detectClaude(deps(empty, { settings: () => ({ enabled: true, path: join(tmp, "nope", "claude") }) })));
    expect(missing).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "claudeCode", reason: "pathMissing" } });
    const info = await Effect.runPromise(claudeProviderInfo(deps(empty)));
    expect(info).toMatchObject({ harness: "claudeCode", detected: false, floor: CLAUDE_FLOOR, enabled: true, problem: { code: "PROVIDER_UNAVAILABLE" } });
  });

  test.skipIf(NO_FAKE)("version_parsed_and_floor_enforced", async () => {
    needFake();
    expect(parseVersion("2.1.321 (Claude Code)\n")).toBe("2.1.321");
    expect(compareVersions("2.1.1000", "2.1.321")).toBeGreaterThan(0);
    expect(compareVersions("2.1.314", "2.1.321")).toBeLessThan(0);
    expect(compareVersions(CLAUDE_FLOOR, "2.1.314")).toBeGreaterThanOrEqual(0);
    const ok = await Effect.runPromise(detectClaude(deps(installFake("ok"))));
    expect(ok).toMatchObject({ path: join(tmp, "ok", WIN ? "claude.exe" : "claude"), version: "2.1.321", floor: CLAUDE_FLOOR });
    const newer = await Effect.runPromise(detectClaude(deps(installFake("newer", { version: "2.2.0" }))));
    expect(newer.version).toBe("2.2.0");
    const old = installFake("old", { version: "2.1.300" });
    const e = await failure(detectClaude(deps(old)));
    expect(e).toMatchObject({ code: "PROVIDER_VERSION", details: { harness: "claudeCode", version: "2.1.300", floor: CLAUDE_FLOOR } });
    const info = await Effect.runPromise(claudeProviderInfo(deps(old)));
    expect(info).toMatchObject({ detected: true, version: "2.1.300", supported: false, floor: CLAUDE_FLOOR, problem: { code: "PROVIDER_VERSION" } });
  });

  test.skipIf(NO_FAKE)("garbled_version_is_protocol", async () => {
    needFake();
    for (const line of ["2.1.321", "Claude Code 2.1.321", "2.1.321 (Claude Code) extra", "v2.1.321 (Claude Code)", ""]) {
      expect(thrown(() => parseVersion(line)).code, line).toBe("PROVIDER_PROTOCOL");
    }
    const e = await failure(detectClaude(deps(installFake("garbled", { version: "two.one (beta)" }))));
    expect(e).toMatchObject({ code: "PROVIDER_PROTOCOL", details: { harness: "claudeCode", reason: "version" } });
    expect(await Effect.runPromise(claudeProviderInfo(deps(join(tmp, "garbled"))))).toMatchObject({ detected: true, problem: { code: "PROVIDER_PROTOCOL" } });
    if (WIN) return;
    // A CLI that does not answer within the timeout is killed and is the same refusal.
    const slow = join(tmp, "slow");
    mkdirSync(slow);
    writeFileSync(join(slow, "claude"), "#!/bin/sh\nexec sleep 30\n", { mode: 0o755 });
    // A first, untimed detection keeps the host's directory answers (the trust check's, kept
    // across checks), so the timed one is the search, the spawn and the kill: well under the
    // CLI's 30 s, however slowly a loaded macOS host answers `dsmemberutil`. A failed detection
    // keeps nothing of the CLI, so the second one spawns it again.
    expect(await failure(detectClaude(deps(slow, { timeoutMs: 300 })))).toMatchObject({ code: "PROVIDER_PROTOCOL", details: { reason: "timeout" } });
    const started = Date.now();
    const t = await failure(detectClaude(deps(slow, { timeoutMs: 300 })));
    expect(t).toMatchObject({ code: "PROVIDER_PROTOCOL", details: { reason: "timeout", step: "--version" } });
    expect(Date.now() - started).toBeLessThan(10_000);
  });

  test.skipIf(NO_FAKE)("detect_runs_on_the_cli_home", async () => {
    needFake();
    const dir = installFake("home");
    const d = deps(dir);
    // The user's own home holds the profile `auth status` names the account from (Decision 19):
    // only the CLI process reads it; finisherd resolves the root and opens nothing in it.
    writeFileSync(join(cliHome(), ".claude.json"), JSON.stringify({ oauthAccount: { emailAddress: "cli-home.7d19@example.invalid" } }));
    spy.touched.length = 0;
    const r = await Effect.runPromise(detectClaude(d));
    const seen = [...spy.touched];
    expect(r).toMatchObject({ signedIn: true, accountHash: hashOf(d, "cli-home.7d19@example.invalid") });
    expect(seen.length, "the fs spy records finisherd's calls").toBeGreaterThan(0);
    expect(seen.some((p) => p.includes(`${sep}agents${sep}host-`))).toBe(true);
    expect(seen.filter((p) => p.startsWith(cliHome() + sep))).toEqual([]);
    expect(seen.filter((p) => p.includes(`${sep}providers`))).toEqual([]);
    // The host sandbox's own environment has no home or store variable: the CLI process alone
    // gets `finisherd`'s `CLAUDE_CONFIG_DIR` at spawn (`SpawnOptions.cliHome`).
    const out = await Effect.runPromise(
      Effect.scoped(
        Effect.gen(function* () {
          const { openHostSandbox } = yield* Effect.promise(() => import("../src/agent/sandbox.ts"));
          const box = yield* openHostSandbox("detect", "claudeCode", d.sandbox);
          return { env: box.env, rule: box.cliHome };
        }),
      ),
    );
    expect(out.env.CLAUDE_CONFIG_DIR).toBeUndefined();
    expect(out.env.CLAUDE_SECURESTORAGE_CONFIG_DIR).toBeUndefined();
    expect(out.rule?.roots).toContain(cliHome());
    expect(readdirSync(join(d.sandbox.serverData, "agents")).filter((n) => n.startsWith("host-"))).toEqual([]);
    expect(existsSync(join(d.sandbox.serverData, "providers"))).toBe(false);
    // Signed out when the home holds no sign-in.
    rmSync(join(cliHome(), ".credentials.json"));
    invalidateClaudeDetection();
    expect((await Effect.runPromise(detectClaude(d))).signedIn).toBe(false);
  });

  test.skipIf(NO_FAKE)("signed_in_from_auth_status_json", async () => {
    needFake();
    // An answer naming the account (as under a sign-in home holding the profile, Decision 19).
    const signedIn = await Effect.runPromise(detectClaude(deps(installFake("in", { auth: { email: "in.7d2@example.invalid" } }))));
    expect(signedIn).toMatchObject({ signedIn: true, authMethod: "claude.ai" });
    expect(signedIn.problem).toBeUndefined();
    // Signed out: exit 1 with JSON is an answer, not a failure; no method is kept.
    const out = await Effect.runPromise(detectClaude(deps(installFake("out", { auth: { loggedIn: false } }))));
    expect(out).toMatchObject({ signedIn: false });
    expect(out.authMethod).toBeUndefined();
    // A method outside the allow-list (it could be anything) is "other", never its text.
    const odd = await Effect.runPromise(detectClaude(deps(installFake("odd", { auth: { authMethod: "someone@example.invalid" } }))));
    expect(odd).toMatchObject({ signedIn: true, authMethod: "other" });
    // The parser on its own: exit 0/1 with a boolean `loggedIn`, nothing else.
    expect(parseAuthStatus(0, JSON.stringify({ loggedIn: true, authMethod: "console", email: "x@y.z" }))).toEqual({ signedIn: true, authMethod: "console" });
    expect(parseAuthStatus(1, JSON.stringify({ loggedIn: false, authMethod: "none" }))).toEqual({ signedIn: false });
    for (const [code, body] of [[2, '{"loggedIn": false}'], [0, "Logged in"], [1, '{"loggedIn": "no"}'], [null, "{}"], [0, "[]"]] as const) {
      expect(thrown(() => parseAuthStatus(code, body)).code, body).toBe("PROVIDER_PROTOCOL");
    }
    // An unusable answer leaves the version standing, `signedIn` unknown with the problem.
    if (WIN) return;
    const broken = join(tmp, "broken");
    mkdirSync(broken);
    writeFileSync(join(broken, "claude"), '#!/bin/sh\nif [ "$1" = --version ]; then echo "2.1.321 (Claude Code)"; else echo "Logged in"; fi\n', { mode: 0o755 });
    const b = await Effect.runPromise(detectClaude(deps(broken)));
    expect(b).toMatchObject({ version: "2.1.321", signedIn: null, problem: { code: "PROVIDER_PROTOCOL" } });
  });

  test.skipIf(NO_FAKE || WIN)("detection_cached_and_single_flight", async () => {
    needFake();
    const dir = join(tmp, "counted");
    mkdirSync(dir);
    const log = join(dir, "runs");
    writeFileSync(
      join(dir, "claude"),
      `#!/bin/sh\necho "$1" >> '${log}'\nif [ "$1" = --version ]; then echo "2.1.321 (Claude Code)"; else sleep 0.3; echo '{"loggedIn":true,"authMethod":"console"}'; fi\n`,
      { mode: 0o755 },
    );
    const runs = () => (existsSync(log) ? readFileSync(log, "utf8").trim().split("\n") : []);
    let clock = 1_000_000;
    const d = deps(dir, { now: () => clock });
    // Concurrent callers share one run of each command.
    const all = await Promise.all([1, 2, 3, 4].map(() => Effect.runPromise(detectClaude(d))));
    expect(all.every((r) => r.signedIn === true && r.authMethod === "console")).toBe(true);
    expect(runs()).toEqual(["--version", "auth"]);
    // Within 30 s nothing runs again; after it only `auth status` does (the version is the same file).
    await Effect.runPromise(claudeProviderInfo(d));
    expect(runs()).toHaveLength(2);
    clock += 31_000;
    await Effect.runPromise(detectClaude(d));
    expect(runs()).toEqual(["--version", "auth", "auth"]);
    // Invalidation forgets both.
    invalidateClaudeDetection();
    await Effect.runPromise(detectClaude(d));
    expect(runs()).toEqual(["--version", "auth", "auth", "--version", "auth"]);
  });

  test.skipIf(NO_FAKE)("switching_home_within_the_ttl_reads_again (review of e1c555581): the sign-in answer is the home's", async () => {
    needFake();
    const log = join(tmp, "homes-runs.jsonl");
    const dir = installFake("homes", { invocations: [log] });
    const runs = () =>
      existsSync(log)
        ? readFileSync(log, "utf8")
            .trim()
            .split("\n")
            .map((l) => (JSON.parse(l) as { argv: string[] }).argv[0])
        : [];
    const [a, b] = [join(dir, "home-a"), join(dir, "home-b")];
    for (const [h, email] of [
      [a, "home-a@example.invalid"],
      [b, "home-b@example.invalid"],
    ] as const) {
      mkdirSync(h);
      writeFileSync(join(h, ".credentials.json"), "{}");
      writeFileSync(join(h, ".claude.json"), JSON.stringify({ oauthAccount: { emailAddress: email } }));
    }
    const at = (home: string) => deps(dir, { now: () => 1_000_000, sandbox: { ...sandboxDeps(), parent: { ...parent(), CLAUDE_CONFIG_DIR: home } } });
    invalidateClaudeDetection();
    const first = await Effect.runPromise(detectClaude(at(a)));
    const cached = await Effect.runPromise(detectClaude(at(a)));
    expect(runs()).toEqual(["--version", "auth"]);
    expect(cached.accountHash).toBe(first.accountHash);
    // Another home within AUTH_TTL_MS: asked again (the version is the same file's, kept).
    const second = await Effect.runPromise(detectClaude(at(b)));
    expect(runs()).toEqual(["--version", "auth", "auth"]);
    expect(second.accountHash).not.toBe(first.accountHash);
  });

  test.skipIf(NO_FAKE)("providers_line_names_a_home_folder_in_a_sessions_workspace (review 7D codexo-13)", async () => {
    // A CLI-home folder linked into any Finisher session's workspace is a server-wide problem on
    // `agent.providers`, with the fix naming it; an ordinary home has none.
    needFake();
    const dir = installFake("overlap", { auth: { email: "overlap.7d@example.invalid" } });
    invalidateClaudeDetection();
    const ok = await Effect.runPromise(claudeProviderInfo(deps(dir)));
    expect(ok.problem).toBeUndefined();
    const project = join(tmp, "proj");
    mkdirSync(join(project, "workspace", "S-ANY"), { recursive: true });
    writeFileSync(join(project, "finisher.project.json"), "{}");
    symlinkSync(join(project, "workspace", "S-ANY"), join(cliHome(), "unknown-folder"), WIN ? "junction" : "dir");
    invalidateClaudeDetection();
    const bad = await Effect.runPromise(claudeProviderInfo(deps(dir)));
    expect(bad.problem).toMatchObject({ code: "PROVIDER_UNAVAILABLE" });
    expect(bad.problem?.fix).toContain("unknown-folder");
  });

  test.skipIf(NO_FAKE || WIN)("cache_invalidated_by_binary_change", async () => {
    needFake();
    const dir = join(tmp, "swap");
    mkdirSync(dir);
    const script = (v: string) => `#!/bin/sh\nif [ "$1" = --version ]; then echo "${v} (Claude Code)"; else echo '{"loggedIn":true}'; fi\n`;
    writeFileSync(join(dir, "claude"), script("2.1.321"), { mode: 0o755 });
    const d = deps(dir);
    expect((await Effect.runPromise(detectClaude(d))).version).toBe("2.1.321");
    // The same path now holds another build (a different size): the cached version is not reused.
    writeFileSync(join(dir, "claude"), script("2.1.400"), { mode: 0o755 });
    expect((await Effect.runPromise(detectClaude(d))).version).toBe("2.1.400");
    // Same size, new mtime.
    writeFileSync(join(dir, "claude"), script("2.1.401"), { mode: 0o755 });
    utimesSync(join(dir, "claude"), new Date(0), new Date(1_000_000));
    expect((await Effect.runPromise(detectClaude(d))).version).toBe("2.1.401");
  });

  /** What the user's own `claude auth login` leaves in the CLI's home: the profile, or none. */
  const signInHome = (_d: ClaudeDetectDeps, profile: Record<string, unknown> | undefined) => {
    writeFileSync(join(cliHome(), ".claude.json"), JSON.stringify(profile === undefined ? { numStartups: 1 } : { oauthAccount: profile }));
    invalidateClaudeDetection();
  };

  test.skipIf(NO_FAKE || WIN)("account_label_from_cli_home: the e-mail, else the organization, of the CLI home's profile (Decision 19)", async () => {
    needFake();
    const d = deps(installFake("home"));
    // Verified on 2.1.321 (7D Task 0, 04-auth-status D): with the sign-in home as its config dir
    // `auth status` names the account; the e-mail is hashed, as an instance's `initialize.account.email` is.
    signInHome(d, { emailAddress: "home-a.7d2@example.invalid", organizationUuid: "org-a", organizationName: "Org A" });
    const a = await Effect.runPromise(claudeProviderInfo(d));
    expect(a).toMatchObject({ detected: true, signedIn: true, authMethod: "claude.ai", accountHash: hashOf(d, "home-a.7d2@example.invalid") });
    expect(a.problem).toBeUndefined();
    // No e-mail: the organization names it (another subject than any e-mail).
    signInHome(d, { organizationUuid: "org-b" });
    const b = await Effect.runPromise(detectClaude(d));
    expect(b.accountHash).toMatch(/^[0-9a-f]{8}$/);
    expect(b.accountHash).not.toBe(a.accountHash);
    expect(b.accountHash).not.toBe(hashOf(d, "org-b"));
    expect(b.problem).toBeUndefined();
  });

  test.skipIf(NO_FAKE || WIN)("signed_in_naming_no_account_is_provider_auth: a CLI home naming neither e-mail nor organization (Decision 19)", async () => {
    needFake();
    // Verified on 2.1.321 (7D Task 0, 04-auth-status B): a config dir without the profile answers
    // a claude.ai sign-in with `email`/`orgId`/`orgName` null. Under the sign-in home that is a
    // sign-in Finisher cannot tell apart from another: refused, never hashed.
    for (const profile of [undefined, { displayName: "x" }]) {
      const d = deps(installFake("nolabel"));
      signInHome(d, profile);
      const line = await Effect.runPromise(claudeProviderInfo(d));
      expect(line).toMatchObject({ detected: true, signedIn: true, authMethod: "claude.ai", problem: { code: "PROVIDER_AUTH" } });
      expect(line.problem?.fix).toContain("claude auth login");
      expect(line.accountHash).toBeUndefined();
    }
    // A home holding no sign-in (never signed in): the CLI is signed out (`loggedIn: false`, exit 1).
    const never = deps(installFake("fresh"));
    rmSync(cliHome(), { recursive: true, force: true });
    const fresh = await Effect.runPromise(detectClaude(never));
    expect(fresh.signedIn).toBe(false);
    expect(fresh.accountHash).toBeUndefined();
    expect((fresh.problem?.details as { reason?: unknown } | undefined)?.reason).not.toBe("noAccount");
  });

  test.skipIf(NO_FAKE || WIN)("unidentified_account_refused_on_every_os", async () => {
    // Decision 19 fails closed on every OS (plan 7D Task 19: Windows runs on the user's own home
    // too, so its sign-in names the account as anywhere): the same refusal whatever the platform
    // detection is told it runs on. The binary is named for Windows (the native build).
    needFake();
    for (const platform of ["linux", "darwin", "win32"] as const) {
      const dir = installFake(`os-${platform}`);
      const bin = join(dir, "claude.exe");
      copyFileSync(join(dir, "claude"), bin);
      chmodSync(bin, 0o755);
      // Windows' path as Windows spells it, resolved to this host's copy (`realpath`, `isFile`).
      const named = platform === "win32" ? "C:\\Claude\\claude.exe" : bin;
      // Its home fully qualified as Windows requires (#831: a POSIX `/x` is the current drive's
      // there, refused `relativeHome`): the UNC spelling `//<first>/<second>/…`, which this host
      // reads as the same folder, so the fake still finds the sign-in in it.
      const sandbox = platform === "win32" ? { ...sandboxDeps(), parent: { ...parent(), CLAUDE_CONFIG_DIR: `/${cliHome()}` } } : sandboxDeps();
      const d = deps("", { platform, sandbox, settings: () => ({ enabled: true, path: named }), isFile: () => true, realpath: () => bin });
      writeFileSync(join(cliHome(), ".claude.json"), JSON.stringify({ numStartups: 1 }));
      invalidateClaudeDetection();
      const line = await Effect.runPromise(claudeProviderInfo(d));
      expect(line, `${platform}: ${JSON.stringify(line)}`).toMatchObject({ signedIn: true, problem: { code: "PROVIDER_AUTH" } });
      expect(line.accountHash, platform).toBeUndefined();
      const r = await Effect.runPromise(detectClaude(d));
      expect((r.problem?.details as { reason?: unknown } | undefined)?.reason, platform).toBe("noAccount");
    }
  });

  test.skipIf(NO_FAKE)("providers_never_carry_label_or_token", async () => {
    needFake();
    const label = "owner-label-7c1@example.invalid";
    const token = "sk-ant-oat01-SECRETTOKEN";
    const dir = installFake("label", { auth: { email: label, orgName: "Label Org 7c1", accessToken: token, authMethod: "claude.ai" } });
    const d = deps(dir);
    const admin = new AgentAdmin({ serverData: d.sandbox.serverData, secrets: undefined, localPresets: {}, audit: () => undefined, claudeCode: () => claudeProviderInfo(d) });
    const answer = await Effect.runPromise(admin.providers(new Map(), () => true));
    // What the RPC sends, through its schema.
    const encoded = Schema.encodeUnknownSync(AgentProvidersSuccess)(answer);
    const wire = JSON.stringify(encoded);
    for (const s of [label, "Label Org 7c1", token, "example.invalid"]) expect(wire, s).not.toContain(s);
    const line = answer.providers.find((p) => p.harness === "claudeCode") as ProviderInfo;
    expect(line).toMatchObject({ detected: true, version: "2.1.321", supported: true, signedIn: true, authMethod: "claude.ai", floor: CLAUDE_FLOOR, enabled: true });
    expect(line.account).toBeUndefined();
    // Task 11: the account as its keyed hash only (`claude/account.ts`).
    expect(line.accountHash).toMatch(/^[0-9a-f]{8}$/);
    // `warnings`: the documented residuals (7D Task 20 item 11), never a label or token.
    expect(Object.keys(line).sort()).toEqual(["accountHash", "authMethod", "capabilities", "detected", "enabled", "floor", "harness", "path", "signedIn", "supported", "version", "warnings"]);
    // The schema holds `accountHash` to 8 hex characters.
    // (Decoded from the wire's form: `harnessCapabilities` there, #571.)
    const wireLine = encoded.providers.find((p) => p.harness === "claudeCode")!;
    expect(() => Schema.decodeUnknownSync(AgentProvidersSuccess)({ ...encoded, providers: [{ ...wireLine, accountHash: label }] })).toThrow();
    expect(() => Schema.decodeUnknownSync(AgentProvidersSuccess)({ ...encoded, providers: [{ ...wireLine, accountHash: "0a1b2c3d" }] })).not.toThrow();
  });

  test("enabled_by_default_explicit_false_turns_it_off", async () => {
    const d = sandboxDeps();
    const settings = (v: unknown) => writeFileSync(join(d.serverData, "settings.json"), JSON.stringify(v));
    // Owner 2026-11-16 "ship": on when nothing says otherwise.
    expect(readAgentSettings(d.serverData).settings.claudeCode).toEqual({ enabled: true });
    settings({ agents: { claudeCode: {} } });
    expect(readAgentSettings(d.serverData).settings.claudeCode).toEqual({ enabled: true });
    settings({ agents: { claudeCode: { enabled: true, path: "/opt/claude/bin/claude" } } });
    expect(readAgentSettings(d.serverData).settings.claudeCode).toEqual({ enabled: true, path: "/opt/claude/bin/claude" });
    settings({ agents: { claudeCode: { enabled: false } } });
    expect(readAgentSettings(d.serverData).settings.claudeCode).toEqual({ enabled: false });
    // An unusable value is reported and fails closed: a mistyped `"false"` never turns it on.
    settings({ agents: { claudeCode: { enabled: "false", path: "" } } });
    const bad = readAgentSettings(d.serverData);
    expect(bad.settings.claudeCode).toEqual({ enabled: false });
    expect(bad.error).toMatch(/agents\.claudeCode\.path.*agents\.claudeCode\.enabled/);
    settings({ agents: { claudeCode: "off" } });
    expect(readAgentSettings(d.serverData).settings.claudeCode).toEqual({ enabled: false });
    writeFileSync(join(d.serverData, "settings.json"), "{ not json");
    expect(readAgentSettings(d.serverData).settings.claudeCode).toEqual({ enabled: false });
    if (WIN) return;
    // Explicitly off: the line says so, and the CLI is looked for but never run.
    settings({ agents: { claudeCode: { enabled: false } } });
    const { dir, marker } = installMarker("off");
    const info = await Effect.runPromise(claudeProviderInfo({ sandbox: d, pathEnv: dir, residuals: [] }));
    expect(info).toMatchObject({
      harness: "claudeCode",
      detected: true,
      enabled: false,
      floor: CLAUDE_FLOOR,
      problem: { code: "PROVIDER_UNAVAILABLE", message: "Claude Code is off on this server", fix: "set agents.claudeCode.enabled to true in settings.json" },
    });
    expect(info.version).toBeUndefined();
    expect(info.warnings).toBeUndefined();
    // Off with residuals: the fix names them; the list itself turned nothing off.
    const listed = await Effect.runPromise(claudeProviderInfo({ sandbox: d, pathEnv: dir, residuals: [RESIDUAL] }));
    expect(listed.problem?.fix).toMatch(/^set agents\.claudeCode\.enabled to true in settings\.json.*codexo-17-A1 \(class A\)/);
    expect(existsSync(marker)).toBe(false);
    // Not off by the list: with no setting the CLI is run (the marker answers nothing usable).
    rmSync(join(d.serverData, "settings.json"));
    const on = await Effect.runPromise(claudeProviderInfo({ sandbox: d, pathEnv: dir, residuals: [RESIDUAL] }));
    expect(on).toMatchObject({ enabled: true, detected: true, problem: { code: "PROVIDER_PROTOCOL" } });
    expect(existsSync(marker)).toBe(true);
    expect(on.warnings?.map((w) => w.code)).toEqual(["claudeCodeResiduals"]);
  });

  test.skipIf(NO_FAKE)("residuals_warn_on_the_line_only_when_listed", async () => {
    needFake();
    const dir = installFake("residuals", { auth: { email: "owner-res@example.invalid", authMethod: "claude.ai" } });
    // On with an empty list: the line is today's, no warning.
    const clean = await Effect.runPromise(claudeProviderInfo(deps(dir, { residuals: [] })));
    expect(clean).toMatchObject({ enabled: true, detected: true, signedIn: true });
    expect(clean.problem).toBeUndefined();
    expect(clean.warnings).toBeUndefined();
    // On with residuals (the owner left it on): one warning listing each, nothing else changed.
    invalidateClaudeDetection();
    const listed = await Effect.runPromise(claudeProviderInfo(deps(dir, { residuals: [RESIDUAL, { id: "codexo-17-C1", class: "C", summary: "another", spec: "§28.7" }] })));
    expect({ ...listed, warnings: undefined }).toEqual({ ...clean, warnings: undefined });
    expect(listed.warnings).toEqual([expect.objectContaining({ code: "claudeCodeResiduals", message: expect.stringMatching(/codexo-17-A1 \(class A\).*codexo-17-C1 \(class C\)/) })]);
    const wire = JSON.stringify(Schema.encodeUnknownSync(AgentProvidersSuccess)({ providers: [listed], local: { configured: false }, openrouter: { keySet: false } }));
    expect(wire).toContain("codexo-17-A1");
    // The console line shows it.
    expect(providerLine(listed).join("\n")).toContain("codexo-17-A1 (class A)");
  });
});

describe("where the CLI is", () => {
  test("relative_path_entry_ignored", () => {
    const asked: string[] = [];
    const isFile = (p: string) => (asked.push(p), false);
    const e = thrown(() => resolveClaudePath({ pathEnv: [".", "bin", "", "./x", "/abs/dir"].join(":"), platform: "linux", isFile }));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "notOnPath" } });
    expect(asked).toEqual(["/abs/dir/claude"]);
    // A relative entry before the real one is skipped even when it would hold a `claude`.
    const found = resolveClaudePath({ pathEnv: ["bin", "/usr/local/bin"].join(":"), platform: "linux", isFile: (p) => p === "bin/claude" || p === "/usr/local/bin/claude" });
    expect(found).toBe("/usr/local/bin/claude");
    // Windows: a drive-less rooted or relative entry is skipped too; quotes are taken off.
    const winAsked: string[] = [];
    expect(() => resolveClaudePath({ pathEnv: ["\\tools", "tools", '"C:\\Program Files\\Claude"'].join(";"), platform: "win32", isFile: (p) => (winAsked.push(p), false) })).toThrow();
    expect(winAsked.every((p) => p.startsWith("C:\\Program Files\\Claude\\"))).toBe(true);
    // The setting must be absolute.
    expect(thrown(() => resolveClaudePath({ setting: "bin/claude", platform: "linux", isFile: () => true }))).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "relativePath" } });
    // A real relative entry with a real `claude` in it is never used.
    if (WIN) return;
    const { dir } = installMarker("rel");
    expect(thrown(() => resolveClaudePath({ pathEnv: [`.${sep}${dir.slice(tmp.length + 1)}`, join(tmp, "nothing")].join(delimiter), platform: "linux" })).code).toBe("PROVIDER_UNAVAILABLE");
    expect(resolveClaudePath({ pathEnv: [join(tmp, "nothing"), dir].join(delimiter), platform: "linux" })).toBe(join(dir, "claude"));
  });

  test("windows_npm_shim_refused", () => {
    const files = new Set(["C:\\npm\\claude.cmd", "C:\\npm\\claude.ps1", "C:\\npm\\claude", "C:\\native\\claude.exe"]);
    const isFile = (p: string) => files.has(p);
    // #874: a shim earlier on PATH no longer stops the search: a native build in a later folder wins.
    expect(resolveClaudePath({ pathEnv: "C:\\npm;C:\\native", platform: "win32", isFile })).toBe("C:\\native\\claude.exe");
    expect(resolveClaudePath({ pathEnv: "C:\\native;C:\\npm", platform: "win32", isFile })).toBe("C:\\native\\claude.exe");
    // A shim with no native build anywhere (PATH or the fallback folders) is still refused, not skipped.
    const e = thrown(() => resolveClaudePath({ pathEnv: "C:\\npm;C:\\empty", platform: "win32", isFile, fallbacks: ["C:\\Users\\u\\.local\\bin\\claude.exe"] }));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", fix: "install the native build", details: { harness: "claudeCode", reason: "npmShim" } });
    for (const setting of ["C:\\npm\\claude.cmd", "C:\\npm\\node_modules\\@anthropic-ai\\claude-code\\cli.js", "C:\\npm\\claude.ps1", "C:\\npm\\claude"]) {
      expect(thrown(() => resolveClaudePath({ setting, platform: "win32", isFile: () => true })).fix, setting).toBe("install the native build");
    }
    expect(resolveClaudePath({ setting: "C:\\native\\claude.exe", platform: "win32", isFile })).toBe("C:\\native\\claude.exe");
    // A setting naming no file is missing, whatever its name: never a (detected) shim.
    expect(thrown(() => resolveClaudePath({ setting: "C:\\nope\\claude", platform: "win32", isFile }))).toMatchObject({ details: { reason: "pathMissing" } });
  });

  test("windows_npm_shim_maps_to_its_native_exe (#874)", () => {
    const exe = "C:\\npm\\node_modules\\@anthropic-ai\\claude-code\\bin\\claude.exe";
    const files = new Set(["C:\\npm\\claude.cmd", "C:\\npm\\claude.ps1", exe, "C:\\later\\claude.exe"]);
    // The shim's own package holds the native build: that is the CLI, ahead of a later folder's.
    expect(resolveClaudePath({ pathEnv: "C:\\npm;C:\\later", platform: "win32", isFile: (p) => files.has(p) })).toBe(exe);
    // Without it the shim is skipped for the later native build; a fallback one also beats the shim.
    files.delete(exe);
    expect(resolveClaudePath({ pathEnv: "C:\\npm;C:\\later", platform: "win32", isFile: (p) => files.has(p) })).toBe("C:\\later\\claude.exe");
    const fallback = "C:\\Users\\u\\.local\\bin\\claude.exe";
    expect(resolveClaudePath({ pathEnv: "C:\\npm", platform: "win32", isFile: (p) => p === fallback || files.has(p), fallbacks: [fallback] })).toBe(fallback);
    // The Node script beside it is never a native build.
    const js = new Set(["C:\\npm\\claude.cmd", "C:\\npm\\node_modules\\@anthropic-ai\\claude-code\\cli.js"]);
    expect(thrown(() => resolveClaudePath({ pathEnv: "C:\\npm", platform: "win32", isFile: (p) => js.has(p) }))).toMatchObject({ details: { reason: "npmShim" } });
  });
});

describe("where the CLI is looked for (#874)", () => {
  const set = (...files: string[]) => {
    const s = new Set(files);
    return (p: string) => s.has(p);
  };

  test("login_path_is_searched_first_then_the_process_path", async () => {
    const isFile = set("/login/bin/claude", "/usr/bin/claude", "/only-own/claude");
    const search = { loginPath: async () => "/login/bin:/opt/x" };
    // The process PATH alone has no `claude`: the login PATH's folder holds the only one.
    expect((await locateClaude({ ownPath: "/usr/local/sbin:/bin", platform: "linux", isFile, search })).path).toBe("/login/bin/claude");
    // Both hold one: the login PATH's comes first.
    expect((await locateClaude({ ownPath: "/usr/bin:/bin", platform: "linux", isFile, search })).path).toBe("/login/bin/claude");
    // The process PATH's entries the login PATH lacks still resolve.
    expect((await locateClaude({ ownPath: "/only-own", platform: "linux", isFile, search: { loginPath: async () => "/opt/x" } })).path).toBe("/only-own/claude");
    // A setting is never searched for: the login PATH is not even asked.
    let asked = 0;
    expect((await locateClaude({ setting: "/usr/bin/claude", ownPath: "", platform: "linux", isFile, search: { loginPath: async () => (asked++, "/login/bin") } })).path).toBe("/usr/bin/claude");
    expect(asked).toBe(0);
  });

  test("login_path_failure_or_timeout_falls_back_to_the_process_path", async () => {
    const isFile = set("/own/claude", "/login/claude");
    const failing = { loginPath: async () => Promise.reject(new Error("no shell")) };
    expect((await locateClaude({ ownPath: "/own", platform: "linux", isFile, search: failing })).path).toBe("/own/claude");
    const hanging = { loginPath: () => new Promise<string | undefined>(() => undefined), loginWaitMs: 20 };
    expect((await locateClaude({ ownPath: "/own", platform: "linux", isFile, search: hanging })).path).toBe("/own/claude");
    expect((await locateClaude({ ownPath: "/own", platform: "linux", isFile, search: { loginPath: async () => undefined } })).path).toBe("/own/claude");
  });

  test.skipIf(NO_FAKE || WIN)("login_path_cli_detected: finisherd's own PATH is /usr/bin:/bin, the login PATH holds the only claude", async () => {
    needFake();
    const dir = installFake("login-bin");
    const before = await Effect.runPromise(claudeProviderInfo(deps("/usr/bin:/bin")));
    expect(before).toMatchObject({ detected: false, problem: { code: "PROVIDER_UNAVAILABLE" } });
    const d = deps("/usr/bin:/bin", { search: { loginPath: async () => `${dir}:/usr/bin` } });
    expect((await Effect.runPromise(detectClaude(d))).path).toBe(join(dir, "claude"));
    expect(await Effect.runPromise(claudeProviderInfo(d))).toMatchObject({ detected: true, version: "2.1.321" });
    // A login PATH that fails or never answers changes nothing: the process PATH's CLI is found.
    const own = installFake("own-bin");
    invalidateClaudeDetection();
    const failed = deps(`${own}:/usr/bin`, { search: { loginPath: async () => Promise.reject(new Error("no shell")) } });
    expect(await Effect.runPromise(claudeProviderInfo(failed))).toMatchObject({ detected: true });
    const hung = deps(`${own}:/usr/bin`, { search: { loginPath: () => new Promise(() => undefined), loginWaitMs: 20 } });
    expect((await Effect.runPromise(detectClaude(hung))).path).toBe(join(own, "claude"));
  });

  test("fallback_folders_after_path", async () => {
    expect(claudeFallbacks("linux", "/h")).toEqual(["/h/.local/bin/claude", "/h/.claude/local/claude", "/opt/homebrew/bin/claude", "/usr/local/bin/claude"]);
    expect(claudeFallbacks("darwin", "/Users/u")[0]).toBe("/Users/u/.local/bin/claude");
    expect(claudeFallbacks("win32", "C:\\Users\\u")).toEqual(["C:\\Users\\u\\.local\\bin\\claude.exe"]);
    // An empty PATH finds each of them.
    for (const f of claudeFallbacks("linux", "/h")) {
      expect(resolveClaudePath({ pathEnv: "", platform: "linux", isFile: set(f), fallbacks: claudeFallbacks("linux", "/h") }), f).toBe(f);
    }
    const win = claudeFallbacks("win32", "C:\\Users\\u")[0]!;
    expect(resolveClaudePath({ pathEnv: "", platform: "win32", isFile: set(win), fallbacks: [win] })).toBe(win);
    // A PATH hit still wins over every fallback.
    const all = set("/p/claude", ...claudeFallbacks("linux", "/h"));
    expect(resolveClaudePath({ pathEnv: "/p", platform: "linux", isFile: all, fallbacks: claudeFallbacks("linux", "/h") })).toBe("/p/claude");
    expect(resolveClaudePath({ pathEnv: "C:\\p", platform: "win32", isFile: set("C:\\p\\claude.exe", win), fallbacks: [win] })).toBe("C:\\p\\claude.exe");
    // None anywhere: not on PATH, as before.
    expect(thrown(() => resolveClaudePath({ pathEnv: "", platform: "linux", isFile: () => false, fallbacks: claudeFallbacks("linux", "/h") }))).toMatchObject({ details: { reason: "notOnPath" } });
    // The server's search carries them, under its home.
    expect(claudeSearch("linux", { home: "/h" }).fallbacks).toEqual(claudeFallbacks("linux", "/h"));
    expect((await locateClaude({ ownPath: "", platform: "linux", isFile: set("/h/.claude/local/claude"), search: claudeSearch("linux", { home: "/h" }) })).path).toBe("/h/.claude/local/claude");
  });

  test("windows_registry_path_is_the_login_path_and_fresh_rereads_it", async () => {
    let reads = 0;
    let registry = "C:\\Windows\\system32";
    const reader = async () => (reads++, registry);
    const isFile = set("C:\\Tools\\claude.exe");
    const search = claudeSearch("win32", { registry: reader, home: "C:\\Users\\u" });
    // The registry PATH has no CLI yet: not installed.
    await expect(locateClaude({ ownPath: "C:\\Windows", platform: "win32", isFile, search })).rejects.toMatchObject({ details: { reason: "notOnPath" } });
    // Installed while finisherd runs: the registry is not asked again until a fresh read.
    registry = "C:\\Windows\\system32;C:\\Tools";
    await expect(locateClaude({ ownPath: "C:\\Windows", platform: "win32", isFile, search })).rejects.toMatchObject({ details: { reason: "notOnPath" } });
    expect(reads).toBe(1);
    // `agent.providers {fresh: true}` clears detection's caches, the registry's PATH with them.
    invalidateClaudeDetection();
    expect((await locateClaude({ ownPath: "C:\\Windows", platform: "win32", isFile, search })).path).toBe("C:\\Tools\\claude.exe");
    expect(reads).toBe(2);
    // A failing reader is no login PATH: the process PATH is still searched.
    invalidateClaudeDetection();
    const broken = claudeSearch("win32", { registry: async () => Promise.reject(new Error("no powershell")) });
    expect((await locateClaude({ ownPath: "C:\\Tools", platform: "win32", isFile, search: broken })).path).toBe("C:\\Tools\\claude.exe");
    // Machine then User, one per line, each a `;` list; blanks and repeats dropped.
    expect(registryPathOf("C:\\Windows;C:\\Tools;\r\nC:\\Users\\u\\bin;C:\\Tools\r\n")).toBe("C:\\Windows;C:\\Tools;C:\\Users\\u\\bin");
    expect(registryPathOf("\r\n\r\n")).toBeUndefined();
  });

  test("setting_with_a_leading_tilde_is_the_home's (#874)", () => {
    expect(resolveClaudePath({ setting: "~/bin/claude", home: "/h", platform: "linux", isFile: set("/h/bin/claude") })).toBe("/h/bin/claude");
    expect(resolveClaudePath({ setting: "~\\bin\\claude.exe", home: "C:\\Users\\u", platform: "win32", isFile: set("C:\\Users\\u\\bin\\claude.exe") })).toBe("C:\\Users\\u\\bin\\claude.exe");
    // `~user/` and a bare `~` stay relative, so refused.
    expect(thrown(() => resolveClaudePath({ setting: "~other/claude", home: "/h", platform: "linux", isFile: () => true }))).toMatchObject({ details: { reason: "relativePath" } });
    expect(expandHome("~/x/claude", "/h", "linux")).toBe("/h/x/claude");
    expect(expandHome("/abs/claude", "/h", "linux")).toBe("/abs/claude");
    // settings.json's `~/` reads as this account's home.
    const d = sandboxDeps();
    writeFileSync(join(d.serverData, "settings.json"), JSON.stringify({ agents: { claudeCode: { path: "~/.local/bin/claude" } } }));
    expect(readAgentSettings(d.serverData).settings.claudeCode.path).toBe(join(homedir(), ".local", "bin", "claude"));
  });

  test("signin_lines_name_the_cli_the_server_finds (#874)", async () => {
    const isFile = set("/login/bin/claude", "/h/.local/bin/claude");
    const settings = { enabled: true };
    const lines = await signinLines(tmp, "login", { platform: "linux", pathEnv: "/usr/bin:/bin", isFile, settings, search: { loginPath: async () => "/login/bin" }, home: null });
    expect(lines).toContain("'/login/bin/claude' auth login");
    expect(lines.join("\n")).toContain("login shell's PATH");
    // No login PATH: the fallback folder's, as the server would run.
    const fallback = await signinLines(tmp, "logout", { platform: "linux", pathEnv: "/usr/bin", isFile, settings, search: claudeSearch("linux", { home: "/h" }), home: null });
    expect(fallback).toContain("'/h/.local/bin/claude' auth logout");
  });

  // The login-PATH reader unrefs its handles; `provider signin` has nothing else alive, so in a
  // process of its own (no vitest handles) it must still print and then exit by itself (#831).
  test("signin_lines_keep_the_console_alive_for_the_login_read (#831)", () => {
    // A file URL: a bare Windows path (`D:\…`) is not an import specifier.
    const detect = pathToFileURL(join(import.meta.dirname, "../src/agent/claude/detect.ts")).href;
    const code = [
      `const { signinLines } = await import(${JSON.stringify(detect)});`,
      `const loginPath = () => new Promise((r) => { const t = setTimeout(() => r("/login/bin"), 300); t.unref(); });`,
      `const lines = await signinLines(${JSON.stringify(tmp)}, "login", { platform: "linux", pathEnv: "/usr/bin", isFile: (p) => p === "/login/bin/claude", settings: { enabled: true }, search: { loginPath }, home: null });`,
      `console.log("printed", lines.some((l) => l.includes("/login/bin/claude")));`,
    ].join("\n");
    const out = spawnSync(process.execPath, ["--input-type=module", "-e", code], { encoding: "utf8", timeout: 30_000 });
    expect(out.stderr).not.toMatch(/unsettled top-level await/);
    expect(out.stdout).toContain("printed true");
    expect(out.error).toBeUndefined();
    expect(out.status).toBe(0);
  }, 40_000);

  test("version_probe_waits_20_s", () => {
    expect(DETECT_TIMEOUT_MS).toBe(20_000);
  });
});

describe("the sign-in commands", () => {
  test("signin_prints_and_runs_nothing", async () => {
    const data = join(tmp, "server data");
    mkdirSync(data, { mode: 0o700 });
    const { dir, marker } = WIN ? { dir: join(tmp, "bin"), marker: join(tmp, "bin", "ran") } : installMarker("it's bin");
    const path = join(dir, WIN ? "claude.exe" : "claude");
    if (WIN) {
      mkdirSync(dir);
      writeFileSync(path, "");
    }
    writeFileSync(join(data, "settings.json"), JSON.stringify({ agents: { claudeCode: { path } } }));
    const lines: string[] = [];
    const errs: string[] = [];
    const output = { out: (s: string) => void lines.push(s), err: (s: string) => void errs.push(s) };
    expect(await runConsole(["provider", "signin", "claudeCode", "--server-data", data], { output }), errs.join("\n")).toBe(0);
    const text = lines.join("\n");
    // Nothing ran, nothing was made, and no server was needed.
    expect(existsSync(marker)).toBe(false);
    expect(existsSync(join(data, "providers"))).toBe(false);
    const home = "# finisherd uses Claude Code's own home (agents.claudeCode.home, else CLAUDE_CONFIG_DIR from finisherd's or your login shell's environment, else ~/.claude): sign in there as you would for the plain CLI.";
    if (!WIN) {
      const q = (s: string) => `'${s.replaceAll("'", `'\\''`)}'`;
      // The plain CLI's own sign-in (plan 7D Task 19): no folder, and a variable only for the home
      // the server chooses when it is not the default (review of e1c555581: the test run's own).
      const env = process.env.CLAUDE_CONFIG_DIR;
      const pre = env === undefined ? "" : `CLAUDE_CONFIG_DIR=${q(env)} `;
      // On by default (owner 2026-11-16 "ship"): no "off" line.
      expect(lines).toEqual(["# Run in sh, bash or zsh on this server, as the account that runs finisherd.", "# finisherd is not running, so this is the CLI this console finds, looking as the server does.", "# The CLI is the one agents.claudeCode.path names.", home, `${pre}${q(path)} auth login`, "# Or run /login inside an interactive claude."]);
      // Explicitly off: the commands say how it is turned on.
      writeFileSync(join(data, "settings.json"), JSON.stringify({ agents: { claudeCode: { path, enabled: false } } }));
      lines.length = 0;
      expect(await runConsole(["provider", "signin", "claudeCode", "--server-data", data], { output })).toBe(0);
      expect(lines[2]).toBe("# Claude Code is off on this server: sessions start on it once agents.claudeCode.enabled is true in settings.json.");
      writeFileSync(join(data, "settings.json"), JSON.stringify({ agents: { claudeCode: { path } } }));
      expect(text.replace(pre, "")).not.toMatch(/CLAUDE_SECURESTORAGE_CONFIG_DIR|CLAUDE_CONFIG_DIR=|umask|mkdir/);
      lines.length = 0;
      expect(await runConsole(["provider", "signout", "claudeCode", "--server-data", data], { output })).toBe(0);
      expect(lines.join("\n")).toContain(`${q(path)} auth logout`);
      expect(existsSync(marker)).toBe(false);
    }
    // No host or user name beyond the CLI's own path and the home the test run itself names.
    const rest = text.replaceAll(path, "").replaceAll(tmp, "").replaceAll(process.env.CLAUDE_CONFIG_DIR || path, "");
    for (const name of [hostname(), userInfo().username]) if (name.length > 2) expect(rest, name).not.toContain(name);
    // Windows: the PowerShell form, quoted for it.
    const ps = signinCommands("login", { path: "C:\\Users\\O'Neil\\.local\\bin\\claude.exe", platform: "win32" });
    expect(ps).toEqual(["# Run in PowerShell on this server, as the account that runs finisherd.", home, "& 'C:\\Users\\O''Neil\\.local\\bin\\claude.exe' auth login", "# Or run /login inside an interactive claude."]);
    // PowerShell reads U+2018 to U+201B as quotes too: each is doubled.
    const smart = signinCommands("logout", { path: "C:\\Users\\O\u2019Neil\\claude.exe", platform: "win32" });
    expect(smart).toContain("& 'C:\\Users\\O\u2019\u2019Neil\\claude.exe' auth logout");
    // A chosen home other than the default is named on the command, quoted (review of e1c555581).
    expect(signinCommands("login", { path: "/opt/claude", platform: "linux", home: "/srv/it's claude" })).toContain("CLAUDE_CONFIG_DIR='/srv/it'\\''s claude' '/opt/claude' auth login");
    expect(signinCommands("login", { path: "C:\\claude.exe", platform: "win32", home: "D:\\O'Neil" })).toContain("$env:CLAUDE_CONFIG_DIR = 'D:\\O''Neil'");
    // A control character in a path never reaches the terminal.
    const ctl = signinCommands("logout", { path: "/bin/cla\u001b[2Jude", platform: "linux" });
    expect(ctl.join("\n")).not.toContain("\u001b");
    // A harness with no sign-in command (7E Task 6 added Codex's); a CLI that is not there is the detection's refusal.
    expect(await runConsole(["provider", "signin", "gemini", "--server-data", data], { output })).not.toBe(0);
    writeFileSync(join(data, "settings.json"), JSON.stringify({ agents: { claudeCode: { path: join(tmp, "missing", "claude") } } }));
    errs.length = 0;
    expect(await runConsole(["provider", "signin", "claudeCode", "--server-data", data], { output })).not.toBe(0);
    expect(errs.join("\n")).toContain("PROVIDER_UNAVAILABLE");
  });
});

describe("Git Bash on Windows (7D Task 20, AM-14)", () => {
  const files = (...present: string[]) => (p: string) => present.includes(p);

  test("windows_git_bash_found_by_env", () => {
    const env = { CLAUDE_CODE_GIT_BASH_PATH: "D:\\tools\\Git\\bin\\bash.exe", PATH: "C:\\Program Files\\Git\\cmd" };
    expect(findGitBash({ env, isFile: files("D:\\tools\\Git\\bin\\bash.exe", "C:\\Program Files\\Git\\cmd\\git.exe", "C:\\Program Files\\Git\\bin\\bash.exe") })).toEqual({ path: "D:\\tools\\Git\\bin\\bash.exe", source: "env" });
    // Set but wrong (not a bash.exe, or missing): none, never a guess elsewhere.
    expect(findGitBash({ env: { ...env, CLAUDE_CODE_GIT_BASH_PATH: "D:\\tools\\sh.exe" }, isFile: () => true })).toBeNull();
    expect(findGitBash({ env, isFile: files("C:\\Program Files\\Git\\bin\\bash.exe") })).toBeNull();
  });

  test("windows_git_bash_found_beside_git", () => {
    const bash = "C:\\Program Files\\Git\\bin\\bash.exe";
    for (const dir of ["C:\\Program Files\\Git\\cmd", "C:\\Program Files\\Git\\bin", "C:\\Program Files\\Git\\mingw64\\bin"]) {
      expect(findGitBash({ env: { Path: `C:\\Windows;relative;${dir}` }, isFile: files(`${dir}\\git.exe`, bash) }), dir).toEqual({ path: bash, source: "git" });
    }
    // A relative PATH entry is never looked in.
    expect(findGitBash({ env: { PATH: "Git\\cmd" }, isFile: () => true })).toBeNull();
  });

  test("windows_git_bash_missing_reported_with_fix", () => {
    expect(findGitBash({ env: { PATH: "C:\\Windows" }, isFile: () => false })).toBeNull();
    const e = gitBashMissing();
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "claudeCode", reason: "gitBashMissing", gitBash: "missing" } });
    expect(e.fix).toBe("install Git for Windows, or set CLAUDE_CODE_GIT_BASH_PATH for the server");
  });

  test("git_bash_not_checked_off_windows", async () => {
    // `detectClaude` looks for Git Bash only on win32: elsewhere the detection has no `gitBash`.
    const src = readFileSync(new URL("../src/agent/claude/detect.ts", import.meta.url), "utf8");
    expect(src).toMatch(/if \(platform !== "win32"\) return \{ \.\.\.probed, version, floor: CLAUDE_FLOOR, \.\.\.auth \}/);
  });

});

describe("the providers line names the unconfined-Bash residual (7D Task 20, review S3)", () => {
  const warned = async (cache?: unknown, o: { cli?: string; bashSandbox?: false } = {}) => {
    const d = sandboxDeps();
    if (cache !== undefined) {
      mkdirSync(join(d.serverData, "agents"), { recursive: true });
      writeFileSync(join(d.serverData, "agents", "claude-probe.json"), JSON.stringify(cache));
    }
    invalidateClaudeDetection();
    // No CLI on this `PATH` unless `cli`: the line has a problem, and the residuals' warning all the same.
    const settings = () => ({ enabled: true, ...(o.bashSandbox === undefined ? {} : { bashSandbox: o.bashSandbox }) });
    const info = await Effect.runPromise(claudeProviderInfo({ sandbox: d, pathEnv: o.cli ?? join(tmp, "nowhere"), settings }));
    return (info.warnings ?? []).map((w) => w.message).join(" ");
  };
  const entry = (proof?: "pass" | "fail" | "readable", version = "2.1.322", canary = true) => ({ version, flagsHash: "h", os: process.platform, result: { version, permissionPath: "stdio", tools: [], models: [], capabilities: [], bashSandbox: { enabled: true, ...(proof === undefined ? {} : { proof, ...(canary ? { canary: true as const } : {}) }) } } });

  test("named unless a probe proved the sandbox for the detected CLI version", async () => {
    expect(await warned()).toContain("am-qb-bash-unconfined");
    expect(await warned({ entries: [entry()] })).toContain("am-qb-bash-unconfined");
    expect(await warned({ entries: [entry("fail")] })).toContain("am-qb-bash-unconfined");
    // No CLI detected: no version a proof could be for.
    expect(await warned({ entries: [entry("pass")] })).toContain("am-qb-bash-unconfined");
  });

  test.skipIf(NO_FAKE)("a passed probe of this version with the setting on drops it; another version's or the setting off keeps it", async () => {
    needFake();
    const cli = installFake("s3-version", { version: "2.1.322", auth: { email: "owner-s3@example.invalid", authMethod: "claude.ai" } });
    const proven = await warned({ entries: [entry("pass")] }, { cli });
    expect(proven).not.toContain("am-qb-bash-unconfined");
    expect(proven).toContain("am-q1b-bash-home");
    expect(await warned({ entries: [entry("pass", "2.1.321")] }, { cli })).toContain("am-qb-bash-unconfined");
    expect(await warned({ entries: [entry("pass")] }, { cli, bashSandbox: false })).toContain("am-qb-bash-unconfined");
    // #189: a pass from before the canary read, or a canary read back, keeps it.
    expect(await warned({ entries: [entry("pass", "2.1.322", false)] }, { cli })).toContain("am-qb-bash-unconfined");
    expect(await warned({ entries: [entry("readable")] }, { cli })).toContain("am-qb-bash-unconfined");
  });
});

describe("the shared locator's review fixes (#874, review of 014e68664)", () => {
  /** A fake file system with owners and modes: `entries` map a path to `[uid, mode, kind]`; `links` a path to its target. */
  const fsOf = (entries: Record<string, [number, number, "d" | "f"]>, links: Record<string, string> = {}) => ({
    lstat: (p: string) => {
      if (links[p] !== undefined) return { uid: 1000, mode: 0o777, isDirectory: () => false, isSymbolicLink: () => true };
      const e = entries[p];
      if (e === undefined) throw new Error(`ENOENT ${p}`);
      return { uid: e[0], mode: e[1], isDirectory: () => e[2] === "d", isSymbolicLink: () => false };
    },
    readlink: (p: string) => {
      if (links[p] === undefined) throw new Error(`EINVAL ${p}`);
      return links[p]!;
    },
    uid: 1000,
  });
  const tree = (over: Record<string, [number, number, "d" | "f"]> = {}) => fsOf({ "/": [0, 0o755, "d"], "/home": [0, 0o755, "d"], "/home/u": [1000, 0o750, "d"], "/home/u/bin": [1000, 0o755, "d"], "/home/u/bin/claude": [1000, 0o755, "f"], ...over });

  test("trust_check_rejects_a_writable_or_foreign_candidate (locate.ts:68)", () => {
    expect(trustProblem("/home/u/bin/claude", tree())).toBeUndefined();
    // The file, its folder or any folder up to `/`: writable by group or other, or another user's.
    expect(trustProblem("/home/u/bin/claude", tree({ "/home/u/bin/claude": [1000, 0o775, "f"] }))).toMatch(/writable by its group/);
    // Group write by the user's own private group (umask 002 with user private groups) is the user's alone.
    const priv = { ...tree({ "/home/u/bin": [1000, 0o775, "d"], "/home/u/bin/claude": [1000, 0o775, "f"] }), privateGroup: (g: number) => g === 1000 };
    expect(trustProblem("/home/u/bin/claude", { ...priv, lstat: (p: string) => ({ ...priv.lstat(p), gid: 1000 }) })).toBeUndefined();
    expect(trustProblem("/home/u/bin/claude", { ...priv, lstat: (p: string) => ({ ...priv.lstat(p), gid: 1001 }) })).toMatch(/writable by its group/);
    expect(trustProblem("/home/u/bin/claude", tree({ "/home/u/bin": [1000, 0o777, "d"] }))).toMatch(/\/home\/u\/bin is writable by other users/);
    expect(trustProblem("/home/u/bin/claude", tree({ "/home": [0, 0o775, "d"] }))).toMatch(/\/home is writable/);
    expect(trustProblem("/home/u/bin/claude", tree({ "/home/u/bin/claude": [1001, 0o755, "f"] }))).toMatch(/owned by another user \(uid 1001\)/);
    // Root's is trusted; a sticky world-writable folder (`/tmp`) lets no one swap our entry.
    expect(trustProblem("/home/u/bin/claude", tree({ "/home/u/bin/claude": [0, 0o755, "f"] }))).toBeUndefined();
    expect(trustProblem("/home/u/bin/claude", tree({ "/home": [0, 0o1777, "d"] }))).toBeUndefined();
    // A link is followed: its target's folders are checked, and the folder holding the link too.
    const linked = fsOf(
      { "/": [0, 0o755, "d"], "/usr": [0, 0o755, "d"], "/usr/local": [0, 0o755, "d"], "/usr/local/bin": [0, 0o755, "d"], "/usr/local/bin/claude": [0, 0o755, "f"], "/opt": [0, 0o777, "d"], "/opt/c": [1000, 0o755, "d"], "/opt/c/claude": [1000, 0o755, "f"] },
      { "/usr/local/bin/claude": "/opt/c/claude" },
    );
    expect(trustProblem("/usr/local/bin/claude", linked)).toMatch(/\/opt is writable by other users/);
    expect(trustProblem("/home/u/bin/claude", { ...tree(), lstat: () => { throw new Error("EACCES"); } })).toMatch(/cannot be read/);
  });

  test("an_untrusted_candidate_is_skipped_and_the_search_goes_on", () => {
    const files = new Set(["/bad/claude", "/good/claude"]);
    const isFile = (p: string) => files.has(p);
    const trust = (p: string) => (p.startsWith("/bad/") ? "/bad is writable by other users" : undefined);
    expect(resolveClaudePath({ pathEnv: "/bad:/good", platform: "linux", isFile, trust })).toBe("/good/claude");
    // Only untrusted ones: refused with the reason, never run.
    const e = thrown(() => resolveClaudePath({ pathEnv: "/bad", platform: "linux", isFile, trust }));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "claudeCode", reason: "untrusted", cause: "/bad is writable by other users", count: 1 } });
    expect(e.message).toContain("/bad is writable");
    // A fallback is checked as well, and a setting is refused (its file can be swapped all the same).
    expect(thrown(() => resolveClaudePath({ pathEnv: "", fallbacks: ["/bad/claude"], platform: "linux", isFile, trust }))).toMatchObject({ details: { reason: "untrusted" } });
    expect(thrown(() => resolveClaudePath({ setting: "/bad/claude", platform: "linux", isFile, trust }))).toMatchObject({ details: { reason: "untrusted" } });
  });

  test.skipIf(WIN)("an_untrusted_folder_on_this_machine_is_skipped (the real check)", () => {
    const { dir: open } = installMarker("open-bin");
    const { dir: own } = installMarker("own-bin");
    chmodSync(open, 0o777);
    try {
      expect(resolveClaudePath({ pathEnv: [open, own].join(":"), platform: "linux" })).toBe(join(own, "claude"));
      chmodSync(join(own, "claude"), 0o777);
      expect(thrown(() => resolveClaudePath({ pathEnv: [open, own].join(":"), platform: "linux" }))).toMatchObject({ details: { reason: "untrusted" } });
      chmodSync(open, 0o755);
      expect(resolveClaudePath({ pathEnv: [open, own].join(":"), platform: "linux" })).toBe(join(open, "claude"));
      // A link in a trusted folder to a file in an open one is the open one.
      chmodSync(open, 0o777);
      const links = join(tmp, "links");
      mkdirSync(links);
      symlinkSync(join(open, "claude"), join(links, "claude"));
      expect(thrown(() => resolveClaudePath({ pathEnv: links, platform: "linux" }))).toMatchObject({ details: { reason: "untrusted" } });
    } finally {
      chmodSync(open, 0o755);
    }
  });

  test("windows_com_never_ends_its_folder_before_exe (locate.ts:88/118)", () => {
    const set = (...f: string[]) => (p: string) => f.includes(p);
    // `PATHEXT` puts `.com` first; Finisher takes the folder's `.exe`.
    expect(resolveClaudePath({ pathEnv: "C:\\a;C:\\b", platform: "win32", isFile: set("C:\\a\\claude.com", "C:\\a\\claude.exe", "C:\\b\\claude.exe") })).toBe("C:\\a\\claude.exe");
    expect(resolveClaudePath({ pathEnv: "C:\\a", platform: "win32", isFile: set("C:\\a\\claude.cmd", "C:\\a\\claude.exe") })).toBe("C:\\a\\claude.exe");
    // A folder with only a `.com` or an unmapped shim: the search goes on.
    expect(resolveClaudePath({ pathEnv: "C:\\a;C:\\b", platform: "win32", isFile: set("C:\\a\\claude.com", "C:\\b\\claude.exe") })).toBe("C:\\b\\claude.exe");
    expect(resolveClaudePath({ pathEnv: "C:\\a", platform: "win32", isFile: set("C:\\a\\claude.com", "C:\\f\\claude.exe"), fallbacks: ["C:\\f\\claude.exe"] })).toBe("C:\\f\\claude.exe");
    // A `.com` and no native build anywhere: not runnable, never run.
    expect(thrown(() => resolveClaudePath({ pathEnv: "C:\\a", platform: "win32", isFile: set("C:\\a\\claude.com") }))).toMatchObject({ details: { reason: "npmShim" } });
  });

  test("fresh_rereads_the_posix_login_path: a changed shell PATH is found without a restart", async () => {
    let path = "/a";
    let reads = 0;
    const resolver = loginPathResolver({ read: async () => (reads++, path) });
    const search = claudeSearch("linux", { loginPath: resolver, home: "/h" });
    const isFile = (p: string) => p === "/a/claude" || p === "/b/claude";
    expect((await locateClaude({ ownPath: "", platform: "linux", isFile, search })).path).toBe("/a/claude");
    path = "/b";
    expect((await locateClaude({ ownPath: "", platform: "linux", isFile, search })).path).toBe("/a/claude");
    // A person's `agent.providers {fresh: true}` clears detection's caches (`rpc.ts`), the login PATH with them.
    invalidateClaudeDetection();
    expect((await locateClaude({ ownPath: "", platform: "linux", isFile, search })).path).toBe("/b/claude");
    expect(reads).toBe(2);
    resolver.close();
  });

  test("a_tilde_user_setting_is_refused (~user/bin/claude)", () => {
    expect(thrown(() => resolveClaudePath({ setting: "~user/bin/claude", home: "/h", platform: "linux", isFile: () => true }))).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { reason: "relativePath" } });
    expect(thrown(() => resolveClaudePath({ setting: "~", home: "/h", platform: "linux", isFile: () => true }))).toMatchObject({ details: { reason: "relativePath" } });
  });

  test.skipIf(NO_FAKE || WIN)("detection_carries_the_probed_realpath_and_identity", async () => {
    needFake();
    const dir = installFake("probed");
    const links = join(tmp, "links");
    mkdirSync(links);
    symlinkSync(join(dir, "claude"), join(links, "claude"));
    const d = await Effect.runPromise(detectClaude(deps(links)));
    expect(d.path).toBe(join(links, "claude"));
    expect(d.real).toBe(join(dir, "claude"));
    const st = statSync(join(dir, "claude"));
    expect(d.identity).toEqual({ dev: st.dev, ino: st.ino, size: st.size, mtimeMs: st.mtimeMs, ctimeMs: st.ctimeMs });
    expect(checkProbed(CLAUDE_SPEC, d.real!, d.identity)).toBe(d.real);
    utimesSync(d.real!, new Date(), new Date(Date.now() - 60_000));
    expect(thrown(() => checkProbed(CLAUDE_SPEC, d.real!, d.identity))).toMatchObject({ details: { reason: "binaryChanged" } });
  });

  test.skipIf(NO_FAKE || WIN)("binary_changed: a Claude replaced, or changed in place with its mtime put back, between two detect steps is refused and nothing is kept under its old identity (#874, review of 61e61238c)", async () => {
    needFake();
    // Replaced (a new file renamed over it), or changed in place with its mtime put back, as the
    // detect sandbox opens: the `--version` spawn's last check before the exec refuses it.
    const swap = (bin: string) => {
      copyFileSync(bin, `${bin}.next`);
      appendFileSync(`${bin}.next`, "\n");
      renameSync(`${bin}.next`, bin);
    };
    const inPlace = (bin: string) => {
      const st = statSync(bin);
      appendFileSync(bin, "x");
      truncateSync(bin, st.size);
      utimesSync(bin, st.atime, st.mtime);
    };
    for (const [name, change] of [["replaced", swap], ["inPlace", inPlace]] as const) {
      invalidateClaudeDetection();
      const dir = installFake(`swap-${name}`, { auth: { email: "swap.7d2@example.invalid" } });
      const real = realpathSync(join(dir, "claude"));
      const before = cliIdentity(real);
      let changed = false;
      const sandbox = sandboxDeps();
      const d = deps(dir, {
        sandbox: {
          ...sandbox,
          status: () => {
            if (!changed) change(real);
            changed = true;
            return NOT_READY();
          },
        },
      });
      const e = await failure(detectClaude(d));
      expect(changed, name).toBe(true);
      expect(e, name).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "claudeCode", reason: "binaryChanged" } });
      expect(claudeDetectionKept(real, before), name).toBe(false);
      // The new file is checked afresh: detected, and kept under its own identity alone.
      const again = await Effect.runPromise(detectClaude(deps(dir)));
      expect(again.identity, name).not.toEqual(before);
      expect(claudeDetectionKept(real, again.identity), name).toBe(true);
      expect(claudeDetectionKept(real, before), name).toBe(false);
    }
  });

  test.skipIf(WIN)("an identity that cannot be taken refuses detection before anything runs (#874, review of 8f5231eb5)", async () => {
    // The Windows locator, or any check, may find a file whose identity it cannot read: unverifiable, so refused.
    const { dir, marker } = installMarker("no-identity");
    const e = await failure(detectClaude(deps(dir, { trust: () => undefined, identity: () => undefined })));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "claudeCode", reason: "binaryChanged" } });
    expect(existsSync(marker)).toBe(false);
  });

  test.skipIf(WIN)("a Claude changed after `--version` never has `auth status` started (#874, review of 8f5231eb5)", async () => {
    // It answers `--version`, then changes itself (`touch`: a new mtime and ctime) before the next step.
    const dir = join(tmp, "self-change");
    mkdirSync(dir);
    const marker = join(dir, "ran");
    writeFileSync(join(dir, "claude"), `#!/bin/sh\necho "$@" >> '${marker}'\nif [ "$1" = "--version" ]; then echo "9.9.9 (Claude Code)"; sleep 1; touch "$0"; exit 0; fi\necho '{"loggedIn": false}'\n`, { mode: 0o755 });
    const e = await failure(detectClaude(deps(dir)));
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", details: { harness: "claudeCode", reason: "binaryChanged" } });
    expect(readFileSync(marker, "utf8").trim().split("\n")).toEqual(["--version"]);
  });
});

describe("the sign-in lines name the server's binary (#874, review of 014e68664)", () => {
  /** `provider signin <harness>` against a stand-in server answering `agent.providers` with `lines`, or none running. */
  async function signinVia(harness: string, lines: Record<string, unknown>[] | "notRunning"): Promise<{ code: number; out: string[]; err: string[]; calls: string[] }> {
    const data = join(tmp, "data");
    mkdirSync(data, { recursive: true, mode: 0o700 });
    const out: string[] = [];
    const err: string[] = [];
    const calls: string[] = [];
    const ctx = {
      args: parseArgs(["provider", "signin", harness]),
      serverData: data,
      prompt: {} as never,
      output: { out: (s: string) => void out.push(s), err: (s: string) => void err.push(s) },
      connect: async () => {
        if (lines === "notRunning") throw consoleError("SERVER_UNAVAILABLE", "the Finisher server is not running for this server data", { reason: "notListening" });
        return {
          call: async (tag: string) => (calls.push(tag), { ok: true as const, value: { providers: lines } }),
          stream: () => ({ done: Promise.resolve({ ok: true as const, value: null }), stop: () => undefined }),
          close: async () => undefined,
        };
      },
    };
    const code = await provider({ ...ctx, args: { ...ctx.args, words: ctx.args.words.slice(1) } }).catch((e: unknown) => (err.push(String(e)), 1));
    return { code, out, err, calls };
  }

  test("the_running_server's_resolved_binary_is_printed", async () => {
    const r = await signinVia("claudeCode", [{ harness: "claudeCode", detected: true, path: "/srv/real/claude" }]);
    expect(r.code, r.err.join("\n")).toBe(0);
    expect(r.calls).toEqual(["agent.providers"]);
    // The command may name the chosen home first (review of e1c555581); the binary is the server's.
    expect(r.out.some((l) => l.endsWith("'/srv/real/claude' auth login"))).toBe(true);
    expect(r.out.join("\n")).toContain("the running finisherd uses");
    const c = await signinVia("codex", [{ harness: "codex", detected: true, path: "/srv/real/codex" }]);
    expect(c.out.join("\n")).toContain("'/srv/real/codex' login");
    expect(c.out.join("\n")).toContain("the running finisherd uses");
    // The server found none: its problem, never a guess from this console's PATH.
    const none = await signinVia("claudeCode", [{ harness: "claudeCode", detected: false, error: { code: "PROVIDER_UNAVAILABLE", message: "Claude Code is not installed on this server", fix: "install it" } }]);
    expect(none.code).not.toBe(0);
    expect(none.err.join("\n")).toContain("PROVIDER_UNAVAILABLE");
  });

  test("no_server_running: this console's own lookup, saying so", async () => {
    const path = join(tmp, "bin", WIN ? "claude.exe" : "claude");
    mkdirSync(join(tmp, "bin"));
    writeFileSync(path, "", { mode: 0o755 });
    mkdirSync(join(tmp, "data"), { mode: 0o700 });
    writeFileSync(join(tmp, "data", "settings.json"), JSON.stringify({ agents: { claudeCode: { path } } }));
    const r = await signinVia("claudeCode", "notRunning");
    expect(r.code, r.err.join("\n")).toBe(0);
    expect(r.out[1]).toBe("# finisherd is not running, so this is the CLI this console finds, looking as the server does.");
    expect(r.out.join("\n")).toContain("auth login");
  });
});
