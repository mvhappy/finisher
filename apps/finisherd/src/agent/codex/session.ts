// One Codex instance (plan 7E Task 10; Decisions 12–14, 16, 17): an `app-server` process the
// adapter started through the session sandbox, its JSON-RPC client (`rpc.ts`), its one thread,
// its turns, steers and interrupt, and its exit, as `ProviderEvent`s bound to the instance.
//
// - **The instance gate** (Decision 8, Review Focus 1): every notification is held
//   (`cli/gate.ts`) until the adapter's handshake hands the instance's facts to `verify`, and
//   nothing of the instance (the adapter's own notices included) reaches the runtime before the
//   check passed. A failed check kills the group. Server requests are served only once it passed.
// - **Server requests** go to one `CodexRequestPort` (`permissions.ts`: approvals through the
//   runtime), each served only once the instance has handled every notification read before it
//   (`rpc.observe` counts them), so a request's item has started (its call node and the item's
//   changes are known) before the runtime sees the request. One served after `CATCH_UP_MS`
//   without that is `notice {requestCatchUpTimeout}` (its item may be judged on less).
// - **The backstop** (AM-3, AM-4; `backstop.ts`): each completed item is judged before it is
//   mapped. A stray call is `notice {unapprovedTool}`, the turn failed `PROVIDER_PROTOCOL
//   {reason: "unapprovedTool"}` and the group killed (its `toolCompleted` never sent); the CLI's
//   own allow (auto mode, or a known-safe command in manual mode) is a `harnessDecision` before
//   it. The guardian's reviews (`harnessDecision {by: "guardian"}`) are recorded with it. A
//   non-empty stdin write (`item/commandExecution/terminalInteraction`) is judged when it
//   arrives; `item/fileChange/patchUpdated` adds to the item's changes (`CodexItems`) once handled
//   (`#forwarded`, async): one not yet handled when the runtime answers passes the answer's check
//   (S1, `permissions.ts`: best effort); the backstop's `patchChanged` (S2) is the guard.
// - **Turns** (Decision 13): `startTurn` emits `turnStarted` and sends `turn/start {threadId,
//   input: [facts?, text]}`; the turn ends at `turn/completed` for one of the run's turn ids
//   (`map.ts` `turnEnd`). The budget gate is asked once per Codex turn (7D Task 9). Each Codex turn
//   id, once named, is a further `turnStarted {providerTurnId}` (Task 13: the runtime records it
//   with its run, for a rollback's `thread/revert`, `rollback.ts`).
// - **Steer** (owner Q4(a)): `turn/steer {expectedTurnId}` joins the running turn (no new turn,
//   no `turnCompleted`). A refusal (`activeTurnNotSteerable`, no active turn, an id race), a steer
//   while the turn id is not known yet or while Finisher interrupts holds the text; at the turn's
//   successful end every held text goes as one next Codex turn of the same run. An interrupted
//   or failed turn, a refusal, the exit or the close hands what is held back as `notice
//   {steerReturned}` (7D's owner decision of 2026-11-13), never sent. A steer reaching a run that
//   ended is refused `SESSION_BUSY {reason: "runEnded"}`.
// - **Interrupt** (Decision 16): open server requests answered first (`interrupting`), then
//   `turn/interrupt {threadId, turnId}`, up to `interruptWaitMs` (5 s) for `turn/completed`
//   (`interrupted` → `turnCompleted {interrupted}`); then stdin's end (the app-server exits on
//   EOF, Task 0); then the sandbox's group kill.
// - **Exit**: the process's end (after its last notification) is `exited {code, signal}`, then the
//   stream ends (the runtime fails an open turn `PROVIDER_EXITED`). Closing the instance drops its
//   later notifications, ends stdin and kills it after `closeGraceMs`.
import type { FinError, ProviderEvent } from "@finisher/contracts";
import { Cause, Effect, Queue, Stream } from "effect";
import { finError, toFinError } from "../../errors.ts";
import type { BoundEvent, CallGate, ProjectedUsage, ProviderRef, ProviderSession, RuntimeAnswer, TurnInput, UserInput } from "../adapter.ts";
import { type EventGate, eventGate } from "../cli/gate.ts";
import type { CliInstance, EventSink } from "../cli/instances.ts";
import type { SandboxedChild } from "../sandbox.ts";
import { CodexBackstop } from "./backstop.ts";
import type { Closed, UserInput as CodexInput } from "./generated/protocol.ts";
import type { CodexMode, CodexTools } from "./launch.ts";
import { CodexMapper, turnEnd, type UsageSource } from "./map.ts";
import { CodexItems, type CodexRequestPort } from "./permissions.ts";
import { type AgentPlaces, type InstanceFacts, type InstanceItem, versionError } from "./probe-check.ts";
import type { CodexRpc, KnownNotification, ServerNotification } from "./rpc.ts";

