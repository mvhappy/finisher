// Codex's notifications as the runtime's `ProviderEvent`s (plan 7E Task 10, Decision 14). Pure
// but for its per-instance memory (the names already noticed, the items started, the retries of
// the open turn, the usage totals seen): the session (`session.ts`) feeds it every decoded
// notification of its thread that passed the instance gate, and ends turns itself (`turnEnd`).
//
// - Deltas: `item/agentMessage/delta` → `messageDelta`, `item/reasoning/summaryTextDelta` →
//   `reasoningDelta`, `item/fileChange/outputDelta`, `item/commandExecution/outputDelta` and
//   `item/commandExecution/terminalInteraction` (what was written to the command, on its own
//   item) → `toolOutputDelta` (streamed, never stored). Raw reasoning and plan deltas are not
//   streamed.
// - `item/completed`: `agentMessage` → `message {assistant}`; `reasoning` → `reasoning {summary,
//   text?}` (the raw `content` only where Codex emits it); `plan` → `plan`; `contextCompaction` (or
//   `thread/compacted`, once per turn) → `notice {compacted}`; `userMessage` (the turn's input and
//   joined steers) → nothing.
// - Tool pairs: `fileChange` → `toolStarted {tool: "apply_patch", input: {changes: [{path, kind:
//   {type, move_path?}, diff}]}}` (plain JSON: `permissions.ts`'s path rules, the CLI-home check
//   and the lifts read every `path` and `move_path` of it, #175) at `item/started` and
//   `toolCompleted {ok: status == completed}` at `item/completed`; Codex's own commands (owner
//   D2b: `commandExecution` from the agent or unified exec) → `shell {command, cwd}` (a string
//   command, as `permissions.ts` and attribution read it) and `toolCompleted {ok: status ==
//   completed, output: {status, exitCode, output}}`, the output capped at `COMMAND_OUTPUT_MAX`;
//   `webSearch`
//   → `WebSearch`; `mcpToolCall` (a server of the user's own Codex configuration: Decision 14 as
//   amended by the owner, 2026-11-14) → `mcp:<server>/<tool>`, never killed. A completion without
//   its start announces it first.
// - The user's own hooks: `hookPrompt` and every `hook/*` notification → `notice {hook: <kind>}`;
//   MCP server status (`mcpServer/*` notifications) → `notice {mcpServer}`.
// - **Killed, not noticed** (Decision 14 as amended: off by design): `collabAgentToolCall` and
//   `subAgentActivity` (native subagents), a `userShell` command (only `thread/shellCommand`
//   makes one, which Finisher never sends: AM-12), `imageGeneration`, `enteredReviewMode` →
//   `notice {unexpected}` and `kill` (`PROVIDER_VERSION {missing: "unexpectedItem"}`).
//   `exitedReviewMode`, `imageView`, `sleep`, `functionCallOutput` and `dynamicToolCall` (none is
//   declared since D2b) → `notice {unexpected}` only. A kind this pin does not know → `unknown`
//   once.
// - **The guardian** (auto mode, AM-3): `item/autoApprovalReview/completed` → `harnessDecision
//   {providerId: targetItemId ?? reviewId, decision: approved → allow, else deny, by: "guardian",
//   reason: rationale (≤ 1 KiB), risk}`; its `started` → nothing. Both are `[UNSTABLE]` in the
//   pin's schema: one that does not decode is `notice {guardianUnstable}`, never a kill
//   (`rpc.ts` `UNSTABLE_NOTIFICATIONS`). `autoApprovalReview/strictReviewRequired` → `notice
//   {strictReview}`; `guardianWarning` → `notice {guardianWarning}`, its message capped. Codex's
//   Windows sandbox notifications → `notice {codexWindowsSandbox}` (`notices.ts`, Q-W).
// - `thread/tokenUsage/updated` → `usage` through `UsageSource` (Task 13's `usage.ts` replaces
//   `TotalDeltaUsage`); `turn/plan/updated` → `plan`; `error {willRetry: true}` → `notice
//   {retry}` (a final `error` is the turn's, in `turn/completed`); `warning`, `configWarning`,
//   `deprecationNotice`, `model/rerouted`, `account/updated` → notices. Thread and turn
//   housekeeping, `remoteControl/status/changed` (it names the host, Task 0) and
//   `serverRequest/resolved` (the session's) → nothing; any other method → `unknown` once.
import type { FinError, ProviderEvent } from "@finisher/contracts";
import { finError } from "../../errors.ts";
import * as P from "./generated/protocol.ts";
import { codexSandboxNotices } from "./notices.ts";
import type { KnownNotification, ServerNotification } from "./rpc.ts";

