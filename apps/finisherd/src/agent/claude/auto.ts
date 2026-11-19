// Claude Code's calls as auto mode decides them (plan 7D Task 20 items 5, 8 and 11; auto-modes
// plan AM-3, AM-4): the backstop for both modes, the CLI's own decisions as `harnessDecision`
// events, and the instance's start notices. `map.ts` and `session.ts` call it; it keeps the
// instance's memory of its calls.
//
// - **Stray calls** (AM-4; `stray`, fed each `user` line before it is mapped): a call that
//   completes (a non-error `tool_result`) and (i) Finisher was asked about it (`can_use_tool` or
//   the MCP `approve`) and did not allow it (denied, still waiting, withdrawn, expired: a user
//   `PermissionRequest` hook won the race, offset 312590400, or the CLI ran past a deny), or
//   (ii) its tool is outside what the instance was launched with (`--tools`, the served
//   `mcp__finisher__*` tools, the user's own `mcp__<server>__*` tools), or (iii) in manual mode
//   no request Finisher allowed preceded it (every `--tools` tool is in the settings' `ask` list).
//   The session stops the instance (`notice {unapprovedTool}`, the turn failed
//   `PROVIDER_PROTOCOL {reason: "unapprovedTool"}`, the group killed).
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
import { type InstanceSandbox, sandboxNotice } from "./bash-sandbox.ts";

/** The longest classifier reason a `harnessDecision` keeps (item 5). */
export const CLASSIFIER_REASON_MAX = 1024;

/** What the backstop asks the instance's permission prompts. */
export interface Prompts {
  /** Finisher was asked about this call this turn (a prompt named its `tool_use_id`). */
  prompted(toolUseId: string): boolean;
  /** Finisher allowed a prompt for this call. */
  approved(toolUseId: string): boolean;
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
  /** This instance's calls, by `tool_use_id`. */
  readonly #calls = new Map<string, string>();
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
  announced(toolUseId: string, tool: string): void {
    this.#calls.set(toolUseId, tool);
  }

  #launched(tool: string): boolean {
    if (tool.startsWith("mcp__")) return !tool.startsWith(FINISHER_TOOL) || this.#plan.mcpTools.includes(tool);
    return this.#plan.tools.includes(tool);
  }

  /** The first stray call `line` completes (module docs), else null. */
  stray(line: UserMsg): Stray | null {
    if (line.parent_tool_use_id != null || typeof line.message.content === "string") return null;
    for (const b of line.message.content) {
      if (b.type !== "tool_result" || b.is_error === true) continue;
      const tool = this.#calls.get(b.tool_use_id);
      if (tool === undefined) continue;
      const id = b.tool_use_id;
      if (this.#prompts.approved(id)) continue;
      if (this.#prompts.prompted(id)) return { tool, toolUseId: id, why: "notAllowed" };
      if (!this.#launched(tool)) return { tool, toolUseId: id, why: "outsideLaunch" };
      if (this.#plan.mode === "manual" && this.#plan.asked.includes(tool)) return { tool, toolUseId: id, why: "unapproved" };
    }
    return null;
  }

  /** In auto mode, the CLI's own allow of a call Finisher was never asked about (before its `toolCompleted`). */
  allowed(toolUseId: string, isError: boolean | undefined): ProviderEvent[] {
    if (this.#plan.mode !== "auto" || isError === true || !this.#calls.has(toolUseId)) return [];
    if (this.#prompts.prompted(toolUseId) || this.#prompts.approved(toolUseId)) return [];
    return [{ type: "harnessDecision", providerId: toolUseId, decision: "allow", by: "harness" }];
  }

  /** `system/permission_denied` (module docs): a classifier's is a `harnessDecision`, the rest wait for the result's `cliDenied`. */
  denied(l: PermissionDenied): ProviderEvent[] {
    const type = l.decision_reason_type ?? "unknown";
    if (l.tool_use_id !== undefined) this.#denied.set(l.tool_use_id, type);
    if (type !== "classifier" || l.tool_use_id === undefined) return [];
    const reason = l.decision_reason ?? undefined;
    const code = l.decision_reason_code ?? undefined;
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
