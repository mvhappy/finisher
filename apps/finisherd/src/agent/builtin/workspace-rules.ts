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
//   `sub/*.key`). So the call is decided, carded and run with one input: the tool's own fields
//   only (a decoy `file_path` or `notebook_path` is what the rules would spell first) and its
//   path as the tool opens it, spelled `./a/b` (`.` for the workspace itself) so the rules
//   resolve it against the workspace and expand nothing: the tool's `~/x` is its folder `~`,
//   which the rules would read as the home. An absolute path, `..`, or
//   a path or folder name with white space around it (the rules trim it, the tool does not, so
//   `"a.key "` is another file), or on Windows a name ending in `.` (Win32 strips it, so
//   `x.key.` opens `x.key`) or holding a `:` (a file's stream, `x.key::$DATA`; #592), is
//   `PATH_NOT_ALLOWED` before any rule or card.
// - **deny:** the call does not run; its tool result is `RULE_DENIED` (exit 7: do not retry),
//   unless the deny is only for want of time (`Explained.late`: a path, a rule folder or the path
//   worker did not answer in time; never a deny a rule matched for certain), which is the
//   retryable `CONFLICT {reason: decisionLate}` of a decision taken again (below; #676). Its
//   message is the provider requests' `denyMessage` (the rule and its layer, or the mode) and its
//   details name the reason, rule and layer. No host path reaches the model or the
//   session (spec §9.1): the result leaves out the name the rules decided on, and a card names
//   its path relative to the workspace (`workspace-names.ts`), so it offers `remember: session`
//   alone (`subject.rememberScopes`; `project` and `projectLocal` are refused `workspaceCard`,
//   owner decision 2026-11-24, #592; a CLI card naming its host path there offers `session`
//   alone too, refused `hostPath`, #672).
// - **ask:** a `provider` card, written as a CLI request's is (`approvals.ts` `subjectOf`, rpc
//   `provider.request`, its `remember: false` cases), which moves the session to
//   `waitingApproval`; the call waits on it as a `fin` call waits on a rule's card
//   (`approval-wait.ts`, waits of `slice` ms). An allow consumes the card and the call runs; a
//   deny or an expiry is `APPROVAL_DENIED` (exit 7). Identical calls pending at once share one
//   card (`approvals.ts`), so one allow runs each of them. A card whose call sees it expire is
//   expired then (`withdraw`; CLI cards have their own timers, `provider-requests.ts`), whether
//   or not the run closed meanwhile (only an open row changes; #592), so the session leaves
//   `waitingApproval` without waiting for the hourly sweep.
//   - **The wait cap:** a session has at most `MAX_WAITS_PER_SESSION` waits at once, and the
//     loop runs up to 8 reads in parallel. A wait refused with `APPROVAL_LIMIT` is no answer: the
//     call looks at its card itself every `WAIT_POLL_MS` (`status`) and tries the wait again, so
//     every card is waited on until it is answered or expires.
//   - **Ended without an answer:** an abort (`SESSION_INTERRUPTED`) or a wait that fails for any
//     other reason leaves the card; the last identical call to leave it withdraws it (`withdraw`:
//     an open row is expired, a settled one stays as it is, so no answerable card is left
//     behind), and a failed
//     wait's result says the call may be retried. A card the run's close expired is the close's:
//     the call ends `SESSION_INTERRUPTED`.
//   - **No card:** one that cannot be opened (no approvals, no run, `APPROVAL_LIMIT`), or rules
//     that cannot be read, is an error the call may be retried after, never a do-not-retry
//     denial; its error leaves host paths out (`pathFree`; an `INTERNAL` one reaches the model by
//     its code and a fixed message only).
// - **Decided again** (owner decision 2026-11-24, #589 gap 3): after a card's allow the same call
//   is decided again, right before it runs, so a deny added during the wait wins: a deny is
//   `RULE_DENIED`; an allow, or an ask naming the same file as the card (the rules' resolved
//   name), runs; an ask naming another file (a link moved meanwhile) is `CONFLICT {reason:
//   targetMoved}`, whose retry opens a card naming it; a decision that failed closed because a
//   path, a rule folder or the path worker did not answer in time (`Explained.late`; never a
//   deny a rule or check gave on its own, which stays `RULE_DENIED`) is `CONFLICT {reason:
//   decisionLate, late, rule?}`, naming what was late (a rule's id, never a host path), a
//   residual: while it stays late no allowed card runs the call (spec §7.4); rules that cannot
//   be read, a retryable error. Neither CONFLICT says do not retry.
// - **allow:** the call runs, held to what the deciding decision resolved when it resolved one
//   (`bind`, `ToolCall.opened`: its real path and identities as the rules spelled it,
//   `path-identity.ts`): the tool opens it and compares (`workspace-tools.ts`), so a link or hard
//   link put there after the decision is refused, never followed.
//
// `builtinExecutor` is the built-in harness's whole executor as `wiring.ts` runs it: the `fin`
// tool's waits (`waitingOnApprovals`) around these rules around `builtinTools`. The `fin` tool
// is not decided here: its commands meet the command rules in the chain, whatever paths its argv
// names (#570). The frames a `fin` result names are decided by the read rules (`frame-rules.ts`).
import { type Approval, type FinError, portableRootOf, type Session } from "@finisher/contracts";
import { Cause, Effect, Exit } from "effect";
import { exitCodeOf } from "@finisher/contracts/errors";
import { finError } from "../../errors.ts";
import { type Approvals, argsHash, requestArgs, subjectOf, WAIT_POLL_MS, type WaitOutcome } from "../approvals.ts";
import type { Explained, ProviderPermissions } from "../permissions.ts";
import { denyMessage } from "../provider-requests.ts";
import { exactlyRememberable } from "../remember.ts";
import type { ToolCall, ToolExecutor, ToolOutcome } from "../runtime-deps.ts";
import { denied, interrupted, pause, shape, WAIT_SLICE_MS, waitingOnApprovals } from "./approval-wait.ts";
import type { Late } from "../path-identity.ts";
import { pathFree } from "./path-free.ts";
import { type BuiltinToolsDeps, builtinTools } from "./tools.ts";
import { relativeName } from "./workspace-names.ts";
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
  /** The OS whose file names the paths are (default this process's): Windows strips a trailing `.`. */
  readonly platform?: NodeJS.Platform;
}