type Event = ProviderEvent;
type Params<M extends KnownNotification["method"]> = Extract<KnownNotification, { method: M }>["params"];
type Item = Params<"item/completed">["item"];
type TurnT = Params<"turn/completed">["turn"];
type TurnErrorT = NonNullable<TurnT["error"]>;

/** The sign-in commands' printer (`finisherd provider signin codex`, Task 6). */
export const SIGNIN_FIX = "finisherd provider signin codex";
const HARNESS = "codex";

/** What one notification becomes: its events and, when the design broke, why the instance must die. */
export interface Mapped {
  readonly events: Event[];
  readonly kill?: FinError;
}

/** Where `thread/tokenUsage/updated` becomes `usage` (Task 13's `usage.ts` replaces the default). */
export interface UsageSource {
  usage(u: Params<"thread/tokenUsage/updated">): Event[];
}

/**
 * Each update charged as the delta of `total` over the last `total` this instance saw
 * (Decision 15's rule, without Task 13's resume baseline or money): input less its cached part,
 * cached input as `cacheRead`, `reasoningOutputTokens` as `reasoning`. Nothing new is no event.
 */
export class TotalDeltaUsage implements UsageSource {
  #last: P.TokenUsageBreakdown | null = null;

  usage(u: Params<"thread/tokenUsage/updated">): Event[] {
    const t = u.tokenUsage.total;
    const l = this.#last ?? { inputTokens: 0, cachedInputTokens: 0, outputTokens: 0, reasoningOutputTokens: 0, totalTokens: 0, cacheWriteInputTokens: 0 };
    this.#last = t;
    const d = (a: number | undefined, b: number | undefined) => Math.max(0, (a ?? 0) - (b ?? 0));
    const cacheRead = d(t.cachedInputTokens, l.cachedInputTokens);
    const input = Math.max(0, d(t.inputTokens, l.inputTokens) - cacheRead);
    const e = { type: "usage" as const, input, output: d(t.outputTokens, l.outputTokens), cacheRead, cacheWrite: d(t.cacheWriteInputTokens, l.cacheWriteInputTokens), reasoning: d(t.reasoningOutputTokens, l.reasoningOutputTokens) };
    return e.input + e.output + e.cacheRead + e.cacheWrite + e.reasoning === 0 ? [] : [e];
  }
}

/** The most characters of a command's output its tool result keeps (Codex caps what it runs itself). */
export const COMMAND_OUTPUT_MAX = 65_536;
/** The most characters of the guardian's rationale (and of its warnings) a node or notice keeps. */
export const GUARDIAN_REASON_MAX = 1024;

/** Item kinds Finisher's design turned off: their presence kills the instance (a `userShell` command too). */
const KILLED: ReadonlySet<string> = new Set(["collabAgentToolCall", "subAgentActivity", "imageGeneration", "enteredReviewMode"]);
/** Item kinds no Finisher setting asks for, shown but harmless. */
const NOTICED: ReadonlySet<string> = new Set(["imageView", "sleep", "exitedReviewMode", "functionCallOutput", "dynamicToolCall"]);
/** A command from `thread/shellCommand` (never sent, AM-12), not the model's. */
const userShell = (item: Item): boolean => item instanceof P.UnknownMember || item.type !== "commandExecution" ? false : nameOf(item.source) === "userShell";
/** Notifications that carry nothing the record needs. */
const SILENT: ReadonlySet<string> = new Set([
  "remoteControl/status/changed",
  "thread/started",
  "thread/status/changed",
  "thread/closed",
  "thread/reverted",
  "thread/name/updated",
  "thread/section/changed",
  "thread/settings/updated",
  "turn/started",
  "turn/completed",
  "turn/diff/updated",
  "turn/moderationMetadata",
  "serverRequest/resolved",
  "item/plan/delta",
  "item/reasoning/summaryPartAdded",
  "item/reasoning/textDelta",
  "item/autoApprovalReview/started",
  "item/fileChange/patchUpdated",
  "item/mcpToolCall/progress",
]);

