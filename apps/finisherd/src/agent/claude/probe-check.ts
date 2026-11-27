// The capability predicates of plan 7D Decision 8 (Task 5), apart from the probe's process code:
// what an `initialize` answer must hold, what every instance's `system/init` must hold
// (`checkInit`), the first-turn gate that holds an instance's events back until its init passed,
// and the `untestedVersion` notice (the `finisher` server's handshake is `mcp-host.ts`'s).
//
// Drift fails closed (Review Focus 6): a key the predicate reads that is absent is a failure
// naming it, never a pass. Since the owner decision of 2026-11-14 ("the CLI's own home", plan 7D
// Task 19) the user's own configuration reaches every instance by design: their MCP servers and
// their tools, plugins, skills, slash commands, subagent definitions, memory paths and
// additional directories are accepted, not refused. What is still checked (Decision 8 as
// amended) guards Finisher's own guarantees:
// - the native tools (`init.tools` without `mcp__*`) ⊆ the instance's `--tools`, and every tool
//   Finisher asked for is there; a `mcp__finisher__*` tool Finisher did not serve refuses (the
//   user's own `mcp__<server>__*` tools are admitted: owner question O2, recorded only);
// - `finisher` is `connected` (an unanswered handshake comes up `failed`, Task 0) and is
//   Finisher's own: **`finisher` is a reserved server name**, so a `finisher` entry that is not
//   the `sdk` one refuses, with the fix to rename the user's server (spec §8.6.2);
// - `session_id` the UUID Finisher passed; `permissionMode` the planned mode's (`auto` for
//   `--permission-mode auto`, `default` for `manual`; plan 7D Task 20 item 4): an `auto` launch
//   reporting `default` is auto mode not being available (AM-11, owner Q3(a): refused
//   `PROVIDER_UNAVAILABLE {reason: "autoModeUnavailable"}` with the fix, never silently run in
//   manual mode), any other value `isolation`;
// - an ignored sign-in (`oauth`): decided from the instance's `initialize.account`
//   (`signInIgnored`), never from `apiKeySource` (verified on 2.1.321, 7D Task 0: a claude.ai
//   sign-in reports `apiKeySource: "none"`);
// - every later init of the instance (the CLI sends one before every turn) repeating its first
//   on the stable keys (`INIT_STABLE_KEYS`: the user's MCP servers may connect late); a later
//   init dropping from `auto` to `default` is the circuit breaker (offset 296216175): AM-11 too;
// - with the probe's settings canary, `output_style` shows it (a settings file that fails the
//   CLI's validation is dropped whole and silently, Task 0).
import type { ErrorDetails, FinError, ProviderEvent } from "@finisher/contracts";
import { finError } from "../../errors.ts";
import { type GateStep as CliGateStep, eventGate } from "../cli/gate.ts";
import { type CliModel, parseClaudeInitialize } from "../catalogue/cli-models.ts";
import { type LaunchPlan, MCP_SERVER } from "./launch.ts";
import { CANARY_STYLE } from "./probe-types.ts";
import { isMcpToolCall } from "./mcp-host.ts";
import type { CliLine, SystemInit } from "./protocol.ts";

export { isMcpToolCall, mcpReply } from "./mcp-host.ts";

export { CANARY_STYLE } from "./probe-types.ts";

/** `PROVIDER_VERSION {missing, item?}`: what the installed CLI lacks or added. */
export function versionError(missing: string, message: string, extra: ErrorDetails["PROVIDER_VERSION"] = {}, fix?: string): FinError {
  return finError("PROVIDER_VERSION", message, { harness: "claudeCode", missing, ...extra }, fix);
}

/** The fix of a user MCP server named `finisher` (spec §8.6.2). */
export const RENAME_FIX = "rename your own MCP server named finisher in Claude Code's configuration (claude mcp list shows it): Finisher reserves the name";

const isolation = (item: string, version: string | undefined): FinError =>
  versionError("isolation", `the Claude Code instance is not isolated: ${item}`, { item, ...(version === undefined ? {} : { version }) });

