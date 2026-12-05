// The Codex launch plan (plan 7E Task 7, reworked by Task 9R and Task 9S; Decisions 4–7, 9, 19, 21
// as amended by the owner decisions of 2026-11-14, "the CLI's own home", and 2026-11-16, D2b,
// "Codex's own shell and the guardian"): the `app-server` argv, the one variable a Codex process
// adds to the session environment, and the `thread/start` and `thread/resume` parameters of one
// instance in its mode (AM-1: `agents.codex.guardian`). Pure but for reading the committed pin files; the
// session (Task 10) spawns `argv` through the session sandbox with `cwd` = `startParams.cwd` and
// `SpawnOptions.cliHome`, so the app server runs on the user's own `~/.codex` (or `finisherd`'s
// `CODEX_HOME`) with the user's configuration (spec §8.6.1).
//
// - **Only what Finisher's design needs is overridden** (Decision 4 as amended): the pin never
//   updates itself, the project's `AGENTS.md` stays out (O1), web search follows the role, the
//   environment of commands Codex would run is the session's, native subagents are off. The
//   user's sign-in store, analytics, history, skills and MCP servers are theirs.
// - **`--strict-config` is the probe's only**: the user's `config.toml` may hold keys the pin does
//   not know (written by a newer Codex), which would stop every session; the probe's throwaway
//   home still turns a misspelt Finisher key into a start failure (Task 0: exit 1 "unknown
//   configuration field" / "Unknown feature flag").
// - **Every default-on feature is classified** (`FEATURE_POLICY`, Decision 6 as amended by Task
//   9S): `off` where it would bypass Finisher's design (each gets `--disable`, which outranks the
//   user's `config.toml`), `default` where the user's configuration or Codex decides, `role` for
//   Codex's shell and its snapshot (on for a role that runs commands, AM-9), `reviewer` for the
//   guardian (on in auto mode, AM-10); `code_mode_host` and `code_mode_interrupt` are forced on
//   (`-c`) for a command role in both modes (#831) and `write_stdin_approval` for one in manual
//   mode (`forcedFeatures`, Gitea #480). A row a re-pin adds and the table lacks fails the launch:
//   a new feature is decided at the re-pin.
// - **The role prompt goes over the protocol** (`developerInstructions`), never argv or a file in
//   the workspace (spec §4.6). Budget facts go in each turn's first input item (§4.1), not here.
// - **Commands are Codex's own** (owner D2b, 2026-11-16): a role that may run commands (`fin` or
//   `Bash`) keeps Codex's shell, which runs in Codex's own sandbox; Finisher declares no dynamic
//   tool. The modes (AM-8): **auto** `workspace-write` + `on-request` + `auto_review` (the
//   guardian reviews what the sandbox does not permit); **manual** `read-only` + `untrusted` +
//   `user` (every command and patch asks a person). Where the probe found Codex's sandbox cannot
//   start or blocks `fin`'s server: `danger-full-access` + `untrusted` in both modes (non-safe
//   commands still reach the guardian or a person). On Windows (Q-W) Codex's own Windows sandbox
//   runs as the plain CLI's: no proof, no fallback, no `[windows]` key set by Finisher.
// - **Frames withheld** (#365, `agents.frames` off for the session's project): `view_image` is
//   `--disable`d whatever its row's default or policy (a default-off row too: the flag outranks the
//   user's `config.toml`, and the instance check reads it back off), a pin with no such row
//   refuses the launch, and the developer instructions end with `cli/frames.ts`' note.
// - **No `forced_login_method`**: its values (`chatgpt | api`) would each refuse the other sign-in.
import { readFileSync } from "node:fs";
import { posix, win32 } from "node:path";
import type { Session } from "@finisher/contracts";
import { finError } from "../../errors.ts";
import type { SessionSpec } from "../adapter.ts";
import { withFramesNote } from "../cli/frames.ts";
import { assertSessionEnv, assertSpawnEnv, CODEX_REMOTE_CONTROL_OFF, harnessExtra } from "../sandbox-env.ts";
import { featuresFor } from "./features-os.ts";
import type { Closed, ThreadResumeParams, ThreadStartParams } from "./generated/protocol.ts";
import { devCodexBinary } from "./pin.ts";
import type { CodexMode, CodexProbe, FinServerKind } from "./probe-types.ts";

export type { CodexMode, CodexProbe };

