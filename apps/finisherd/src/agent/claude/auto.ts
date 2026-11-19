// Claude Code's calls as auto mode decides them (plan 7D Task 20 items 5, 8 and 11; auto-modes
// plan AM-3, AM-4): the backstop for both modes, the CLI's own decisions as `harnessDecision`
// events, and the instance's start notices. `map.ts` and `session.ts` call it; it keeps the
// instance's memory of its calls.
//
// - **Stray calls** (AM-4; `stray`, fed each `user` line before it is mapped): a call that
//   completes and (i) Finisher was asked about it (`can_use_tool` or
//   the MCP `approve`) and did not allow it (denied, still waiting, withdrawn, expired: a user
//   `PermissionRequest` hook won the race, offset 312590400, or the CLI ran past a deny), or
//   (ii) its tool is outside what the instance was launched with (`--tools`, the served
//   `mcp__finisher__*` tools, the user's own `mcp__<server>__*` tools), or (iii) in manual mode
//   no request Finisher allowed preceded it (every `--tools` tool is in the settings' `ask` list).
//   The session stops the instance (`notice {unapprovedTool}`, the turn failed
//   `PROVIDER_PROTOCOL {reason: "unapprovedTool"}`, the group killed). A call of a tool outside the
//   launch set is stray even when allowed.
// - **What completes** (review B1 of 7D Task 20): a non-error `tool_result`; for `Bash` an error
//   one too, since a command that ran and exited non-zero is one, unless the call was not run:
//   the CLI says so itself (a `system/permission_denied`, or `tool_result_meta`'s
//   `non_execution_kind` for that id, 2.1.321 s2a), Finisher denied it, it asked to run in the
//   background (refused under `CLAUDE_CODE_DISABLE_BACKGROUND_TASKS=1`, 7D Task 0), or Finisher's
//   interrupt stopped it. The command's own output is never read for this: it is the model's.
// - **Not stray in auto mode:** a completion Finisher was never asked about is the CLI's own
//   allow (a classifier allow, the read-only allowlist, the in-cwd edit shortcut, or a sandboxed
//   command): `harnessDecision {decision: "allow", by: "harness"}` before its `toolCompleted`
//   (AM-3: the stream does not say which).
// - **The CLI's denials** (`system/permission_denied`): `decision_reason_type: "classifier"` is
//   `harnessDecision {decision: "deny", by: "classifier", reason, code}`, and the turn's
//   `result.permission_denials` entry for it is not also a `cliDenied` notice; any other type
//   (the `blockWrites…` refusal, a settings deny, "auto mode is unavailable") stays a `cliDenied`
//   notice, with the type in its details.
// - **Start notices** (`startNotices`): `permissionMode` once per instance (so a transcript shows
//   which regime decided its calls, AM-1); `bashSandbox` (`bash-sandbox.ts`); and in auto mode,
//   when a rule layer holds a `tool:*` `deny` or `ask` rule, `rulesAdvisory` (item 8: such rules
//   apply only to the calls Claude Code escalates).
import type { ProviderEvent } from "@finisher/contracts";
import type { ClaudeMode, LaunchPlan } from "./launch.ts";
import { MCP_SERVER } from "./launch.ts";
import type { PermissionDenied, UserMsg } from "./protocol.ts";
import { reasonOf } from "./protocol-auto.ts";
import { type InstanceSandbox, sandboxNotice } from "./bash-sandbox.ts";

/** The longest classifier reason a `harnessDecision` keeps (item 5). */
export const CLASSIFIER_REASON_MAX = 1024;

/** What the backstop asks the instance's permission prompts. */
export interface Prompts {
  /** Finisher was asked about this call this turn (by its `tool_use_id`, or for an id-less prompt by `tool` and `input`). */
  prompted(toolUseId: string, tool?: string, input?: unknown): boolean;
  /** Finisher allowed a prompt for this call. */
  approved(toolUseId: string, tool?: string, input?: unknown): boolean;
  /** Finisher denied a prompt for this call (the CLI then never ran it). */
  refused(toolUseId: string, tool?: string, input?: unknown): boolean;
}

/** A stray call (module docs). */
export interface Stray {
  readonly tool: string;
  readonly toolUseId: string;
  readonly why: "notAllowed" | "outsideLaunch" | "unapproved";
}

const FINISHER_TOOL = `mcp__${MCP_SERVER}__`;

/** One instance's memory of its calls (module docs). */
export class AutoCalls {
  readonly #plan: Pick<LaunchPlan, "mode" | "tools" | "mcpTools" | "asked">;
  readonly #prompts: Prompts;
  /** This instance's calls, by `tool_use_id`: the tool and its input. */
  readonly #calls = new Map<string, { readonly tool: string; readonly input: unknown }>();
  /** The `tool_use_id`s the CLI denied itself, with the `decision_reason_type`. */
  readonly #denied = new Map<string, string>();

  constructor(plan: Pick<LaunchPlan, "mode" | "tools" | "mcpTools" | "asked">, prompts: Prompts) {
    this.#plan = plan;
    this.#prompts = prompts;
  }

  get mode(): ClaudeMode {
    return this.#plan.mode;
  }

  /** A `tool_use` the instance announced. */
  announced(toolUseId: string, tool: string, input?: unknown): void {
    this.#calls.set(toolUseId, { tool, input });
  }

