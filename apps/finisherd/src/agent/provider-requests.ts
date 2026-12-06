// A provider's permission requests in the runtime (sub-project 7B Task 5, Decision 13; spec
// §7.4): the engine hands each `request` event here (`RuntimeEngine.providerRequest`).
//
// - **Policy first.** `permissions.ts` decides: `allow` and `deny` are answered at once through
//   `ProviderSession.respond` and recorded as an `approval` node with `by: policy` (the rule,
//   layer or mode that decided). A deny only for want of time (`Explained.late`: a path, a rule
//   folder or the path worker did not answer in time; never a deny a rule matched for certain)
//   is denied `decisionLate`, whose message tells the model to retry (#676); the CLI protocol has
//   no retry flag, so the message is all that says it.
// - **Ask.** A request a rule marks `ask` opens a `provider` approval (the card's subject is
//   the tool's name and input, written by the server; the same quotas and one-card-per-identical
//   request as a rule's, `approvals/`), its node, and the session waits (`waitingApproval`);
//   the provider's request stays unanswered meanwhile. A person's answer (`Runtime.approve`)
//   settles it: the decision goes back through `respond` and is an `approval` node with `by:
//   user`; an allowed card is consumed (it grants this request only). An expired card is a
//   `deny` by policy, settled at its `expiresAt`: a timer per open card (cleared on its answer;
//   one that fires early by the injected clock waits on) runs the runtime's expiry
//   (`Runtime.expireApprovals`), so a request waits at most the card's 30 minutes; the hourly
//   sweep stays as a backstop. A request that cannot get a card (the
//   run ended, `APPROVAL_LIMIT`) is denied by policy.
// - **Decided again** (owner decision 2026-11-24, #589 gap 3): an allowed card's requests are
//   each decided again before the answer goes out, so a deny added during the wait wins: a deny
//   answers the rule's deny; an allow, or an ask naming the same file as the card, is allowed;
//   an ask naming another file (a link moved meanwhile) is denied `targetMoved`, a decision that
//   failed closed for want of time (`Explained.late`) `decisionLate`, both saying the call may
//   be retried (its retry asks afresh); rules that cannot be read deny `rulesUnreadable`. The
//   node says the policy denied it and who allowed the card. The CLI opens the file itself
//   after the answer, so a link swapped after this second decision stays a residual (spec §7.4).
// - **Withdrawn.** A provider may take back a request it still waits on (Claude Code's
//   `control_cancel_request`, the `requestCancelled` event): `withdraw` drops it with an
//   `approval` node `{status: expired, reason: withdrawn}` and sends no answer; the card, once no
//   identical request waits on it, is expired (`Expiry.withdraw`). A request already answered is
//   not withdrawn (nothing waits).
// - **Run closed.** A run that closes under a waiting request (an interrupt, an end, the
//   provider's exit, a turn's end) expires its cards in the same transition (`session.ts`); the
//   engine then drops the run's requests here (`dropRun`, for every harness): an `approval` node
//   `{status: expired, reason: runClosed, stop}` each, their timers stopped, no answer sent (the
//   instance's own interrupt or exit has already ended what waited there). A late answer to the
//   card is refused (it is expired) and reaches no one.
// - **Deny messages.** Every deny carries the server's reason (`denyMessage`), which a provider
//   shows its model (Claude Code's `deny.message`).
// - **Unconfined.** `RequestContext.unconfined` (`unconfinedOf`: `true` where the session
//   sandbox's `agent` profile confines nothing, `"cli"` where only the CLI process runs outside
//   it, owner question O5) is handed to `permissions.ts`, whose managed rule then applies (owner Q3a).
// - **Gone.** Requests waiting here are the live instance's: a restart loses them with the
//   instance (the provider is gone too); an answer then reaches no one and is still recorded.
// - **Allowed shell calls** (7D Task 12): every allow, by policy or by a person, first opens the
//   call's attribution window (`attribution.allowed`), then the answer goes out. Since the
//   auto-modes plan (AM-5) an adapter opens it at the call's announcement, so `allowed` is a
//   fallback that opens one only where none was announced; a deny marks the announced window
//   denied (`attribution.denied`: it matches no commit).
// - **The harness policy** (plan 7D/7E auto modes, AM-0): for a harness in `HARNESS_POLICY`
//   every request is `finalAsk` (no rule match asks a person, `harness.ask`) and a request of one
//   of its own shell tools (`shellToolsOf`) is `nativeShell` (`unconfined: "cli"` reads as
//   unconfined). Both are derived here from the session's harness, never read from the event,
//   so an adapter cannot drop them. Both CLIs are in the set (Claude Code since 7D Task 20).
// - **Cards say what the CLI said and what a person may do:** a request's `escalation` (why the
//   CLI asks) is copied into its card's subject (the CLI's words, not Finisher's); a card carries
//   `remember: false` where no remembered rule could lift it: under the managed
//   `sandbox.notEnforced` rule (a shell while the session is unconfined), or when its command is
//   not exactly rememberable (`remember.ts` `exactlyRememberable`: a `*`, a character a rule
//   cannot hold, past 200 characters, a bare tool name), or when `permissions.ts` says no
//   remembered allow could lift it (`Explained.remember`: a search, a file tool's path that does
//   not normalise or whose `..` walk reaches another file, `path-rules.ts` "Lifts").
//   `approvals/` refuses an answer with `remember` on it.
// - `userInput` requests have no one to answer them yet: the provider is told to go on without.
import type { Approval, FinError, Harness, ProviderEvent, Session } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import type { RuntimeAnswer } from "./adapter.ts";
import type { Clock } from "./clock.ts";
import { argsHash, type AgentApprovals, requestArgs, subjectOf } from "./approvals/index.ts";
import type { CliHomeRule } from "./cli-home.ts";
import { type Explained, type ProviderPermissions, shellToolsOf, UNCONFINED_SHELL_RULE } from "./permissions.ts";
import { exactlyRememberable } from "./remember.ts";

