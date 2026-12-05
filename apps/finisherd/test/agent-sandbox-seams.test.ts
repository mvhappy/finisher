// The sandbox seams 7D needs (plan 7D Task 3b): a process's own environment on top of the
// session's (`SpawnOptions.env`, held to `assertSessionEnv` with the harness's names), and the
// host sandbox (`openHostSandbox`) that starts a CLI with no session for detection and the
// probe: no project, no credential, a throwaway directory removed at close, the CLI's own home
// for detection's CLI process only (plan 7D Task 19), and the same mode rules as a session.
// `sandbox.ts` stays the only module that starts one.
import { chmodSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";
import type { Harness, Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { resolveNearest } from "../src/agent/cli-home-core.ts";
import { assertSessionEnv, openHostSandbox, openSessionSandbox, type SandboxedChild, type SessionSandbox, type SessionSandboxDeps, unconfinedOf } from "../src/agent/sandbox.ts";
import { assertSpawnEnv, CLAUDE_CODE_ENV, harnessExtra, NEVER_IN_SESSION, sessionKeys } from "../src/agent/sandbox-env.ts";
import { ensureHostDirs, hostProjectDir, removeHostDirs, sweepHostSandboxes } from "../src/agent/session-dirs.ts";
import { resolveSandboxExecPath } from "../src/sandbox/exec.ts";
import type { SandboxStatus } from "../src/sandbox/status.ts";
import { collectOutput } from "./support/child-output.ts";

const WIN = process.platform === "win32";
const require = process.env.FIN_REQUIRE_LANDLOCK === "1" || process.env.FIN_REQUIRE_SANDBOX === "1";
const saved = { hooks: process.env.FIN_TEST_HOOKS, ready: process.env.FIN_TEST_SANDBOX_READY };
beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
  // The `agent` profile is not in `READY` until 7C Task 16: the test-hooks build adds it.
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
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-seams-")));
});
afterEach(() => {
  rmSync(tmp, { recursive: true, force: true });
});

const withAgent = (agent: SandboxStatus["agent"]): (() => SandboxStatus) => () => ({ ...sandboxStatus(), agent });
const NOT_READY = withAgent({ kind: "disabled", reason: "profileNotReady" });
const ENFORCED_STUB = withAgent({ kind: "enforced", detail: "stub" });
const SESSION_ID = "01S0000000000000000000000A";
/** The CLI's own home `finisherd` names in these tests (`CLAUDE_CONFIG_DIR`, plan 7D Task 19). */
const cliHome = () => join(tmp, "claude-home");
/**
 * The fake user's home: a link (`<tmp>/u`) to a folder of its own (`<tmp>/real`), so every path
 * under it has a resolved spelling that differs, as `/home` on a Mac (#265), and nothing under a
 * system link: on macOS `/home` links to `/System/Volumes/Data/home`, whose denies the base
 * toolchain's `/System` would hold (refused, #874). Windows: a plain path (no link privilege).
 */
const U_BASE = WIN ? "" : realpathSync(mkdtempSync(join(tmpdir(), "agent-seams-home-")));
if (!WIN) {
  mkdirSync(join(U_BASE, "real"));
  symlinkSync(join(U_BASE, "real"), join(U_BASE, "u"));
}
const U = WIN ? "/home/u" : join(U_BASE, "u");
afterAll(() => {
  if (!WIN) rmSync(U_BASE, { recursive: true, force: true });
});
// The grant's paths as the code resolves them (`resolveNearest`).
const STATE = process.platform === "darwin" ? ["Library/Caches/claude-cli-nodejs", "Library/Logs/claude-cli-nodejs", ".local/state/claude"] : [".cache/claude-cli-nodejs", ".local/state/claude"];
const grantedPaths = () => Promise.all([...STATE, ".config/anthropic"].map((p) => resolveNearest(join(U, p))));
const parent = () =>
  WIN
    ? { Path: process.env.Path ?? process.env.PATH ?? "", SystemRoot: process.env.SystemRoot ?? "C:\\Windows", CLAUDE_CONFIG_DIR: cliHome() }
    : { PATH: process.env.PATH ?? "/usr/bin:/bin", HOME: U, LANG: "C.UTF-8", CLAUDE_CONFIG_DIR: cliHome() };

function deps(over: Partial<SessionSandboxDeps> = {}): SessionSandboxDeps {
  const data = join(tmp, "data");
  const project = join(tmp, "P");
  mkdirSync(data, { recursive: true, mode: 0o700 });
  mkdirSync(project, { recursive: true });
  mkdirSync(join(tmp, "hosts"), { recursive: true });
  mkdirSync(cliHome(), { recursive: true, mode: 0o700 });
  return { serverData: data, projectDirOf: () => project, finPath: "/bin/sh", localEndpoint: join(data, "run", "fin.sock"), status: NOT_READY, killGraceMs: 2000, parent: parent(), hostRoot: join(tmp, "hosts"), ...over };
}

/** Runs `f` with a sandbox opened in its own scope, which is closed after. */
async function within<A>(open: Effect.Effect<SessionSandbox, unknown, Scope.Scope>, f: (box: SessionSandbox) => Promise<A>): Promise<A> {
  const scope = await Effect.runPromise(Scope.make());
  try {
    const box = await Effect.runPromise(Scope.provide(scope)(open) as Effect.Effect<SessionSandbox>);
    return await f(box);
  } finally {
    await Effect.runPromise(Scope.close(scope, Exit.void));
  }
}

const session = (harness: Harness) => ({ id: SESSION_ID, projectId: "01P0000000000000000000000A", harness, mode: "draft" }) as unknown as Session;

/** Runs `argv` in `box` to its end: its output and exit. */
async function run(box: SessionSandbox, argv: readonly string[], env?: Record<string, string>): Promise<{ code: number | null; stdout: string; stderr: string }> {
  const child = await Effect.runPromise(box.spawn(argv, { cwd: box.workspace, stdio: "pipe", ...(env === undefined ? {} : { env }) }));
  return collect(child);
}

/** A child's output, each stream read to its end (#1021), and its exit code. */
async function collect(child: SandboxedChild) {
  const { exit, stdout, stderr } = await collectOutput(child, child.exited);
  return { code: exit.code, stdout, stderr };
}

/** The refusal of `box.spawn(argv, {env})`: its code and details. */
async function refusal(box: SessionSandbox, argv: readonly string[], env: Record<string, string> | undefined, cliHome = false) {
  const exit = await Effect.runPromiseExit(box.spawn(argv, { cwd: box.workspace, stdio: "pipe", ...(env === undefined ? {} : { env }), ...(cliHome ? { cliHome: true as const } : {}) }));
  expect(Exit.isFailure(exit), JSON.stringify(env)).toBe(true);
  const s = JSON.stringify(Exit.isFailure(exit) ? exit.cause : null);
  return { code: /"code":"([A-Z_]+)"/.exec(s)?.[1], name: /"name":"([^"]+)"/.exec(s)?.[1], reason: /"reason":"([^"]+)"/.exec(s)?.[1] };
}

/** Prints the named variables, one `k=v` a line (`-` when unset). */
const printEnv = (...names: string[]) => [process.execPath, "-e", `for (const k of ${JSON.stringify(names)}) console.log(k + "=" + (process.env[k] ?? "-"))`];
const lines = (s: string) => Object.fromEntries(s.trim().split(/\r?\n/).map((l) => [l.slice(0, l.indexOf("=")), l.slice(l.indexOf("=") + 1)]));