/** The session UUID an instance's argv passes (`--session-id <uuid>` or `--resume=<uuid>`). */
export function planUuid(plan: Pick<LaunchPlan, "argv">): string | null {
  const i = plan.argv.indexOf("--session-id");
  if (i >= 0) return plan.argv[i + 1] ?? null;
  const r = plan.argv.find((a) => a.startsWith("--resume="));
  return r === undefined ? null : r.slice("--resume=".length);
}

export interface CheckOptions {
  /**
   * The CLI ignored the sign-in `auth status` reports: its `initialize.account` says so
   * (`signInIgnored`). The init is then refused `oauth` whatever its `apiKeySource`.
   */
  readonly signInIgnored?: boolean;
  /** The settings carried the probe's canary: `output_style` must show it. */
  readonly canary?: boolean;
  /** The probe's unsigned turn (Decision 8 step 2): `apiKeySource` must be `none`, else `unsigned`. */
  readonly unsigned?: boolean;
  /** The probe: an `auto` launch whose init says `default` passes (the first real instance completes it). */
  readonly autoPending?: boolean;
}

/** The fix of an auto-mode launch the CLI ran in another mode (AM-11). */
export const AUTO_MODE_FIX =
  "Claude Code's auto mode is not available for this sign-in, plan or model (or your settings turn it off); set agents.claudeCode.autoMode to false to run in manual mode";

/** `PROVIDER_UNAVAILABLE {reason: "autoModeUnavailable"}` (AM-11): `reported` is the init's mode. */
export function autoModeUnavailable(reported: unknown, version?: string): FinError {
  return finError("PROVIDER_UNAVAILABLE", "Claude Code's auto mode is not available", { harness: "claudeCode", reason: "autoModeUnavailable", reported: label(reported), ...(version === undefined ? {} : { version }) }, AUTO_MODE_FIX);
}

/** The `--permission-mode` an instance's argv passes (`auto` or `manual`). */
export function planMode(plan: Pick<LaunchPlan, "argv">): string | null {
  const i = plan.argv.indexOf("--permission-mode");
  return i >= 0 ? (plan.argv[i + 1] ?? null) : null;
}

/** The init's `permissionMode` for a planned mode (`manual` is `default`). */
const initMode = (mode: string | null): string => (mode === "auto" ? "auto" : "default");

/** Init keys the predicate reads that the decoder leaves optional: absent is a failure. */
const REQUIRED_KEYS = ["permissionMode", "apiKeySource", "mcp_servers"] as const;

/** A tool of an MCP server (`mcp__<server>__<tool>`): the CLI's native tools have no prefix. */
const isMcpTool = (t: string) => t.startsWith("mcp__");
/** Finisher's own server's tool prefix (a reserved name, spec §8.6.2). */
const FINISHER_TOOL = `mcp__${MCP_SERVER}__`;

const label = (v: unknown): string => (typeof v === "string" ? v : JSON.stringify(v) ?? String(v)).slice(0, 80);

/**
 * `init` against the instance `plan` started (Decision 8): null when it holds, else
 * `PROVIDER_VERSION {missing, item}` — `missing` a key's name when the key is absent,
 * `isolation` (with `item`) for a native tool outside `--tools`, a `finisher` tool Finisher did
 * not serve, a `finisher` server that is not Finisher's or a changed mode or session, `oauth` for
 * an ignored sign-in, `mcp` for a `finisher` server that is not connected, `settings` for a
 * missing canary.
 */