const clip = (s: string, n = 500) => s.slice(0, n);
const str = (v: unknown): string | undefined => (typeof v === "string" ? v.slice(0, 128) : undefined);
/** An MCP server status notification's notice: the method, and the server's name and status when given. */
function mcpStatus(method: string, params: unknown): Record<string, string> {
  const p = (params ?? {}) as { name?: unknown; status?: unknown };
  const name = str(p.name);
  const status = str(p.status);
  return { method: method.slice(0, 64), ...(name === undefined ? {} : { name }), ...(status === undefined ? {} : { status }) };
}
const nameOf = (v: unknown): string => (v instanceof P.UnknownMember ? v.name : typeof v === "string" ? v : "unknown");

/** A patch's changes as plain JSON (`{path, kind: {type, move_path?}, diff}`, #175). */
function plainChanges(changes: readonly P.FileUpdateChange[]): unknown[] {
  return changes.map((c) => {
    const k = c.kind as unknown;
    const type = k instanceof P.UnknownMember ? k.name : nameOf((k as { type?: unknown } | null)?.type);
    const move = (k as { move_path?: unknown } | null)?.move_path;
    const kind = { type, ...(move === undefined ? {} : { move_path: typeof move === "string" ? move : null }) };
    return { path: c.path, kind, diff: c.diff };
  });
}
const PLAN_STATUS: ReadonlySet<string> = new Set(["pending", "inProgress", "completed"]);
const planStatus = (s: unknown): "pending" | "inProgress" | "completed" => (typeof s === "string" && PLAN_STATUS.has(s) ? (s as "pending") : "pending");

/** A `CodexErrorInfo`'s name and, for the HTTP variants, its status. */
export function errorInfo(info: unknown): { readonly name: string; readonly status: number | null } {
  if (info === null || info === undefined) return { name: "none", status: null };
  if (typeof info === "string") return { name: info, status: null };
  if (info instanceof P.UnknownMember) return { name: info.name, status: null };
  if (typeof info === "object") {
    const [key, body] = Object.entries(info as Record<string, unknown>)[0] ?? ["unknown", null];
    const status = (body as { httpStatusCode?: unknown } | null)?.httpStatusCode;
    return { name: key, status: typeof status === "number" ? status : null };
  }
  return { name: "unknown", status: null };
}

/** A retried failure as the built-in agent's retry notice names it (one shape for consumers). */
export function retryCode(info: unknown): string {
  const { name, status } = errorInfo(info);
  if (name === "unauthorized" || status === 401 || status === 403) return "PROVIDER_AUTH";
  if (name === "usageLimitExceeded" || name === "rateLimitExceeded" || status === 429) return "PROVIDER_RATE_LIMITED";
  if (name === "serverOverloaded" || (status !== null && status >= 500)) return "PROVIDER_OVERLOADED";
  return "PROVIDER_UNAVAILABLE";
}

/**
 * A failed turn's error from its `codexErrorInfo` (Decision 14). Task 0 (unsigned): a signed-out
 * turn fails `httpConnectionFailed {401}` after four `responseStreamDisconnected {401}` retries,
 * not `unauthorized`, so any 401 (or 403) is `PROVIDER_AUTH`.
 */