describe("a process's own environment (SpawnOptions.env)", () => {
  test("spawn_env_merged_and_checked", async () => {
    // The harness's names: Claude Code's switches (plan 7D Decision 5) and, since 7D Task 20, its
    // Git Bash on Windows (AM-14) but no `FIN_CALL` (no process of Finisher's runs its calls);
    // nothing else. Plan 7D Task 19: telemetry, auto memory, `CLAUDE.md` and Bash's timeout are gone.
    expect(harnessExtra("claudeCode")).toEqual(["CLAUDE_CODE_TMPDIR", "DISABLE_AUTOUPDATER", "CLAUDE_CODE_DISABLE_BACKGROUND_TASKS", "CLAUDE_CODE_GIT_BASH_PATH"]);
    // Codex: `NO_COLOR` too (plan 7E Decision 5, `agent-codex-seams.test.ts`) and Remote Control off (#831).
    expect(harnessExtra("codex")).toEqual(["NO_COLOR", "FIN_CALL", "CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED"]);
    expect(harnessExtra("fake")).toEqual(["FIN_CALL"]);
    for (const h of ["claudeCode", "codex", "fake"] as const) {
      for (const k of harnessExtra(h)) {
        expect(NEVER_IN_SESSION, k).not.toContain(k);
        expect(k, k).not.toMatch(/_API_KEY$|TOKEN|ENTRYPOINT/);
      }
    }
    const marker = join(tmp, "started");
    const d = deps();
    await within(openSessionSandbox(session("claudeCode"), "claudeCode", d), async (box) => {
      // The CLI temporary directory outside server data (#189), not `TMPDIR`.
      const tmpDir = box.cliTmp!;
      const add = { CLAUDE_CODE_TMPDIR: tmpDir, DISABLE_AUTOUPDATER: "1", CLAUDE_CODE_DISABLE_BACKGROUND_TASKS: "1" };
      const r = await run(box, printEnv("CLAUDE_CODE_TMPDIR", "DISABLE_AUTOUPDATER", "CLAUDE_CODE_DISABLE_BACKGROUND_TASKS", "FIN_SESSION", "FIN_PROJECT_DIR", "CLAUDE_CONFIG_DIR"), add);
      expect(r.code, r.stderr).toBe(0);
      const seen = lines(r.stdout);
      // Merged over the session's: both are there; no home variable (the CLI process alone gets one).
      expect(seen).toMatchObject({ CLAUDE_CODE_TMPDIR: tmpDir, DISABLE_AUTOUPDATER: "1", CLAUDE_CODE_DISABLE_BACKGROUND_TASKS: "1", FIN_SESSION: SESSION_ID, FIN_PROJECT_DIR: box.env.FIN_PROJECT_DIR, CLAUDE_CONFIG_DIR: "-" });
      // The sandbox's own environment is not changed by a process's.
      expect(box.env.DISABLE_AUTOUPDATER).toBeUndefined();
      // A name outside the harness's list, or a secret, is refused before anything starts.
      const plant = [process.execPath, "-e", `require("fs").writeFileSync(${JSON.stringify(marker)}, "x")`];
      for (const [env, reason] of [
        [{ EDITOR: "vi" }, "a variable outside the harness's"],
        [{ PATH: "/tmp/planted" }, "a variable outside the harness's"],
        // Admitted since 7D Task 20 (AM-14), but only as `finisherd`'s own value of an existing `bash.exe`.
        [{ CLAUDE_CODE_GIT_BASH_PATH: "C:\\git\\bash.exe" }, "a wrong value"],
        [{ CLAUDE_CODE_ENTRYPOINT: "sdk-ts" }, "a variable outside the harness's"],
        // The CLI's home and the removed switches (plan 7D Task 19): never a process's own name.
        [{ CLAUDE_CONFIG_DIR: `${U}/.claude` }, "a variable outside the harness's"],
        [{ CLAUDE_CODE_DISABLE_CLAUDE_MDS: "1" }, "a variable outside the harness's"],
        [{ BASH_DEFAULT_TIMEOUT_MS: "120000" }, "a variable outside the harness's"],
        [{ CLAUDE_SECURESTORAGE_CONFIG_DIR: "/x" }, "a variable that never passes"],
        [{ ANTHROPIC_API_KEY: "k" }, "a secret"],
        // Named in `NEVER_IN_SESSION` since plan 7E Decision 5.
        [{ OPENAI_API_KEY: "k" }, "a variable that never passes"],
        [{ CLAUDE_CODE_OAUTH_TOKEN: "t" }, "a variable that never passes"],
        [{ SSH_AUTH_SOCK: "/run/ssh" }, "a variable that never passes"],
        [{ FIN_CALL_IDEM: "1" }, "a variable that never passes"],
      ] as const) {
        const r = await refusal(box, plant, env);
        expect(r, JSON.stringify(env)).toEqual({ code: "SANDBOX_ENV", name: Object.keys(env)[0], reason });
      }
      expect(existsSync(marker)).toBe(false);
      // Codex has none of Claude Code's names.
      return undefined;
    });
    await within(openSessionSandbox(session("codex"), "codex", deps()), async (box) => {
      expect(await refusal(box, ["/bin/true"], { DISABLE_AUTOUPDATER: "1" })).toEqual({ code: "SANDBOX_ENV", name: "DISABLE_AUTOUPDATER", reason: "a variable outside the harness's" });
    });
    // A secret is refused even when a harness would list it (the contract's own rule).
    const env = { ...(await within(openSessionSandbox(session("claudeCode"), "claudeCode", deps()), async (b) => b.env)) };
    for (const k of ["ANTHROPIC_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN", ...NEVER_IN_SESSION]) {
      expect(() => assertSessionEnv({ ...env, [k]: "x" }, { id: SESSION_ID, harness: "claudeCode" }, { extra: [...CLAUDE_CODE_ENV, k] }), k).toThrow(/the session environment is wrong/);
    }
  });

  test("spawn_env_cannot_override_session_names", async () => {
    await within(openSessionSandbox(session("claudeCode"), "claudeCode", deps()), async (box) => {
      const names = [...sessionKeys("claudeCode")];
      for (const k of ["FIN_CREDENTIAL", "FIN_SERVER", "FIN_SESSION", "FIN_PROJECT_DIR", "TMPDIR", "GIT_CONFIG_GLOBAL", "GIT_CONFIG_NOSYSTEM", "GIT_CONFIG_COUNT", "GIT_CONFIG_VALUE_0", "GNUPGHOME", "HOME"]) {
        expect(names, k).toContain(k);
      }
      // No session has the CLI's home variable or the store variable (plan 7D Task 19).
      for (const k of ["CLAUDE_CONFIG_DIR", "CLAUDE_SECURESTORAGE_CONFIG_DIR", "CODEX_HOME"]) expect(names, k).not.toContain(k);
      for (const k of names) {
        // Another value, and even the sandbox's own: a process never names a session variable.
        for (const v of ["/elsewhere", box.env[k]!]) {
          expect(await refusal(box, ["/bin/true"], { [k]: v }), `${k}=${v}`).toEqual({ code: "SANDBOX_ENV", name: k, reason: "a session variable" });
        }
      }
    });
  });

  test("fin_call_per_spawn", async () => {
    // Claude Code's calls run in its own `Bash` since 7D Task 20: a `FIN_CALL` is no name of its.
    await within(openSessionSandbox(session("claudeCode"), "claudeCode", deps()), async (box) => {
      expect(await refusal(box, ["/bin/true"], { FIN_CALL: "01CALLA" })).toEqual({ code: "SANDBOX_ENV", name: "FIN_CALL", reason: "a variable outside the harness's" });
    });
    for (const harness of ["codex", "fake"] as const) {
      await within(openSessionSandbox(session(harness), harness, deps()), async (box) => {
        expect(box.env.FIN_CALL).toBeUndefined();
        // Each process its own call id; one started without one has none.
        const [a, b, none] = await Promise.all([run(box, printEnv("FIN_CALL"), { FIN_CALL: "01CALLA" }), run(box, printEnv("FIN_CALL"), { FIN_CALL: "01CALLB" }), run(box, printEnv("FIN_CALL"))]);
        expect([a.stdout.trim(), b.stdout.trim(), none.stdout.trim()]).toEqual(["FIN_CALL=01CALLA", "FIN_CALL=01CALLB", "FIN_CALL=-"]);
        expect(box.env.FIN_CALL).toBeUndefined();
        // A call id as `fin` takes it (`agent/reach.ts`), nothing else.
        for (const v of ["", "a b", "a/b", "../x", "x".repeat(129), "a\nb", "é"]) {
          expect(await refusal(box, ["/bin/true"], { FIN_CALL: v }), JSON.stringify(v)).toEqual({ code: "SANDBOX_ENV", name: "FIN_CALL", reason: "a wrong value" });
        }
      });
    }
  });

  test("spawn_env_values_checked", async () => {
    const flags = ["DISABLE_AUTOUPDATER", "CLAUDE_CODE_DISABLE_BACKGROUND_TASKS"];
    await within(openSessionSandbox(session("claudeCode"), "claudeCode", deps()), async (box) => {
      const tmpDir = box.cliTmp!;
      // Plan 7D Decision 5's values (as amended 2026-11-29, #189: `TMPDIR` itself is refused), and a call id as `fin` takes it (`agent/reach.ts`).
      const good: Record<string, string> = { CLAUDE_CODE_TMPDIR: tmpDir, ...Object.fromEntries(flags.map((k) => [k, "1"])) };
      const r = await run(box, printEnv(...Object.keys(good)), good);
      expect(r.code, r.stderr).toBe(0);
      expect(lines(r.stdout)).toEqual(good);
      const bad: Array<readonly [string, string]> = [
        ["CLAUDE_CODE_TMPDIR", "/tmp"],
        ["CLAUDE_CODE_TMPDIR", box.env.TMPDIR!],
        ["CLAUDE_CODE_TMPDIR", join(tmpDir, "x")],
        ["CLAUDE_CODE_TMPDIR", `${tmpDir}/`],
        ["CLAUDE_CODE_TMPDIR", ""],
        ...flags.flatMap((k) => ["0", "true", "", " 1", "1\n", "01"].map((v) => [k, v] as const)),
        // Git Bash (AM-14): only `finisherd`'s own value, an existing `bash.exe` (none here).
        ["CLAUDE_CODE_GIT_BASH_PATH", "/usr/bin/bash.exe"],
      ];
      for (const [k, v] of bad) {
        expect(await refusal(box, ["/bin/true"], { ...good, [k]: v }), `${k}=${JSON.stringify(v)}`).toEqual({ code: "SANDBOX_ENV", name: k, reason: "a wrong value" });
        // The contract itself, as an adapter calls it on a launch environment.
        expect(() => assertSessionEnv({ ...box.env, ...good, [k]: v }, { id: SESSION_ID, harness: "claudeCode" }, { extra: CLAUDE_CODE_ENV }), `${k}=${JSON.stringify(v)}`).toThrow(/a wrong value/);
      }
      expect(() => assertSessionEnv({ ...box.env, ...good }, { id: SESSION_ID, harness: "claudeCode" }, { extra: CLAUDE_CODE_ENV, expect: box.env })).not.toThrow();
      // A toolchain root the sandbox did not name is not the sandbox's value (re-review round 3).
      if (!WIN) {
        expect(() => assertSessionEnv({ ...box.env, ...good, VOLTA_HOME: "/elsewhere" }, { id: SESSION_ID, harness: "claudeCode" }, { extra: CLAUDE_CODE_ENV, expect: box.env })).toThrow(/not the sandbox's value/);
      }
      // A name in another case is the same variable on Windows: a session name, a name that
      // never passes, or not the harness's exact name.
      for (const [k, reason] of [
        ["fin_session", "a session variable"],
        ["Fin_Credential", "a session variable"],
        ["Claude_Securestorage_Config_Dir", "a variable that never passes"],
        ["claude_config_dir", "a variable outside the harness's"],
        ["tmpdir", "a session variable"],
        ["Path", "a variable outside the harness's"],
        ["claude_code_oauth_token", "a variable that never passes"],
        ["Ssh_Auth_Sock", "a variable that never passes"],
        ["fin_call_idem", "a variable that never passes"],
        ["anthropic_api_key", "a secret"],
        ["fin_call", "a variable outside the harness's"],
        ["disable_autoupdater", "a variable outside the harness's"],
      ] as const) {
        expect(await refusal(box, ["/bin/true"], { [k]: "1" }), k).toEqual({ code: "SANDBOX_ENV", name: k, reason });
        expect(() => assertSpawnEnv({ [k]: "1" }, { id: SESSION_ID, harness: "claudeCode" }, "win32"), k).toThrow(new RegExp(reason));
      }
      // Empty values are refused (O4), the flags' alike (the call id's under `fake` below).
      for (const k of [...flags, "CLAUDE_CODE_TMPDIR"]) {
        expect((await refusal(box, ["/bin/true"], { [k]: "" })).reason, k).toBe("a wrong value");
      }
    });
    // Any harness's call id is checked; a host sandbox's too.
    await within(openSessionSandbox(session("fake"), "fake", deps()), async (box) => {
      expect(await refusal(box, ["/bin/true"], { FIN_CALL: "" })).toEqual({ code: "SANDBOX_ENV", name: "FIN_CALL", reason: "a wrong value" });
    });
    await within(openHostSandbox("probe", "claudeCode", deps()), async (box) => {
      expect(await refusal(box, ["/bin/true"], { CLAUDE_CODE_TMPDIR: "/tmp" })).toEqual({ code: "SANDBOX_ENV", name: "CLAUDE_CODE_TMPDIR", reason: "a wrong value" });
      expect(await refusal(box, ["/bin/true"], { claude_securestorage_config_dir: "/x" })).toEqual({ code: "SANDBOX_ENV", name: "claude_securestorage_config_dir", reason: "a variable that never passes" });
      expect((await run(box, printEnv("CLAUDE_CODE_TMPDIR"), { CLAUDE_CODE_TMPDIR: box.cliTmp! })).stdout.trim()).toBe(`CLAUDE_CODE_TMPDIR=${box.cliTmp}`);
    });
  });
});

/** The host sandboxes' directories in server data, and their workspaces in the host project folder. */
const hostDirs = (d: SessionSandboxDeps) => {
  const workspaces = join(hostProjectDir(d.hostRoot!, d.serverData), "workspace");
  return [
    ...(existsSync(join(d.serverData, "agents")) ? readdirSync(join(d.serverData, "agents")).filter((n) => n.startsWith("host-")) : []),
    ...(existsSync(workspaces) ? readdirSync(workspaces) : []),
  ];
};

describe("the host sandbox (detection and the probe)", () => {
  test("host_sandbox_has_no_credential_no_project_no_cli_home", async () => {
    const d = deps();
    await within(openHostSandbox("probe", "claudeCode", d), async (box) => {
      expect(box.mode).toBe("direct");
      expect(box.warning).toMatchObject({ code: "SANDBOX_DISABLED", details: { profile: "agent", reason: "profileNotReady" } });
      // The environment: no connection to the server, no session, no credential, no project,
      // no home or store variable (plan 7D Task 19); temp and `HOME` are the host directory's.
      for (const k of ["FIN_SERVER", "FIN_SESSION", "FIN_CREDENTIAL", "FIN_PROJECT_DIR", "CLAUDE_SECURESTORAGE_CONFIG_DIR", "CLAUDE_CONFIG_DIR"]) expect(box.env[k], k).toBeUndefined();
      const agents = join(d.serverData, "agents");
      const [id] = readdirSync(agents);
      expect(id).toMatch(/^host-[0-9A-Z]{26}$/);
      const dir = join(agents, id!);
      // The probe's has no CLI home at all (and no `cliHome` rule).
      expect(box.cliHome).toBeUndefined();
      expect(box.env.TMPDIR).toBe(join(dir, "tmp"));
      expect(box.env.GIT_CONFIG_GLOBAL).toBe(join(dir, "git", "config"));
      // The explicit host variant of the contract: it passes, and each session name fails it.
      const host = { id: id!, harness: "claudeCode" as const };
      expect(() => assertSessionEnv(box.env, host, { host: true, expect: box.env })).not.toThrow();
      expect(() => assertSessionEnv(box.env, host)).toThrow(/a missing variable/);
      for (const k of ["FIN_CREDENTIAL", "FIN_SESSION", "FIN_PROJECT_DIR", "FIN_SERVER"]) {
        expect(() => assertSessionEnv({ ...box.env, [k]: join(dir, "x") }, host, { host: true }), k).toThrow(/a session variable in a host sandbox/);
      }
      expect(() => assertSessionEnv({ ...box.env, CLAUDE_SECURESTORAGE_CONFIG_DIR: "/x" }, host, { host: true })).toThrow(/a variable that never passes/);
      expect(() => assertSessionEnv({ ...box.env, CLAUDE_CONFIG_DIR: "/x" }, host, { host: true })).toThrow(/a CLI home variable outside the CLI process/);
      // The probe's spawn never runs on the CLI's home.
      expect((await refusal(box, ["/bin/true"], undefined, true)).reason).toBe("noCliHome");
      // The directories: no credential, no store link, nothing made under `providers/`.
      expect(existsSync(join(dir, "credential.json"))).toBe(false);
      expect(readdirSync(join(dir, "provider"))).toEqual([]);
      expect(existsSync(join(d.serverData, "providers"))).toBe(false);
      // The workspace is an empty throwaway folder `workspace/<id>` of the server's one host
      // project folder: in no project, outside server data.
      expect(readdirSync(box.workspace)).toEqual([]);
      expect(box.workspace).toBe(join(hostProjectDir(d.hostRoot!, d.serverData), "workspace", id!));
      expect(relative(d.serverData, box.workspace).startsWith("..")).toBe(true);
      expect(box.workspace.startsWith(join(tmp, "P") + sep)).toBe(false);
      // What a process there sees, and that it cannot be handed a session name either.
      const r = await run(box, printEnv("FIN_CREDENTIAL", "FIN_SESSION", "FIN_PROJECT_DIR", "CLAUDE_SECURESTORAGE_CONFIG_DIR", "CLAUDE_CONFIG_DIR", "DISABLE_AUTOUPDATER"), { DISABLE_AUTOUPDATER: "1" });
      expect(lines(r.stdout)).toEqual({ FIN_CREDENTIAL: "-", FIN_SESSION: "-", FIN_PROJECT_DIR: "-", CLAUDE_SECURESTORAGE_CONFIG_DIR: "-", CLAUDE_CONFIG_DIR: "-", DISABLE_AUTOUPDATER: "1" });
      for (const k of ["CLAUDE_SECURESTORAGE_CONFIG_DIR", "FIN_CREDENTIAL", "CLAUDE_CONFIG_DIR"]) {
        expect((await refusal(box, ["/bin/true"], { [k]: "/x" })).code, k).toBe("SANDBOX_ENV");
      }
    });
  });

  test("host_sandbox_has_throwaway_home", async () => {
    // `$HOME/.config/anthropic/*` and the like can sign a CLI in: a host sandbox's `HOME` is its
    // own empty directory `tmp/home`, never the server's. So is a Claude Code session's (7D
    // Decision 5, Task 0 signed in) and a Codex session's (plan 7E Decision 5); a fake one keeps the server's.
    const d = deps();
    await within(openHostSandbox("probe", "claudeCode", d), async (box) => {
      const [id] = readdirSync(join(d.serverData, "agents"));
      const home = join(d.serverData, "agents", id!, "tmp", "home");
      expect(box.env.HOME).toBe(home);
      if (WIN) expect(box.env.USERPROFILE).toBe(home);
      expect(readdirSync(home)).toEqual([]);
      expect(lines((await run(box, printEnv("HOME"))).stdout)).toEqual({ HOME: home });
      const host = { id: id!, harness: "claudeCode" as const };
      expect(() => assertSessionEnv(box.env, host, { host: true, expect: box.env })).not.toThrow();
      expect(() => assertSessionEnv({ ...box.env, HOME: U }, host, { host: true })).toThrow(/not the session's own path/);
      const { HOME: _, ...homeless } = box.env;
      expect(() => assertSessionEnv(homeless, host, { host: true })).toThrow(/a missing variable/);
      // A process cannot be handed another.
      expect((await refusal(box, ["/bin/true"], { HOME: U })).code).toBe("SANDBOX_ENV");
    });
    await within(openHostSandbox("detect", "claudeCode", d), async (box) => {
      expect(box.env.HOME).toMatch(/[\\/]tmp[\\/]home$/);
    });
    await within(openSessionSandbox(session("claudeCode"), "claudeCode", d), async (box) => {
      const home = join(d.serverData, "agents", SESSION_ID, "tmp", "home");
      expect(box.env.HOME).toBe(home);
      if (WIN) expect(box.env.USERPROFILE).toBe(home);
      else expect(box.env.SHELL).toMatch(/^\/bin\/(ba)?sh$/);
      expect(readdirSync(home)).toEqual([]);
      expect(lines((await run(box, printEnv("HOME"))).stdout)).toEqual({ HOME: home });
    });
    if (!WIN) {
      await within(openSessionSandbox(session("codex"), "codex", d), async (box) => {
        expect(box.env.HOME).toBe(join(d.serverData, "agents", SESSION_ID, "tmp", "home"));
        expect(box.env.SHELL).toMatch(/^\/bin\/(ba)?sh$/);
      });
      await within(openSessionSandbox(session("fake"), "fake", d), async (box) => {
        expect(box.env.HOME).toBe(U);
        expect(box.env.SHELL).toBeUndefined();
      });
    }
  });

  test.skipIf(WIN)("host_sandbox_uses_launcher_when_enforced", async () => {
    // A launcher that records its request (descriptor 3) and runs the program: what the host
    // sandbox hands `fin-sandbox-exec`.
    const stub = join(tmp, "launcher.sh");
    const request = join(tmp, "request.json");
    writeFileSync(stub, `#!/bin/sh\ncat <&3 > '${request}'\nshift 3\nexec "$@"\n`, { mode: 0o755 });
    const d = deps({ status: ENFORCED_STUB, launcher: () => stub });
    await within(openHostSandbox("probe", "claudeCode", d), async (box) => {
      expect(box.mode).toBe("launcher");
      expect(box.warning).toBeUndefined();
      expect(await run(box, ["/bin/echo", "ran"])).toMatchObject({ code: 0, stdout: "ran\n" });
      const req = JSON.parse(readFileSync(request, "utf8")) as { profile: string; input: Record<string, unknown> };
      expect(req.profile).toBe("agent");
      const id = String(req.input.sessionId);
      expect(id).toMatch(/^host-/);
      // No sign-in store, no `fin` endpoint (so no listener), no shared workspace, no libraries;
      // the project is the empty throwaway folder whose workspace the process started in.
      expect(req.input.cliHome).toBeUndefined();
      expect(req.input.fin).toBeUndefined();
      expect(req.input.sharedDir).toBeUndefined();
      expect(req.input.libraryRoots).toEqual([]);
      expect(req.input.mode).toBe("plan");
      expect(req.input.sessionDir).toBe(join(d.serverData, "agents", id));
      expect(req.input.workspaceDir).toBe(box.workspace);
      expect(req.input.workspaceDir).toBe(join(String(req.input.projectDir), "workspace", id));
      expect(String(req.input.projectDir).startsWith(d.hostRoot!)).toBe(true);
    });
    // The same mode rules as a session: Landlock off runs the launcher (F2), a profile not
    // ready runs directly with the warning, an unavailable one opens nothing.
    await within(openHostSandbox("detect", "codex", deps({ status: withAgent({ kind: "disabled", reason: "landlockDisabled" }), launcher: () => stub })), async (box) => {
      expect(box.mode).toBe("launcher");
      expect(box.warning).toMatchObject({ code: "SANDBOX_DISABLED", details: { reason: "landlockDisabled" } });
    });
    const u = deps({ status: withAgent({ kind: "unavailable", need: "kernel ≥ 6.2" }) });
    const refused = await Effect.runPromiseExit(Effect.scoped(openHostSandbox("detect", "claudeCode", u)));
    expect(Exit.isFailure(refused) && JSON.stringify(refused.cause)).toMatch(/SANDBOX_UNAVAILABLE/);
    expect(hostDirs(u)).toEqual([]);
    // Under the real launcher, where the `agent` profile is enforced here: the host directory's
    // provider folder is written, server data's other files are not read.
    const m = sandboxStatus().agent;
    if (m.kind !== "enforced" || !existsSync(resolveSandboxExecPath())) {
      expect(require, `FIN_REQUIRE_LANDLOCK=1 but the agent profile is ${JSON.stringify(m)}`).toBe(false);
      return;
    }
    const { status: _stub, ...real } = deps();
    mkdirSync(join(real.serverData, "auth"), { recursive: true });
    writeFileSync(join(real.serverData, "auth", "local.key"), "secret");
    await within(openHostSandbox("probe", "claudeCode", real), async (box) => {
      expect(box.mode).toBe("launcher");
      const write = await run(box, ["/bin/sh", "-c", 'echo hi > "$TMPDIR/x" && cat "$TMPDIR/x" && pwd']);
      expect(write.code, write.stderr).toBe(0);
      expect(write.stdout).toBe(`hi\n${box.workspace}\n`);
      const key = await run(box, ["/bin/cat", join(real.serverData, "auth", "local.key")]);
      expect(key.code).not.toBe(0);
      expect(key.stdout).toBe("");
    });
  });

  test("host_dir_removed_at_close", async () => {
    const d = deps();
    const scope = await Effect.runPromise(Scope.make());
    const box = await Effect.runPromise(Scope.provide(scope)(openHostSandbox("detect", "claudeCode", d)));
    // Its own `provider/` (no CLI uses it, plan 7D Task 19).
    writeFileSync(join(box.env.TMPDIR!, "..", "provider", "settings.json"), "{}");
    writeFileSync(join(box.workspace, "left.txt"), "x");
    const child = await Effect.runPromise(box.spawn([process.execPath, "-e", "setTimeout(() => {}, 300000)"], { cwd: box.workspace, stdio: "pipe" }));
    expect(hostDirs(d)).toHaveLength(2);
    await Effect.runPromise(Scope.close(scope, Exit.void));
    // Its processes are killed as a session's are, then both folders go.
    expect(await child.exited).toEqual({ code: null, signal: "SIGKILL" });
    expect(hostDirs(d)).toEqual([]);
    expect(existsSync(box.workspace)).toBe(false);
    // A closed host sandbox starts nothing more.
    // (`/bin/sh`, which every Unix has, in the workspace, so only the closed guard can refuse it.)
    const closed = await Effect.runPromiseExit(box.spawn(["/bin/sh", "-c", "true"], { cwd: box.workspace, stdio: "pipe" }));
    expect(Exit.isFailure(closed)).toBe(true);
    expect(JSON.stringify(Exit.isFailure(closed) ? closed.cause : null)).toContain('"code":"SESSION_INTERRUPTED"');
    // Two at once never share a directory.
    await within(openHostSandbox("detect", "claudeCode", d), (a) =>
      within(openHostSandbox("probe", "claudeCode", d), async (b) => {
        expect(a.env.TMPDIR).not.toBe(b.env.TMPDIR);
        expect(a.workspace).not.toBe(b.workspace);
      }),
    );
    expect(hostDirs(d)).toEqual([]);
  });

  test.skipIf(WIN)("the_cli_process_is_granted_only_its_home_beyond_the_shells (owner 2026-11-15, two layers)", async () => {
    // Layer 1: under the launcher a session's Claude Code process gets the input every process of
    // the session gets, plus its CLI home (the config dir, its state paths on this OS, the
    // Anthropic store the child resolves), and nothing else; Finisher's shell gets no home.
    const stub = join(tmp, "launcher.sh");
    const request = join(tmp, "request.json");
    writeFileSync(stub, `#!/bin/sh\ncat <&3 > '${request}'\nshift 3\nexec "$@"\n`, { mode: 0o755 });
    const read = () => (JSON.parse(readFileSync(request, "utf8")) as { profile: string; input: Record<string, unknown> });
    await within(openSessionSandbox(session("claudeCode"), "claudeCode", deps({ status: ENFORCED_STUB, launcher: () => stub, agentListener: async () => "tcp:127.0.0.1:9" })), async (box) => {
      expect(box.mode).toBe("launcher");
      expect(unconfinedOf(box)).toBe(false);
      await collect(await Effect.runPromise(box.spawn(["/bin/true"], { cwd: box.workspace, stdio: "pipe", cliHome: true })));
      const cli = read();
      await run(box, ["/bin/true"]);
      const shell = read();
      expect(cli.profile).toBe("agent");
      expect(shell.input.cliHome).toBeUndefined();
      const { cliHome: granted, ...rest } = cli.input;
      expect(rest).toEqual(shell.input);
      expect(granted).toEqual([cliHome(), ...(await grantedPaths())]);
      // Confined, the guard is the home's own: its roots are the grant's, as written and resolved.
      expect(box.cliHome?.own?.roots).toEqual(expect.arrayContaining(granted as string[]));
    });
  });

  test.skipIf(WIN)("probe_host_sandbox_never_has_store", async () => {
    const stub = join(tmp, "launcher.sh");
    const request = join(tmp, "request.json");
    writeFileSync(stub, `#!/bin/sh\ncat <&3 > '${request}'\nshift 3\nexec "$@"\n`, { mode: 0o755 });
    const d = deps({ status: ENFORCED_STUB, launcher: () => stub });
    for (const harness of ["claudeCode", "fake", "codex"] as const) {
      await within(openHostSandbox("probe", harness, d), async (box) => {
        expect(box.env.CLAUDE_SECURESTORAGE_CONFIG_DIR).toBeUndefined();
        const r = await run(box, printEnv("CLAUDE_SECURESTORAGE_CONFIG_DIR"));
        expect(r.stdout.trim()).toBe("CLAUDE_SECURESTORAGE_CONFIG_DIR=-");
        const req = JSON.parse(readFileSync(request, "utf8")) as { input: Record<string, unknown> };
        expect(req.input.cliHome, harness).toBeUndefined();
        // No link to a store in its provider directory either.
        expect(readdirSync(join(String(req.input.sessionDir), "provider")), harness).toEqual([]);
        const host = { id: String(req.input.sessionId), harness };
        expect(() => assertSessionEnv(box.env, host, { host: true, expect: box.env })).not.toThrow();
      });
    }
    expect(existsSync(join(d.serverData, "providers"))).toBe(false);
  });

  test.skipIf(WIN)("detect_host_has_cli_home", async () => {
    // Plan 7D Task 19 (spec §8.6.3): detection's CLI process runs `auth status` on the user's
    // own home: its spawn (`cliHome`) gets `finisherd`'s `HOME` and `CLAUDE_CONFIG_DIR` and the
    // grant; any other process of the host sandbox has neither.
    const stub = join(tmp, "launcher.sh");
    const request = join(tmp, "request.json");
    writeFileSync(stub, `#!/bin/sh\ncat <&3 > '${request}'\nshift 3\nexec "$@"\n`, { mode: 0o755 });
    const d = deps({ status: ENFORCED_STUB, launcher: () => stub });
    await within(openHostSandbox("detect", "claudeCode", d), async (box) => {
      expect(box.mode).toBe("launcher");
      expect(box.cliHome?.roots).toContain(cliHome());
      const cli = await collect(await Effect.runPromise(box.spawn(printEnv("HOME", "CLAUDE_CONFIG_DIR", "CLAUDE_SECURESTORAGE_CONFIG_DIR"), { cwd: box.workspace, stdio: "pipe", cliHome: true })));
      expect(lines(cli.stdout)).toEqual({ HOME: U, CLAUDE_CONFIG_DIR: cliHome(), CLAUDE_SECURESTORAGE_CONFIG_DIR: "-" });
      const req = JSON.parse(readFileSync(request, "utf8")) as { input: Record<string, unknown> };
      expect(req.input.cliHome).toEqual([cliHome(), ...(await grantedPaths())]);
      expect(req.input.fin).toBeUndefined();
      expect(req.input.signInStore).toBeUndefined();
      // The same sandbox's other process: the throwaway home, no variable, no grant.
      const other = await run(box, printEnv("HOME", "CLAUDE_CONFIG_DIR"));
      expect(lines(other.stdout)).toEqual({ HOME: box.env.HOME, CLAUDE_CONFIG_DIR: "-" });
      expect((JSON.parse(readFileSync(request, "utf8")) as { input: Record<string, unknown> }).input.cliHome).toBeUndefined();
      // A process cannot name the home itself.
      expect(await refusal(box, ["/bin/true"], { CLAUDE_CONFIG_DIR: cliHome() })).toEqual({ code: "SANDBOX_ENV", name: "CLAUDE_CONFIG_DIR", reason: "a variable outside the harness's" });
    });
    // Without `CLAUDE_CONFIG_DIR` (`~/.claude` + `~/.claude.json`): no grant is written on Linux
    // or macOS (owner question O5: the CLI rewrites `~/.claude.json` by rename in `$HOME`), so
    // the CLI process alone starts `direct`; every other process stays under the launcher with
    // the home denied (review 7D-1 S1), and the warning names why.
    const { CLAUDE_CONFIG_DIR: _c, ...noVar } = parent();
    await within(openHostSandbox("detect", "claudeCode", deps({ status: ENFORCED_STUB, launcher: () => stub, parent: noVar })), async (box) => {
      expect(box.mode).toBe("launcher");
      expect(box.status.kind).toBe("enforced");
      expect(box.cliUnconfined).toBe("O5");
      expect(unconfinedOf(box)).toBe("cli");
      expect(box.warning).toMatchObject({ code: "SANDBOX_DISABLED", details: { profile: "agent", reason: "cliHomeNotGranted", cliHome: "notGranted", question: "O5" } });
      expect(box.warning?.fix).not.toMatch(/CLAUDE_CONFIG_DIR for finisherd and sign/);
      // The rule guards every known CLI home and state path, the session's own first (review 7D-3 S1).
      // The Anthropic stores and Claude's state paths as the union of every OS's (review 7D opus-r3 B2, PC run at 3963230d).
      // As written, each with its resolved spelling, which differs: the home is a link (#265).
      const own = [`${U}/.claude`, `${U}/.claude.json`, `${U}/.codex`];
      const resolved = await Promise.all(own.map((p) => resolveNearest(p)));
      const aliases = resolved.filter((r, i) => r !== own[i]);
      if (!WIN) expect(resolved).toEqual(own.map((p) => p.replace(join(U_BASE, "u"), join(U_BASE, "real"))));
      expect(box.cliHome?.roots.filter((r) => !aliases.includes(r)).slice(0, 3)).toEqual(own);
      expect(box.cliHome?.roots).toEqual(expect.arrayContaining(resolved));
      expect(box.cliHome?.roots).toEqual(expect.arrayContaining([`${U}/.config/anthropic`, `${U}/.config/anthropic/credentials/federation`, `${U}/AppData/Roaming/Anthropic`, `${U}/.cache/claude-cli-nodejs`, `${U}/.local/state/claude`, `${U}/Library/Caches/claude-cli-nodejs`, `${U}/AppData/Local/claude-cli-nodejs/Log`]));
      expect([...(box.cliHome?.prefixes ?? [])].sort()).toEqual([...new Set([`${U}/.claude.json`, resolved[1]])].sort());
      rmSync(request, { force: true });
      const cli = await collect(await Effect.runPromise(box.spawn(printEnv("HOME", "CLAUDE_CONFIG_DIR"), { cwd: box.workspace, stdio: "pipe", cliHome: true })));
      expect(lines(cli.stdout)).toEqual({ HOME: U, CLAUDE_CONFIG_DIR: "-" });
      // Started without the launcher: no policy request was written for it.
      expect(existsSync(request)).toBe(false);
      const other = await run(box, printEnv("HOME"));
      expect(lines(other.stdout)).toEqual({ HOME: box.env.HOME });
      const req = JSON.parse(readFileSync(request, "utf8")) as { input: Record<string, unknown> };
      expect(req.input.cliHome).toBeUndefined();
    });
    // Codex: its own home, and the same CLI-only rule.
    await within(openHostSandbox("detect", "codex", deps({ status: ENFORCED_STUB, launcher: () => stub })), async (box) => {
      expect(box.mode).toBe("launcher");
      await collect(await Effect.runPromise(box.spawn(["/bin/sh", "-c", "true"], { cwd: box.workspace, stdio: "pipe", cliHome: true })));
      const req = JSON.parse(readFileSync(request, "utf8")) as { input: Record<string, unknown> };
      // Resolved, as the grant's paths (#265).
      expect(req.input.cliHome).toEqual([await resolveNearest(`${U}/.codex`)]);
    });
    expect(existsSync(join(d.serverData, "providers"))).toBe(false);
    // Under the real launcher: the CLI process reads and writes its home, another process not.
    const m = sandboxStatus().agent;
    if (m.kind !== "enforced" || !existsSync(resolveSandboxExecPath())) {
      expect(require, `FIN_REQUIRE_LANDLOCK=1 but the agent profile is ${JSON.stringify(m)}`).toBe(false);
      return;
    }
    const { status: _stub, launcher: _l, ...real } = d;
    writeFileSync(join(cliHome(), ".credentials.json"), "{}");
    writeFileSync(join(cliHome(), ".claude.json"), '{"oauthAccount":{}}');
    await within(openHostSandbox("detect", "claudeCode", real), async (box) => {
      expect(box.mode).toBe("launcher");
      const sh = (cmd: string, cli: boolean) => Effect.runPromise(box.spawn(["/bin/sh", "-c", cmd], { cwd: box.workspace, stdio: "pipe", ...(cli ? { cliHome: true as const } : {}) })).then(collect);
      const read = await sh('cat "$CLAUDE_CONFIG_DIR/.claude.json" && echo x > "$CLAUDE_CONFIG_DIR/.claude.json.tmp.1" && mv "$CLAUDE_CONFIG_DIR/.claude.json.tmp.1" "$CLAUDE_CONFIG_DIR/.claude.json"', true);
      expect(read.code, read.stderr).toBe(0);
      expect(read.stdout).toBe('{"oauthAccount":{}}');
      expect(readFileSync(join(cliHome(), ".claude.json"), "utf8")).toBe("x\n");
      const other = await sh(`cat '${join(cliHome(), ".credentials.json")}'`, false);
      expect(other.code).not.toBe(0);
    });
  });

  test.skipIf(WIN)("host_project_folder_stable_and_private", async () => {
    const d = deps();
    const folder = hostProjectDir(d.hostRoot!, d.serverData);
    expect(folder.startsWith(d.hostRoot! + sep)).toBe(true);
    expect(relative(d.serverData, folder).startsWith("..")).toBe(true);
    // One per server: another server's data has another folder.
    expect(hostProjectDir(d.hostRoot!, join(tmp, "data2"))).not.toBe(folder);
    const seen = new Set<string>();
    for (const purpose of ["detect", "probe", "probe"] as const) {
      await within(openHostSandbox(purpose, "claudeCode", d), async (box) => {
        seen.add(box.env.TMPDIR!);
        expect(box.workspace.startsWith(join(folder, "workspace") + sep)).toBe(true);
        expect(statSync(folder).mode & 0o777).toBe(0o700);
      });
    }
    // The same folder each time (one AppContainer profile on Windows), each open its own workspace.
    expect(seen.size).toBe(3);
    expect(readdirSync(folder)).toEqual(["workspace"]);
    expect(readdirSync(join(folder, "workspace"))).toEqual([]);
    // Made private again.
    chmodSync(folder, 0o755);
    await within(openHostSandbox("probe", "claudeCode", d), async () => expect(statSync(folder).mode & 0o777).toBe(0o700));
    // A link or a file planted at its name is refused, never followed; nothing is left behind.
    const elsewhere = join(tmp, "elsewhere");
    mkdirSync(elsewhere);
    rmSync(folder, { recursive: true });
    for (const plant of [() => symlinkSync(elsewhere, folder), () => writeFileSync(folder, "x")]) {
      plant();
      const refused = await Effect.runPromiseExit(Effect.scoped(openHostSandbox("probe", "claudeCode", d)));
      expect(Exit.isFailure(refused) && JSON.stringify(refused.cause)).toMatch(/SANDBOX_UNAVAILABLE/);
      expect(readdirSync(join(d.serverData, "agents")).filter((n) => n.startsWith("host-"))).toEqual([]);
      expect(readdirSync(elsewhere)).toEqual([]);
      rmSync(folder);
    }
  });

  test("host_sandboxes_swept_at_start", async () => {
    const d = deps();
    const agents = join(d.serverData, "agents");
    // What a crash leaves: open host sandboxes, never closed.
    const scope = await Effect.runPromise(Scope.make());
    for (const p of ["detect", "probe"] as const) await Effect.runPromise(Scope.provide(scope)(openHostSandbox(p, "claudeCode", d)));
    mkdirSync(join(agents, SESSION_ID, "tmp"), { recursive: true });
    mkdirSync(join(agents, "host-notanid"));
    const other = hostProjectDir(d.hostRoot!, join(tmp, "data2"));
    mkdirSync(other, { mode: 0o700 });
    const folder = hostProjectDir(d.hostRoot!, d.serverData);
    expect(existsSync(folder)).toBe(true);
    await sweepHostSandboxes(d.serverData, { hostRoot: d.hostRoot! });
    // Every host directory and this server's host folder go; a session's, a name that is not a
    // host id and another server's folder stay.
    expect(readdirSync(agents).sort()).toEqual([SESSION_ID, "host-notanid"].sort());
    expect(existsSync(folder)).toBe(false);
    expect(existsSync(other)).toBe(true);
    await Effect.runPromise(Scope.close(scope, Exit.void));
    // Nothing to sweep is fine; a link at the folder's name goes, its target stays.
    await sweepHostSandboxes(join(tmp, "nothing"), { hostRoot: d.hostRoot! });
    if (!WIN) {
      const elsewhere = join(tmp, "elsewhere");
      mkdirSync(elsewhere);
      writeFileSync(join(elsewhere, "keep"), "x");
      symlinkSync(elsewhere, folder);
      await sweepHostSandboxes(d.serverData, { hostRoot: d.hostRoot! });
      expect(existsSync(folder)).toBe(false);
      expect(readdirSync(elsewhere)).toEqual(["keep"]);
    }
    // The server sweeps after the ACL broker's sweep and before anything listens (no host
    // sandbox is alive then).
    const main = readFileSync(new URL("../src/server.ts", import.meta.url), "utf8");
    const at = main.indexOf("sweepHostSandboxes(serverData");
    expect(at).toBeGreaterThan(main.indexOf("sweepAtStart(acl)"));
    expect(at).toBeLessThan(main.indexOf("new RemoteListener("));
    expect(main.indexOf("serveAgentListener(")).toBeGreaterThan(0);
    expect(at).toBeLessThan(main.indexOf("serveAgentListener("));
  });

  test("host_dirs_partial_creation_removed", async () => {
    const agents = join(tmp, "data", "agents");
    const id = "host-01ARZ3NDEKTSV4RRFFQ69G5FAV";
    // A directory where the git configuration file goes: the creation fails after the first folders.
    mkdirSync(join(agents, id, "git", "config"), { recursive: true });
    await expect(ensureHostDirs(agents, { id })).rejects.toThrow();
    expect(existsSync(join(agents, id))).toBe(false);
    const made = await ensureHostDirs(agents);
    expect(made.id).toMatch(/^host-[0-9A-Z]{26}$/);
    expect(made.dirs.dir).toBe(join(agents, made.id));
    await removeHostDirs(agents, made.id);
    expect(existsSync(made.dirs.dir)).toBe(false);
  });

  test("remove_host_dirs_only_host_ids", async () => {
    const agents = join(tmp, "data", "agents");
    mkdirSync(join(agents, SESSION_ID), { recursive: true });
    mkdirSync(join(tmp, "data", "host-01ARZ3NDEKTSV4RRFFQ69G5FAV"), { recursive: true });
    for (const id of [SESSION_ID, "shared", "host-", "host-x", "host-01arz3ndektsv4rrffq69g5fav", "host-01ARZ3NDEKTSV4RRFFQ69G5FAVX", `host-01ARZ3NDEKTSV4RRFFQ69G5FAV/../${SESSION_ID}`, "../host-01ARZ3NDEKTSV4RRFFQ69G5FAV", "host-01ARZ3NDEKTSV4RRFFQ69G5FA/"]) {
      await expect(removeHostDirs(agents, id), id).rejects.toThrow(/not a host sandbox's directory/);
    }
    expect(existsSync(join(agents, SESSION_ID))).toBe(true);
    expect(existsSync(join(tmp, "data", "host-01ARZ3NDEKTSV4RRFFQ69G5FAV"))).toBe(true);
  });
});

describe("the spawn gate (scripts/check-agent-spawn.mjs)", () => {
  test("spawn_gate_unchanged", async () => {
    const repo = fileURLToPath(new URL("../../../", import.meta.url));
    const gate = (await import(new URL("../../../scripts/check-agent-spawn.mjs", import.meta.url).href)) as {
      ALLOWED: Set<string>;
      THREADS_ONLY: Set<string>;
      checked: (p: string) => boolean;
      findings: (p: string, text: string) => string[];
    };
    // `sandbox.ts` stays the only spawner of `agent/` (beside our own `fin`'s two).
    expect([...gate.ALLOWED].sort()).toEqual(["apps/finisherd/src/agent/builtin/environment.ts", "apps/finisherd/src/agent/builtin/fin-tool.ts", "apps/finisherd/src/agent/sandbox.ts"]);
    // The path worker (#288) may start a thread, never a process: `worker_threads` only.
    expect([...gate.THREADS_ONLY].sort()).toEqual(["apps/finisherd/src/agent/path-worker-thread.ts", "apps/finisherd/src/agent/path-worker.ts"]);
    for (const f of gate.THREADS_ONLY) expect(gate.findings(f, 'import { spawn } from "node:child_process";\n'), f).toHaveLength(1);
    // Its helpers start nothing, and nothing the Claude Code adapter has does (whatever is there yet).
    const claude = join(repo, "apps/finisherd/src/agent/claude");
    const files = ["apps/finisherd/src/agent/sandbox-input.ts", "apps/finisherd/src/agent/sandbox-env.ts", "apps/finisherd/src/agent/session-dirs.ts", ...(existsSync(claude) ? readdirSync(claude, { recursive: true, encoding: "utf8" }).map((f) => `apps/finisherd/src/agent/claude/${f.split(sep).join("/")}`) : [])].filter((f) => /\.(?:[cm]?[jt]s|tsx)$/.test(f));
    for (const f of files) {
      expect(gate.checked(f), f).toBe(true);
      const text = readFileSync(join(repo, f), "utf8");
      expect(gate.findings(f, text), f).toEqual([]);
      expect(text, f).not.toMatch(/child_process/);
    }
  });
});

describe("the workspace captured at open (#374)", () => {
  test.skipIf(WIN)("a session sandbox keeps the workspace's real path and its configured spelling", async () => {
    const d = deps();
    // The user put `<project>/workspace` on another disk: a link.
    const elsewhere = join(tmp, "elsewhere");
    mkdirSync(elsewhere, { recursive: true });
    symlinkSync(elsewhere, join(tmp, "P", "workspace"), "dir");
    await within(openSessionSandbox(session("claudeCode"), "claudeCode", d), async (box) => {
      expect(box.workspace).toBe(join(elsewhere, SESSION_ID));
      expect(box.workspaceGiven).toBe(join(tmp, "P", "workspace", SESSION_ID));
    });
  });
});

// Plan 7C Task 20 decision B (#425): with the Linux `agent` row (forced by this file's
// `FIN_TEST_SANDBOX_READY=agent` until it is in `READY`, #551), what each harness's session
// sandbox confines on the real status and launcher (spec §25.3, §8.6.3). Linux only, and
// skipped unless the profile is enforced here (a failure under `FIN_REQUIRE_LANDLOCK=1`).
describe.runIf(process.platform === "linux")("each harness under the Linux agent row (#425)", () => {
  const real = () => {
    const s = sandboxStatus();
    if (s.agent.kind === "enforced") return s;
    expect(require, `FIN_REQUIRE_LANDLOCK=1 but the agent profile is ${JSON.stringify(s.agent)}`).toBe(false);
    return undefined;
  };

  test("codex: its app server and its commands start under the launcher", async ({ skip }) => {
    if (real() === undefined) return skip("the agent profile is not enforced here");
    await within(openSessionSandbox(session("codex"), "codex", deps({ status: sandboxStatus, agentListener: async () => "tcp:127.0.0.1:4711" })), async (box) => {
      expect(box.mode).toBe("launcher");
      expect(box.cliUnconfined).toBeUndefined();
      expect(unconfinedOf(box)).toBe(false);
      expect(box.warning).toBeUndefined();
      // `fin` reaches the server over the agent listener, not the socket.
      expect(box.env.FIN_SERVER).toBe("tcp:127.0.0.1:4711");
    });
  });

  test("claudeCode with CLAUDE_CONFIG_DIR: confined, the home granted", async ({ skip }) => {
    if (real() === undefined) return skip("the agent profile is not enforced here");
    await within(openSessionSandbox(session("claudeCode"), "claudeCode", deps({ status: sandboxStatus, agentListener: async () => "tcp:127.0.0.1:4711" })), async (box) => {
      expect(box.mode).toBe("launcher");
      expect(box.cliUnconfined).toBeUndefined();
      expect(unconfinedOf(box)).toBe(false);
      expect(box.cliHome?.roots).toContain(cliHome());
    });
  });

  test("claudeCode on the default home (O5): the CLI alone starts direct, cliHomeNotGranted", async ({ skip }) => {
    if (real() === undefined) return skip("the agent profile is not enforced here");
    const { CLAUDE_CONFIG_DIR: _c, ...noVar } = parent();
    await within(openSessionSandbox(session("claudeCode"), "claudeCode", deps({ status: sandboxStatus, agentListener: async () => "tcp:127.0.0.1:4711", parent: noVar })), async (box) => {
      expect(box.mode).toBe("launcher");
      expect(box.cliUnconfined).toBe("O5");
      expect(unconfinedOf(box)).toBe("cli");
      expect(box.warning).toMatchObject({ code: "SANDBOX_DISABLED", details: { profile: "agent", reason: "cliHomeNotGranted" } });
    });
  });
});
