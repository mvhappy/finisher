// The built-in loop's workspace tools under the path rules (#371; spec agent §7.4): the built-in
// harness runs its own tools (`RuntimeDeps.tools.builtin`), so no CLI `request` event reaches the
// provider permissions for them. This executor asks the same engine (`permissions.ts`
// `explain`, the provider requests' decision) before each `workspace_read`, `workspace_write`
// and `workspace_list` call runs, with the request a CLI's would be (tool and input; the
// workspace the project's `workspace/<session>/`, as a request with no sandbox capture):
//
// - **deny:** the call does not run; its tool result is `RULE_DENIED` (exit 7: do not retry),
//   whose message is the provider requests' `denyMessage` (the rule and its layer, or the mode)
//   and whose details name the reason, rule and layer. No host path reaches the model or the
//   session (spec §9.1): the result leaves out the name the rules decided on, and a card names
//   its path relative to the workspace (`workspace-names.ts`).
// - **ask:** a `provider` card, written as a CLI request's is (`approvals.ts` `subjectOf`, rpc
//   `provider.request`, its `remember: false` cases), which moves the session to
//   `waitingApproval`; the call waits on it as a `fin` call waits on a rule's card
//   (`approval-wait.ts`, waits of `slice` ms). An allow consumes the card (it grants this call
//   only) and the call runs; a deny or an expiry is `APPROVAL_DENIED` (exit 7).
//   - **The wait cap:** a session has at most `MAX_WAITS_PER_SESSION` waits at once, and the
//     loop runs up to 8 reads in parallel. A wait refused with `APPROVAL_LIMIT` is no answer: the
//     call looks at its card itself every `WAIT_POLL_MS` (`status`) and tries the wait again, so
//     every card is waited on until it is answered or expires.
//   - **Ended without an answer:** an abort (`SESSION_INTERRUPTED`) or a wait that fails for any
//     other reason first withdraws the card (`withdraw`: expired, so no answerable card is left
//     behind), and the latter's result says the call may be retried.
//   - **No card:** one that cannot be opened (no approvals, no run, `APPROVAL_LIMIT`) is an error
//     the call may be retried after, never a do-not-retry denial.
// - **allow:** the call runs.
//
// `builtinExecutor` is the built-in harness's whole executor as `wiring.ts` runs it: the `fin`
// tool's waits (`waitingOnApprovals`) around these rules around `builtinTools`. The `fin` tool
// is not decided here: its commands meet the command rules in the chain.
import type { Approval, FinError, Session } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import { finError } from "../../errors.ts";
import { type Approvals, argsHash, requestArgs, subjectOf, WAIT_POLL_MS, type WaitOutcome } from "../approvals.ts";
import type { Explained, ProviderPermissions } from "../permissions.ts";
import { denyMessage } from "../provider-requests.ts";
import { exactlyRememberable } from "../remember.ts";
import type { ToolCall, ToolExecutor, ToolOutcome } from "../runtime-deps.ts";
import { denied, interrupted, shape, WAIT_SLICE_MS, waitingOnApprovals } from "./approval-wait.ts";
import { type BuiltinToolsDeps, builtinTools } from "./tools.ts";
import { realWorkspace, relativeName } from "./workspace-names.ts";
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
  /** Expires a card no call waits on any more (`Runtime.withdrawApproval`). */
  readonly withdraw: (approvalId: string) => void;
  /** A card's outcome as stored, looked at past the wait cap (module docs). */
  readonly status: (approvalId: string) => WaitOutcome;
  /** One wait on a card (default `WAIT_SLICE_MS`). */
  readonly slice?: number;
}

/** `RULE_DENIED` as a tool result (exit 7), in the provider requests' words. */
function ruleDenied(why: { readonly reason: string; readonly rule?: string | undefined; readonly layer?: string | undefined }): ToolOutcome {
  const named = { reason: why.reason, ...(why.rule === undefined ? {} : { rule: why.rule }), ...(why.layer === undefined ? {} : { layer: why.layer }) };
  const e = finError("RULE_DENIED", denyMessage(named), named, "A person decides the rules: `finisherd agent rules ls` lists them. Do not retry this call.");
  return { ok: false, output: { exit: 7, error: shape(e) } };
}

/** A call that met no answer (module docs): `e` with a fix saying it may be retried. */
const retryable = (e: FinError, fix: string): ToolOutcome => ({ ok: false, output: { error: shape({ ...e, fix }) } });

/** A failed effect's error, else an `INTERNAL` one. */
function errorOf(exit: Exit.Exit<unknown, FinError>): FinError {
  const e = Exit.findErrorOption(exit);
  return e._tag === "Some" ? e.value : finError("INTERNAL", "the approval call failed", {});
}

/** `ms` of real time, or less when `signal` aborts. */
const pause = (ms: number, signal: AbortSignal) =>
  new Promise<void>((resolve) => {
    const t = setTimeout(done, ms);
    function done() {
      clearTimeout(t);
      signal.removeEventListener("abort", done);
      resolve();
    }
    signal.addEventListener("abort", done, { once: true });
  });

