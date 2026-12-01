// The session environment of spec §8.5 (plan 7C Task 11): `childEnv()` plus exactly the
// session's variables. `sessionEnv` builds it; `assertSessionEnv` is the contract a CLI
// adapter (7D, 7E) checks its launch environment against, so a harness that sets its own
// environment cannot drop `FIN_PROJECT_DIR` or pass a secret by accident. The CLI process alone
// (`SpawnOptions.cliHome`, plan 7D Task 19) has `finisherd`'s own `HOME`, `SHELL` and home
// variable (`cli-home.ts` `cliEnv`), checked in CLI mode (`AssertOptions.cli`).
import { cliTmpOfTmpdir } from "./cli-tmp.ts";
import { existsSync } from "node:fs";
import { posix, win32 } from "node:path";
import type { Harness, Session } from "@finisher/contracts";
import { childEnv, NEVER_PASSED, secretName } from "../env.ts";
import { finError } from "../errors.ts";
import { SCOPE_ENV, SCOPE_VALUE } from "../sandbox/marked-sweep.ts";
import { isGitBashPath } from "./claude/git-bash.ts";
import { CLI_HOME_ENV } from "./cli-home.ts";
import { PROVIDER_DIR_ENV, type SessionDirs } from "./session-dirs.ts";

/**
 * The session's git settings at command-line precedence (`GIT_CONFIG_COUNT`), because a
 * repository's own `.git/config` overrides the global file: no fsmonitor (a daemon, and a
 * program a repository could name) and no credential helper (credential-cache is a daemon on
 * a Unix socket). Signing stays off through the global file.
 */
export const GIT_OVERRIDES: ReadonlyArray<readonly [string, string]> = [
  ["core.fsmonitor", "false"],
  ["credential.helper", ""],
];

/** The names a host sandbox (detection, the probe: no session) never has: the session's connection to the server and its project. */
export const SESSION_ONLY: ReadonlyArray<string> = ["FIN_SERVER", "FIN_SESSION", "FIN_CREDENTIAL", "FIN_PROJECT_DIR"];

/**
 * Claude Code's own switches a launch adds (plan 7D Decision 5): non-secret, documented, each
 * fixed by the adapter. `CLAUDE_CODE_GIT_BASH_PATH` only on Windows and only with `finisherd`'s
 * own value (7D Task 20, AM-14: the Git Bash its `Bash` runs through). Not
 * `CLAUDE_CODE_ENTRYPOINT` (Finisher is not the SDK), never a token.
 */
export const CLAUDE_CODE_ENV: ReadonlyArray<string> = ["CLAUDE_CODE_TMPDIR", "DISABLE_AUTOUPDATER", "CLAUDE_CODE_DISABLE_BACKGROUND_TASKS", "CLAUDE_CODE_GIT_BASH_PATH"];

/**
 * The names a harness's adapter may add to one process (`SpawnOptions.env`, the `extra` of
 * `assertSessionEnv`): Claude Code's switches, Codex's `NO_COLOR` (plan 7E Decision 5), and
 * `FIN_CALL` (a per-call process's call id, spec §12.3) for every harness but Claude Code, whose
 * shell is its own `Bash` since 7D Task 20 (no process of Finisher's runs a call). Nothing else.
 */
export function harnessExtra(harness: Harness): ReadonlyArray<string> {
  if (harness === "claudeCode") return CLAUDE_CODE_ENV;
  return harness === "codex" ? ["NO_COLOR", "FIN_CALL", CODEX_REMOTE_CONTROL_OFF] : ["FIN_CALL"];
}

/**
 * Codex 0.167's switch for its app server's Remote Control (#831, fifth review): `1` starts it
 * `DisabledEphemeral` (`codex-rs/app-server-transport/src/transport/remote_control/mod.rs`, read
 * and removed at start-up), so no persisted enrollment can hand a Finisher-launched app server a
 * turn over a second transport. The one `CODEX_INTERNAL_*` name that passes: set by Finisher on
 * every Codex app server it starts, with that value, never inherited (`childEnv` drops the prefix).
 */
