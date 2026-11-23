// The built-in loop's workspace tools under the path rules (#371; spec agent §7.4): the built-in
// harness runs its own tools (`RuntimeDeps.tools.builtin`), so no CLI `request` event reaches the
// provider permissions for them. This executor asks the same engine (`permissions.ts`
// `explain`, the provider requests' decision) before each `workspace_read`, `workspace_write`
// and `workspace_list` call runs, with the request a CLI's would be (tool and input; the
// workspace the project's `workspace/<session>/`, as a request with no sandbox capture):
//
// - **The path as the tool opens it** (#371 review): the tool splits its `path` on `/` and `\`
//   on every OS and drops `.` (`workspace-tools.ts` `segments`), while the rules would spell the
//   raw text as a POSIX path, where `\` is part of a name (`sub\a.key` would meet no
//   `sub/*.key`). So the call is decided, carded and run with its path as the tool opens it
//   (`a/b`, `.` for the workspace itself); an absolute path or `..` is `PATH_NOT_ALLOWED` before
//   any rule or card, as the tool would answer.
// - **deny:** the call does not run; its tool result is `RULE_DENIED` (exit 7: do not retry),
//   whose message is the provider requests' `denyMessage` (the rule and its layer, or the mode)
//   and whose details name the reason, rule and layer. No host path reaches the model or the
//   session (spec §9.1): the result leaves out the name the rules decided on, and a card names
//   its path relative to the workspace (`workspace-names.ts`).
// - **ask:** a `provider` card, written as a CLI request's is (`approvals.ts` `subjectOf`, rpc
//   `provider.request`, its `remember: false` cases), which moves the session to
//   `waitingApproval`; the call waits on it as a `fin` call waits on a rule's card
//   (`approval-wait.ts`, waits of `slice` ms). An allow consumes the card and the call runs; a
//   deny or an expiry is `APPROVAL_DENIED` (exit 7). Identical calls pending at once share one
//   card (`approvals.ts`), so one allow runs each of them.
//   - **The wait cap:** a session has at most `MAX_WAITS_PER_SESSION` waits at once, and the
//     loop runs up to 8 reads in parallel. A wait refused with `APPROVAL_LIMIT` is no answer: the
//     call looks at its card itself every `WAIT_POLL_MS` (`status`) and tries the wait again, so
//     every card is waited on until it is answered or expires.
//   - **Ended without an answer:** an abort (`SESSION_INTERRUPTED`) or a wait that fails for any
//     other reason leaves the card; the last call to leave it withdraws it (`withdraw`: expired,
//     so no answerable card is left behind), and a failed wait's result says the call may be
//     retried. A card the run's close expired is the close's (the call sees `expired`).
//   - **No card:** one that cannot be opened (no approvals, no run, `APPROVAL_LIMIT`), or rules
//     that cannot be read, is an error the call may be retried after, never a do-not-retry
//     denial; its error leaves host paths out (`pathFree`).
// - **allow:** the call runs.
//
// `builtinExecutor` is the built-in harness's whole executor as `wiring.ts` runs it: the `fin`
// tool's waits (`waitingOnApprovals`) around these rules around `builtinTools`. The `fin` tool
// is not decided here: its commands meet the command rules in the chain.
import type { Approval, FinError, Session } from "@finisher/contracts";
import { Cause, Effect, Exit } from "effect";
import { finError } from "../../errors.ts";
import { type Approvals, argsHash, requestArgs, subjectOf, WAIT_POLL_MS, type WaitOutcome } from "../approvals.ts";
import type { Explained, ProviderPermissions } from "../permissions.ts";
import { denyMessage } from "../provider-requests.ts";
import { exactlyRememberable } from "../remember.ts";
import type { ToolCall, ToolExecutor, ToolOutcome } from "../runtime-deps.ts";
import { denied, interrupted, pause, shape, WAIT_SLICE_MS, waitingOnApprovals } from "./approval-wait.ts";
import { pathFree } from "./path-free.ts";
import { type BuiltinToolsDeps, builtinTools } from "./tools.ts";
import { realWorkspace, relativeName } from "./workspace-names.ts";
import { segments, WORKSPACE_TOOLS } from "./workspace-tools.ts";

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

/** A failed effect's error, its host paths left out (`pathFree`: a defect reaches the model by its cause's code). */
function errorOf(exit: Exit.Exit<unknown, FinError>): FinError {
  if (Exit.isSuccess(exit)) return finError("INTERNAL", "the approval call failed", {});
  const e = Exit.findErrorOption(exit);
  return pathFree("the approval call", e._tag === "Some" ? e.value : Cause.squash(exit.cause));
}

/**
 * `call` with its `path` spelled as the tool opens it (`workspace-tools.ts` `segments`: `\` is a
 * separator on every OS, `.` and empty segments dropped), `.` for the workspace itself; an
 * absolute path or `..` throws `PATH_NOT_ALLOWED`, as the tool would. An input the tool cannot
 * read is left to the tool to refuse.
 */
function asOpened(call: ToolCall): ToolCall {
  const input = call.input;
  if (input === null || typeof input !== "object" || Array.isArray(input)) return call;
  const path = (input as { path?: unknown }).path;
  if (path === undefined && call.tool === "workspace_list") return call;
  let parts: string[];
  try {
    parts = segments(path);
  } catch (e) {
    throw pathFree(call.tool, e);
  }
  return { ...call, input: { ...input, path: parts.length === 0 ? "." : parts.join("/") } };
}

