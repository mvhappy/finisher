// The Claude Code launch plan (plan 7D Task 4; Decisions 1, 2, 4, 5, 7, 10, 12, 15, 21): the
// argv, the files under `agents/<id>/settings/` (the session settings, the MCP config, the role
// prompt) and the extra environment of one CLI instance. Pure: `writeLaunchFiles` writes the
// files, the adapter spawns `argv` through the session sandbox with `env` as `SpawnOptions.env`.
//
// - **Files, not argv,** carry the prompt and the settings: no prompt text in `ps`, and the
//   Windows command-line limit. `settings/` is a protected root of the `agent` profile, so the
//   CLI reads these files and cannot change them.
// - **The user's own home** (owner decision 2026-11-14, plan 7D Task 19, spec §8.6): the CLI runs
//   on `~/.claude` (or `finisherd`'s `CLAUDE_CONFIG_DIR`) with the user's hooks, MCP servers,
//   skills, `CLAUDE.md`, plugins and model settings, as the plain CLI; the adapter's spawn sets
//   `SpawnOptions.cliHome`. What still keeps the agent's own writing out is
//   `--setting-sources user`: verified on 2.1.321 (Task 19 Step 0) that it alone keeps the
//   workspace's `.claude/settings*.json`, `.mcp.json` (also under `enableAllProjectMcpServers`),
//   `CLAUDE.md` and `CLAUDE.local.md` out, so neither `--strict-mcp-config` nor
//   `CLAUDE_CODE_DISABLE_CLAUDE_MDS` is passed.
// - **`--tools` is the role's allow-set** intersected with the CLI tools Finisher maps (Decision
//   2), plus `Skill` for every session (the user's skills, asked like every tool): a tool a newer
//   CLI adds stays off. `--disallowedTools` is a second layer naming the agentic tools (native
//   subagents, workflows, cron, worktrees: they bypass Finisher's subagents, budgets and runs);
//   it never holds an `mcp__*` wildcard (deny beats allow: it would also remove Finisher's own
//   `finisher` server's tools and the user's).
// - **The settings file is written from a typed schema** (Task 0: one wrongly typed known key
//   makes `-p` drop the whole file silently, the `ask` list with it). Flag settings outrank the
//   user's, so a user `allow` never lifts Finisher's `ask`.
// - **The mode** (plan 7D Task 20; auto-modes plan AM-1, owner D2a 2026-11-16):
//   `agents.claudeCode.autoMode` (default on) launches `--permission-mode auto` and the settings'
//   `defaultMode: "auto"` with **no `ask` list** (an `ask` rule would skip the classifier for its
//   tool: no hybrid rules; `checkSettings` refuses one); off, `--permission-mode manual` and an
//   `ask` list naming every `--tools` tool, so every call reaches Finisher.
// - **The shell is Claude Code's own `Bash`** (owner Q1(b), 2026-11-18, AM-13): in `--tools` when
//   the role names `Bash` or `fin`; Finisher's brokered shell is gone (Q-C). `Bash` runs as the
//   CLI's child with the CLI's environment and grant. The `finisher` SDK MCP server is declared
//   for the documented `mcp__finisher__approve` permission-prompt fallback (Decision 10) only.
// - **Claude Code's own Bash sandbox** (AM-18, owner Q-B): `bash-sandbox.ts` decides the
//   `sandbox` keys an instance's settings carry (none on Windows, Q-W).
// - **Frames withheld** (#365, `agents.frames` off for the session's project): the settings'
//   `permissions.deny` holds `cli/frames.ts`' `Read` rules for image files under the project's
//   `workspace/` and the resolved `shared/`, and the role file ends with the note saying why; the argv
//   is unchanged.
// - **Reads denied** (#189, owner 2026-11-28, option (a) widened): where the CLI runs unconfined,
//   `permissions.deny` also holds `read-deny.ts`' `Read(//…)` rules for the agent profile's
//   deny-read list minus the CLI home (server data, the sensitive home paths), and, with the Bash
//   sandbox keys, `sandbox.filesystem.allowRead` the shell's holes in them (its own folders). The
//   two are the only `deny` rules a session's settings hold (`checkSettings`).
// - **Paths come from the sandbox**: `settings/` is derived from the session environment's
//   `TMPDIR`, so it names the directory the sandbox protects; `CLAUDE_CODE_TMPDIR` is the sandbox's
//   CLI temporary directory outside server data (`cli-tmp.ts`, #189, judge 2026-11-29), which the
//   sandbox grants and the environment check derives from `TMPDIR`.
// - **The session id** is the session ULID's 128 bits written as a UUID (Decision 12), so a
//   resume is `--resume=<uuid>` with no table between them.
import { randomBytes } from "node:crypto";
import { chmod, rename, rm, writeFile } from "node:fs/promises";
import { posix, win32 } from "node:path";
import type { Session } from "@finisher/contracts";
import { Schema } from "effect";
import { finError } from "../../errors.ts";
import type { SessionSpec } from "../adapter.ts";
import { claudeFrameRules, type FrameFolders, withFramesNote } from "../cli/frames.ts";
import { assertSpawnEnv } from "../sandbox-env.ts";
import { type SessionDirs, sessionDirs } from "../session-dirs.ts";
import type { SandboxSettings } from "./bash-sandbox.ts";
import { type ReadDeny, writableHoles } from "./read-deny.ts";
import { GIT_BASH_ENV } from "./git-bash.ts";
import { CANARY_STYLE, type ProbeResult } from "./probe-types.ts";