export const CODEX_REMOTE_CONTROL_OFF = "CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED";
const finisherSwitch = (k: string, v: string | undefined, harness: Harness) => harness === "codex" && k === CODEX_REMOTE_CONTROL_OFF && v === "1";

/** A call id as `fin` takes it from `FIN_CALL` (`agent/reach.ts`, `crates/fin/src/agent_env.rs`). */
const CALL_ID = /^[0-9A-Za-z._:-]{1,128}$/;

/**
 * The value each name a harness adds must have (plan 7D Decision 5): the switches exactly `1`,
 * the timeout a whole number of milliseconds, the CLI's temporary directory the session's own
 * outside server data (#189), the call id one `fin` accepts. `env` is the whole launch environment.
 */
const EXTRA_VALUES: Readonly<Record<string, (v: string, env: Readonly<Record<string, string | undefined>>, platform: NodeJS.Platform) => boolean>> = {
  // The session's CLI temporary directory outside server data (`cli-tmp.ts`, #189, judge
  // 2026-11-29), derived from its `TMPDIR`: never `TMPDIR` itself any more.
  CLAUDE_CODE_TMPDIR: (v, env, platform) => v !== "" && v === cliTmpOfTmpdir(env.TMPDIR, { platform }),
  DISABLE_AUTOUPDATER: (v) => v === "1",
  CLAUDE_CODE_DISABLE_BACKGROUND_TASKS: (v) => v === "1",
  NO_COLOR: (v) => v === "1",
  [CODEX_REMOTE_CONTROL_OFF]: (v) => v === "1",
  FIN_CALL: (v) => CALL_ID.test(v),
  // `finisherd`'s own value, an absolute path to an existing `bash.exe` (AM-14).
  CLAUDE_CODE_GIT_BASH_PATH: (v) => v !== "" && v === process.env.CLAUDE_CODE_GIT_BASH_PATH && isGitBashPath(v) && existsSync(v),
};

/**
 * The shells a Claude Code session's `SHELL` may name (plan 7D Decision 5), in order of choice.
 * Verified on 2.1.321 (7D Task 0, s3B): without `SHELL` the CLI's Bash tool starts the passwd
 * login shell, which sources the user's rc files and hands their exports to every tool process.
 */
export const SESSION_SHELLS: ReadonlyArray<string> = ["/bin/bash", "/bin/sh"];

/** The first of `SESSION_SHELLS` this host has (`/bin/sh` at worst). */
export function sessionShell(exists: (p: string) => boolean = existsSync): string {
  return SESSION_SHELLS.find((p) => exists(p)) ?? SESSION_SHELLS.at(-1)!;
}

/**
 * The harnesses whose session environment gets its own `HOME` (`tmp/home`, Windows
 * `USERPROFILE` too) and, off Windows, an explicit `SHELL` (plan 7D Decision 5, Task 0 signed
 * in): what Finisher's shell starts never sources the user's rc files. Since plan 7D Task 19 this
 * governs the session environment only: the CLI process itself runs with `finisherd`'s own
 * (`cliEnv`, `AssertOptions.cli`).
 */
const OWN_HOME: ReadonlySet<Harness> = new Set(["claudeCode", "codex"]);

/** `names` holds `k` in any case (Windows reads environment names case-insensitively). */
const hasFolded = (names: Iterable<string>, k: string) => {
  const u = k.toUpperCase();
  for (const n of names) if (n.toUpperCase() === u) return true;
  return false;
};

/**
 * The variables that point a toolchain manager's shims at the user's own root when the session's
 * grants hold it (owner answer O11, `agent/sandbox-toolchain.ts`): the session's processes have a
 * `HOME` of their own, where volta and asdf would otherwise look. Each to its root under the home.
 */
export const TOOLCHAIN_ROOT_ENV: Readonly<Record<string, string>> = { VOLTA_HOME: ".volta", ASDF_DATA_DIR: ".asdf", ELAN_HOME: ".elan", RUSTUP_HOME: ".rustup" };