  /**
   * Whether the call's `tool_result` (in `line`) is a completion (module docs, "What completes"):
   * a non-error one always; an error one only for `Bash`, and not when it was never run.
   */
  completed(line: UserMsg, toolUseId: string, isError: boolean, interrupting: boolean): boolean {
    if (!isError) return true;
    const call = this.#calls.get(toolUseId);
    if (call?.tool !== "Bash") return false;
    if (interrupting || this.#denied.has(toolUseId) || this.#prompts.refused(toolUseId, call.tool, call.input)) return false;
    if ((call.input as { run_in_background?: unknown } | undefined)?.run_in_background === true) return false;
    return !notExecuted(line.tool_result_meta, toolUseId);
  }

  #launched(tool: string): boolean {
    if (tool.startsWith("mcp__")) return !tool.startsWith(FINISHER_TOOL) || this.#plan.mcpTools.includes(tool);
    return this.#plan.tools.includes(tool);
  }

  /** The first stray call `line` completes (module docs), else null. `interrupting`: Finisher's interrupt is in flight. */
  stray(line: UserMsg, interrupting = false): Stray | null {
    if (line.parent_tool_use_id != null || typeof line.message.content === "string") return null;
    for (const b of line.message.content) {
      if (b.type !== "tool_result") continue;
      const call = this.#calls.get(b.tool_use_id);
      if (call === undefined) continue;
      const { tool, input } = call;
      const id = b.tool_use_id;
      if (!this.completed(line, id, b.is_error === true, interrupting)) continue;
      if (!this.#launched(tool)) return { tool, toolUseId: id, why: "outsideLaunch" };
      if (this.#prompts.approved(id, tool, input)) continue;
      if (this.#prompts.prompted(id, tool, input)) return { tool, toolUseId: id, why: "notAllowed" };
      if (this.#plan.mode === "manual" && this.#plan.asked.includes(tool)) return { tool, toolUseId: id, why: "unapproved" };
    }
    return null;
  }

  /** In auto mode, the CLI's own allow of a call Finisher was never asked about (before its `toolCompleted`). */
  allowed(line: UserMsg, toolUseId: string, isError: boolean, interrupting = false): ProviderEvent[] {
    const call = this.#calls.get(toolUseId);
    if (this.#plan.mode !== "auto" || call === undefined || !this.completed(line, toolUseId, isError, interrupting)) return [];
    if (this.#prompts.prompted(toolUseId, call.tool, call.input) || this.#prompts.approved(toolUseId, call.tool, call.input)) return [];
    return [{ type: "harnessDecision", providerId: toolUseId, decision: "allow", by: "harness" }];
  }

  /** `system/permission_denied` (module docs): a classifier's is a `harnessDecision`, the rest wait for the result's `cliDenied`. */
  denied(l: PermissionDenied): ProviderEvent[] {
    const named = reasonOf(l.decision_reason);
    const type = l.decision_reason_type ?? named.type ?? "unknown";
    if (l.tool_use_id !== undefined) this.#denied.set(l.tool_use_id, type);
    if (type !== "classifier" || l.tool_use_id === undefined) return [];
    const reason = named.reason;
    const code = typeof l.decision_reason_code === "string" ? l.decision_reason_code : undefined;
    return [
      {
        type: "harnessDecision",
        providerId: l.tool_use_id,
        decision: "deny",
        by: "classifier",
        ...(reason === undefined || reason === "" ? {} : { reason: reason.slice(0, CLASSIFIER_REASON_MAX) }),
        ...(code === undefined || code === "" ? {} : { code: code.slice(0, 128) }),
      },
    ];
  }

  /** How the CLI denied `toolUseId` itself (a `permission_denied`'s type), if it said. */
  denialType(toolUseId: string | undefined): string | undefined {
    return toolUseId === undefined ? undefined : this.#denied.get(toolUseId);
  }
}

/** Whether the CLI's `tool_result_meta` marks call `id` as not executed (2.1.321, s2a). */
function notExecuted(meta: unknown, id: string): boolean {
  if (!Array.isArray(meta)) return false;
  return meta.some((m) => typeof m === "object" && m !== null && (m as { id?: unknown }).id === id && typeof (m as { non_execution_kind?: unknown }).non_execution_kind === "string");
}

/** Whether a rule pattern names a provider tool (`tool:*`). */
const isToolRule = (r: { readonly effect: string; readonly command: string }) => (r.effect === "deny" || r.effect === "ask") && r.command.startsWith("tool:");

/** The number of `tool:*` `deny`/`ask` rules among `rules` (item 8). */
export function toolRuleCount(rules: readonly { readonly effect: string; readonly command: string }[]): number {
  return rules.filter(isToolRule).length;
}

/** An instance's start notices (module docs), released with its first events. */
export function startNotices(mode: ClaudeMode, sandbox: InstanceSandbox, toolRules: number): ProviderEvent[] {
  const out: ProviderEvent[] = [{ type: "notice", name: "permissionMode", details: { harness: "claudeCode", permissionMode: mode } }, sandboxNotice(sandbox)];
  if (mode === "auto" && toolRules > 0) {
    out.push({ type: "notice", name: "rulesAdvisory", details: { harness: "claudeCode", count: toolRules, message: "in auto mode, tool rules apply only to calls Claude Code escalates" } });
  }
  return out;
}