/** The harnesses whose requests get the CLI policy (module docs): Codex, and Claude Code since 7D Task 20. */
export const HARNESS_POLICY: ReadonlySet<Harness> = new Set<Harness>(["codex", "claudeCode"]);

export type RequestEvent = Extract<ProviderEvent, { type: "request" }>;

/** What the engine gives one request: its session and run, its node writer and its answer. */
export interface RequestContext {
  readonly session: Session;
  readonly runId: string;
  /** Appends an `approval` node to the run. */
  readonly node: (payload: Record<string, unknown>) => Promise<void>;
  /** Answers the provider's request (the error it refused the answer with, if any). */
  readonly respond: (a: RuntimeAnswer) => Promise<FinError | null | undefined>;
  readonly log: (message: string, details: Record<string, unknown>) => void;
  /** What of the session confines nothing (`unconfinedOf`; `permissions.ts`, owner Q3a). */
  readonly unconfined?: boolean | "cli";
  /** The instance's CLI home (`permissions.ts`'s `cliHome` rule, plan 7D Task 19). */
  readonly cliHome?: CliHomeRule | undefined;
  /** The workspace the session sandbox captured at open (`permissions.ts`, #374). */
  readonly workspace?: import("./session-workspace.ts").SessionWorkspace | undefined;
  /** The Finisher call the request asks about (`request.providerId`'s), when announced. */
  readonly callId?: string | undefined;
}

export interface ProviderRequestsDeps {
  readonly permissions: ProviderPermissions;
  /** The approvals (made after the runtime: looked up when a request asks). */
  readonly approvals: () => AgentApprovals | undefined;
  readonly key: Buffer;
  /** Marks an allowed provider card used (`AgentStore.consumeApproval`). */
  readonly consume: (approvalId: string) => void;
  /** Runs `f` in `ms` of real time; answers the cancel (default `setTimeout`, unref'd). */
  readonly schedule?: Schedule;
  /** Opens an allowed shell call's window before its answer where none was announced; marks a denied one (`cli/attribution.ts`). */
  readonly attribution?: {
    allowed(sessionId: string, callId: string | undefined, tool: string, input: unknown, providerId?: string): Promise<void>;
    denied?(sessionId: string, providerId: string): void;
  };
}

export type Schedule = (ms: number, f: () => void) => () => void;

/** The runtime's side of a card's expiry (`Runtime` binds it). */
export interface Expiry {
  readonly clock: Clock;
  /** Expires every overdue approval and settles the provider requests waiting on them. */
  readonly expire: () => void;
  /** Expires card `approvalId` now: the requests that waited on it were withdrawn. */
  readonly withdraw?: (approvalId: string) => void;
}