/** Every name `sessionEnv` adds on top of `childEnv`'s allow-list, by harness. */
export function sessionKeys(harness: Harness, platform: NodeJS.Platform = process.platform): Set<string> {
  const keys = new Set<string>([
    "FIN_SERVER",
    "FIN_SESSION",
    "FIN_CREDENTIAL",
    "FIN_PROJECT_DIR",
    "TMPDIR",
    "GIT_CONFIG_GLOBAL",
    "GIT_CONFIG_NOSYSTEM",
    "GIT_CONFIG_COUNT",
    "GNUPGHOME",
    ...GIT_OVERRIDES.flatMap((_, n) => [`GIT_CONFIG_KEY_${n}`, `GIT_CONFIG_VALUE_${n}`]),
  ]);
  const provider = PROVIDER_DIR_ENV[harness];
  if (provider !== undefined) keys.add(provider);
  if (platform === "win32") for (const k of ["TEMP", "TMP", "LOCALAPPDATA"]) keys.add(k);
  if (OWN_HOME.has(harness)) for (const k of platform === "win32" ? ["HOME", "USERPROFILE"] : ["HOME", "SHELL"]) keys.add(k);
  return keys;
}

/** The names a session's environment may carry but need not (`TOOLCHAIN_ROOT_ENV`, off Windows). */
export function optionalSessionKeys(platform: NodeJS.Platform = process.platform): Set<string> {
  return new Set(platform === "win32" ? [] : Object.keys(TOOLCHAIN_ROOT_ENV));
}

export interface SessionEnvInput {
  readonly session: Pick<Session, "id" | "harness">;
  /** `FIN_SERVER`: the local socket, the agent listener (`tcp:`) or the pipe. */
  readonly server: string;
  /** The session's project folder, links resolved. */
  readonly projectDir: string;
  readonly dirs: SessionDirs;
  readonly parent?: NodeJS.ProcessEnv;
  readonly platform?: NodeJS.Platform;
}

/** The names a host sandbox's environment adds on top of `childEnv`'s allow-list. */
export function hostKeys(harness: Harness, platform: NodeJS.Platform = process.platform): Set<string> {
  const keys = sessionKeys(harness, platform);
  for (const k of SESSION_ONLY) keys.delete(k);
  return keys;
}

/** The session environment (§8.5). */
export function sessionEnv(i: SessionEnvInput): Record<string, string> {
  const platform = i.platform ?? process.platform;
  const env = childEnv(
    { FIN_SERVER: i.server, FIN_SESSION: i.session.id, FIN_PROJECT_DIR: i.projectDir, FIN_CREDENTIAL: i.dirs.credential },
    i.parent ?? process.env,
    platform,
  );
  return ownDirs(env, i.session.harness, i.dirs, platform);
}

export interface HostEnvInput {
  readonly harness: Harness;
  readonly dirs: SessionDirs;
  readonly parent?: NodeJS.ProcessEnv;
  readonly platform?: NodeJS.Platform;
}

/**
 * A host sandbox's environment (plan 7D Task 3b): `childEnv()` and the directory's own `TMPDIR`,
 * provider directory, git settings and `GNUPGHOME`; no `FIN_*` connection, no project, no
 * credential. `HOME` (and Windows' `USERPROFILE`) is the throwaway `SessionDirs.home`, never the
 * server's: what a CLI reads under the user's home (`$HOME/.config/anthropic/…`) cannot sign the
 * probe in. Detection's CLI process runs on the user's own home all the same: its spawn sets
 * `SpawnOptions.cliHome` (plan 7D Task 19, `cliEnv`), the probe's never.
 */
export function hostEnv(i: HostEnvInput): Record<string, string> {
  const platform = i.platform ?? process.platform;
  const env = childEnv({}, i.parent ?? process.env, platform);
  // `tmp/home` (`SessionDirs.home`, made by `ensureSessionDirs`), the one spelling of it.
  env.HOME = i.dirs.home;
  if (platform === "win32") env.USERPROFILE = env.HOME;
  return ownDirs(env, i.harness, i.dirs, platform);
}