const isWorkspaceTool = (tool: string) => (WORKSPACE_TOOLS as ReadonlyArray<string>).includes(tool);

/** `exec`, its workspace tool calls decided by the provider permissions first (module docs). */
export function ruledWorkspaceTools(exec: ToolExecutor, d: WorkspaceRulesDeps): ToolExecutor {
  /** The calls waiting on each card (identical calls share one: `approvals.ts`). */
  const waiters = new Map<string, number>();
  return {
    run: async (call: ToolCall, signal: AbortSignal) => {
      if (!isWorkspaceTool(call.tool)) return exec.run(call, signal);
      // The path as the tool will open it (module docs): a refused one is refused before any rule.
      const c = asOpened(call);
      const s = d.session(c.sessionId);
      if (s === undefined) return ruleDenied({ reason: "noSession" });
      const decided = await Effect.runPromiseExit(d.permissions.explain(s, { tool: c.tool, input: c.input }));
      if (Exit.isFailure(decided)) return retryable(errorOf(decided), "Finisher could not read its rules: retry this call later.");
      const x = decided.value;
      if (x.decision === "deny") return ruleDenied(x);
      if (x.decision === "ask") {
        const outcome = await asked(d, waiters, s, c, x, signal);
        if (outcome !== "allow") return outcome;
      }
      if (signal.aborted) return interrupted();
      return exec.run(c, signal);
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
async function asked(d: WorkspaceRulesDeps, waiters: Map<string, number>, s: Session, call: ToolCall, x: Explained, signal: AbortSignal): Promise<"allow" | ToolOutcome> {
  const approvals = d.approvals();
  if (approvals === undefined || x.rule === undefined || x.layer === undefined) return retryable(finError("INTERNAL", "no person can be asked about this call now", { reason: "approvalsUnavailable" }), "Retry this call later.");
  const input = call.input ?? null;
  const subject = cardOf(call, x, x.rule, x.layer, input);
  const hash = argsHash(d.key, { command: subject.command, rpc: RPC, args: requestArgs(RPC, input), branches: [] });
  const opened = await Effect.runPromiseExit(approvals.ask(s, "provider", subject, hash));
  if (Exit.isFailure(opened)) return retryable(errorOf(opened), "No card was opened: retry this call once fewer approvals are open.");
  if (opened.value === undefined) return retryable(finError("SESSION_INTERRUPTED", "the run ended before a card was opened", { reason: "noRun" }), "The run ended before a card was opened: retry this call in the next run.");
  const id = opened.value.id;
  waiters.set(id, (waiters.get(id) ?? 0) + 1);
  // The last call to leave a card unanswered withdraws it; one still waiting keeps it open.
  let left = false;
  const leave = (): boolean => {
    if (left) return false;
    left = true;
    const n = (waiters.get(id) ?? 1) - 1;
    if (n > 0) waiters.set(id, n);
    else waiters.delete(id);
    return n <= 0;
  };
  let o: Awaited<ReturnType<typeof waitOn>>;
  try {
    o = await waitOn(d, approvals, id, signal, () => void (leave() && d.withdraw(id)));
  } finally {
    leave();
  }
  if (typeof o !== "string") return o;
  if (o !== "allow") return denied(id, o);
  d.consume(id);
  return "allow";
}

/** Card `id`'s answer, or the tool result of a wait ended without one (module docs). */
async function waitOn(d: WorkspaceRulesDeps, approvals: Pick<Approvals, "wait">, id: string, signal: AbortSignal, withdraw: () => void): Promise<Exclude<WaitOutcome, "pending"> | ToolOutcome> {
  const gone = (): ToolOutcome => {
    withdraw();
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
      withdraw();
      return retryable(e, `The wait on approval ${id} failed: retry this call to ask again.`);
    }
    // The session's waits are all taken: the card itself says whether it was answered.
    await pause(WAIT_POLL_MS, signal);
    if (signal.aborted) return gone();
    const now = d.status(id);
    if (now !== "pending") return now;
  }
}

/** The stored outcome of a card at `now` (`WorkspaceRulesDeps.status`): an open one past its `expiresAt` is expired. */
export function storedOutcome(a: (Pick<Approval, "status" | "expiresAt"> & { readonly decision?: Approval["decision"] }) | undefined, now: number): WaitOutcome {
  if (a === undefined || a.status === "expired") return "expired";
  if (a.status === "answered") return a.decision ?? "deny";
  return a.expiresAt <= now ? "expired" : "pending";
}

export interface BuiltinExecutorDeps extends BuiltinToolsDeps {
  readonly permissions: Pick<ProviderPermissions, "explain">;
  readonly approvals: () => Pick<Approvals, "ask" | "wait"> | undefined;
  readonly store: { get(id: string): Session | undefined; approval(id: string): Approval | undefined; consumeApproval(id: string): boolean };
  readonly key: Buffer;
  readonly withdraw: (approvalId: string) => void;
  /** The runtime's clock (a card's `expiresAt`). */
  readonly now: () => number;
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
    status: (id) => storedOutcome(d.store.approval(id), d.now()),
    ...(d.slice === undefined ? {} : { slice: d.slice }),
  });
  return waitingOnApprovals(ruled, d.approvals, d.slice ?? WAIT_SLICE_MS, (id) => storedOutcome(d.store.approval(id), d.now()));
}