/** The instance's permission mode (`agents.claudeCode.autoMode`, AM-1): the CLI's classifier, or every call to Finisher. */
export type ClaudeMode = "auto" | "manual";

/** What one instance is started with: `argv` through the sandbox, `files` written first, `env` added. */
export interface LaunchPlan {
  readonly argv: string[];
  readonly files: { path: string; body: string }[];
  readonly env: Record<string, string>;
  /** The `--tools` set: the instance's allow-set for the init check (Decision 8). */
  readonly tools: readonly string[];
  /** The `finisher` SDK MCP server's tools this instance is served (`mcp__finisher__*`). */
  readonly mcpTools: readonly string[];
  /** `--permission-mode`: `auto` or `manual` (AM-1). */
  readonly mode: ClaudeMode;
  /** The tools the settings' `ask` list routes to Finisher (every `--tools` tool in manual mode; none in auto). */
  readonly asked: readonly string[];
  /** Role tool names no CLI tool maps to: never passed; the caller records a notice. */
  readonly dropped: readonly string[];
}

/** What the launch needs beyond the session, its spec and the probe. */
export interface LaunchContext {
  /** The detected CLI, absolute (`agents.claudeCode.path` or `PATH`, resolved). */
  readonly binary: string;
  /** The money left in the session's budget, in micros, at this (re)start; null without a money limit. */
  readonly remainingMoneyMicros: number | null;
  /** The sign-in is a subscription plan: its money is shown, not charged, so no backstop (Decision 15). */
  readonly planSignIn: boolean;
  /**
   * On a resume, the money the CLI counts from earlier runs against `--max-budget-usd` (Facts:
   * "on `--resume` totals restored from earlier runs count"), so the flag is the remainder on
   * top of it. Verified 2.1.321, Task 0: the totals are restored after the last process's clean
   * exit (then the adapter sets this), restarted after a kill (then 0).
   */
  readonly restoredCostMicros?: number;
  /** The permission mode (`agents.claudeCode.autoMode`, read per open; default `auto`). */
  readonly mode?: ClaudeMode;
  /** Claude Code's own Bash sandbox keys for this instance (`bash-sandbox.ts`), when it gets them. */
  readonly sandbox?: SandboxSettings;
  /**
   * `agents.frames` withholds frames for the session's project (#365, read per process start):
   * the folders the deny rules cover (`cli/frames.ts`).
   */
  readonly framesWithheld?: FrameFolders;
  /** The CLI runs unconfined (#189): its `Read` deny rules and the shell's holes (`read-deny.ts` `claudeReadDeny`). */
  readonly readDeny?: ReadDeny;
  /** Claude Code's CLI temporary directory (`cli-tmp.ts`, #189): `CLAUDE_CODE_TMPDIR`, outside server data. */
  readonly cliTmp: string;
}