/** The directory-derived names of a session or host environment. */
function ownDirs(env: Record<string, string>, harness: Harness, dirs: SessionDirs, platform: NodeJS.Platform): Record<string, string> {
  env.TMPDIR = dirs.tmp;
  if (platform === "win32") {
    env.TEMP = dirs.tmp;
    env.TMP = dirs.tmp;
    env.LOCALAPPDATA = dirs.localAppData;
  }
  const provider = PROVIDER_DIR_ENV[harness];
  if (provider !== undefined) env[provider] = dirs.provider;
  env.GIT_CONFIG_GLOBAL = dirs.gitConfig;
  env.GIT_CONFIG_NOSYSTEM = "1";
  env.GIT_CONFIG_COUNT = String(GIT_OVERRIDES.length);
  GIT_OVERRIDES.forEach(([k, v], n) => {
    env[`GIT_CONFIG_KEY_${n}`] = k;
    env[`GIT_CONFIG_VALUE_${n}`] = v;
  });
  env.GNUPGHOME = dirs.gnupg;
  if (OWN_HOME.has(harness)) {
    env.HOME = dirs.home;
    if (platform === "win32") env.USERPROFILE = env.HOME;
    else env.SHELL = sessionShell();
  }
  return env;
}

/**
 * Never in a session's environment (§8.5), whatever an adapter adds: `NEVER_PASSED`, Claude
 * Code's token, `FIN_CALL_IDEM` (a shell runs several `fin`s, §3.4), Codex's and OpenAI's
 * sign-in, endpoint and account variables, and `RUST_LOG` (Codex's log level: plan 7E Decision 5
 * leaves it unset); with `NEVER_IN_SESSION_PREFIXES` and `secretName`, what `assertSessionEnv`
 * holds an adapter's own environment to.
 */
export const NEVER_IN_SESSION: ReadonlyArray<string> = [
  ...NEVER_PASSED,
  "CLAUDE_CODE_OAUTH_TOKEN",
  // The revision 3–11 store variable (spec §8.6.6): never set since plan 7D Task 19.
  "CLAUDE_SECURESTORAGE_CONFIG_DIR",
  "FIN_CALL_IDEM",
  "CODEX_ACCESS_TOKEN",
  "CODEX_API_KEY",
  "OPENAI_API_KEY",
  "OPENAI_BASE_URL",
  "OPENAI_ORG_ID",
  "OPENAI_PROJECT_ID",
  "RUST_LOG",
];

/**
 * Name prefixes never in a session's environment (plan 7E Decision 5): the markers Codex sets
 * for the commands it sandboxes itself (`CODEX_SANDBOX`, `CODEX_SANDBOX_NETWORK_DISABLED`), which
 * a session's Codex must never inherit, and its internal switches (`CODEX_INTERNAL_*`).
 */
export const NEVER_IN_SESSION_PREFIXES: ReadonlyArray<string> = ["CODEX_SANDBOX", "CODEX_INTERNAL_"];

/** `k` (any case) never passes into a session: `NEVER_IN_SESSION` or a prefix of `NEVER_IN_SESSION_PREFIXES`. */
export function neverInSession(k: string): boolean {
  const u = k.toUpperCase();
  return hasFolded(NEVER_IN_SESSION, k) || NEVER_IN_SESSION_PREFIXES.some((p) => u.startsWith(p));
}

