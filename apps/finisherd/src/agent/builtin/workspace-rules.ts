// The built-in loop's workspace tools under the path rules (#371; spec agent §7.4): the built-in
// harness runs its own tools (`RuntimeDeps.tools.builtin`), so no CLI `request` event reaches the
// provider permissions for them. This executor asks the same engine (`permissions.ts`
// `explain`, the provider requests' decision) before each `workspace_read`, `workspace_write`
// and `workspace_list` call runs, with the request a CLI's would be (tool and input; the
// workspace the project's `workspace/<session>/`, as a request with no sandbox capture):
//
// - **deny:** the call does not run; its tool result is `RULE_DENIED` (exit 7: do not retry),
//   whose message is the provider requests' `denyMessage` (the rule and its layer, or the mode)
//   and whose details name the reason, rule and layer, never the command the rules decided on
//   (it holds the workspace's host path, which the model never sees: `path-free.ts`).
// - **ask:** a `provider` card, written as a CLI request's is (`approvals.ts` `subjectOf`, rpc
//   `provider.request`, its `remember: false` cases), which moves the session to
//   `waitingApproval`; the call waits on it as a `fin` call waits on a rule's card
//   (`approval-wait.ts`, waits of `slice` ms). An allow consumes the card (it grants this call
//   only) and the call runs; a deny or an expiry is `APPROVAL_DENIED` (exit 7). A card that
//   cannot be written or waited on (no approvals, no run, `APPROVAL_LIMIT`) is a `RULE_DENIED`
//   naming why. An abort stops the wait: `SESSION_INTERRUPTED`, as any call.
// - **allow:** the call runs.
//
// The `fin` tool is not decided here: its commands meet the command rules in the chain.
import type { FinError, Session } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import { finError } from "../../errors.ts";
import { type Approvals, argsHash, requestArgs, subjectOf, type WaitOutcome } from "../approvals.ts";
import type { Explained, ProviderPermissions } from "../permissions.ts";
import { denyMessage } from "../provider-requests.ts";
import { exactlyRememberable } from "../remember.ts";
import type { ToolCall, ToolExecutor, ToolOutcome } from "../runtime-deps.ts";
import { denied, interrupted, shape, WAIT_SLICE_MS } from "./approval-wait.ts";
import { WORKSPACE_TOOLS } from "./workspace-tools.ts";

const RPC = "provider.request";

export interface WorkspaceRulesDeps {
  readonly permissions: Pick<ProviderPermissions, "explain">;
  /** The approvals (made after the runtime: looked up when a call asks). */
  readonly approvals: () => Pick<Approvals, "ask" | "wait"> | undefined;
  readonly session: (sessionId: string) => Session | undefined;
  /** The approval key (`argsHash`). */
  readonly key: Buffer;
  /** Marks an allowed card used (`AgentStore.consumeApproval`). */
  readonly consume: (approvalId: string) => void;
  /** One wait on a card (default `WAIT_SLICE_MS`). */
  readonly slice?: number;
}

/** `RULE_DENIED` as a tool result (exit 7), in the provider requests' words. */
function ruleDenied(why: { readonly reason: string; readonly rule?: string | undefined; readonly layer?: string | undefined }): ToolOutcome {
  const named = { reason: why.reason, ...(why.rule === undefined ? {} : { rule: why.rule }), ...(why.layer === undefined ? {} : { layer: why.layer }) };
  const e = finError("RULE_DENIED", denyMessage(named), named, "A person decides the rules: `finisherd agent rules ls` lists them. Do not retry this call.");
  return { ok: false, output: { exit: 7, error: shape(e) } };
}

/** A failed effect's error code, else `fallback`. */
function codeOf(exit: Exit.Exit<unknown, FinError>, fallback: string): string {
  const e = Exit.findErrorOption(exit);
  return e._tag === "Some" ? e.value.code : fallback;
}

const isWorkspaceTool =(tool: string) => (WORKSPACE_TOOLS as ReadonlyArray<string>).includes(tool);

/** `exec`, its workspace tool calls decided by the provider permissions first (module docs). */
export function ruledWorkspaceTools(exec: ToolExecutor, d: WorkspaceRulesDeps): ToolExecutor {
  return {
    run: async (call: ToolCall, signal: AbortSignal) => {
      if (!isWorkspaceTool(call.tool)) return exec.run(call, signal);
      const s = d.session(call.sessionId);
      if (s === undefined) return ruleDenied({ reason: "noSession" });
      const decided = await Effect.runPromiseExit(d.permissions.explain(s, { tool: call.tool, input: call.input }));
      if (Exit.isFailure(decided)) return ruleDenied({ reason: "rulesUnreadable" });
      const x = decided.value;
      if (x.decision === "deny") return ruleDenied(x);
      if (x.decision === "ask") {
        const outcome = await asked(d, s, call, x, signal);
        if (outcome !== "allow") return outcome;
      }
      if (signal.aborted) return interrupted();
      return exec.run(call, signal);
    },
  };
}

/** A card for the call, waited on: `allow`, or the tool result it ended with. */
async function asked(d: WorkspaceRulesDeps, s: Session, call: ToolCall, x: Explained, signal: AbortSignal): Promise<"allow" | ToolOutcome> {
  const approvals = d.approvals();
  if (approvals === undefined || x.rule === undefined || x.layer === undefined) return ruleDenied({ reason: "approvalsUnavailable" });
  const input = call.input ?? null;
  const subject = subjectOf({ command: x.command, tag: RPC, payload: input, rule: x.rule, layer: x.layer, ...(x.remember === false || !exactlyRememberable(x.command) ? { remember: false as const } : {}) });
  const hash = argsHash(d.key, { command: x.command, rpc: RPC, args: requestArgs(RPC, input), branches: [] });
  const opened = await Effect.runPromiseExit(approvals.ask(s, "provider", subject, hash));
  if (Exit.isFailure(opened)) return ruleDenied({ reason: codeOf(opened, "approvalFailed") });
  if (opened.value === undefined) return ruleDenied({ reason: "noRun" });
  const id = opened.value.id;
  let o: WaitOutcome = "pending";
  while (o === "pending") {
    if (signal.aborted) return interrupted();
    const waited = await Effect.runPromiseExit(approvals.wait(id, d.slice ?? WAIT_SLICE_MS, signal));
    if (Exit.isFailure(waited)) return signal.aborted ? interrupted() : ruleDenied({ reason: codeOf(waited, "approvalWaitFailed") });
    o = waited.value;
  }
  if (o !== "allow") return denied(id, o);
  d.consume(id);
  return "allow";
}