/** The CLI tools Finisher maps, in `--tools` order (Decision 2; `Bash` again since 7D Task 20, AM-13). */
export const CLI_TOOLS = ["Read", "Edit", "Write", "Glob", "Grep", "WebFetch", "WebSearch", "Bash"] as const;

/** The CLI tool every session has whatever its role (plan 7D Task 19): the user's skills. */
export const SKILL_TOOL = "Skill";
/** The built-in agent's tool names: not CLI tools (`fin` is reached through `Bash`, AM-13). */
const BUILTIN_ONLY: ReadonlySet<string> = new Set(["fin", "workspace_read", "workspace_write", "workspace_list"]);

/** The second layer (Decision 2, with Task 0's additions from the 2.1.321 default set). */
export const DISALLOWED_TOOLS = [
  "Task",
  "Agent",
  "Workflow",
  "SendMessage",
  "Cron*",
  "ScheduleWakeup",
  "Monitor",
  "EnterWorktree",
  "ExitWorktree",
  "AskUserQuestion",
  "NotebookEdit",
  "ToolSearch",
  "EnterPlanMode",
  "ExitPlanMode",
  "ListAgents",
  "ReportFindings",
  "TaskStop",
] as const;

/** Finisher's SDK MCP server (Decision 21) and its tools as the CLI names them. */
export const MCP_SERVER = "finisher";
export const APPROVE_TOOL = `mcp__${MCP_SERVER}__approve`;

const SETTINGS_FILE = "claude.json";
const MCP_FILE = "mcp.json";
const ROLE_FILE = "role.md";

// The session settings (Decision 4 as plan 7D Task 19 amended it): every key typed to the one
// value a session may have. No `disableAllHooks`, `autoMemoryEnabled`, `attribution` or
// `cleanupPeriodDays`: the user's own hooks, memory, attribution and transcript retention apply.
const ClaudeSettings = Schema.Struct({
  crossSessionInbound: Schema.Literal("refuse"),
  permissions: Schema.Struct({
    defaultMode: Schema.Literals(["default", "auto"]),
    blockWritesOutsideWorkingDirectories: Schema.Literal(true),
    // Manual mode only: absent in auto mode (module docs; `checkSettings`).
    ask: Schema.optionalKey(Schema.Array(Schema.String.check(Schema.isMinLength(1)))),
    // `Read(//…)` rules only: the frames' (#365, `cli/frames.ts`) and the read denies' (#189, `read-deny.ts`).
    deny: Schema.optionalKey(Schema.Array(Schema.String.check(Schema.isMinLength(1)))),
  }),
  // Claude Code's own Bash sandbox (AM-18, #296; the same keys on 2.1.321 to 2.1.327): on, no
  // per-call escape, no auto-allow, no weaker nesting, no local binding, and only the allowance
  // `fin` needs (never every socket).
  sandbox: Schema.optionalKey(
    Schema.Struct({
      enabled: Schema.Literal(true),
      autoAllowBashIfSandboxed: Schema.Literal(false),
      allowUnsandboxedCommands: Schema.Literal(false),
      enableWeakerNestedSandbox: Schema.Literal(false),
      network: Schema.optionalKey(
        Schema.Struct({
          allowLocalBinding: Schema.Literal(false),
          allowUnixSockets: Schema.optionalKey(Schema.Array(Schema.String.check(Schema.isMinLength(1)))),
          allowedDomains: Schema.optionalKey(Schema.Array(Schema.String.check(Schema.isMinLength(1)))),
        }),
      ),
      // The shell's holes in the `Read` denies (#189): absolute paths, never a grant beyond them.
      // and (#189) the CLI temporary directories' parent denied, the session's own written.
      filesystem: Schema.optionalKey(
        Schema.Struct({
          allowRead: Schema.Array(Schema.String.check(Schema.isMinLength(1))),
          denyRead: Schema.optionalKey(Schema.Array(Schema.String.check(Schema.isMinLength(1)))),
          allowWrite: Schema.optionalKey(Schema.Array(Schema.String.check(Schema.isMinLength(1)))),
        }),
      ),
    }),
  ),
  // Exactly `{}`: a settings `env` would reach the CLI's tools past the sandbox's environment.
  env: Schema.Record(Schema.String, Schema.Never),
  /** The probe's canary only (Decision 4): an applied file shows it in `system/init`. */
  outputStyle: Schema.optionalKey(Schema.Literal(CANARY_STYLE)),
});
export type ClaudeSettings = typeof ClaudeSettings.Type;