/** Decision 16: how long `turn/completed` may take after `turn/interrupt`. */
export const INTERRUPT_WAIT_MS = 5_000;
/** How long the turn's end (or the exit) may take after stdin's end, before the group kill. */
export const STDIN_GRACE_MS = 2_000;
/** How long a closed instance may take to exit after stdin's end before it is killed. */
export const CLOSE_GRACE_MS = 2_000;
/** How long a killed instance may take to be gone before `close` reports it still running. */
export const CLOSE_EXIT_WAIT_MS = 5_000;
/** How long a server request waits for the notifications before it to be handled (`catchUpMs`). */
export const CATCH_UP_MS = 30_000;
/** The stray call's fix (AM-4). */
export const UNAPPROVED_FIX =
  "a rule or hook in your Codex configuration (~/.codex/rules, a trusted project's rules) let Codex run a call itself, or Codex ran a call Finisher refused or did not launch it with; remove that rule from your configuration, then resume the session";

export interface CodexInstanceOptions {
  /** This instance's id (a ULID): every event carries it. */
  readonly instance: string;
  /** Default: the instance's own stream (`session().events`). */
  readonly sink?: EventSink;
  readonly child: SandboxedChild;
  readonly rpc: CodexRpc;
  /** The instance's check of its facts (the adapter's: `checkInstance` against the plan). */
  readonly check: (facts: InstanceFacts, places: AgentPlaces) => FinError | null;
  /** Makes the instance's server-request port (the adapter's: `codexPermissions`), over the items it saw start. */
  readonly requests: (emit: (e: ProviderEvent) => void, items: CodexItems) => CodexRequestPort;
  /** The instance's mode and the role's tools (the backstop's, AM-4). */
  readonly mode: CodexMode;
  readonly tools: Pick<CodexTools, "commands" | "patches" | "webSearch">;
  /** Codex's known-safe commands (default `known-safe.ts`'s: none on 0.167.0; tests). */
  readonly knownSafe?: (argv: readonly string[]) => boolean;
  /** The adapter's own events (a dropped tool's notice), released once the check passed. */
  readonly notices?: readonly ProviderEvent[];
  readonly usage?: UsageSource;
  /** The runtime's budget check, once per Codex turn, with the turn's projection. */
  readonly gate?: CallGate;
  readonly projection?: () => ProjectedUsage;
  readonly interruptWaitMs?: number;
  /** Default `CATCH_UP_MS` (tests). */
  readonly catchUpMs?: number;
  readonly stdinGraceMs?: number;
  readonly closeGraceMs?: number;
  readonly exitWaitMs?: number;
  readonly ref: () => ProviderRef | null;
  /** Task 13: `thread/revert` for a rollback to `toRun` (`rollback.ts`); absent, a rollback is refused. */
  readonly revert?: (toRun: number, threadId: string) => Effect.Effect<void, FinError>;
}

type Item = InstanceItem<ServerNotification>;
const ZERO: ProjectedUsage = { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, reasoning: 0 };
const asFailed = (e: FinError): ProviderEvent => ({ type: "turnFailed", error: { code: e.code, message: e.message, details: e.details ?? {}, ...(e.fix === undefined ? {} : { fix: e.fix }) } });
const text = (t: string): Closed<CodexInput> => ({ type: "text", text: t });
const run = <A>(e: Effect.Effect<A, FinError>): Promise<A> =>
  Effect.runPromise(Effect.result(e)).then((r) => {
    if (r._tag === "Failure") throw r.failure;
    return r.success;
  });