export function turnError(e: TurnErrorT | null | undefined): FinError {
  const { name, status } = errorInfo(e?.codexErrorInfo);
  const details = { harness: HARNESS, codexErrorInfo: name, ...(status === null ? {} : { status }) };
  const message = clip(e?.message ?? "", 200);
  if (name === "unauthorized" || status === 401 || status === 403) return finError("PROVIDER_AUTH", "Codex's sign-in was refused", details, SIGNIN_FIX);
  if (name === "usageLimitExceeded" || name === "rateLimitExceeded" || status === 429) return finError("PROVIDER_RATE_LIMITED", `Codex is rate limited: ${message}`, details);
  if (name === "serverOverloaded") return finError("PROVIDER_OVERLOADED", "Codex's model is overloaded", details);
  if (name === "modelNotFound") return finError("MODEL_UNKNOWN", `Codex does not offer the session's model: ${message}`, details);
  if (name === "contextWindowExceeded") return finError("PROVIDER_UNAVAILABLE", "the Codex thread is past its model's context window", { ...details, reason: "contextWindow" }, "start a new session");
  if (name === "sessionBudgetExceeded") return finError("BUDGET_EXCEEDED", "Codex reports the session's budget used up", { ...details, kind: "provider" });
  return finError("PROVIDER_UNAVAILABLE", `Codex failed the turn: ${message}`, { ...details, reason: "turnError" });
}

const failed = (e: FinError): Event => ({ type: "turnFailed", error: { code: e.code, message: e.message, details: e.details, ...(e.fix === undefined ? {} : { fix: e.fix }) } });

/**
 * The event `turn/completed` ends the turn with (Decision 14): `completed` → `turnCompleted`;
 * `interrupted` while Finisher interrupts → `turnCompleted {interrupted}`, otherwise (an interrupt
 * Finisher did not ask for, 7D part B S1) a failure; `failed` → `turnError`; anything else (an
 * `inProgress` end, a status this pin does not know) fails the turn closed.
 */
export function turnEnd(turn: TurnT, interrupting: boolean): Event {
  const status = nameOf(turn.status);
  if (status === "completed") return { type: "turnCompleted", stopReason: "endTurn" };
  if (status === "interrupted") {
    if (interrupting) return { type: "turnCompleted", stopReason: "interrupted" };
    return failed(finError("PROVIDER_UNAVAILABLE", "Codex interrupted the turn itself", { harness: HARNESS, reason: "interruptedByCodex" }));
  }
  if (status === "failed") return failed(turnError(turn.error));
  return failed(finError("PROVIDER_PROTOCOL", `a Codex turn ended ${clip(status, 64)}`, { harness: HARNESS, status: clip(status, 64) }));
}

/** A completed guardian review as the CLI's own decision (module docs). */
function guardianDecision(p: Params<"item/autoApprovalReview/completed">): Event {
  const r = p.review;
  const reason = typeof r.rationale === "string" && r.rationale !== "" ? { reason: r.rationale.slice(0, GUARDIAN_REASON_MAX) } : {};
  const risk = r.riskLevel == null ? {} : { risk: nameOf(r.riskLevel).slice(0, 64) };
  const target = typeof p.targetItemId === "string" && p.targetItemId !== "" ? p.targetItemId : p.reviewId;
  return { type: "harnessDecision", providerId: target, decision: nameOf(r.status) === "approved" ? "allow" : "deny", by: "guardian", ...reason, ...risk };
}

/** What one instance's notifications become, with the memory the mapping needs. */
export class CodexMapper {
  readonly #usage: UsageSource;
  readonly #noticed = new Set<string>();
  /** Items announced as tools (their `toolStarted` sent), and items already killed or noticed. */
  readonly #started = new Set<string>();
  readonly #seen = new Set<string>();
  #retries = 0;
  #compacted = false;

  constructor(usage: UsageSource = new TotalDeltaUsage()) {
    this.#usage = usage;
  }

  /** The open turn ended: the per-turn memory starts again. */
  turnEnded(): void {
    this.#retries = 0;
    this.#compacted = false;
  }