/** `RULE_DENIED` as a tool result (exit 7), in the provider requests' words. */
function ruleDenied(why: { readonly reason: string; readonly rule?: string | undefined; readonly layer?: string | undefined }): ToolOutcome {
  const named = { reason: why.reason, ...(why.rule === undefined ? {} : { rule: why.rule }), ...(why.layer === undefined ? {} : { layer: why.layer }) };
  const e = finError("RULE_DENIED", denyMessage(named), named, "A person decides the rules: `finisherd agent rules ls` lists them. Do not retry this call.");
  return { ok: false, output: { exit: 7, error: shape(e) } };
}

/** A call that met no answer (module docs): `e` with a fix saying it may be retried, and `fin`'s exit code for it (`exitCodeOf`). */
const retryable = (e: FinError, fix: string): ToolOutcome => ({ ok: false, output: { exit: exitCodeOf(e.code), error: shape(e.code === "INTERNAL" ? finError("INTERNAL", "Finisher failed while deciding this call", {}, fix) : { ...e, fix }) } });

/** A failed effect's error, its host paths left out (`pathFree`: a defect reaches the model by its cause's code). */
function errorOf(exit: Exit.Exit<unknown, FinError>): FinError {
  if (Exit.isSuccess(exit)) return finError("INTERNAL", "the approval call failed", {});
  const e = Exit.findErrorOption(exit);
  return pathFree("the approval call", e._tag === "Some" ? e.value : Cause.squash(exit.cause));
}

/** Each workspace tool's own input fields (`workspace-tools.ts`): nothing else reaches the rules, the card or the tool. */
const FIELDS: Readonly<Record<string, readonly string[]>> = {
  workspace_read: ["path", "offset", "limit"],
  workspace_write: ["path", "content", "mode"],
  workspace_list: ["path"],
};

const trailingDot = (path: string) =>
  finError("PATH_NOT_ALLOWED", `${JSON.stringify(path)}: on Windows a file or folder name ending in "." is refused`, { path, reason: "trailingDot" }, "name the path without a trailing dot");

const whitespace = (path: string) =>
  finError("PATH_NOT_ALLOWED", `${JSON.stringify(path)}: a path or folder name with leading or trailing white space is refused`, { path, reason: "whitespace" }, "name the path without spaces around it or its folder names");

/**
 * `call` as the tool will run it (module docs): its input rebuilt from the tool's own fields
 * (a decoy `file_path` would be the path the rules decide on), its `path` spelled as the tool
 * opens it (`workspace-tools.ts` `segments`: `\` is a separator on every OS, `.` and empty
 * segments dropped), `.` for the workspace itself. An absolute path, `..`, or a path or segment
 * with white space around it (the rules trim, the tool does not), or on Windows a name ending
 * in `.` (Win32 strips it) or holding a `:` (a file's stream, #592) throws `PATH_NOT_ALLOWED`;
 * an input that is no object throws `USAGE`, as the tool would.
 */