const decodeSettings = Schema.decodeUnknownResult(ClaudeSettings);

/** A deny rule the settings may hold: `Read` of an absolute path (`cli/frames.ts`, `read-deny.ts`). */
const FRAME_DENY = /^Read\(\/\/[^\n]+\)$/;

/**
 * `body` as the session settings, or throws `INTERNAL`: a key of another type (or an unknown
 * one) would make the CLI drop the whole file without a sign (Task 0).
 */
export function checkSettings(body: unknown): ClaudeSettings {
  const r = decodeSettings(body, { onExcessProperty: "error" });
  if (r._tag === "Success") {
    // No hybrid rules (AM-2, D2a): an `ask` rule in auto mode would skip the classifier for its tool.
    if (r.success.permissions.defaultMode === "auto" && r.success.permissions.ask !== undefined) {
      throw finError("INTERNAL", "the Claude Code session settings name ask rules in auto mode", { issue: "askInAuto" });
    }
    // Only absolute `Read` path rules (#365, #189): a deny of a whole tool would beat every allow of it.
    if (r.success.permissions.deny?.some((d) => !FRAME_DENY.test(d))) {
      throw finError("INTERNAL", "the Claude Code session settings deny something other than an absolute Read path", { issue: "denyNotRead" });
    }
    // Holes in nothing: an `allowRead` with no `Read` deny would only widen the sandbox.
    if (r.success.sandbox?.filesystem !== undefined && (r.success.permissions.deny ?? []).length === 0) {
      throw finError("INTERNAL", "the Claude Code session settings open reads with no Read deny", { issue: "holesWithoutDeny" });
    }
    return r.success;
  }
  throw finError("INTERNAL", "the Claude Code session settings do not match their schema", { issue: String(r.failure) });
}

/**
 * The session settings for an instance whose `--tools` are `tools` in `mode` (Decision 4, AM-1):
 * in manual mode every enabled tool asks; in auto mode none does (the classifier decides), and
 * `sandbox` turns on Claude Code's own Bash sandbox (AM-18); `deny` is the frames' (#365) and the read denies' (#189) rules.
 */
export function sessionSettings(tools: readonly string[], mode: ClaudeMode, sandbox?: SandboxSettings, canary = false, deny?: readonly string[]): ClaudeSettings {
  return checkSettings({
    crossSessionInbound: "refuse",
    // No `allow` and no other `deny` path rules: deny beats allow, and a single-`/` path is
    // relative to the settings file (the frames' and read denies' rules are `//`, absolute). The `ask` list makes
    // every call of every enabled tool a `can_use_tool`.
    permissions: {
      defaultMode: mode === "auto" ? "auto" : "default",
      blockWritesOutsideWorkingDirectories: true,
      ...(mode === "auto" ? {} : { ask: [...tools] }),
      ...(deny === undefined ? {} : { deny: [...deny] }),
    },
    ...(sandbox === undefined ? {} : { sandbox }),
    env: {},
    ...(canary ? { outputStyle: CANARY_STYLE } : {}),
  });
}

/** The `--mcp-config` body: Finisher's SDK server only, served over `mcp_message`. */
export function mcpConfig(): { mcpServers: Record<string, { type: "sdk"; name: string }> } {
  return { mcpServers: { [MCP_SERVER]: { type: "sdk", name: MCP_SERVER } } };
}