const threadOf = (n: ServerNotification): unknown => (n.method === "unknown" ? undefined : (n.params as { threadId?: unknown } | null)?.threadId);

/** One running instance; `session()` is its `ProviderSession`. */
export class CodexInstance implements CliInstance {
  readonly #o: CodexInstanceOptions;
  readonly #queue: Queue.Queue<BoundEvent, Cause.Done>;
  readonly #gate: EventGate<Item>;
  readonly #map: CodexMapper;
  readonly #items = new CodexItems();
  #port: CodexRequestPort | null = null;
  #backstop: CodexBackstop | null = null;
  /** Notifications read (`rpc.observe`) and handled: a request waits for the ones before it. */
  #received = 0;
  #handled = 0;
  #thread: string | null = null;
  /** The adapter's events waiting for the gate. */
  #pending: ProviderEvent[];
  #turnOpen = false;
  /** The running Codex turn's id, once `turn/start` (or `turn/started`) named it. */
  #turnId: string | null = null;
  /** Every Codex turn id of the open run (a held steer's turn is one more). */
  readonly #turnIds = new Set<string>();
  /** Every Codex turn id this instance announced (`turnStarted {providerTurnId}`), once each. */
  readonly #named = new Set<string>();
  /** A `turn/start` not answered yet. */
  #starting: Promise<void> | null = null;
  #turnWritten: Promise<boolean> = Promise.resolve(false);
  /** Steers held for the next Codex turn of the run, in order. */
  #held: UserInput[] = [];
  /** Held steers sent as the running Codex turn (handed back if it does not complete). */
  #inFlight: UserInput[] = [];
  /** `turn/steer` requests not answered yet: a turn's end waits for them. */
  readonly #steering = new Set<Promise<void>>();
  #interrupting = false;
  #reserved = false;
  #closed = false;
  #refused = false;
  #exit: { code: number | null; signal: string | null } | null = null;
  #wake: (() => void)[] = [];
  #listening: Promise<void> = Promise.resolve();

  private constructor(o: CodexInstanceOptions, queue: Queue.Queue<BoundEvent, Cause.Done>) {
    this.#o = o;
    this.#queue = queue;
    this.#gate = eventGate<Item>((item) => (item.kind === "facts" ? o.check(item.facts, item.places) : versionError("instanceFacts", "an event was checked in place of the instance's facts")));
    this.#map = new CodexMapper(o.usage);
    this.#pending = [...(o.notices ?? [])];
  }

  /** Starts reading `o.rpc`'s notifications (held until `verify`) and watching the exit. */
  static start(o: CodexInstanceOptions): CodexInstance {
    const i = new CodexInstance(o, Effect.runSync(Queue.unbounded<BoundEvent, Cause.Done>()));
    i.#listen();
    return i;
  }