export function checkInit(init: SystemInit, plan: Pick<LaunchPlan, "argv" | "tools" | "mcpTools">, opts: CheckOptions = {}): FinError | null {
  const v = init.claude_code_version;
  for (const k of REQUIRED_KEYS) {
    if (init[k] === undefined) return versionError(k, `the Claude Code init has no ${k}`, { item: k, ...(v === undefined ? {} : { version: v }) });
  }
  if (init.session_id !== planUuid(plan)) return isolation("session_id", v);
  const want = initMode(planMode(plan));
  if (init.permissionMode !== want) {
    if (want === "auto" && init.permissionMode === "default") {
      if (opts.autoPending !== true) return autoModeUnavailable(init.permissionMode, v);
    } else return isolation(`permissionMode:${label(init.permissionMode)}`, v);
  }
  const allowed = new Set([...plan.tools, ...plan.mcpTools]);
  // The user's own MCP tools are admitted (module docs); Finisher's server's only as served.
  // TODO(owner O2): the user's own MCP tools recorded only, not routed through 7B's rules.
  for (const t of init.tools) if ((!isMcpTool(t) || t.startsWith(FINISHER_TOOL)) && !allowed.has(t)) return isolation(`tool:${label(t)}`, v);
  // `finisher` is reserved: an entry of that name that is not Finisher's SDK server refuses.
  for (const s of init.mcp_servers ?? []) {
    if (s.name === MCP_SERVER && s.source !== undefined && s.source !== "sdk") {
      return versionError("isolation", "an MCP server of the user's is named finisher, a name Finisher reserves for its own", { item: `mcp_server:${MCP_SERVER}`, ...(v === undefined ? {} : { version: v }) }, RENAME_FIX);
    }
  }
  const finisher = init.mcp_servers?.find((s) => s.name === MCP_SERVER);
  if (finisher?.status !== "connected") {
    return versionError("mcp", "Finisher's MCP server did not connect to the Claude Code instance", { item: MCP_SERVER, status: finisher?.status ?? "absent", ...(v === undefined ? {} : { version: v }) });
  }
  const present = new Set(init.tools);
  for (const t of [...plan.tools, ...plan.mcpTools]) {
    if (!present.has(t)) return versionError("tools", `the Claude Code instance lacks the tool ${t}`, { item: t, ...(v === undefined ? {} : { version: v }) });
  }
  // Verified on 2.1.321 (7D Task 0): a claude.ai sign-in reports `apiKeySource: "none"`, so
  // `apiKeySource` says nothing of an ignored sign-in; `initialize.account` does.
  if (opts.signInIgnored === true) {
    return versionError("oauth", "the Claude Code instance ignored its sign-in", { item: "account", ...(v === undefined ? {} : { version: v }) });
  }
  if (opts.unsigned === true && init.apiKeySource !== "none") {
    return versionError("unsigned", "the Claude Code probe instance is signed in by other means", { item: "apiKeySource", ...(v === undefined ? {} : { version: v }) });
  }
  if (opts.canary === true && init.output_style !== CANARY_STYLE) {
    return versionError("settings", "the Claude Code instance did not apply its settings file", { item: "outputStyle", ...(v === undefined ? {} : { version: v }) });
  }
  return null;
}

/** What step 1 learns from the `initialize` answer. Never the account itself: whether it is unsigned only. */
export interface InitializeFacts {
  readonly models: readonly CliModel[];
  readonly capabilities: readonly string[];
  /**
   * The account is exactly `{tokenSource: "none", apiProvider: "firstParty"}` and nothing else.
   * Anything more or other is a sign-in (2.1.321: an API key adds `apiKeySource`, an
   * `apiKeyHelper` is `tokenSource: "apiKeyHelper"`, Bedrock has `apiProvider: "bedrock"` and no
   * `tokenSource`), and the probe sends no user line.
   */
  readonly unsigned: boolean;
}

const isUnsigned = (account: Record<string, unknown>): boolean =>
  Object.keys(account).length === 2 && account.tokenSource === "none" && account.apiProvider === "firstParty";

/**
 * Whether an instance's `initialize.account` shows the CLI ignored a sign-in `auth status`
 * reports with `authMethod` (Decision 8 as Task 0 amended it): no account object, an unsigned
 * one (`tokenSource: "none"`), or for a plan sign-in (`claude.ai`) no `subscriptionType`.
 * Verified on 2.1.321 (7D Task 0): signed in with claude.ai the account is `{subscriptionType,
 * apiProvider}` (plus `email` once the CLI has the profile), with no `tokenSource` key; the
 * `subscriptionType` text varies for one account ("Claude Max", "Claude Ultra"), so only its
 * presence counts, never its value. TODO(7D Task 0 Step 4): a Console sign-in's account shape
 * (not run); only an unsigned account refuses it.
 */