function asOpened(call: ToolCall, platform: NodeJS.Platform): ToolCall {
  const input = call.input ?? {};
  if (typeof input !== "object" || Array.isArray(input)) throw finError("USAGE", `${call.tool} takes an object`, {});
  const given = input as Record<string, unknown>;
  const own: Record<string, unknown> = {};
  // A `null` field is an absent one, as the tool reads it (`args.path ?? "."`).
  for (const f of FIELDS[call.tool] ?? []) if (given[f] !== undefined && given[f] !== null) own[f] = given[f];
  const path = own.path;
  if (path === undefined && call.tool === "workspace_list") return { ...call, input: own };
  if (typeof path === "string" && (path !== path.trim() || path.split(/[\\/]+/).some((p) => p !== p.trim()))) throw whitespace(path);
  // Win32 strips a name's trailing `.` (and spaces, refused above): `x.key.` opens `x.key`.
  if (platform === "win32" && typeof path === "string" && path.split(/[\\/]+/).some((p) => p.endsWith(".") && p !== "." && p !== "..")) throw trailingDot(path);
  let parts: string[];
  try {
    // On Windows a `:` in a name (a file's stream) is refused here too (`segments`, #592).
    parts = segments(path, platform);
  } catch (e) {
    throw pathFree(call.tool, e);
  }
  // `./` first: the rules resolve it against the workspace and expand nothing (a leading `~` is
  // the tool's folder `~`, never the home).
  return { ...call, input: { ...own, path: parts.length === 0 ? "." : `./${parts.join("/")}` } };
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
      const c = asOpened(call, d.platform ?? process.platform);
      const s = d.session(c.sessionId);
      if (s === undefined) return ruleDenied({ reason: "noSession" });
      const decided = await Effect.runPromiseExit(d.permissions.explain(s, { tool: c.tool, input: c.input, bind: true }));
      if (Exit.isFailure(decided)) return retryable(errorOf(decided), "Finisher could not read its rules: retry this call later.");
      let x = decided.value;
      // A deny only for want of time is no rule's answer: retryable, as when decided again (#676).
      if (x.decision === "deny") return x.late === undefined ? ruleDenied(x) : retryable(lateError(x.late), lateFix(x.late));
      if (x.decision === "ask") {
        const outcome = await asked(d, waiters, s, c, x, signal);
        if (outcome !== "allow") return outcome;
        // Decided again on the same call, right before it runs (module docs, "Decided again").
        const again = await decidedAgain(d, c, x);
        if (!("decision" in again)) return again;
        x = again;
      }
      if (signal.aborted) return interrupted();
      // The file the (last) decision resolved: the tool opens exactly that one (`workspace-tools.ts`).
      const opened = x.opened?.[0];
      return exec.run(opened === undefined ? c : { ...c, opened }, signal);
    },
  };
}

/** What was late, in words with no host path (§9.1: a rule's id, never its folder). */
export function lateWhat(late: Late): string {
  if (late.what === "ruleFolder") return `the folder of rule ${late.rule ?? "?"} did not resolve in time`;
  if (late.what === "pathWorker") return "Finisher's path checks did not finish in time";
  if (late.what === "rulesFile") return "the project's rule files could not be read in time";
  return "a path of this call did not resolve in time";
}
const lateError = (late: Late, again = false) =>
  finError("CONFLICT", `this call was not run: ${again ? "when it was decided again after its card, " : ""}${lateWhat(late)}`, { reason: "decisionLate", late: late.what, ...(late.rule === undefined ? {} : { rule: late.rule }) });
const lateFix = (late: Late) =>
  `Retry this call. While ${late.what === "rulesFile" ? "the project's folder" : lateWhat(late).replace(/ did not .*/, "")} stays slow or unresponsive (an offline or hung mount), Finisher refuses it, even after a person allows it: a person must fix that mount or rule first.`;

/**
 * The call decided again after its card's allow (module docs, "Decided again"): the decision it
 * runs under, or the tool result refusing it.
 */
async function decidedAgain(d: WorkspaceRulesDeps, c: ToolCall, first: Explained): Promise<Explained | ToolOutcome> {
  const s = d.session(c.sessionId);
  if (s === undefined) return ruleDenied({ reason: "noSession" });
  const decided = await Effect.runPromiseExit(d.permissions.explain(s, { tool: c.tool, input: c.input, bind: true }));
  if (Exit.isFailure(decided)) return retryable(errorOf(decided), "Finisher could not read its rules: retry this call later.");
  const x = decided.value;
  // A path that did not answer in time: fail closed, but this is no rule's answer.
  if (x.late !== undefined && x.decision !== "allow") return retryable(lateError(x.late, true), lateFix(x.late));
  if (x.decision === "deny") return ruleDenied(x);
  // Asked about another file than the card named (a link moved meanwhile): the retry's card names it.
  if (x.decision === "ask" && x.command !== first.command) {
    return retryable(finError("CONFLICT", "the call's path leads to another file than its card named", { reason: "targetMoved" }), "Retry this call: a person is asked about the file it reaches now.");
  }
  return x;
}