/** The role's allow-set as Codex's tools (`codexTools`). */
export interface CodexTools {
  /** The role runs commands (`fin` or `Bash`): Codex's own shell and its snapshot stay on (AM-9). */
  readonly commands: boolean;
  /**
   * The role may write files (`Edit`, `Write`, `MultiEdit`). No 0.167.0 key removes Codex's
   * `apply_patch` (Task 0), so `codex/permissions.ts` (Task 11) declines every patch when false.
   */
  readonly patches: boolean;
  /** `web_search="live"` (`WebSearch`), else `"disabled"`. */
  readonly webSearch: boolean;
  /** Role tool names no Codex tool maps to: never passed; the session records a notice. */
  readonly dropped: readonly string[];
}

/** One instance's launch (frozen in the plan; `tools` added for Tasks 10–11). */
export interface CodexLaunch {
  readonly argv: string[];
  /** The mode (AM-1): the thread's reviewer, sandbox and approval policy follow it (AM-8). */
  readonly mode: CodexMode;
  /** The probe's sandbox proof this launch was planned from (`checkSandboxPlan` admits AM-8's fallback only after one). */
  readonly codexSandbox: CodexProbe["codexSandbox"];
  /** What a Codex process adds to the session environment (`SpawnOptions.env`). */
  readonly env: Record<string, string>;
  /** What Finisher writes is `Closed`: no member this pin does not know. */
  readonly startParams: Closed<ThreadStartParams>;
  /** The `--disable` features, in `features.txt` order: the probe reads each back (Task 8). */
  readonly disabledFeatures: string[];
  /** The `-c features.F=true` features (`forcedFeatures`): the probe reads each back on, from Finisher's flags. */
  readonly enabledFeatures: string[];
  readonly tools: CodexTools;
  /**
   * A session's app server runs on the user's own Codex home (plan 7D Task 19, spec §8.6.1): its
   * spawn sets `SpawnOptions.cliHome`, which gives that process alone `finisherd`'s `HOME` and
   * `CODEX_HOME` (when set) and the grant. False for the probe's (a throwaway `HOME`).
   */
  readonly cliHome: boolean;
}

/** What the committed pin says beyond the binary (`vendor/codex/pin.json`). */
export interface CodexPinFacts {
  readonly version: string;
}

export interface CodexLaunchOptions {
  /** The mode (AM-1: `agents.codex.guardian`, read by the caller per instance). */
  readonly mode: CodexMode;
  /** The user's Codex as detection resolved it (default only a test-hooks build's `FIN_CODEX_BIN`). */
  readonly binary?: string;
  /** Its version as detection read it (default the pin's): the probe must be of it (#874). */
  readonly version?: string;
  /** The pin's `features list` output (default the committed `vendor/codex/<pin>/features.txt`). */
  readonly features?: string;
  /**
   * The capability probe's launch (Task 8): `spec.env` is a host sandbox's (`hostEnv`, no
   * session), checked as one (`assertSessionEnv` with `host`), and `s.id` is its `host-<ulid>`.
   */
  readonly host?: boolean;
  /** `agents.frames` withholds frames for the session's project (#365, read per process start). */
  readonly framesWithheld?: boolean;
}

/**
 * How Finisher treats one default-on feature of the pin (Decision 6 as amended by Task 9S):
 * `off` always `--disable`d; `default` the user's or Codex's; `role` the Codex default for a role
 * that runs commands, else `--disable`d (AM-9); `reviewer` the Codex default in auto mode, else
 * `--disable`d (AM-10).
 */
export type FeaturePolicy = "off" | "default" | "role" | "reviewer";

/**
 * Every `true` row of the 0.167.0 pin's `features.txt`, classified (Decision 6 as amended,
 * 2026-11-14 and by Task 9S). `--disable` is a `sessionFlags` value, above the user's
 * `config.toml`; `every_feature_row_is_classified` fails on a row a re-pin adds.
 *
 * Read back on 0.167.0 (unsigned, Task 7): `config/read` reports every `--disable` as `false`,
 * but `experimentalFeature/list` still reports `unified_exec` and six removed rows enabled;
 * Task 9S's fake refuses a command when `shell_tool` and `unified_exec` are both disabled.
 */