const isWorkspaceTool = (tool: string) => (WORKSPACE_TOOLS as ReadonlyArray<string>).includes(tool);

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

/** The card's subject: its name relative to the workspace (`workspace-names.ts`). */
function cardOf(call: ToolCall, x: Explained, rule: string, layer: NonNullable<Explained["layer"]>, input: unknown) {
  const named = relativeName(x.command, call.cwd, realWorkspace(call.cwd));
  // A name outside the workspace is the request's own words, never remembered.
  const command = named?.command ?? `tool:${call.tool}(${String((input as { path?: unknown } | null)?.path ?? ".")})`;
  const never = named === undefined || x.remember === false || !exactlyRememberable(x.command);
  const subject = subjectOf({ command, tag: RPC, payload: input, rule, layer, ...(never ? { remember: false as const } : {}) });
  return named?.workspace === undefined ? subject : { ...subject, workspace: named.workspace };
}

/** A card for the call, waited on: `allow`, or the tool result it ended with. */
async function asked(d: WorkspaceRulesDeps, s: Session, call: ToolCall, x: Explained, signal: AbortSignal): Promise<"allow" | ToolOutcome> {
  const approvals = d.approvals();
  if (approvals === undefined || x.rule === undefined || x.layer === undefined) return retryable(finError("INTERNAL", "no person can be asked about this call now", { reason: "approvalsUnavailable" }), "Retry this call later.");
  const input = call.input ?? null;
  const subject = cardOf(call, x, x.rule, x.layer, input);
  const hash = argsHash(d.key, { command: subject.command, rpc: RPC, args: requestArgs(RPC, input), branches: [] });
  const opened = await Effect.runPromiseExit(approvals.ask(s, "provider", subject, hash));
  if (Exit.isFailure(opened)) return retryable(errorOf(opened), "No card was opened: retry this call once fewer approvals are open.");
  if (opened.value === undefined) return retryable(finError("SESSION_INTERRUPTED", "the run ended before a card was opened", { reason: "noRun" }), "The run ended before a card was opened: retry this call in the next run.");
  const id = opened.value.id;
  const o = await waitOn(d, approvals, id, signal);
  if (typeof o !== "string") return o;
  if (o !== "allow") return denied(id, o);
  d.consume(id);
  return "allow";
}

/** Card `id`'s answer, or the tool result of a wait ended without one (module docs). */
async function waitOn(d: WorkspaceRulesDeps, approvals: Pick<Approvals, "wait">, id: string, signal: AbortSignal): Promise<Exclude<WaitOutcome, "pending"> | ToolOutcome> {
  const gone = (): ToolOutcome => {
    d.withdraw(id);
    return interrupted();
  };
  for (;;) {
    if (signal.aborted) return gone();
    const waited = await Effect.runPromiseExit(approvals.wait(id, d.slice ?? WAIT_SLICE_MS, signal));
    if (signal.aborted) return gone();
    if (Exit.isSuccess(waited)) {
      if (waited.value !== "pending") return waited.value;
      continue;
    }
    const e = errorOf(waited);
    if (e.code !== "APPROVAL_LIMIT") {
      d.withdraw(id);
      return retryable(e, `The wait on approval ${id} failed and its card was withdrawn: retry this call to ask again.`);
    }
    // The session's waits are all taken: the card itself says whether it was answered.
    await pause(WAIT_POLL_MS, signal);
    if (signal.aborted) return gone();
    const now = d.status(id);
    if (now !== "pending") return now;
  }
}

/** The stored outcome of a card (`WorkspaceRulesDeps.status`). */
export function storedOutcome(a: Pick<Approval, "status" | "decision"> | undefined): WaitOutcome {
  if (a === undefined || a.status === "expired") return "expired";
  return a.status === "answered" ? (a.decision ?? "deny") : "pending";
}

export interface BuiltinExecutorDeps extends BuiltinToolsDeps {
  readonly permissions: Pick<ProviderPermissions, "explain">;
  readonly approvals: () => Pick<Approvals, "ask" | "wait"> | undefined;
  readonly store: { get(id: string): Session | undefined; approval(id: string): Pick<Approval, "status" | "decision"> | undefined; consumeApproval(id: string): boolean };
  readonly key: Buffer;
  readonly withdraw: (approvalId: string) => void;
  readonly slice?: number;
}

/** The built-in harness's executor as `wiring.ts` runs it (module docs). */
export function builtinExecutor(d: BuiltinExecutorDeps): ToolExecutor {
  const ruled = ruledWorkspaceTools(builtinTools(d), {
    permissions: d.permissions,
    approvals: d.approvals,
    session: (id) => d.store.get(id),
    key: d.key,
    consume: (id) => void d.store.consumeApproval(id),
    withdraw: d.withdraw,
    status: (id) => storedOutcome(d.store.approval(id)),
    ...(d.slice === undefined ? {} : { slice: d.slice }),
  });
  return waitingOnApprovals(ruled, d.approvals, d.slice ?? WAIT_SLICE_MS);
}