export function signInIgnored(account: unknown, authMethod: string | undefined): boolean {
  if (typeof account !== "object" || account === null || Array.isArray(account)) return true;
  const a = account as Record<string, unknown>;
  if (a.tokenSource === "none") return true;
  return authMethod === "claude.ai" && (typeof a.subscriptionType !== "string" || a.subscriptionType === "");
}

const strings = (v: unknown): v is string[] => Array.isArray(v) && v.every((x) => typeof x === "string");

/**
 * The `initialize` answer's body (`control_response.response.response`) against Decision 8's
 * step 1: `models`, `capabilities`, `claude_code_version` equal to `version`, `output_style` the
 * canary (the probe always runs with it, on a throwaway home where no user `outputStyle` can
 * mask it; a settings file the CLI dropped answers `default`), an `account` object. A missing
 * one is `PROVIDER_VERSION {missing}`. `commands` is not checked (plan 7D Task 19: the user's
 * own skills and commands load).
 */
export function checkInitialize(body: unknown, version: string): InitializeFacts | FinError {
  if (typeof body !== "object" || body === null || Array.isArray(body)) return versionError("initialize", "the Claude Code initialize answer is not an object");
  const o = body as Record<string, unknown>;
  let models: CliModel[];
  try {
    models = parseClaudeInitialize(o);
  } catch {
    return versionError("models", "the Claude Code initialize answer has no models", { item: "models", version });
  }
  if (models.length === 0) return versionError("models", "the Claude Code initialize answer lists no models", { item: "models", version });
  if (!strings(o.capabilities)) return versionError("capabilities", "the Claude Code initialize answer has no capabilities", { item: "capabilities", version });
  if (o.claude_code_version !== version) {
    return versionError("version", "the Claude Code CLI reports another version than detected", { item: "claude_code_version", version, got: label(o.claude_code_version) });
  }
  if (o.output_style !== CANARY_STYLE) return versionError("settings", "the Claude Code CLI did not apply the probe's settings file", { item: "outputStyle", version });
  const account = o.account;
  if (typeof account !== "object" || account === null || Array.isArray(account)) {
    return versionError("account", "the Claude Code initialize answer has no account", { item: "account", version });
  }
  return { models, capabilities: o.capabilities, unsigned: isUnsigned(account as Record<string, unknown>) };
}

// ---- the first-turn gate ----

/**
 * The init keys a later init must repeat (Decision 8 as plan 7D Task 19 amended it): the mode,
 * the output style and the native tools. The user's MCP servers and their tools may connect
 * late, so `mcp_servers` and the `mcp__*` tools may change.
 */
export const INIT_STABLE_KEYS = ["permissionMode", "output_style", "tools"] as const;

const nativeTools = (i: SystemInit) => (i.tools ?? []).filter((t) => !isMcpTool(t));

/**
 * A later init against the instance's first: null when every stable key (`INIT_STABLE_KEYS`,
 * `tools` as its native tools) is the same (2.1.321 repeats the first exactly within one process,
 * 7D Task 0 s1a/s1b/s1d), else `isolation` naming the first key that differs. Other keys may
 * change (`model`: a plan's automatic fallback; the session shows it as a notice).
 */
export function initChanged(first: SystemInit, later: SystemInit): FinError | null {
  const a = first as unknown as Record<string, unknown>;
  const b = later as unknown as Record<string, unknown>;
  for (const k of INIT_STABLE_KEYS) {
    const [x, y] = k === "tools" ? [nativeTools(first), nativeTools(later)] : [a[k], b[k]];
    // The circuit breaker turned auto mode off mid-instance (AM-11).
    if (k === "permissionMode" && x === "auto" && y === "default") return autoModeUnavailable(y, later.claude_code_version);
    if (JSON.stringify(x) !== JSON.stringify(y)) return isolation(`init:${label(k)}`, later.claude_code_version);
  }
  return null;
}

/** What the caller does with a line (`cli/gate.ts`): pass these on, nothing yet, or stop the instance. */
export type GateStep = CliGateStep<CliLine>;