export const FEATURE_POLICY: Readonly<Record<string, FeaturePolicy>> = {
  // Codex's own shell and its snapshot (AM-9; `shell_snapshot` on is Q5(b), owner, 2026-11-18):
  // as in the plain CLI for a role that runs commands, off for one that does not.
  shell_tool: "role",
  unified_exec: "role",
  unified_exec_tty: "role",
  write_stdin_approval: "role",
  shell_snapshot: "role",
  // The guardian follows the reviewer (AM-10): on in auto mode, off in manual mode.
  guardian_approval: "reviewer",
  guardian_reuse_parent_compaction: "reviewer",
  // The code-mode host (#831): every model 0.167.0 offers is `tool_mode: code_mode_only`, so its
  // one tool, `exec`, runs Codex's own tools (the shell among them, under the same sandbox and
  // approvals) from `codex-code-mode-host` beside the user's `codex` (never shipped: `host.ts`);
  // off, a session has no tools at all ("code-mode host is disabled"). On for a role that runs commands.
  code_mode_host: "role",
  code_mode_interrupt: "role",
  // Native subagents bypass Finisher's subagents, budgets and branches (with `agents.enabled=false`).
  multi_agent: "off",
  // Acting on the host outside the tools Finisher routes.
  computer_use: "off",
  browser_use: "off",
  browser_use_external: "off",
  browser_use_full_cdp_access: "off",
  browser_annotation_api: "off",
  in_app_browser: "off",
  in_app_local_automation: "off",
  // Another binary, or a process outside the session.
  in_app_updates: "off",
  daemon_auto_start: "off",
  // An item and a spend Finisher does not map.
  image_generation: "off",
  // A skill would bring in and start an MCP server, which runs with the app server's grant.
  skill_mcp_dependency_install: "off",
  // Sign-in flows are the user's, never through Finisher; Bedrock is refused (Decision 11).
  auth_elicitation: "off",
  bedrock_setup_wizard: "off",
  // Changes the interrupt Decision 16 relies on.
  instant_interrupt: "off",
  // TODO(owner O9): effect not known; built `off` until shown harmless (plan Q15). Whatever O9
  // decides, a session whose frames are withheld has it off (#365, `FeatureContext.framesWithheld`).
  view_image: "off",
  sleep_tool: "off",
  goals: "off",
  fast_mode: "off",
  ultrafast_mode: "off",
  workspace_dependencies: "off",
  in_app_chat: "off",
  in_app_dictation: "off",
  in_app_voice: "off",
  cli_daybreak: "off",
  mentions_v2: "off",
  prediction_preserve_parent_tools: "off",
  api_key_cyber_access_programs: "off",
  // The user's extensions and how their tools are offered (spec §8.6.4).
  hooks: "default",
  plugins: "default",
  apps: "default",
  remote_plugin: "default",
  plugin_discovery_prefetch: "default",
  plugin_sharing: "default",
  skill_search: "default",
  mcp_oauth_refresh_coordination: "default",
  tool_call_mcp_elicitation: "default",
  tool_suggest: "default",
  incremental_tools: "default",
  deferred_tool_world_state: "default",
  // Transport and model behaviour: no tool or actor.
  enable_request_compression: "default",
  unbounded_connection_retries: "default",
  system_proxy_fallback: "default",
  compaction_image_budget: "default",
  reasoning_effort_override: "default",
  // `removed` on 0.167.0: no-ops on the pin.
  collaboration_modes: "default",
  realtime_conversation: "default",
  resize_all_images: "default",
  terminal_resize_reflow: "default",
  tool_search_always_defer_mcp_tools: "default",
  tui_app_server: "default",
  worktrees: "default",
  // Items carry ids, which the mapper keys every event on (Decision 14; removed, `--disable` ignored).
  item_ids: "default",
  // The state database thread persistence and `thread/resume` use (Decisions 12, 17; removed).
  sqlite: "default",
  // `turn/steer` joining a running turn (Decision 13, owner Q4(a); removed).
  steer: "default",
  // `model/list` lists an API-key account's models from the API (Decision 10); adds no tool.
  api_key_model_discovery: "default",
  // Typed content items in tool outputs: no actor, no tool of its own.
  content_item_kinds: "default",
};

/**
 * The rows only Codex's Windows build turns on (`features.win32.txt`), classified for Windows
 * alone (#861, judge ruling on #832): Linux and macOS keep `FEATURE_POLICY` as their whole table,
 * so the row on any other OS, or any other new Windows row, still fails the launch.
 */