export interface AssertOptions {
  /**
   * The sandbox's own session environment (`SessionSandbox.env`): every session name must have
   * exactly its value there (the strict check; without it only the shape is checked).
   */
  readonly expect?: Readonly<Record<string, string>>;
  /**
   * Names the adapter may add beyond the session's (a CLI's own documented switches, Claude
   * Code's non-secret `CLAUDE_CODE_*` among them). Never a name of `NEVER_IN_SESSION`, one
   * starting with a `NEVER_IN_SESSION_PREFIXES` prefix (`neverInSession`, any case) or a key
   * (`secretName`): those are refused even when listed here.
   */
  readonly extra?: ReadonlyArray<string>;
  /**
   * A host sandbox's environment (`hostEnv`; `s.id` is its `host-<ulid>`): the names of
   * `SESSION_ONLY` are refused instead of required, the own paths are checked from `TMPDIR`, and
   * `HOME` (Windows: `USERPROFILE` too) must be its throwaway `tmp/home`.
   */
  readonly host?: boolean;
  /**
   * The CLI process's own names (`cliEnv`, plan 7D Task 19): `HOME` (Windows `USERPROFILE`) must
   * be exactly these, `SHELL` this one when given (else a session shell), and the harness's home
   * variable (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`) this one, or absent when it is not given.
   * Without it the home variable is refused and `HOME` is `tmp/home`.
   */
  readonly cli?: Readonly<Record<string, string>>;
  /** A host sandbox's Codex process (the probe, #831): `CODEX_HOME` must be its throwaway home's `.codex`. */
  readonly hostCodexHome?: { readonly written: string; readonly canonical: string };
  readonly platform?: NodeJS.Platform;
}

const ALLOW_LIST = new Set(["PATH", "HOME", "LANG", "TMPDIR", "Path", "USERPROFILE", "SYSTEMROOT", "SystemRoot", "TEMP", "TMP", "LOCALAPPDATA"]);
/** A key whatever an adapter declares: every `*_API_KEY` (§8.5). */
const isKey = (k: string) => /_API_KEY$/i.test(k);

/**
 * Throws `SANDBOX_ENV` (a `FinError`) unless `env` is a session environment of `s` (§8.5):
 * every name `sessionEnv` sets is present; `FIN_SESSION` is the session's id; the credential,
 * `TMPDIR`, the provider directory, the git configuration and `GNUPGHOME` are the session's own
 * paths under `agents/<id>/` (absolute), and for Claude Code and Codex `HOME` (Windows
 * `USERPROFILE`) its `tmp/home` and `SHELL` one of `SESSION_SHELLS` (the CLI process: `opts.cli`'s
 * own, and its home variable only there); the git settings are exactly `GIT_OVERRIDES` with
 * `GIT_CONFIG_NOSYSTEM=1`; `FIN_PROJECT_DIR` is absolute; no name of `NEVER_IN_SESSION` and no
 * key (names in any case); nothing outside the allow-list, `LC_*`, the session's names,
 * `FIN_CALL` and `opts.extra`; `FIN_CALL` and the extra names with their fixed values
 * (`EXTRA_VALUES`); the sandbox's marker `FIN_SANDBOX_SCOPE` (`sandbox/marked-sweep.ts`) admitted
 * when present, 32 lowercase hex characters. With `opts.expect` (the sandbox's `env`), every
 * session name has its value exactly, the marker too where the sandbox has one. 7D and 7E call it on every launch
 * environment.
 */