/** The card's subject: its name relative to the workspace (`workspace-names.ts`). */
function cardOf(call: ToolCall, x: Explained, rule: string, layer: NonNullable<Explained["layer"]>, input: unknown, platform: NodeJS.Platform) {
  // The real workspace as the decision resolved it, never on the event loop (#530 review).
  const named = relativeName(x.command, call.cwd, x.workspace, platform);
  // A name outside the workspace is the request's own words, never remembered.
  const command = named?.command ?? `tool:${call.tool}(${String((input as { path?: unknown } | null)?.path ?? ".")})`;
  // Its `${workspace}` name (#687 P4), relative to the real workspace only: offers `session` and `project` (`remember-scopes.ts`).
  const portable = named?.workspace === "real" && x.portable !== undefined && portableRootOf(x.portable) === "workspace" ? x.portable : undefined;
  const never = named === undefined || x.remember === false || (!exactlyRememberable(x.command) && portable === undefined);
  // A decided name no rule can hold is remembered by its portable name alone: marked so `limitOf` refuses `session` as it lists (#763).
  const only = portable !== undefined && !never && !exactlyRememberable(x.command);
  // Named relative to the workspace: offers `session` alone without that name (`approvals.ts` `scopesOf`, #592).
  return subjectOf({ command, tag: RPC, payload: input, rule, layer, ...(never ? { remember: false as const } : {}), ...(named?.workspace === undefined ? {} : { workspace: named.workspace }), ...(portable === undefined ? {} : { portable }), ...(only ? { portableOnly: true as const } : {}) });
}

/** A card for the call, waited on: `allow`, or the tool result it ended with. */
async function asked(d: WorkspaceRulesDeps, waiters: Map<string, number>, s: Session, call: ToolCall, x: Explained, signal: AbortSignal): Promise<"allow" | ToolOutcome> {
  const approvals = d.approvals();
  if (approvals === undefined || x.rule === undefined || x.layer === undefined) return retryable(finError("INTERNAL", "no person can be asked about this call now", { reason: "approvalsUnavailable" }), "Retry this call later.");
  const input = call.input ?? null;
  const subject = cardOf(call, x, x.rule, x.layer, input, d.platform ?? process.platform);
  const hash = argsHash(d.key, { command: subject.command, rpc: RPC, args: requestArgs(RPC, input), branches: [] });
  // Identical calls share one card (the same command and hash): each counts as its card's
  // waiter from before its ask, so a sibling's failed wait never withdraws a card another
  // call is still asking for or waiting on; the last to leave it unanswered withdraws it.
  const key = `${s.id}\0${subject.command}\0${hash}`;
  waiters.set(key, (waiters.get(key) ?? 0) + 1);
  let left = false;
  const leave = (): boolean => {
    if (left) return false;
    left = true;
    const n = (waiters.get(key) ?? 1) - 1;
    if (n > 0) waiters.set(key, n);
    else waiters.delete(key);
    return n <= 0;
  };
  try {
    const opened = await Effect.runPromiseExit(approvals.ask(s, "provider", subject, hash));
    if (Exit.isFailure(opened)) return retryable(errorOf(opened), "No card was opened: retry this call once fewer approvals are open.");
    if (opened.value === undefined) return retryable(finError("SESSION_INTERRUPTED", "the run ended before a card was opened", { reason: "noRun" }), "The run ended before a card was opened: retry this call in the next run.");
    const id = opened.value.id;
    // Withdrawn (only an open row changes: one the run's close or an answer settled stays as it is).
    const o = await waitOn(d, approvals, id, signal, () => void (leave() && d.withdraw(id)));
    if (typeof o !== "string") return o;
    // Expired: the row too, now (no per-card timer for built-in cards; only an open row changes,
    // so a card the run's close expired stays the close's; #592).
    if (o === "expired") d.withdraw(id);
    // A card the run's close expired: the call was interrupted, not denied.
    if (o === "expired" && (signal.aborted || runClosed(d.session(s.id)))) return interrupted();
    if (o !== "allow") return denied(id, o);
    d.consume(id);
    return "allow";
  } finally {
    leave();
  }
}

/** Whether `s` has no run going on any more (an interrupt or an end closed it). */
const runClosed = (s: Session | undefined) => s === undefined || s.status === "interrupted" || s.status === "ended";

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
  return waitingOnApprovals(ruled, d.approvals, d.slice ?? WAIT_SLICE_MS, { status: (id) => storedOutcome(d.store.approval(id), d.now()), withdraw: d.withdraw });
}