export const FEATURE_POLICY_WIN32: Readonly<Record<string, FeaturePolicy>> = {
  // The CLI keeps its own sign-in secret in the OS credential store (Windows Credential Manager).
  // Finisher never handles it: sessions run on the user's own CLI home (spec §8.6.3), so the
  // CLI's own default stays, as the other rows that leave sign-in to the user.
  secret_auth_storage: "default",
};

/** The class of feature `name` on `os` (`FEATURE_POLICY`, with `FEATURE_POLICY_WIN32` added on Windows), `undefined` when unclassified. */
export function featurePolicy(name: string, os: NodeJS.Platform = process.platform): FeaturePolicy | undefined {
  if (Object.hasOwn(FEATURE_POLICY, name)) return FEATURE_POLICY[name];
  return os === "win32" && Object.hasOwn(FEATURE_POLICY_WIN32, name) ? FEATURE_POLICY_WIN32[name] : undefined;
}

/** The role tool names that map to a Codex tool. */
const SHELL_NAMES: ReadonlySet<string> = new Set(["fin", "Bash"]);
const PATCH_NAMES: ReadonlySet<string> = new Set(["Edit", "Write", "MultiEdit"]);
/** The built-in agent's own tools: not CLI tools, neither mapped nor noticed (7D's rule). */
const BUILTIN_ONLY: ReadonlySet<string> = new Set(["workspace_read", "workspace_write", "workspace_list"]);

/** The role's allow-set as Codex's tools; `undefined` (no allow-set) maps to none. */
export function codexTools(allow: readonly string[] | undefined): CodexTools {
  const named = [...new Set(allow ?? [])];
  const known = (t: string) => SHELL_NAMES.has(t) || PATCH_NAMES.has(t) || t === "WebSearch" || BUILTIN_ONLY.has(t);
  return {
    commands: named.some((t) => SHELL_NAMES.has(t)),
    patches: named.some((t) => PATCH_NAMES.has(t)),
    webSearch: named.includes("WebSearch"),
    dropped: named.filter((t) => !known(t)),
  };
}

/** What decides the `role` and `reviewer` rows (`disabledFeatures`). */
export interface FeatureContext {
  /** The role runs commands (`CodexTools.commands`). */
  readonly commands: boolean;
  readonly mode: CodexMode;
  /** Frames withheld (#365): `view_image` is disabled whatever its row says. */
  readonly framesWithheld?: boolean;
  /** The OS whose list this is (default the host's): a row only that OS turns on is classified by `FEATURE_POLICY_WIN32`. */
  readonly os?: NodeJS.Platform;
}

/** Codex's tool that shows the model a local image (#365). */
export const VIEW_IMAGE = "view_image";

/** Whether one classified row is `--disable`d for `c` (Decision 6 as amended by Task 9S). */
export function featureOffFor(policy: FeaturePolicy, c: FeatureContext): boolean {
  if (policy === "off") return true;
  if (policy === "role") return !c.commands;
  if (policy === "reviewer") return c.mode !== "auto";
  return false;
}

/**
 * The features of a `features list` output (`name  stage  default`, the stage one or two words)
 * that are on by default and disabled for `c` (`featureOffFor`), and `view_image` whatever its
 * default when `c.framesWithheld` (#365), in the file's order. Throws `INTERNAL` for a default-on
 * row the table does not classify (decided at the re-pin, never by default), a row whose default
 * is neither `true` nor `false`, a text with no rows (a list that cannot be read cannot prove
 * anything off), or frames withheld and no `view_image` row.
 */
export function disabledFeatures(text: string, c: FeatureContext): string[] {
  const out: string[] = [];
  let rows = 0;
  let viewImage = false;
  for (const line of text.split("\n")) {
    const cols = line.trim().split(/\s+/);
    if (cols.length === 1 && cols[0] === "") continue;
    const [name, last] = [cols[0]!, cols.at(-1)!];
    if (cols.length < 3 || !/^[a-z0-9_.]+$/.test(name) || (last !== "true" && last !== "false")) {
      throw finError("INTERNAL", "the pinned Codex feature list has a row that is not `name stage default`", { row: line.slice(0, 120) });
    }
    rows++;
    const frames = c.framesWithheld === true && name === VIEW_IMAGE;
    viewImage ||= name === VIEW_IMAGE;
    if (last !== "true") {
      if (frames) out.push(name);
      continue;
    }
    const policy = featurePolicy(name, c.os ?? process.platform);
    if (policy === undefined) throw finError("INTERNAL", `the pinned Codex turns on ${name}, which Finisher has not classified`, { feature: name.slice(0, 80) });
    if (frames || featureOffFor(policy, c)) out.push(name);
  }
  if (rows === 0) throw finError("INTERNAL", "the pinned Codex feature list is empty", {});
  if (c.framesWithheld === true && !viewImage) throw finError("INTERNAL", "frames are withheld and the pinned Codex has no view_image feature to turn off", { feature: VIEW_IMAGE });
  return out;
}