export interface FirstTurnGate {
  /** Feed every decoded line of the instance, in order. */
  push(line: CliLine): GateStep;
  readonly state: "waiting" | "open" | "refused";
}

/** Lines the caller always handles at once: the SDK MCP handshake and answers to its own requests. */
const passes = (l: CliLine): boolean => (l.kind === "controlRequest" && l.request.subtype === "mcp_message" && !isMcpToolCall(l.request.message)) || l.kind === "controlResponse";

/**
 * Holds every event of an instance back until its `system/init` passes `checkInit` (Decision 8,
 * Review Focus 1), so nothing reaches the runtime from an instance that fails it. Then it
 * releases what it held in arrival order, the init last, and forwards everything. The CLI sends
 * an init before every turn (verified on 2.1.321, 7D Task 0): each one is checked, in any
 * state, and must repeat the instance's first on every stable key (`initChanged`: a tool
 * set, server or mode that changed mid-instance is `PROVIDER_VERSION {missing: "isolation",
 * item: "init:<key>"}`; a model change is not, `session.ts` shows it); a
 * failing one refuses (the caller kills the instance and fails the turn). A later init is
 * forwarded alone: nothing is held once the gate is open. A `result` before any init releases that
 * `result` alone when it is an error (an unknown `--resume`), dropping what was held, and
 * refuses otherwise. Held lines include `can_use_tool`, an MCP `tools/call` and every other CLI
 * request. A cancel whose request is held drops that request (it never reaches the runtime, Task
 * 8); any other cancel is forwarded. Control lines the caller must answer at once (the MCP
 * handshake, control responses) always pass; a refused instance's other control requests too,
 * so a caller may deny them (Task 7's session instead kills the instance at once and drops every
 * later line).
 */
export function firstTurnGate(plan: Pick<LaunchPlan, "argv" | "tools" | "mcpTools">, opts: CheckOptions = {}): FirstTurnGate {
  let first: SystemInit | undefined;
  // The Claude predicate: every init checked, and each later one against the instance's first.
  const gate = eventGate<CliLine>((line) => {
    const init = line as SystemInit & CliLine;
    const e = checkInit(init, plan, opts) ?? (first === undefined ? null : initChanged(first, init));
    if (e === null) first ??= init;
    return e;
  });
  return {
    get state() {
      return gate.state;
    },
    push(line) {
      if (passes(line)) return { kind: "forward", lines: [line] };
      if (gate.state === "refused") return line.kind === "controlRequest" ? { kind: "forward", lines: [line] } : { kind: "drop" };
      if (line.kind === "controlCancel") {
        return gate.withdraw((h) => h.kind === "controlRequest" && h.request_id === line.request_id) ? { kind: "drop" } : { kind: "forward", lines: [line] };
      }
      if (line.kind === "init") return gate.verify(line);
      if (gate.state === "waiting" && line.kind === "result") {
        if (!line.is_error) return gate.refuse(versionError("init", "the Claude Code instance ended a turn without its init", { item: "system/init" }));
        gate.discard();
        return { kind: "forward", lines: [line] };
      }
      return gate.push(line);
    },
  };
}

// ---- untested versions ----

/**
 * The versions Task 15's recorded transcript suite passes (`test/fixtures/claude/<version>/`,
 * checked by `floor_is_lowest_passing_version`): they run without the `untestedVersion` notice,
 * every other version on the probe alone (spec §4.5). Added per Finisher release with a recording.
 */
export const TESTED_VERSIONS: readonly string[] = ["2.1.321"];

/**
 * A notice source for the session layer (Task 7): `notice {untestedVersion}` the first time a
 * version outside `tested` is used, null for a tested version and on every later use.
 */
export function untestedVersionNotices(tested: readonly string[] = TESTED_VERSIONS): (version: string) => ProviderEvent | null {
  const seen = new Set<string>();
  return (version) => {
    if (tested.includes(version) || seen.has(version)) return null;
    seen.add(version);
    return { type: "notice", name: "untestedVersion", details: { harness: "claudeCode", version } };
  };
}