  #listen(): void {
    const { child, rpc } = this.#o;
    child.stderr.on("data", () => 0);
    rpc.observe(() => void this.#received++);
    this.#listening = Effect.runPromise(
      Stream.runForEach(rpc.notifications, (n) => Effect.promise(() => this.#notification(n))).pipe(
        // Drift (`PROVIDER_PROTOCOL`, Review Focus 6) or a defect: the instance stops.
        Effect.catchCause((c) => Effect.sync(() => this.#refuse(toFinError(Cause.squash(c))))),
      ),
    );
    void child.exited.then(async (e) => {
      // Its last notifications first; a descendant holding stdout open cannot hold the exit back long.
      await Promise.race([this.#listening, new Promise((r) => setTimeout(r, 500).unref())]);
      this.#exit = { code: e.code, signal: e.signal ?? null };
      this.#port?.closed?.();
      this.#returnHeld();
      this.#turnOpen = false;
      this.#notify();
      if (!this.#closed) this.#out({ type: "exited", code: e.code, signal: e.signal ?? null });
      this.#end();
    });
  }

  /**
   * The instance's facts (the adapter's handshake) and its thread: the check opens the gate
   * (releasing the held notifications, then the adapter's own events) and the server requests
   * start being served; a failure kills the group and is returned.
   */
  verify(facts: InstanceFacts, threadId: string, places: AgentPlaces): FinError | null {
    this.#thread = threadId;
    const step = this.#gate.verify({ kind: "facts", facts, places });
    if (step.kind === "refuse") {
      this.#refuse(step.error);
      return step.error;
    }
    if (step.kind !== "forward") return this.#gone() ?? finError("INTERNAL", "the Codex instance gate is closed", {});
    const port = this.#o.requests((e) => this.notice(e), this.#items);
    this.#port = port;
    this.#backstop = new CodexBackstop({ mode: this.#o.mode, tools: this.#o.tools, asked: port, items: this.#items, ...(this.#o.knownSafe === undefined ? {} : { knownSafe: this.#o.knownSafe }) });
    this.#flush();
    for (const item of step.lines) if (item.kind === "event") void this.#forwarded(item.event);
    this.#o.rpc.serve({
      request: (r) => {
        // Every notification read before the request is handled first (module docs).
        const before = this.#received;
        return Effect.andThen(
          Effect.promise(async () => {
            const caught = await this.#until(() => this.#handled >= before || this.#gone() !== null, this.#o.catchUpMs ?? CATCH_UP_MS);
            const method = r.method === "unknown" ? r.name : r.method;
            if (!caught) this.notice({ type: "notice", name: "requestCatchUpTimeout", details: { harness: "codex", method: method.slice(0, 64) } });
          }),
          port.request(r),
        );
      },
    });
    return null;
  }

  #out(event: ProviderEvent): void {
    if (this.#o.sink !== undefined) this.#o.sink.offer(event);
    else Queue.offerUnsafe(this.#queue, { instance: this.#o.instance, event });
  }

  #end(): void {
    if (this.#o.sink !== undefined) this.#o.sink.end();
    else Queue.endUnsafe(this.#queue);
  }

  #notify(): void {
    for (const w of this.#wake.splice(0)) w();
  }

  #deliver(events: readonly ProviderEvent[]): void {
    if (this.#closed) return;
    for (const event of events) this.#out(event);
  }

  /** The adapter's own events: held until the gate lets the instance through. */
  #emit(event: ProviderEvent): void {
    if (this.#gate.state === "open") this.#deliver([event]);
    else if (this.#gate.state === "waiting") this.#pending.push(event);
  }

  #flush(): void {
    const p = this.#pending;
    this.#pending = [];
    this.#deliver(p);
  }

  notice(event: ProviderEvent): void {
    if (!this.#closed && !this.#refused) this.#emit(event);
  }

  busy(): boolean {
    return this.#turnOpen && this.#exit === null && !this.#closed && !this.#refused;
  }

  exited(): boolean {
    return this.#exit !== null;
  }

  turnWritten(): Promise<boolean> {
    return this.#turnWritten;
  }

  /** The run's held steers (and a batch sent whose turn has not completed), handed back whole. */
  #returnHeld(): void {
    const all = [...this.#inFlight, ...this.#held];
    this.#inFlight = [];
    this.#held = [];
    if (all.length === 0) return;
    const steers = all.map((h) => ({ text: h.text, ...(h.nodeId === undefined ? {} : { nodeId: h.nodeId }), ...(h.at === undefined ? {} : { at: h.at }) }));
    this.#deliver([{ type: "notice", name: "steerReturned", details: { harness: "codex", steers } }]);
  }

  /** The open run ends with `event` (its held steers handed back first, its reservation returned). */
  #endRun(event: ProviderEvent): void {
    this.#returnHeld();
    if (this.#reserved) this.#o.gate?.release();
    this.#reserved = false;
    this.#deliver([event]);
    this.#turnOpen = false;
    this.#turnId = null;
    this.#notify();
  }

  /** The instance cannot go on: its turn fails with `error`, its group is killed at once. */
  #refuse(error: FinError): void {
    if (this.#refused || this.#closed) return;
    this.#pending = [];
    this.#returnHeld();
    this.#deliver([asFailed(error)]);
    this.#turnOpen = false;
    this.#refused = true;
    this.#port?.closed?.();
    this.#notify();
    this.#o.child.kill("SIGKILL");
  }

  async #notification(n: ServerNotification): Promise<void> {
    try {
      await this.#handle(n);
    } finally {
      this.#handled++;
      this.#notify();
    }
  }

  async #handle(n: ServerNotification): Promise<void> {
    if (this.#closed || this.#refused) return;
    // One thread per instance: another thread's notifications are not this session's.
    const thread = threadOf(n);
    if (this.#thread !== null && typeof thread === "string" && thread !== this.#thread) return;
    const step = this.#gate.push({ kind: "event", event: n });
    if (step.kind === "refuse") return this.#refuse(step.error);
    if (step.kind !== "forward") return;
    for (const item of step.lines) if (item.kind === "event") await this.#forwarded(item.event);
  }

  async #forwarded(n: ServerNotification): Promise<void> {
    if (n.method === "turn/started") {
      // `turn/start`'s answer may come after the turn's first notifications.
      if (this.#turnOpen && this.#turnId === null && this.#starting !== null) this.#adopt(n.params.turn.id);
      return;
    }
    if (n.method === "turn/completed") return this.#turnCompleted(n.params.turn);
    if (n.method === "item/started" || n.method === "item/completed") this.#items.see(n.params.item);
    if (n.method === "item/fileChange/patchUpdated") this.#items.updated(n.params.itemId, n.params.changes);
    // The backstop (AM-4): a stray call stops the instance before its completion (or write) is mapped.
    const verdict =
      n.method === "item/completed"
        ? this.#backstop?.completed(n.params.item)
        : n.method === "item/commandExecution/terminalInteraction" && n.params.stdin !== ""
          ? (this.#backstop?.wrote(n.params.itemId) ?? undefined)
          : undefined;
    if (verdict !== undefined && "stray" in verdict) {
      const { tool, itemId, why } = verdict.stray;
      this.#deliver([{ type: "notice", name: "unapprovedTool", details: { harness: "codex", tool, itemId: itemId.slice(0, 64), why } }]);
      return this.#refuse(finError("PROVIDER_PROTOCOL", `Codex ran ${tool} without Finisher's approval`, { harness: "codex", reason: "unapprovedTool", tool, why }, UNAPPROVED_FIX));
    }
    if (verdict !== undefined) this.#deliver(verdict.events);
    const r = this.#map.map(n);
    for (const e of r.events) this.#backstop?.reviewed(e);
    if (r.events.some((e) => e.type === "usage")) this.#reserved = false;
    this.#deliver(r.events);
    if (r.kill !== undefined) this.#refuse(r.kill);
  }

  #adopt(id: string): void {
    this.#turnId = id;
    this.#name(id);
  }

  /** A Codex turn id of the run, announced once (Decision 18). */
  #name(id: string): void {
    this.#turnIds.add(id);
    if (this.#named.has(id) || id === "" || id.length > 128) return;
    this.#named.add(id);
    this.#emit({ type: "turnStarted", providerTurnId: id });
  }

  async #turnCompleted(turn: Extract<KnownNotification, { method: "turn/completed" }>["params"]["turn"]): Promise<void> {
    if (!this.#turnOpen) return;
    if (!this.#turnIds.has(turn.id)) {
      // Before `turn/start` was answered, the turn's end is the one being started; else stale.
      if (this.#turnId !== null || this.#starting === null) return;
      this.#adopt(turn.id);
    }
    // A steer in flight joined this turn, or was refused and is held: it decides what follows.
    while (this.#steering.size > 0) await Promise.all([...this.#steering]);
    if (this.#closed || this.#refused || !this.#turnOpen) return;
    this.#map.turnEnded();
    this.#turnId = null;
    const end = turnEnd(turn, this.#interrupting);
    this.#inFlight = [];
    // Held steers after a successful end: the run goes on with them as the next Codex turn.
    if (end.type === "turnCompleted" && end.stopReason === "endTurn" && this.#held.length > 0 && !this.#interrupting) {
      if (this.#reserved) this.#o.gate?.release();
      this.#reserved = false;
      this.#steerTurn(this.#held.splice(0));
      return;
    }
    this.#endRun(end);
  }

  /** The budget gate for one Codex turn; a refusal ends the run (true when it may go on). */
  #ask(): boolean {
    const g = this.#o.gate?.beforeCall(this.#o.projection?.() ?? ZERO);
    if (g !== undefined && !g.ok) {
      const capped = (g.error.details as { kind?: unknown } | null)?.kind === "modelCalls";
      this.#endRun(capped ? { type: "turnCompleted", stopReason: "modelCallCap" } : asFailed(g.error));
      return false;
    }
    this.#reserved = g !== undefined;
    return true;
  }

  /** The held steers as the run's next Codex turn (Decision 13), asked of the budget gate. */
  #steerTurn(steers: readonly UserInput[]): void {
    this.#held = [...steers];
    if (!this.#ask()) return;
    this.#held = [];
    this.#inFlight = [...steers];
    this.#begin(steers.map((s) => s.text));
  }

  /** Sends `turn/start` with `texts` (each one input item); its answer names the turn. */
  #begin(texts: readonly string[]): void {
    let written!: (ok: boolean) => void;
    this.#turnWritten = new Promise<boolean>((r) => (written = r));
    const thread = this.#thread!;
    const starting = (async () => {
      try {
        const r = await run(this.#o.rpc.request("turn/start", { threadId: thread, input: texts.map(text) }));
        written(true);
        if (this.#turnId === null && this.#turnOpen && !this.#turnIds.has(r.turn.id)) this.#adopt(r.turn.id);
        else this.#name(r.turn.id);
      } catch (e) {
        written(false);
        if (this.#gone() !== null || !this.#turnOpen) return;
        this.#endRun(asFailed(toFinError(e)));
      }
    })();
    this.#starting = starting;
    void starting.finally(() => {
      if (this.#starting === starting) this.#starting = null;
      this.#notify();
    });
  }

  #steer(i: UserInput): void {
    const turn = this.#turnId;
    if (this.#interrupting || turn === null) {
      this.#held.push(i);
      return;
    }
    const p = run(this.#o.rpc.request("turn/steer", { threadId: this.#thread!, expectedTurnId: turn, input: [text(i.text)] })).then(
      () => undefined,
      () => {
        // Refused (`activeTurnNotSteerable`, the turn ended, an id race) or not sent (the exit
        // hands it back): held for the run's next Codex turn.
        this.#held.push(i);
        if (!this.#turnOpen) this.#returnHeld();
      },
    );
    this.#steering.add(p);
    void p.finally(() => this.#steering.delete(p));
  }

  async #until(done: () => boolean, ms: number): Promise<boolean> {
    const deadline = Date.now() + ms;
    for (;;) {
      if (done()) return true;
      const left = deadline - Date.now();
      if (left <= 0) return false;
      await new Promise<void>((resolve) => {
        const t = setTimeout(resolve, left);
        this.#wake.push(() => {
          clearTimeout(t);
          resolve();
        });
      });
    }
  }

  #ended(ms: number): Promise<boolean> {
    return this.#until(() => !this.#turnOpen || this.#exit !== null || this.#closed, ms);
  }

  #gone(): FinError | null {
    if (this.#exit !== null) return finError("PROVIDER_EXITED", "the Codex process has exited", { harness: "codex", code: this.#exit.code, signal: this.#exit.signal }, "resume the session");
    if (this.#closed || this.#refused) return finError("SESSION_INTERRUPTED", "this Codex instance is closed", { instance: this.#o.instance });
    return null;
  }

  /** Decision 16, in order: open requests answered, `turn/interrupt`, ≤ 5 s, stdin's end, the group kill. */
  async #interrupt(): Promise<void> {
    if (!this.#turnOpen || this.#gone() !== null) return;
    const wait = this.#o.interruptWaitMs ?? INTERRUPT_WAIT_MS;
    this.#interrupting = true;
    await this.#port?.interrupting?.();
    // The turn's id comes with `turn/start`'s answer.
    if (this.#turnId === null && this.#starting !== null) await this.#until(() => this.#turnId !== null || this.#starting === null || !this.#turnOpen, wait);
    const turn = this.#turnId;
    if (turn !== null && this.#turnOpen) {
      void run(this.#o.rpc.request("turn/interrupt", { threadId: this.#thread!, turnId: turn })).catch(() => 0);
      if (await this.#ended(wait)) return;
    } else if (!this.#turnOpen) return;
    if (this.#gone() !== null) return;
    // Codex exits on stdin's end (Task 0: within ~0.5 s), the turn unfinished.
    this.#o.rpc.end();
    if (await this.#until(() => this.#exit !== null || this.#closed, this.#o.stdinGraceMs ?? STDIN_GRACE_MS)) return;
    // The sandbox's group kill (SIGHUP under the Linux and macOS launchers, then SIGKILL).
    this.#o.child.kill("SIGKILL");
  }

  /**
   * Ends the instance: later notifications are dropped, held steers handed back; stdin's end
   * lets Codex finish its rollout for up to `closeGraceMs`, then it is killed. True once the
   * process is gone; false when it still runs `exitWaitMs` after the kill.
   */
  async close(): Promise<boolean> {
    if (!this.#closed) {
      this.#returnHeld();
      this.#port?.closed?.();
      this.#closed = true;
      this.#pending = [];
      this.#notify();
    }
    this.#end();
    this.#o.rpc.end();
    const gone = (ms: number) => {
      let timer: ReturnType<typeof setTimeout> | undefined;
      return Promise.race([this.#o.child.exited.then(() => true), new Promise<boolean>((r) => (timer = setTimeout(() => r(false), ms)))]).finally(() => clearTimeout(timer));
    };
    if (await gone(this.#o.closeGraceMs ?? CLOSE_GRACE_MS)) return true;
    this.#o.child.kill("SIGKILL");
    return gone(this.#o.exitWaitMs ?? CLOSE_EXIT_WAIT_MS);
  }

  session(): ProviderSession {
    const o = this.#o;
    return {
      instance: o.instance,
      events: Stream.fromQueue(this.#queue),
      startTurn: (i: TurnInput) =>
        Effect.suspend(() => {
          const gone = this.#gone();
          if (gone !== null) return Effect.fail(gone);
          if (this.#thread === null) return Effect.fail(finError("INTERNAL", "the Codex instance has no thread yet", { instance: o.instance }));
          if (this.#turnOpen) return Effect.fail(finError("SESSION_BUSY", "a Codex turn is running", { instance: o.instance }));
          this.#turnWritten = Promise.resolve(false);
          this.#turnOpen = true;
          this.#interrupting = false;
          this.#held = [];
          this.#inFlight = [];
          this.#turnIds.clear();
          this.#turnId = null;
          this.#emit({ type: "turnStarted" });
          if (!this.#ask()) return Effect.void;
          this.#begin([...(i.facts === undefined || i.facts === "" ? [] : [i.facts]), i.text]);
          return Effect.void;
        }),
      steer: (i: UserInput) =>
        Effect.suspend(() => {
          const gone = this.#gone();
          if (gone !== null) return Effect.fail(gone);
          if (!this.#turnOpen) return Effect.fail(finError("SESSION_BUSY", "the Codex run ended before this steer reached it: send it again", { instance: o.instance, reason: "runEnded" }));
          this.#steer(i);
          return Effect.void;
        }),
      interrupt: () => Effect.promise(() => this.#interrupt()),
      respond: (id: string, a: RuntimeAnswer) =>
        Effect.suspend(() => {
          const gone = this.#gone();
          if (gone !== null) return Effect.fail(gone);
          // `respond` answers null when it took the answer: never read that as no port.
          const e = this.#port === null ? finError("INVALID_REQUEST", "no such Codex request", { harness: "codex", id }) : this.#port.respond(id, a);
          return e === null ? Effect.void : Effect.fail(e);
        }),
      rollback: (toRun: number) =>
        Effect.suspend(() => {
          const gone = this.#gone();
          if (gone !== null) return Effect.fail(gone);
          if (this.#turnOpen) return Effect.fail(finError("SESSION_BUSY", "a Codex turn is running", { instance: o.instance }));
          if (this.#thread === null || o.revert === undefined) return Effect.fail(finError("PROVIDER_UNAVAILABLE", "this Codex instance cannot roll its thread back", { harness: "codex", reason: "noRevert" }));
          return o.revert(toRun, this.#thread);
        }),
      ref: () => o.ref(),
    };
  }
}