const VENDOR = new URL("../../../../../vendor/codex/", import.meta.url);

/** The code-mode rows a command role needs on (`FEATURE_POLICY`'s `code_mode_*`), forced by `forcedFeatures`. */
const CODE_MODE_FEATURES: readonly string[] = ["code_mode_host", "code_mode_interrupt"];

/**
 * The `role` rows Finisher turns on itself for `c` (`-c features.F=true`, a `sessionFlags` value
 * above the user's `config.toml`), Gitea #480. `write_stdin_approval` for a command role in manual
 * mode: there the backstop (`backstop.ts`) kills a stdin write no `writeStdin` callback allowed as
 * `unapproved`, so a user's `[features] write_stdin_approval = false` (Codex then writes unasked)
 * would make the first interactive write a stray kill. Auto mode keeps the user's or Codex's
 * value, as the plain CLI: there a write no callback named is the guardian's and the sandbox's and
 * is not judged `unapproved`; one whose callback Finisher denied or still holds stays `notAllowed`
 * in either mode (`backstop.ts`), so forcing the ask would change only who is asked.
 *
 * The code-mode host and its interrupt (`CODE_MODE_FEATURES`, #831) are forced on for a command
 * role in both modes: every 0.167.0 model is `code_mode_only`, so a user's `[features]
 * code_mode_host = false` (or `code_mode_interrupt = false`) would leave the session with no
 * tools at all, and merely not `--disable`ing them does not beat the user's file.
 */
export function forcedFeatures(c: FeatureContext): string[] {
  if (!c.commands) return [];
  return [...CODE_MODE_FEATURES, ...(c.mode === "manual" ? ["write_stdin_approval"] : [])];
}

/** `vendor/codex/pin.json`'s version. */
export function codexPinFacts(): CodexPinFacts {
  const pin = JSON.parse(readFileSync(new URL("pin.json", VENDOR), "utf8")) as { version: string };
  return { version: pin.version };
}

/** The committed `features list` output of `version` for `os` (`vendor/codex/<version>/features.txt`, plus `features.win32.txt` on Windows: `features-os.ts`). */
export const pinnedFeatures = (version: string, os: NodeJS.Platform = process.platform): string => featuresFor(new URL(`${version}/`, VENDOR), os);

/**
 * The `-c` overrides of every Codex app server Finisher starts that do not depend on a session
 * (Decision 4 as amended): the pin never looks for another version, the project's `AGENTS.md`
 * stays out (TODO(owner O1): the decision's literal reading would load it), native subagents are
 * off. Detection's short one uses these alone (`codex/detect.ts`), an instance adds its own.
 */
export const FIXED_CONFIG: readonly string[] = ["check_for_update_on_startup=false", "project_doc_max_bytes=0"];
const SUBAGENTS_OFF = "agents.enabled=false";

/** Detection's overrides: the fixed ones and native subagents off. */
export const DETECT_CONFIG: readonly string[] = [...FIXED_CONFIG, SUBAGENTS_OFF];

/**
 * What every Codex app server Finisher starts carries (detection's account read, the probes, the
 * session; #831, fifth review): Remote Control off (`CODEX_REMOTE_CONTROL_OFF`), so it takes
 * requests from Finisher's stdio alone, never a turn a persisted enrollment would deliver.
 */
export const APP_SERVER_ENV: Readonly<Record<string, string>> = { [CODEX_REMOTE_CONTROL_OFF]: "1" };

/**
 * Detection's `role` and `reviewer` rows (Task 9S): its short app server runs no turn, so it is a
 * role without commands in manual mode (Codex's shell, its snapshot and the guardian off).
 */