/** Why the runtime denied a request, in words for the provider's model. */
export function denyMessage(why: { readonly reason: string; readonly rule?: string; readonly layer?: string; readonly folder?: string }): string {
  switch (why.reason) {
    case "rule":
      return `Finisher's rule ${why.rule ?? "?"} (${why.layer ?? "?"} layer) denies this call. Do not retry it.`;
    case "mode":
      return "This session is in plan mode: Finisher refuses a write outside the session's workspace.";
    case "unconfined":
      return "The agent sandbox is not enforced on this host: Finisher refuses a write outside the session's workspace.";
    case "cliHome":
      // Review 7D-3 S4: a link inside the CLI's skills, plugins or project folder that leads out of it.
      if (why.rule === "cliHome.linkOut") return "Finisher refuses this path: it is a link inside the CLI's own skills, plugins or project folder that leads outside that folder, which Finisher does not follow (spec §8.6.4). Copy the file into the workspace instead. Do not retry it.";
      if (why.rule === "cliHome.scheme") return "Finisher refuses a WebFetch URL that is not http or https. Do not retry it.";
      // Review 7D opus-r3 S5: each refusal says what it is.
      if (why.rule === "cliHome.protected") return "Finisher refuses this path: this session runs outside the OS sandbox, so its file tools are kept off what the sandbox would deny (credentials, keys, browser profiles, Finisher's own data). Do not retry it.";
      if (why.rule === "cliHome.aliased") return "Finisher refuses this file, or a search over a folder holding it: it is a hard link to a CLI's sign-in or key file. Do not retry it.";
      if (why.rule === "cliHome.incomplete") return "Finisher refuses this file tool for now: it could not read, resolve or list a CLI's credential folder in full (unreadable, a link loop, or too many entries), so it cannot tell whether this path leads to a credential. Fix that folder, then retry.";
      if (why.rule === "cliHome.drift") return "Finisher refuses this file tool for now: a folder on the way to this path changed while it was being checked (review 7D codexo-15). Retry once nothing is moving the folder.";
      if (why.rule === "cliHome.unscannable") return "Finisher refuses this search: it could not check every folder under it for a link to a sign-in file (a folder it cannot read, or more than 50,000 entries). Search a smaller folder.";
      if (why.rule === "cliHome.inventoryWritable") return `Finisher refuses this file tool: the CLI home's ${why.folder ?? "folder"} reaches where a Finisher session can write, so the guard cannot rely on it (review 7D codexo-13). A person must move or unlink that folder; do not retry until then.`;
      if (why.rule === "cliHome.unresolvable") return "Finisher refuses a path it cannot resolve as the CLI would open it (too long, a loop, a dangling link, or a spelling it does not accept). Do not retry it.";
      return "Finisher refuses a file tool on a CLI's own configuration and sign-in folder. Do not retry it.";
    case "expired":
      return "No one answered this request in time: it is denied.";
    case "targetMoved":
      return "A person allowed this call, but its path now leads to another file than the one they were asked about (a link moved). Retry the call to ask about the file it reaches now.";
    case "decisionLate":
      return "Finisher could not resolve this call's path or a rule's folder in time (a slow or hung mount), so it refused the call. Retry the call; while that stays slow, Finisher refuses it, even after a person allows it.";
    case "user":
      return "A person denied this call.";
    default:
      return `Finisher denied this call (${why.reason}).`;
  }
}

/** The longest one timer waits (`setTimeout` holds at most 2^31 - 1 ms). */
const TIMER_MAX_MS = 2 ** 31 - 1;

const realTimer: Schedule = (ms, f) => {
  const t = setTimeout(f, ms);
  t.unref?.();
  return () => clearTimeout(t);
};

interface Pending {
  readonly ctx: RequestContext;
  readonly requestId: string;
  readonly tool: string;
  readonly input: unknown;
  /** The call it asks about (`request.providerId`), when the provider names it. */
  readonly providerId?: string | undefined;
  /** The name the card was asked about, and the request decided again (module docs, "Decided again"). */
  readonly command: string;
  readonly decide: () => Promise<Exit.Exit<Explained, FinError>>;
}