/**
 * The role's allow-set as `--tools` (Decision 2 as plan 7D Tasks 19 and 20 amended it): the
 * mapped CLI tools it names, in `CLI_TOOLS` order (`Bash` when it names `Bash` or `fin`, AM-13),
 * then `Skill`. Names that map to nothing are `dropped`.
 */
export function cliTools(allow: readonly string[] | undefined): { tools: string[]; dropped: string[] } {
  const named = new Set(allow ?? []);
  if (named.has("fin")) named.add("Bash");
  const tools = [...CLI_TOOLS.filter((t) => named.has(t)), SKILL_TOOL];
  const known = new Set<string>([...CLI_TOOLS, SKILL_TOOL]);
  const dropped = [...named].filter((t) => !known.has(t) && !BUILTIN_ONLY.has(t));
  return { tools, dropped };
}

/**
 * The extra environment of every instance (Decision 5 as plan 7D Task 19 amended it):
 * non-secret switches, never a token. Telemetry, auto memory and `CLAUDE.md` are the user's
 * choice, as in the plain CLI; background tasks stay off (no turn outside a run) and the
 * auto-updater too (the probed version is the one that runs).
 */
export function launchEnv(cliTmp: string, os: NodeJS.Platform = process.platform, parent: Readonly<Record<string, string | undefined>> = process.env): Record<string, string> {
  // Windows: the Git Bash `finisherd` was told of reaches the CLI (`git-bash.ts`, AM-14).
  const gitBash = os === "win32" ? parent[GIT_BASH_ENV] : undefined;
  return {
    CLAUDE_CODE_TMPDIR: cliTmp,
    DISABLE_AUTOUPDATER: "1",
    CLAUDE_CODE_DISABLE_BACKGROUND_TASKS: "1",
    ...(gitBash === undefined || gitBash === "" ? {} : { [GIT_BASH_ENV]: gitBash }),
  };
}

/**
 * The money left as the dollars `--max-budget-usd` takes, or `BUDGET_EXCEEDED`: 2.1.321 drops a
 * value <= 0 (`maxBudgetUsd>0`), which would be no cap at all, so a spent budget (or a remainder
 * that is no whole number of micros) never launches.
 */
function maxBudgetUsd(s: Session, micros: number, restored: number): string {
  if (!Number.isSafeInteger(micros) || micros <= 0) {
    throw finError("BUDGET_EXCEEDED", "the session's money budget is used up", { sessionId: s.id, kind: "money", remaining: micros });
  }
  return String((micros + (Number.isSafeInteger(restored) && restored > 0 ? restored : 0)) / 1_000_000);
}

/**
 * The session's directories as its sandbox spells them, from the session environment's
 * `TMPDIR` (`<agents>/<id>/tmp`), or `SANDBOX_ENV`: absolute, normal, this session's.
 */
function sandboxDirs(s: Session, env: Readonly<Record<string, string>>, os: NodeJS.Platform): SessionDirs {
  const path = os === "win32" ? win32 : posix;
  const tmp = env.TMPDIR;
  const own = path.sep + path.join("agents", s.id, "tmp");
  if (tmp === undefined || !path.isAbsolute(tmp) || path.normalize(tmp) !== tmp || !tmp.endsWith(own)) {
    throw finError("SANDBOX_ENV", "the session environment is wrong: TMPDIR is not the session's own", { sessionId: s.id, name: "TMPDIR", reason: "not the session's own path" });
  }
  const dirs = sessionDirs(path.dirname(path.dirname(tmp)), s.id, os);
  // `sessionDirs` and the check above spell `tmp/` alike; a drift between them must not launch.
  if (dirs.tmp !== tmp) throw finError("INTERNAL", "the session's directories do not match its TMPDIR", { sessionId: s.id });
  return dirs;
}

/**
 * One instance's launch (Decision 1's order): a new session starts with `--session-id <uuid>`,
 * one with a provider reference resumes with `--resume=<uuid>`. Throws a `FinError`:
 * `PROVIDER_PROTOCOL` for a reference that is not this session's Claude Code session,
 * `INTERNAL` for settings that fail their schema, `SANDBOX_ENV` for a `TMPDIR` that is not the
 * session's own or an environment name outside the harness's, `BUDGET_EXCEEDED` for a money
 * budget with nothing left.
 */