export const DETECT_FEATURES: FeatureContext = { commands: false, mode: "manual" };

/**
 * `app-server` over stdio with each `-c` of `config` and each `--disable` (Decision 4's order);
 * `--strict-config` only when `strict` (the probe's throwaway home, Decision 4 as amended).
 */
export function appServerArgs(config: readonly string[], disabled: readonly string[], strict = false): string[] {
  return ["app-server", "--listen", "stdio://", ...(strict ? ["--strict-config"] : []), ...config.flatMap((c) => ["-c", c]), ...disabled.flatMap((f) => ["--disable", f])];
}

/** A TOML basic string (`-c` values are TOML): JSON's escapes are TOML's, plus DEL. */
export function tomlString(v: string): string {
  if (!v.isWellFormed()) throw finError("INTERNAL", "a session variable is not valid Unicode", {});
  return JSON.stringify(v).replaceAll("\u007f", "\\u007F");
}

/** `{K="v", …}`, keys sorted: an inline table, bare keys where TOML allows them. */
export function tomlTable(env: Readonly<Record<string, string>>): string {
  const key = (k: string) => (/^[A-Za-z0-9_-]+$/.test(k) ? k : tomlString(k));
  const rows = Object.keys(env)
    .sort()
    .map((k) => `${key(k)}=${tomlString(env[k]!)}`);
  return `{${rows.join(", ")}}`;
}

/** The reviewer of each mode (AM-8). */
export const REVIEWER: Readonly<Record<CodexMode, "auto_review" | "user">> = { auto: "auto_review", manual: "user" };

/**
 * The thread's reviewer, sandbox and approval policy for `mode` (AM-8), from the probe's sandbox
 * proof: AM-8's fallback (`danger-full-access` + `untrusted`) where Codex's own sandbox does not
 * start or blocks `fin`'s server; never on Windows (Q-W: no proof, no fallback).
 */
export function threadPolicy(mode: CodexMode, probe: Pick<CodexProbe, "codexSandbox">, os: NodeJS.Platform): Pick<Closed<ThreadStartParams>, "sandbox" | "approvalPolicy" | "approvalsReviewer"> {
  const approvalsReviewer = REVIEWER[mode];
  const fallback = os !== "win32" && (probe.codexSandbox === "unavailable" || probe.codexSandbox === "blocksFin");
  if (fallback) return { sandbox: "danger-full-access", approvalPolicy: "untrusted", approvalsReviewer };
  return mode === "auto" ? { sandbox: "workspace-write", approvalPolicy: "on-request", approvalsReviewer } : { sandbox: "read-only", approvalPolicy: "untrusted", approvalsReviewer };
}

/**
 * The probe's Windows sandbox level (#861, judge ruling (a) on #832; measured on Codex 0.167.0
 * with a limited logon, so tied to the pinned version): Codex's Windows build answers a
 * `workspace-write` thread as `readOnly` until its Windows sandbox is set up, and the setup lives
 * in the Codex home, which the probe's throwaway one never has. `unelevated` needs no admin
 * rights and, as a `-c`, writes nothing. **The probe's argument builder only, on Windows only:**
 * a real session runs on the user's own configuration and sets none (`windowsSandboxRefusal`).
 */
export const PROBE_WINDOWS_SANDBOX = 'windows.sandbox="unelevated"';

/** Codex's keys that keep `/tmp` and `$TMPDIR` out of `workspace-write`'s writable roots. */
export const EXCLUDE_SLASH_TMP = "sandbox_workspace_write.exclude_slash_tmp=true";
export const EXCLUDE_TMPDIR = "sandbox_workspace_write.exclude_tmpdir_env_var=true";

/**
 * Gitea #294 (Task 9S's re-check of review B1, #292): Codex's `workspace-write` keeps `/tmp` and
 * the app server's `$TMPDIR` writable, so where `fin`'s socket lies under either an unreviewed
 * command could replace it and impersonate the server. There the launch sets Codex's own
 * exclusion for that folder (and the thread's answer must show it, `checkThread`); elsewhere,
 * Codex's default stands (as the plain CLI). Only for a socket (`tcp:` and Windows' pipe are no
 * files there) under `workspace-write` (manual mode's `read-only` and AM-8's fallback write
 * nothing more or are unsandboxed anyway).
 */