  #unknown(name: string): Event[] {
    if (this.#noticed.has(name)) return [];
    this.#noticed.add(name);
    return [{ type: "unknown", name: name.slice(0, 64) }];
  }

  map(n: ServerNotification): Mapped {
    const events = (e: Event[]): Mapped => ({ events: e });
    if (n.method === "unknown") {
      if (n.undecoded === true) return events([{ type: "notice", name: "guardianUnstable", details: { harness: HARNESS, method: n.name } }]);
      if (n.name.startsWith("hook/")) return events([{ type: "notice", name: "hook", details: n.name.slice(0, 64) }]);
      if (n.name.startsWith("mcpServer/")) return events([{ type: "notice", name: "mcpServer", details: mcpStatus(n.name, n.params) }]);
      return events(this.#unknown(n.name));
    }
    if (SILENT.has(n.method)) return events([]);
    switch (n.method) {
      case "item/agentMessage/delta":
        return events(n.params.delta === "" ? [] : [{ type: "messageDelta", text: n.params.delta }]);
      case "item/reasoning/summaryTextDelta":
        return events(n.params.delta === "" ? [] : [{ type: "reasoningDelta", text: n.params.delta }]);
      case "item/fileChange/outputDelta":
      case "item/commandExecution/outputDelta":
        return events(n.params.delta === "" ? [] : [{ type: "toolOutputDelta", providerId: n.params.itemId, text: n.params.delta }]);
      case "item/commandExecution/terminalInteraction":
        return events(n.params.stdin === "" ? [] : [{ type: "toolOutputDelta", providerId: n.params.itemId, text: n.params.stdin }]);
      case "item/autoApprovalReview/completed":
        return events([guardianDecision(n.params)]);
      case "autoApprovalReview/strictReviewRequired":
        return events([{ type: "notice", name: "strictReview", details: { harness: HARNESS } }]);
      case "guardianWarning":
        return events([{ type: "notice", name: "guardianWarning", details: { harness: HARNESS, message: clip(n.params.message, GUARDIAN_REASON_MAX) } }]);
      case "windowsSandbox/setupCompleted":
      case "windows/worldWritableWarning":
        return events(codexSandboxNotices(n));
      case "item/started":
        return this.#item(n.params.item, false);
      case "item/completed":
        return this.#item(n.params.item, true);
      case "turn/plan/updated":
        return events([{ type: "plan", steps: n.params.plan.map((s) => ({ text: s.step, status: planStatus(s.status) })) }]);
      case "thread/compacted":
        return events(this.#compaction());
      case "thread/tokenUsage/updated":
        return events(this.#usage.usage(n.params));
      case "error":
        if (!n.params.willRetry) return events([]);
        return events([{ type: "notice", name: "retry", details: { attempt: ++this.#retries, code: retryCode(n.params.error.codexErrorInfo) } }]);
      case "warning":
        return events([{ type: "notice", name: "warning", details: { harness: HARNESS, message: clip(n.params.message) } }]);
      case "configWarning":
        return events([{ type: "notice", name: "configWarning", details: { harness: HARNESS, summary: clip(n.params.summary), ...(n.params.path == null ? {} : { path: clip(n.params.path, 1024) }) } }]);
      case "deprecationNotice":
        return events([{ type: "notice", name: "deprecation", details: { harness: HARNESS, summary: clip(n.params.summary) } }]);
      case "model/rerouted":
        return events([{ type: "notice", name: "modelRerouted", details: { from: clip(n.params.fromModel, 128), to: clip(n.params.toModel, 128), reason: nameOf(n.params.reason) } }]);
      case "account/updated":
        // Task 14 re-reads the account; the method and plan words only, never a label.
        return events([{ type: "notice", name: "accountUpdated", details: { harness: HARNESS, authMode: n.params.authMode == null ? null : nameOf(n.params.authMode), planType: n.params.planType == null ? null : nameOf(n.params.planType) } }]);
      default:
        return events(this.#unknown(n.method));
    }
  }

  #compaction(): Event[] {
    if (this.#compacted) return [];
    this.#compacted = true;
    return [{ type: "notice", name: "compacted", details: { harness: HARNESS } }];
  }

  /** A tool item's start, once (also when only its completion arrives). */
  #start(id: string, tool: string, input: unknown): Event[] {
    if (this.#started.has(id)) return [];
    this.#started.add(id);
    return [{ type: "toolStarted", providerId: id, tool, input }];
  }

  #item(item: Item, completed: boolean): Mapped {
    if (item instanceof P.UnknownMember) return { events: this.#unknown(`item/${item.name}`) };
    const kind = item.type;
    // The user's own hooks (Decision 14 as amended): shown once, when the prompt is complete.
    if (item.type === "hookPrompt") return { events: completed ? [{ type: "notice", name: "hook", details: "hookPrompt" }] : [] };
    if (KILLED.has(kind) || NOTICED.has(kind) || userShell(item)) {
      // Once per item, at whichever of its notifications comes first.
      if (this.#seen.has(item.id)) return { events: [] };
      this.#seen.add(item.id);
      const events: Event[] = [{ type: "notice", name: "unexpected", details: { harness: HARNESS, kind } }];
      if (!KILLED.has(kind) && !userShell(item)) return { events };
      return { events, kill: finError("PROVIDER_VERSION", `Codex ran a ${kind}, which Finisher turned off`, { harness: HARNESS, missing: "unexpectedItem", item: kind }, "reinstall Finisher") };
    }
    switch (item.type) {
      case "fileChange": {
        const start = this.#start(item.id, "apply_patch", { changes: plainChanges(item.changes) });
        if (!completed) return { events: start };
        return { events: [...start, { type: "toolCompleted", providerId: item.id, ok: nameOf(item.status) === "completed", output: { status: nameOf(item.status) } }] };
      }
      case "commandExecution": {
        const start = this.#start(item.id, "shell", { command: item.command, cwd: item.cwd });
        if (!completed) return { events: start };
        const status = nameOf(item.status);
        const output = { status, exitCode: item.exitCode ?? null, output: (item.aggregatedOutput ?? "").slice(0, COMMAND_OUTPUT_MAX) };
        return { events: [...start, { type: "toolCompleted", providerId: item.id, ok: status === "completed", output }] };
      }
      case "webSearch": {
        const start = this.#start(item.id, "WebSearch", { query: item.query });
        if (!completed) return { events: start };
        return { events: [...start, { type: "toolCompleted", providerId: item.id, ok: true, output: { query: item.query, ...(item.action == null ? {} : { action: item.action }) } }] };
      }
      case "mcpToolCall": {
        const start = this.#start(item.id, `mcp:${clip(item.server, 64)}/${clip(item.tool, 64)}`, item.arguments);
        if (!completed) return { events: start };
        const ok = nameOf(item.status) === "completed";
        return { events: [...start, { type: "toolCompleted", providerId: item.id, ok, output: ok ? (item.result ?? null) : { error: item.error ?? null } }] };
      }
      default:
        break;
    }
    if (!completed) return { events: [] };
    switch (item.type) {
      case "agentMessage":
        return { events: item.text === "" ? [] : [{ type: "message", role: "assistant", blocks: [{ type: "text", text: item.text }] }] };
      case "reasoning": {
        const summary = (item.summary ?? []).filter((s) => s !== "").join("\n\n");
        const text = (item.content ?? []).filter((s) => s !== "").join("\n");
        if (summary === "" && text === "") return { events: [] };
        return { events: [{ type: "reasoning", ...(summary === "" ? {} : { summary }), ...(text === "" ? {} : { text }) }] };
      }
      case "plan":
        return { events: item.text === "" ? [] : [{ type: "plan", steps: [{ text: item.text, status: "pending" }] }] };
      case "contextCompaction":
        return { events: this.#compaction() };
      case "userMessage":
        return { events: [] };
      default:
        return { events: this.#unknown(`item/${(item as { type: string }).type}`) };
    }
  }
}