export function launchPlan(s: Session, spec: SessionSpec, probe: ProbeResult, os: NodeJS.Platform, ctx: LaunchContext): LaunchPlan {
  const dirs = sandboxDirs(s, spec.env, os);
  const uuid = sessionUuid(s.id);
  const ref = spec.providerRef;
  if (ref !== null && (ref.kind !== "claudeCode" || ref.id !== uuid)) {
    throw finError("PROVIDER_PROTOCOL", "the session's provider reference is not its Claude Code session", { sessionId: s.id, kind: ref.kind });
  }
  const { tools, dropped } = cliTools(spec.tools);
  const budget = ctx.remainingMoneyMicros !== null && !ctx.planSignIn ? maxBudgetUsd(s, ctx.remainingMoneyMicros, ref === null ? 0 : (ctx.restoredCostMicros ?? 0)) : null;
  // Frames withheld (#365): the deny rules (a path they cannot spell refuses the launch) and the note.
  const frames = ctx.framesWithheld;
  const plan = instancePlan({
    binary: ctx.binary,
    dirs,
    os,
    uuid,
    resume: ref !== null,
    tools,
    mode: ctx.mode ?? "auto",
    ...(ctx.sandbox === undefined ? {} : { sandbox: ctx.sandbox }),
    ...(frames === undefined ? {} : { framesDeny: claudeFrameRules(frames, os) }),
    ...(ctx.readDeny === undefined ? {} : { readDeny: ctx.readDeny }),
    cliTmp: ctx.cliTmp,
    probe,
    model: spec.model,
    system: frames === undefined ? spec.system : withFramesNote(spec.system),
    budgetUsd: budget,
  });
  // The CLI's temporary directory is the sandbox's own (`assertSessionEnv` holds it to `TMPDIR`).
  assertSpawnEnv(plan.env, s, os);
  return { ...plan, dropped };
}

/** One instance's inputs once the session is resolved (`launchPlan`, and the probe's host instance). */
export interface InstanceArgs {
  readonly binary: string;
  /** The instance's directories as its sandbox spells them (`settings/`, `tmp/`). */
  readonly dirs: SessionDirs;
  readonly os: NodeJS.Platform;
  readonly uuid: string;
  /** `--resume=<uuid>` instead of `--session-id <uuid>`. */
  readonly resume: boolean;
  /** The `--tools` set (`cliTools`). */
  readonly tools: readonly string[];
  /** `--permission-mode` (AM-1). */
  readonly mode: ClaudeMode;
  /** Claude Code's own Bash sandbox keys (`bash-sandbox.ts`), when the instance gets them. */
  readonly sandbox?: SandboxSettings;
  readonly probe: Pick<ProbeResult, "permissionPath" | "restricted">;
  readonly model: string;
  readonly system: string;
  /** `--max-budget-usd`'s value, or null for none. */
  readonly budgetUsd: string | null;
  /** The probe's settings canary (Decision 4): `outputStyle` the init must show. */
  readonly canary?: boolean;
  /** The frames' `Read` deny rules (#365, `cli/frames.ts`), when frames are withheld. */
  readonly framesDeny?: readonly string[];
  /** The read denies (#189, `read-deny.ts`): their rules, and the shell's holes where the sandbox keys are written. */
  readonly readDeny?: ReadDeny;
  /** `CLAUDE_CODE_TMPDIR` (`cli-tmp.ts`, #189). */
  readonly cliTmp: string;
}