export function tmpExclusions(sandbox: unknown, env: Readonly<Record<string, string>>, os: NodeJS.Platform): string[] {
  const server = env.FIN_SERVER;
  if (sandbox !== "workspace-write" || os === "win32" || server === undefined || finServerKindOf(server, os) !== "socket") return [];
  const under = (dir: string | undefined): boolean => {
    if (dir === undefined || !posix.isAbsolute(dir)) return false;
    const rel = posix.relative(posix.normalize(dir), posix.normalize(server));
    return rel !== "" && rel.split("/")[0] !== ".." && !posix.isAbsolute(rel);
  };
  return [...(under("/tmp") || under("/private/tmp") ? [EXCLUDE_SLASH_TMP] : []), ...(under(env.TMPDIR) ? [EXCLUDE_TMPDIR] : [])];
}

/** The kind of a session's `FIN_SERVER` (`sandbox-input.ts` `launcherServer`): what its probe must have reached. */
export function finServerKindOf(server: string, os: NodeJS.Platform): FinServerKind {
  if (server.startsWith("tcp:")) return "tcp";
  if (os === "win32" || server.startsWith("pipe:") || server.startsWith("\\\\.\\pipe\\")) return "pipe";
  return "socket";
}

/**
 * Review S4: a probe is per mode and per `FIN_SERVER` kind (its proof reached that kind), so a
 * launch planned from another mode's or another kind's probe is refused (`INTERNAL`). The
 * probe's own launch (a host sandbox, no `FIN_SERVER`) checks the mode only.
 */
function checkProbeFor(probe: Pick<CodexProbe, "mode" | "finServer">, mode: CodexMode, env: Readonly<Record<string, string>>, os: NodeJS.Platform, host: boolean): void {
  if (probe.mode !== mode) throw finError("INTERNAL", "the Codex launch is planned from a probe of the other mode", { probeMode: probe.mode, mode });
  if (host) return;
  const server = env.FIN_SERVER;
  const kind = server === undefined ? undefined : finServerKindOf(server, os);
  if (kind !== probe.finServer) throw finError("INTERNAL", "the Codex launch is planned from a probe of another FIN_SERVER kind", { probeFinServer: probe.finServer, finServer: kind ?? null });
}

/**
 * `spec.cwd`, checked to be exactly `<FIN_PROJECT_DIR>/workspace/<sessionId>` of the session's
 * own environment (absolute, normal): not merely a folder ending in `workspace/<sessionId>`.
 * Throws `INTERNAL`.
 */
function workspaceCwd(s: Session, cwd: string, env: Readonly<Record<string, string>>, os: NodeJS.Platform, host = false): string {
  const path = os === "win32" ? win32 : posix;
  // A host sandbox (the probe) has no project: its cwd is the host's own `.../<host-id>` workspace.
  if (host) {
    if (!path.isAbsolute(cwd) || path.normalize(cwd) !== cwd || path.basename(cwd) !== s.id || !/^host-/.test(s.id)) {
      throw finError("INTERNAL", "the host sandbox's working directory is not its own workspace", { sessionId: s.id });
    }
    return cwd;
  }
  const project = env.FIN_PROJECT_DIR;
  if (project === undefined || !path.isAbsolute(project) || !path.isAbsolute(cwd) || path.normalize(cwd) !== cwd || cwd !== path.join(project, "workspace", s.id)) {
    throw finError("INTERNAL", "the session's working directory is not its own workspace", { sessionId: s.id });
  }
  return cwd;
}

/**
 * One instance's launch: the argv (Decision 4's order), `NO_COLOR` on top of the session
 * environment, and `thread/start`'s parameters. Throws a `FinError`: `PROVIDER_VERSION` for a
 * probe of another version than the one detected (`o.version`, default the pin) or a sandbox under which patches would not ask,
 * `SANDBOX_ENV` for a session environment that is not the session's own (`HOME`, `CODEX_HOME`,
 * a secret…), `INTERNAL` for a cwd outside `workspace/<sessionId>/` or an unreadable feature list,
 * `INTERNAL` when no binary is given (outside a test-hooks build's `FIN_CODEX_BIN`).
 */