export function assertSessionEnv(env: Readonly<Record<string, string | undefined>>, s: Pick<Session, "id" | "harness">, opts: AssertOptions = {}): void {
  const platform = opts.platform ?? process.platform;
  const path = platform === "win32" ? win32 : posix;
  const fail = (reason: string, name: string): never => {
    throw finError("SANDBOX_ENV", `the session environment is wrong: ${reason}`, { sessionId: s.id, name, reason });
  };
  const host = opts.host === true;
  const keys = host ? hostKeys(s.harness, platform) : sessionKeys(s.harness, platform);
  const optional = optionalSessionKeys(platform);
  const cli = opts.cli;
  // The CLI process's home names: checked against `cli` below, not as the session's own paths.
  const homeVar = CLI_HOME_ENV[s.harness];
  const cliNames = new Set(cli === undefined ? [] : ["HOME", "USERPROFILE", "SHELL"]);
  if (cli !== undefined && homeVar !== undefined && cli[homeVar] !== undefined) keys.add(homeVar);
  // Every harness's CLI process has `finisherd`'s own `HOME` and `SHELL`, the fake's too.
  for (const k of cliNames) if (cli?.[k] !== undefined) keys.add(k);
  const hostCodex = host && opts.hostCodexHome !== undefined && s.harness === "codex" && cli === undefined;
  if (hostCodex) keys.add("CODEX_HOME");
  const extra = new Set(opts.extra ?? []);
  for (const [k, v] of Object.entries(env)) {
    if (v === undefined) continue;
    if (neverInSession(k) && !finisherSwitch(k, v, s.harness)) fail("a variable that never passes", k);
    if (isKey(k)) fail("a secret", k);
    if (host && hasFolded(SESSION_ONLY, k)) fail("a session variable in a host sandbox", k);
    if (homeVar !== undefined && k.toUpperCase() === homeVar.toUpperCase() && (cli?.[homeVar] === undefined || k !== homeVar) && !(hostCodex && k === "CODEX_HOME")) fail("a CLI home variable outside the CLI process", k);
    const value = EXTRA_VALUES[k];
    // `FIN_CALL` for every harness but Claude Code, whose calls no process of Finisher's runs (7D Task 20).
    const callId = k === "FIN_CALL" && s.harness !== "claudeCode";
    if (value !== undefined && (extra.has(k) || callId) && !value(v, env, platform)) fail("a wrong value", k);
    // The sandbox's marker (`sandbox/marked-sweep.ts`, issue #478): set by the sandbox, never an adapter.
    if (k === SCOPE_ENV) {
      if (!SCOPE_VALUE.test(v)) fail("a wrong value", k);
      continue;
    }
    if (extra.has(k) && !keys.has(k)) continue;
    if (secretName(k)) fail("a secret", k);
    if (!(ALLOW_LIST.has(k) || k.startsWith("LC_") || keys.has(k) || optional.has(k) || callId)) fail("a variable outside the session's", k);
  }
  const need = (k: string): string => {
    const v = env[k];
    if (v === undefined || (v === "" && !k.startsWith("GIT_CONFIG_VALUE_"))) fail("a missing variable", k);
    return v!;
  };
  for (const k of keys) need(k);
  if (!host && need("FIN_SESSION") !== s.id) fail("another session's id", "FIN_SESSION");
  const own = (k: string, ...rel: string[]) => {
    const v = need(k);
    if (!path.isAbsolute(v) || path.normalize(v) !== v || !v.endsWith(path.sep + path.join("agents", s.id, ...rel))) fail("not the session's own path", k);
    return v;
  };
  // The session's (or host sandbox's) directory, from the credential (or `TMPDIR`).
  const [anchor, rel] = host ? ["TMPDIR", "tmp"] : ["FIN_CREDENTIAL", "credential.json"];
  const first = own(anchor, rel);
  const base = first.slice(0, first.length - rel.length - 1);
  const under = (k: string, ...rel: string[]) => {
    if (own(k, ...rel) !== path.join(base, ...rel)) fail("not the session's own path", k);
  };
  under("TMPDIR", "tmp");
  under("GIT_CONFIG_GLOBAL", "git", "config");
  under("GNUPGHOME", "tmp", "gnupg");
  // The throwaway home's `.codex` as written, passed canonical (as Codex canonicalizes it).
  if (hostCodex && (opts.hostCodexHome!.written !== path.join(base, "tmp", "home", ".codex") || env.CODEX_HOME !== opts.hostCodexHome!.canonical)) fail("not the host sandbox's own Codex home", "CODEX_HOME");
  if (cli !== undefined) {
    // The CLI process (plan 7D Task 19): `finisherd`'s own home names, exactly.
    if (need("HOME") !== cli.HOME) fail("not finisherd's own home", "HOME");
    if (platform === "win32" && need("USERPROFILE") !== cli.USERPROFILE) fail("not finisherd's own home", "USERPROFILE");
    if (platform !== "win32" && env.SHELL !== undefined && env.SHELL !== cli.SHELL && !SESSION_SHELLS.includes(env.SHELL)) fail("not finisherd's own shell", "SHELL");
    if (homeVar !== undefined && cli[homeVar] !== undefined && need(homeVar) !== cli[homeVar]) fail("not finisherd's own CLI home", homeVar);
  } else if (host || OWN_HOME.has(s.harness)) {
    under("HOME", "tmp", "home");
    if (platform === "win32") under("USERPROFILE", "tmp", "home");
  }
  if (cli === undefined && keys.has("SHELL") && !SESSION_SHELLS.includes(need("SHELL"))) fail("not a session shell", "SHELL");
  const provider = PROVIDER_DIR_ENV[s.harness];
  if (provider !== undefined) under(provider, "provider");
  if (platform === "win32") {
    under("TEMP", "tmp");
    under("TMP", "tmp");
    under("LOCALAPPDATA", "localappdata");
  }
  if (need("GIT_CONFIG_NOSYSTEM") !== "1") fail("system git configuration read", "GIT_CONFIG_NOSYSTEM");
  if (need("GIT_CONFIG_COUNT") !== String(GIT_OVERRIDES.length)) fail("not the session's git settings", "GIT_CONFIG_COUNT");
  GIT_OVERRIDES.forEach(([k, v], n) => {
    if (need(`GIT_CONFIG_KEY_${n}`) !== k) fail("not the session's git settings", `GIT_CONFIG_KEY_${n}`);
    if (need(`GIT_CONFIG_VALUE_${n}`) !== v) fail("not the session's git settings", `GIT_CONFIG_VALUE_${n}`);
  });
  if (!host && !path.isAbsolute(need("FIN_PROJECT_DIR"))) fail("not an absolute folder", "FIN_PROJECT_DIR");
  for (const k of Object.keys(TOOLCHAIN_ROOT_ENV)) {
    const v = env[k];
    if (v !== undefined && (!path.isAbsolute(v) || path.normalize(v) !== v)) fail("not an absolute folder", k);
  }
  if (opts.expect !== undefined) {
    for (const k of keys) if (!cliNames.has(k) && k !== homeVar && env[k] !== opts.expect[k]) fail("not the sandbox's value", k);
    for (const k of optional) if (env[k] !== undefined && env[k] !== opts.expect[k]) fail("not the sandbox's value", k);
    if (opts.expect[SCOPE_ENV] !== undefined && env[SCOPE_ENV] !== opts.expect[SCOPE_ENV]) fail("not the sandbox's value", SCOPE_ENV);
  }
}