/** Why a request allowed by a person is denied when decided again (module docs), or undefined: it runs. */
async function deniedAgain(p: Pending): Promise<{ readonly reason: string; readonly rule?: string; readonly layer?: string; readonly folder?: string } | undefined> {
  const decided = await p.decide();
  if (Exit.isFailure(decided)) return { reason: "rulesUnreadable" };
  const x = decided.value;
  if (x.late !== undefined && x.decision !== "allow") {
    // The person's log names what was late (a mount to fix); the model's message does not.
    p.ctx.log("agent runtime: an allowed request could not be decided again in time", { ...x.late, tool: p.tool });
    return { reason: "decisionLate" };
  }
  if (x.decision === "deny") return { reason: x.reason, ...(x.rule === undefined ? {} : { rule: x.rule }), ...(x.layer === undefined ? {} : { layer: x.layer }), ...(x.folder === undefined ? {} : { folder: x.folder }) };
  if (x.decision === "ask" && x.command !== p.command) return { reason: "targetMoved" };
  return undefined;
}

const run = <A, E>(e: Effect.Effect<A, E>) => Effect.runPromiseExit(e);

/** An allow names the call it decided (an adapter whose own process runs it would set `FIN_CALL`). */
const callOf = (ctx: RequestContext) => (ctx.callId === undefined ? {} : { callId: ctx.callId });

/** The 7A answer, kept for a runtime without provider permissions (and for `userInput`). */
async function declined(ctx: RequestContext, e: RequestEvent, reason: string): Promise<void> {
  await ctx.node({ requestId: e.id, kind: e.kind, ...(e.tool === undefined ? {} : { tool: e.tool }), input: e.input ?? null, decision: "deny", by: "policy", reason });
  const answer: RuntimeAnswer = e.kind === "approval" ? { kind: "approval", allow: false, message: denyMessage({ reason }) } : { kind: "userInput", text: "No one can answer now: continue without it." };
  const err = await ctx.respond(answer);
  if (err) ctx.log("agent runtime: the provider refused an answer", { code: err.code });
}

export class ProviderRequests {
  readonly #d: ProviderRequestsDeps;
  /** Requests waiting on a card, by approval id (identical requests share one card). */
  readonly #pending = new Map<string, Pending[]>();
  /** The expiry timer of each card with requests waiting (its cancel). */
  readonly #timers = new Map<string, () => void>();
  #expiry: Expiry | undefined;

  constructor(d: ProviderRequestsDeps) {
    this.#d = d;
  }

  /** The runtime's expiry, for the cards' timers (`Runtime`'s constructor). */
  bind(expiry: Expiry): void {
    this.#expiry = expiry;
  }