export function codexLaunch(s: Session, spec: SessionSpec, probe: CodexProbe, os: NodeJS.Platform, o: CodexLaunchOptions): CodexLaunch {
  // The pin's feature list decides the `--disable`s (the drift reference, #874); the probe must be the running version's.
  const pinned = codexPinFacts().version;
  const running = o.version ?? pinned;
  if (probe.version !== running) {
    throw finError("PROVIDER_VERSION", `the Codex probe is of ${probe.version}, not the running ${running}`, { harness: "codex", version: probe.version, pinned }, "try again: Finisher probes the new version first");
  }
  const cwd = workspaceCwd(s, spec.cwd, spec.env, os, o.host === true);
  checkProbeFor(probe, o.mode, spec.env, os, o.host === true);
  const tools = codexTools(spec.tools);
  const thread = threadPolicy(o.mode, probe, os);
  // The session environment (`HOME` = `tmp/home`, `SHELL`, no `CODEX_HOME`) is the sandbox's; a
  // Codex process adds `NO_COLOR` and Remote Control off (`APP_SERVER_ENV`, #831), and the whole is held to the contract. A session's app
  // server is the CLI process (`cliHome`, plan 7D Task 19): the sandbox gives it `finisherd`'s
  // own `HOME` and `CODEX_HOME` at spawn and checks them in CLI mode (Decision 5 as amended).
  // TODO(owner O7): the CLI process's environment is §8.5's allow-list, not `finisherd`'s whole one.
  const env = { NO_COLOR: "1", ...APP_SERVER_ENV };
  assertSpawnEnv(env, s, os);
  assertSessionEnv({ ...spec.env, ...env }, s, { extra: harnessExtra("codex"), platform: os, ...(o.host === true ? { host: true } : {}) });
  const withheld = o.framesWithheld === true;
  const disabled = disabledFeatures(o.features ?? pinnedFeatures(pinned, os), { commands: tools.commands, mode: o.mode, os, ...(withheld ? { framesWithheld: true } : {}) });
  const enabled = forcedFeatures({ commands: tools.commands, mode: o.mode });
  const config = [
    ...FIXED_CONFIG,
    `web_search="${tools.webSearch ? "live" : "disabled"}"`,
    'shell_environment_policy.inherit="none"',
    // The environment of Codex's own commands (load-bearing since D2b): the session's own
    // (`HOME` = `tmp/home`, no `CODEX_HOME`), never the app server's. `shell_snapshot` adds the
    // user's shell rc exports on top (Q5(b), owner, 2026-11-18; AM-15).
    `shell_environment_policy.set=${tomlTable(spec.env)}`,
    SUBAGENTS_OFF,
    ...enabled.map((f) => `features.${f}=true`),
    ...(o.host === true ? [] : tmpExclusions(thread.sandbox, spec.env, os)),
    ...(o.host === true && os === "win32" ? [PROBE_WINDOWS_SANDBOX] : []),
  ];
  const binary = o.binary ?? devCodexBinary();
  if (binary === undefined) throw finError("INTERNAL", "a Codex launch plan needs the detected binary", { harness: "codex" });
  const argv = [binary, ...appServerArgs(config, disabled, o.host === true)];
  const startParams: Closed<ThreadStartParams> = {
    cwd,
    model: spec.model,
    ...thread,
    developerInstructions: withheld ? withFramesNote(spec.system) : spec.system,
    ephemeral: false,
    serviceName: "finisher",
    config: {},
  };
  return { argv, mode: o.mode, codexSandbox: probe.codexSandbox, env, startParams, disabledFeatures: disabled, enabledFeatures: enabled, tools, cliHome: o.host !== true };
}

/**
 * `thread/resume`'s parameters (Decision 4): the settings common with `l.startParams` (the mode's
 * reviewer, sandbox and approval policy among them, AM-8), never the start-only `ephemeral` or
 * `serviceName` (the pin's `ThreadResumeParams` has none). No dynamic tool is declared (D2b), so
 * none needs restoring.
 */
export function threadResumeParams(l: CodexLaunch, threadId: string): Closed<ThreadResumeParams> {
  if (threadId === "") throw finError("INVALID_REQUEST", "a Codex thread id is empty", {});
  const s = l.startParams;
  return {
    threadId,
    cwd: s.cwd ?? null,
    model: s.model ?? null,
    sandbox: s.sandbox ?? null,
    approvalPolicy: s.approvalPolicy ?? null,
    approvalsReviewer: s.approvalsReviewer ?? null,
    developerInstructions: s.developerInstructions ?? null,
    config: s.config ?? null,
  };
}