/** The argv, files and environment of one instance (Decision 1's order). Throws `INTERNAL` for settings that fail their schema. */
export function instancePlan(a: InstanceArgs): Omit<LaunchPlan, "dropped"> {
  const at = (name: string) => (a.os === "win32" ? win32 : posix).join(a.dirs.settings, name);
  const tools = [...a.tools];
  const mcpTools = a.probe.permissionPath === "mcp" ? [APPROVE_TOOL] : [];
  const deny = [...(a.framesDeny ?? []), ...(a.readDeny?.rules ?? [])];
  const holes = a.readDeny?.allowRead ?? [];
  // Written only with the sandbox keys; then a hole the sandbox could read as a glob refuses (re-check 5).
  const r = a.readDeny;
  const lists = (k: "denyRead" | "allowWrite") => (r?.[k] === undefined ? {} : { [k]: [...writableHoles(r[k])] });
  const sandbox = a.sandbox === undefined || holes.length === 0 || deny.length === 0 ? a.sandbox : { ...a.sandbox, filesystem: { allowRead: [...writableHoles(holes)], ...lists("denyRead"), ...lists("allowWrite") } };
  const files = [
    { path: at(SETTINGS_FILE), body: `${JSON.stringify(sessionSettings(tools, a.mode, sandbox, a.canary === true, deny.length === 0 ? undefined : deny), null, 2)}\n` },
    { path: at(MCP_FILE), body: `${JSON.stringify(mcpConfig(), null, 2)}\n` },
    { path: at(ROLE_FILE), body: a.system },
  ];
  const argv = [
    a.binary,
    "-p",
    ...["--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages"],
    ...["--permission-mode", a.mode, "--permission-prompts", "host"],
    ...["--permission-prompt-tool", a.probe.permissionPath === "mcp" ? APPROVE_TOOL : "stdio"],
    ...(a.probe.restricted === true ? ["--restricted"] : ["--setting-sources", "user"]),
    ...["--settings", at(SETTINGS_FILE), "--mcp-config", at(MCP_FILE)],
    ...["--tools", tools.join(","), "--disallowedTools", DISALLOWED_TOOLS.join(",")],
    ...["--append-system-prompt-file", at(ROLE_FILE), "--model", a.model],
    ...(a.resume ? [`--resume=${a.uuid}`] : ["--session-id", a.uuid]),
    ...(a.budgetUsd === null ? [] : ["--max-budget-usd", a.budgetUsd]),
  ];
  return { argv, files, env: launchEnv(a.cliTmp, a.os), tools, mcpTools, mode: a.mode, asked: a.mode === "auto" ? [] : tools };
}

/**
 * Writes `plan.files` (into `settings/`, which `ensureSessionDirs` made): each to a fresh
 * temporary name beside it (0600, exclusive), then renamed over the old one, so the CLI never
 * reads a half-written file.
 */
export async function writeLaunchFiles(plan: Pick<LaunchPlan, "files">, os: NodeJS.Platform = process.platform): Promise<void> {
  for (const f of plan.files) {
    const tmp = `${f.path}.${randomBytes(6).toString("hex")}.tmp`;
    try {
      await writeFile(tmp, f.body, { mode: 0o600, flag: "wx" });
      if (os !== "win32") await chmod(tmp, 0o600);
      await rename(tmp, f.path);
    } catch (e) {
      await rm(tmp, { force: true });
      throw e;
    }
  }
}

const CROCKFORD = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const ULID = /^[0-7][0-9A-HJKMNP-TV-Z]{25}$/;
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

/** A session ULID's 128 bits written as a UUID (Decision 12): lossless, no table. */
export function sessionUuid(ulid: string): string {
  const u = ulid.toUpperCase();
  if (!ULID.test(u)) throw finError("INVALID_REQUEST", "not a ULID", { ulid: ulid.slice(0, 32) });
  let n = 0n;
  for (const c of u) n = (n << 5n) | BigInt(CROCKFORD.indexOf(c));
  const h = n.toString(16).padStart(32, "0");
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
}

/** The inverse of `sessionUuid`: the ULID a UUID's 128 bits spell (upper case). */
export function sessionUlid(uuid: string): string {
  const id = uuid.toLowerCase();
  if (!UUID.test(id)) throw finError("INVALID_REQUEST", "not a UUID", { uuid: uuid.slice(0, 40) });
  let n = BigInt(`0x${id.replaceAll("-", "")}`);
  let out = "";
  for (let i = 0; i < 26; i++) {
    out = CROCKFORD[Number(n & 31n)]! + out;
    n >>= 5n;
  }
  return out;
}