  /** Every timer stops (shutdown); the requests are the instances', which close too. */
  close(): void {
    for (const cancel of this.#timers.values()) cancel();
    this.#timers.clear();
  }

  /** A timer for card `id` at `expiresAt` (by the bound clock). */
  #arm(id: string, expiresAt: number): void {
    const clock = this.#expiry?.clock;
    if (clock === undefined || !this.#pending.has(id)) return;
    const ms = Math.min(TIMER_MAX_MS, Math.max(0, expiresAt - clock.now()));
    this.#timers.set(id, (this.#d.schedule ?? realTimer)(ms, () => {
      this.#timers.delete(id);
      if (!this.#pending.has(id)) return;
      // Early by the injected clock (or a long wait cut to TIMER_MAX_MS): wait on.
      if (clock.now() < expiresAt) return this.#arm(id, expiresAt);
      this.#expiry?.expire();
    }));
  }

  /** How many requests wait on cards (tests). */
  get waiting(): number {
    return [...this.#pending.values()].reduce((n, l) => n + l.length, 0);
  }

  async handle(ctx: RequestContext, e: RequestEvent): Promise<void> {
    if (e.kind !== "approval") return declined(ctx, e, "userInputUnavailable");
    const tool = e.tool ?? "unknown";
    const input = e.input ?? null;
    const base = { requestId: e.id, kind: "provider", tool, input };
    const escalation = e.escalation === undefined ? {} : { escalation: e.escalation };
    const answer = async (allow: boolean, node: { readonly reason: string; readonly rule?: string; readonly layer?: string }, folder?: string) => {
      await ctx.node({ ...base, decision: allow ? "allow" : "deny", by: "policy", ...node, ...escalation });
      if (allow) await this.#opened(ctx, tool, input, e.providerId);
      else this.#denied(ctx, e.providerId);
      const err = await ctx.respond(allow ? { kind: "approval", allow, ...callOf(ctx) } : { kind: "approval", allow, message: denyMessage(folder === undefined ? node : { ...node, folder }) });
      if (err) ctx.log("agent runtime: the provider refused an answer", { code: err.code });
    };
    // Finisher's policy for the session's harness, never the event's word (module docs).
    const cli = HARNESS_POLICY.has(ctx.session.harness);
    const policy = cli ? { finalAsk: true, ...(shellToolsOf(ctx.session.harness).has(tool) ? { nativeShell: true } : {}) } : {};
    const decide = () => run(this.#d.permissions.explain(ctx.session, { tool, input, ...(ctx.unconfined === true || ctx.unconfined === "cli" ? { unconfined: ctx.unconfined } : {}), ...(ctx.cliHome === undefined ? {} : { cliHome: ctx.cliHome }), ...(ctx.workspace === undefined ? {} : { workspace: ctx.workspace }), ...policy }));
    const decided = await decide();
    if (Exit.isFailure(decided)) return answer(false, { reason: "rulesUnreadable" });
    const x = decided.value;
    const why = { reason: x.reason, ...(x.rule === undefined ? {} : { rule: x.rule }), ...(x.layer === undefined ? {} : { layer: x.layer }) };
    // The folder an overlap names, for the person who must fix it (review 7D codexo-13).
    if (x.folder !== undefined) ctx.log("agent runtime: a CLI-home folder reaches where a session can write", { folder: x.folder, rule: x.rule });
    // A deny only for want of time is no rule's answer: `decisionLate`, which says retry (#676).
    if (x.decision === "deny" && x.late !== undefined) {
      ctx.log("agent runtime: a request could not be decided in time", { ...x.late, tool });
      return answer(false, { reason: "decisionLate" });
    }
    if (x.decision !== "ask") return answer(x.decision === "allow", why, x.folder);
    const approvals = this.#d.approvals();
    if (approvals === undefined || x.rule === undefined || x.layer === undefined) return answer(false, { reason: "approvalsUnavailable" });
    const subject = subjectOf({ command: x.command, tag: "provider.request", payload: input, rule: x.rule, layer: x.layer, sessionId: ctx.session.id, ...escalation, ...(x.portable === undefined ? {} : { portable: x.portable }), ...(x.rule === UNCONFINED_SHELL_RULE || x.remember === false || (!exactlyRememberable(x.command) && x.portable === undefined) ? { remember: false as const } : {}) });
    const hash = argsHash(this.#d.key, { command: x.command, rpc: "provider.request", args: requestArgs("provider.request", input), branches: [] });
    const asked = await run(approvals.ask(ctx.session, "provider", subject, hash));
    if (Exit.isFailure(asked)) {
      const code = Exit.findErrorOption(asked);
      return answer(false, { reason: code._tag === "Some" ? (code.value as FinError).code : "approvalFailed" });
    }
    if (asked.value === undefined) return answer(false, { reason: "noRun" });
    const list = this.#pending.get(asked.value.id) ?? [];
    list.push({ ctx, requestId: e.id, tool, input, providerId: e.providerId, command: x.command, decide });
    this.#pending.set(asked.value.id, list);
    if (!this.#timers.has(asked.value.id)) this.#arm(asked.value.id, asked.value.approval.expiresAt);
  }

  /** An allowed call's attribution window, opened before the answer goes out where none was announced (never fails the answer). */
  async #opened(ctx: RequestContext, tool: string, input: unknown, providerId: string | undefined): Promise<void> {
    try {
      await this.#d.attribution?.allowed(ctx.session.id, ctx.callId, tool, input, providerId);
    } catch (e) {
      ctx.log("agent runtime: a shell call's attribution window did not open", { error: String(e) });
    }
  }

  /** A denied call's announced window matches nothing from now on (never fails the answer). */
  #denied(ctx: RequestContext, providerId: string | undefined): void {
    if (providerId === undefined) return;
    try {
      this.#d.attribution?.denied?.(ctx.session.id, providerId);
    } catch (e) {
      ctx.log("agent runtime: a denied call's attribution window was not closed", { error: String(e) });
    }
  }

  /** A card was answered or expired: its requests get the decision (`by: user`, or a policy `deny` on expiry). */
  async settle(a: Approval): Promise<void> {
    if (a.status === "open") return;
    const list = this.#pending.get(a.id);
    if (list === undefined) return;
    this.#pending.delete(a.id);
    this.#timers.get(a.id)?.();
    this.#timers.delete(a.id);
    const allow = a.status === "answered" && a.decision === "allow";
    if (allow) this.#d.consume(a.id);
    for (const p of list) {
      // Allowed by a person: decided again before it runs (module docs, "Decided again").
      const again = allow ? await deniedAgain(p) : undefined;
      const runs = allow && again === undefined;
      const node = again !== undefined ? { decision: "deny", by: "policy", ...again, answeredBy: a.by } : a.status === "answered" ? { decision: a.decision, by: "user", answeredBy: a.by } : { decision: "deny", by: "policy", reason: "expired" };
      await p.ctx.node({ approvalId: a.id, requestId: p.requestId, kind: "provider", tool: p.tool, ...node });
      if (runs) await this.#opened(p.ctx, p.tool, p.input, p.providerId);
      else this.#denied(p.ctx, p.providerId);
      const why = again ?? { reason: a.status === "answered" ? "user" : "expired" };
      const err = await p.ctx.respond(runs ? { kind: "approval", allow: true, ...callOf(p.ctx) } : { kind: "approval", allow: false, message: denyMessage(why) });
      if (err) p.ctx.log("agent runtime: the provider refused an answer", { code: err.code });
    }
  }

  /**
   * The provider withdrew request `requestId` of `sessionId` (module docs): it leaves its card
   * unanswered, with a node; the card is expired once no request waits on it.
   */
  async withdraw(sessionId: string, requestId: string): Promise<void> {
    for (const [id, list] of this.#pending) {
      const i = list.findIndex((p) => p.ctx.session.id === sessionId && p.requestId === requestId);
      if (i < 0) continue;
      const [p] = list.splice(i, 1);
      if (list.length === 0) {
        this.#pending.delete(id);
        this.#timers.get(id)?.();
        this.#timers.delete(id);
        this.#expiry?.withdraw?.(id);
      }
      await p!.ctx.node({ approvalId: id, requestId, kind: "provider", tool: p!.tool, status: "expired", reason: "withdrawn" });
      return;
    }
  }

  /**
   * Run `runId` of `sessionId` closed (`stop`, module docs): its waiting requests leave, each
   * with a node; their cards' timers stop (the transition already expired the cards).
   */
  async dropRun(sessionId: string, runId: string, stop: string): Promise<void> {
    const dropped: Array<[string, Pending]> = [];
    for (const [id, list] of [...this.#pending]) {
      const kept = list.filter((p) => !(p.ctx.session.id === sessionId && p.ctx.runId === runId));
      if (kept.length === list.length) continue;
      for (const p of list) if (!kept.includes(p)) dropped.push([id, p]);
      if (kept.length > 0) {
        this.#pending.set(id, kept);
        continue;
      }
      this.#pending.delete(id);
      this.#timers.get(id)?.();
      this.#timers.delete(id);
    }
    for (const [id, p] of dropped) {
      try {
        await p.ctx.node({ approvalId: id, requestId: p.requestId, kind: "provider", tool: p.tool, status: "expired", reason: "runClosed", stop });
      } catch (e) {
        p.ctx.log("agent runtime: a dropped request's node was not written", { error: String(e) });
      }
    }
  }

  /** The cards of `sessionId` that are no longer open (the expiry expired them). */
  async settleSession(sessionId: string, approval: (id: string) => Approval | undefined): Promise<void> {
    for (const [id, list] of [...this.#pending]) {
      if (list[0]?.ctx.session.id !== sessionId) continue;
      const a = approval(id);
      if (a !== undefined) await this.settle(a);
    }
  }
}

/** The engine's entry: through `requests` when the runtime has them, else 7A's decline. */
export function handleRequest(requests: ProviderRequests | undefined, ctx: RequestContext, e: RequestEvent): Promise<void> {
  return requests === undefined ? declined(ctx, e, "approvalsUnavailable") : requests.handle(ctx, e);
}