/**
 * Throws `SANDBOX_ENV` unless `add` (one process's `SpawnOptions.env`) only names what `harness`
 * may add (`harnessExtra`): never a name of `NEVER_IN_SESSION` or a key, never a session name
 * (`sessionKeys`, `SESSION_ONLY`: a process cannot move its credential, server, project,
 * temporary, provider or git directories, nor its marker), nothing outside the harness's list; names compared in
 * any case. The merged environment is then held to `assertSessionEnv` as a whole, which checks
 * the values (`EXTRA_VALUES`).
 */
export function assertSpawnEnv(add: Readonly<Record<string, string>>, s: Pick<Session, "id" | "harness">, platform: NodeJS.Platform = process.platform): void {
  const fail = (reason: string, name: string): never => {
    throw finError("SANDBOX_ENV", `a process's environment is wrong: ${reason}`, { sessionId: s.id, name, reason });
  };
  const session = sessionKeys(s.harness, platform);
  const allowed = harnessExtra(s.harness);
  for (const k of Object.keys(add)) {
    // Names in any case: Windows reads `fin_session` as `FIN_SESSION`.
    if (neverInSession(k) && !finisherSwitch(k, add[k], s.harness)) fail("a variable that never passes", k);
    if (isKey(k)) fail("a secret", k);
    if (hasFolded(session, k) || hasFolded(SESSION_ONLY, k) || hasFolded([SCOPE_ENV], k) || hasFolded(Object.keys(TOOLCHAIN_ROOT_ENV), k)) fail("a session variable", k);
    if (!allowed.includes(k)) fail("a variable outside the harness's", k);
  }
}
