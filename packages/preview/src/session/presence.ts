/**
 * `Presence` (#321, arch D50, plan Task 9): a client's half of the presence channel
 * (`presence.subscribe`, `presence.update`; contracts `presence.ts`), over a `PreviewSession`
 * whose handle draws transient overlays (`fin-wasm` `setTransient`, Task 6).
 *
 * ```ts
 * const presence = Presence.start({ rpc, projectId, branch: "main", session });
 * presence.drag(ops);        // the local drag: drawn now as "self", published throttled
 * presence.drag(null);       // the drop: cleared here and for everyone at once
 * presence.setPlayhead({ timeline, time, playing: true, rate: 1 }); // on play, pause, seek, rate
 * presence.setSelection([{ kind: "item", id }]);
 * presence.others();         // everyone else: drags, playheads, selections, agents' focus
 * ```
 *
 * - **Publishing.** One state: the drag, the playhead (with its `timeline`) and the selection, at
 *   the handle's committed position (`at`). At most 20 sends a second, trailing-edge, one update
 *   in flight; a state that drops the drag or empties goes at once (a clear is never held back).
 *   A state that is not empty is sent again every `PRESENCE_REFRESH_MS`, so it does not expire. A
 *   drag whose ops name the client's own pending edits (`{pending, placeholder}`) is drawn here
 *   and not sent: no other client can name those entities. A playing playhead is sent on play,
 *   pause, seek and rate change; a call that only follows playback (within 250 ms of where the
 *   last one sent puts it now) sends nothing; a rate of 0 or not finite is a pause, one past ±16
 *   is held to it, and a time that is not the model's rational at or after 0 is refused
 *   (`INVALID_REQUEST`). A selection sends its first 64 ids and the total. Before the first
 *   snapshot there is no committed position to name, so nothing goes; each snapshot (a new `at`,
 *   maybe a new generation) publishes the state again. A state the server refuses (a coded
 *   error) is in `refused` and not sent on the refresh until it changes (a snapshot still
 *   republishes it).
 * - **Others' drags** are overlays in the core, drawn only under Task 7's frame rule: on this
 *   branch (`branchId`, the id items carry: `main`, the id of a `name#id`, or given), on the
 *   handle's generation, once its rev reached
 *   the drag's `at.rev`. They are drawn in the order their drags began (the receiver's clock,
 *   anchored once by the first item carrying it, from its `age`), ties by connection, each over
 *   the one before and the local drag (`"self"`) last (Fable ruling, 2026-11-27). The core draws
 *   8; one is always kept for the local drag, so the 7 newest-started others are drawn. They are
 *   keyed by rank (`p0`…`p6`), so the core's key order is that order and no clock value or
 *   connection id becomes a core key; only the keys whose ops changed are set again, in one
 *   task. One the core refuses (or that fails to apply) draws nothing and keeps its place; a
 *   sender's ops are data,
 *   applied only inside the core's client-mode apply, within its bounds. Two receivers may stack
 *   two drags of one item differently: both are previews, and the commits on the drops decide.
 * - **Everything else is listed** (`others()`), never drawn: senders on other branches, agents'
 *   `focus`, playheads (`timeAt(now)` extrapolates a playing one) and selections (ids this
 *   receiver does not know are kept: it may be behind; a kind it does not know is skipped). A
 *   sender on another generation is `stale`: nothing of its state is shown.
 * - **Lifetime.** A sender goes on `left`, and when nothing was heard of it for
 *   `PRESENCE_TTL_MS`; an empty state keeps it listed with nothing drawn.
 * - **Reconnect.** The wire client resumes no stream: when `presence.subscribe` ends, every other
 *   sender is dropped (their overlays removed), it subscribes again (backing off as the session
 *   does, from the second short stream in a row) and the local state is published again. A coded
 *   error that a retry does not cure (no such project, no access, an older server without the
 *   RPC) stops it: `error` says why, nobody else is shown and nothing more is published (the local
 *   drag is still drawn here).
 * - **Close.** `close()` removes every overlay, publishes the empty state once and stops.
 * - **One owner of `"self"`.** With a `Presence`, the editor drags through `drag()`, never
 *   `PendingQueue.setTransient("self")`: the two would overwrite each other's overlay.
 *
 * Readers skip an item `type` they do not know and drop unknown fields (arch D39). Nothing here
 * is stored. No value is imported from `@finisher/contracts` (it loads Effect); the bounds are
 * repeated in `PRESENCE_LIMITS`, which a test holds equal to the contracts'.
 */
import type { PresenceItem, PresenceSubscribePayload, PresenceUpdatePayload, PresenceUpdateSuccess } from "@finisher/contracts";
import { ERROR_CLASS } from "../generated/error-class.ts";
import { transport } from "./pending-errors.ts";
import { type Entry, isClientId, PRESENCE_LIMITS, type PresenceOther, otherOf, readItem, sameGeneration, type SelectedKind, seconds } from "./presence-read.ts";
import { type FinErrorLike, finError } from "./rpc.ts";
import { BACKOFF_FIRST_MS, BACKOFF_MAX_MS, HEALTHY_STREAM_MS, type PreviewSession, type SessionHandle, sleepFor } from "./snapshot.ts";

/** The contract would refuse the whole update over this id. */
const notAnId = (what: string, id: string): FinErrorLike => finError("INVALID_REQUEST", `the ${what} ${JSON.stringify(id)} is not an id`, { [what === "timeline" ? "timeline" : "id"]: id }, "pass the id as the model has it (1 to 128 characters, no spaces)");

/** A server-side `unavailable` (busy, shutting down), by the catalogue's class or the answer's own. */
const unavailable = (e: unknown): boolean => {
  const err = e as Partial<FinErrorLike> | undefined;
  const code = err?.code;
  return (typeof code === "string" && Object.hasOwn(ERROR_CLASS, code) ? ERROR_CLASS[code as keyof typeof ERROR_CLASS] : err?.class) === "unavailable";
};

export { PRESENCE_LIMITS, type PresenceOther } from "./presence-read.ts";

export type PresenceSubscribeParams = typeof PresenceSubscribePayload.Type;
export type PresenceUpdateParams = typeof PresenceUpdatePayload.Encoded;
export type PresenceUpdateResult = typeof PresenceUpdateSuccess.Type;
/** A `presence.subscribe` item as the wire carries it (`presence`, `seen`, `speed`, `subjectId`, `session`). */
export type PresenceItemWire = typeof PresenceItem.Encoded;

/** Others' overlays are keyed `p0`…`p6` by rank: the core draws in key order, `"self"` last. */
const KEY_PREFIX = "p";

/** A time at or after 0 as the model writes it (fin-core's `Rational`; at most 64 characters). */
const TIME = /^(0|[1-9]\d*(\/([2-9]\d*|1\d+))?)$/u;

/** A playing playhead within this of where the last one sent puts it now is not sent again. */
const FOLLOW_S = 0.25;

/** What `Presence` needs of the wasm `Session` (which satisfies it). */
export interface PresenceHandle extends SessionHandle {
  setTransient(key: string, opsJson: string): void;
  clearTransient(key: string): void;
}

export interface PresenceTimers {
  set(f: () => void, ms: number): unknown;
  clear(h: unknown): void;
}

export interface PresenceOptions<S extends PresenceHandle> {
  readonly rpc: { presenceSubscribe(params: PresenceSubscribeParams, signal: AbortSignal): AsyncIterable<PresenceItemWire>; presenceUpdate(params: PresenceUpdateParams): Promise<PresenceUpdateResult> };
  readonly projectId: string;
  /** The branch updates name (a name, an id or `name#id`), the session's own. */
  readonly branch: string;
  /**
   * The branch's id, as items carry it. Needed unless `branch` is `main` (its own id) or a
   * `name#id`; `start` refuses one it cannot tell (`INVALID_REQUEST`).
   */
  readonly branchId?: string;
  readonly session: Pick<PreviewSession<S>, "current" | "on" | "changed">;
  /** For tests: a monotonic clock in ms (default `performance.now`) and its timers. */
  readonly now?: () => number;
  readonly timers?: PresenceTimers;
  /** For tests: the resubscribe backoff. */
  readonly sleep?: (ms: number, signal: AbortSignal) => Promise<void>;
}

export interface PlayheadInput {
  readonly timeline: string;
  /** A timeline time (the model's rational), never negative. */
  readonly time: string;
  readonly playing?: boolean;
  /** While playing; default 1. Held to `0 < |rate| <= 16`: 0 or one not finite is a pause. */
  readonly rate?: number;
}

export interface SelectedRef {
  readonly kind: SelectedKind;
  readonly id: string;
}

const REAL_TIMERS: PresenceTimers = { set: (f, ms) => setTimeout(f, ms), clear: (h) => clearTimeout(h as ReturnType<typeof setTimeout>) };

/** Whether `v` holds a reference to a pending entity (`{pending, placeholder}`). */
function namesPending(v: unknown): boolean {
  if (Array.isArray(v)) return v.some(namesPending);
  if (typeof v !== "object" || v === null) return false;
  if (typeof (v as { pending?: unknown }).pending === "string" && "placeholder" in v) return true;
  return Object.values(v).some(namesPending);
}

/** The branch's id as items carry it (`PresenceOptions.branchId`). */
function branchIdOf(o: { readonly branch: string; readonly branchId?: string }): string {
  if (o.branchId !== undefined) return o.branchId;
  if (o.branch === "main") return "main";
  const hash = o.branch.lastIndexOf("#");
  if (hash > 0 && hash < o.branch.length - 1) return o.branch.slice(hash + 1);
  throw finError("INVALID_REQUEST", `presence cannot tell the id of the branch ${JSON.stringify(o.branch)}`, { branch: o.branch }, "pass `branchId`, or the branch as `name#id`");
}

export class Presence<S extends PresenceHandle = PresenceHandle> {
  /** Set when presence stopped for good (a refusal a retry does not cure): nothing is published or shown. */
  error: FinErrorLike | undefined;
  /** The server's refusal of the last state sent (a coded error); the refresh does not send it again until the state changes. */
  refused: FinErrorLike | undefined;
  readonly #o: PresenceOptions<S>;
  readonly #now: () => number;
  readonly #timers: PresenceTimers;
  readonly #abort = new AbortController();
  readonly #listeners = new Set<() => void>();
  readonly #entries = new Map<string, Entry>();
  #closed = false;
  readonly #branchId: string;
  #detach: () => void;
  // The local state.
  #drag: { json: string; ops: readonly unknown[] } | null = null;
  #playhead: { timeline: string; time: string; rate?: number; sentAt: number } | null = null;
  #selection: readonly SelectedRef[] | null = null;
  // Sending.
  #inflight = false;
  #dirty = false;
  #urgent = false;
  #lastSent = Number.NEGATIVE_INFINITY;
  #sendTimer: unknown;
  #refreshTimer: unknown;
  #sweepTimer: unknown;
  /** Whether the last state sent was not empty (so close sends a clear). */
  #shown = false;
  /** Whether the last state sent carried a drag (so dropping it is urgent). */
  #sentDrag = false;
  // Drawing: the handle the overlays are set on, and what is set by rank key.
  #on: S | null = null;
  readonly #set = new Map<string, string>();
  /** The handle the local drag is set on, and its ops there. */
  #selfOn: S | null = null;
  #selfJson: string | null = null;
  #drawn = new Set<string>();

  private constructor(o: PresenceOptions<S>) {
    this.#o = o;
    this.#now = o.now ?? (() => performance.now());
    this.#timers = o.timers ?? REAL_TIMERS;
    this.#branchId = branchIdOf(o);
    this.#detach = o.session.on((e) => {
      if (e.type !== "snapshot" && e.type !== "applied") return;
      const changed = this.#redraw();
      // A new handle: a new committed position (`at`, maybe a new generation) to publish, the
      // first one after a state set before any snapshot; and a local drag it could not hold goes
      // for everyone at once.
      if (e.type === "snapshot") this.#schedule(this.#sentDrag && this.#drag === null);
      if (changed || e.type === "snapshot") this.#notify();
    });
    void this.#loop();
  }

  static start<S extends PresenceHandle>(o: PresenceOptions<S>): Presence<S> {
    return new Presence(o);
  }

  /** Sets the local drag (`"self"`, drawn last) to `ops`, or clears it (`null`, the drop); throws the core's refusal. */
  drag(ops: readonly unknown[] | null): void {
    this.#open();
    const had = this.#drag;
    this.#drag = ops === null ? null : { json: JSON.stringify(ops), ops };
    try {
      this.#redraw(true);
    } catch (e) {
      this.#drag = had;
      this.#redraw();
      throw e;
    }
    this.#schedule(ops === null && this.#sentDrag);
  }

  /** The local playhead: call it on play, pause, seek and rate change (`null`: none). */
  setPlayhead(p: PlayheadInput | null): void {
    this.#open();
    const prev = this.#playhead;
    if (p === null) {
      if (prev === null) return;
      this.#playhead = null;
      return this.#schedule(true);
    }
    if (!isClientId(p.timeline)) throw notAnId("timeline", p.timeline);
    if (p.time.length > 64 || !TIME.test(p.time)) {
      throw finError("INVALID_REQUEST", `the playhead time ${JSON.stringify(p.time)} is not a time at or after 0`, { time: p.time }, 'pass the model\'s rational, such as "3/2"');
    }
    const asked = p.playing === true ? (p.rate ?? 1) : undefined;
    // The contract refuses the whole update over a rate of 0, past ±16 or not finite.
    const rate = asked === undefined || !Number.isFinite(asked) || asked === 0 ? undefined : Math.max(-PRESENCE_LIMITS.rateMax, Math.min(PRESENCE_LIMITS.rateMax, asked));
    if (prev !== null && prev.timeline === p.timeline && prev.rate === rate) {
      const predicted = seconds(prev.time) + ((rate ?? 0) * (this.#now() - prev.sentAt)) / 1000;
      if (rate === undefined ? prev.time === p.time : Math.abs(predicted - seconds(p.time)) < FOLLOW_S) return;
    }
    this.#playhead = { timeline: p.timeline, time: p.time, ...(rate === undefined ? {} : { rate }), sentAt: this.#now() };
    this.#schedule(false);
  }

  /** The local selection (`null` or empty: none). */
  setSelection(items: readonly SelectedRef[] | null): void {
    this.#open();
    for (const i of items ?? []) if (!isClientId(i.id)) throw notAnId("selected id", i.id);
    const next = items === null || items.length === 0 ? null : items.map((i) => ({ kind: i.kind, id: i.id }));
    if (JSON.stringify(next) === JSON.stringify(this.#selection)) return;
    this.#selection = next;
    this.#schedule(next === null);
  }

  /** Whether the local drag is set (it goes by itself when a new handle cannot hold it; `on` hears that). */
  get dragging(): boolean {
    return this.#drag !== null;
  }

  /** Everyone else on the project, in the order they were first heard. */
  others(): PresenceOther[] {
    const handle = this.#handle();
    return [...this.#entries.values()].map((e) => otherOf(e, handle, this.#branchId, this.#drawn.has(e.connection)));
  }

  /** Called whenever `others()` or what is drawn changed. */
  on(listener: () => void): () => void {
    this.#listeners.add(listener);
    return () => void this.#listeners.delete(listener);
  }

  /** Removes every overlay, publishes the empty state once (if anything was shown) and stops. */
  async close(): Promise<void> {
    if (this.#closed) return;
    this.#closed = true;
    this.#detach();
    this.#abort.abort();
    for (const t of [this.#sendTimer, this.#refreshTimer, this.#sweepTimer]) if (t !== undefined) this.#timers.clear(t);
    this.#entries.clear();
    this.#drag = null;
    this.#redraw();
    if (!this.#shown) return;
    this.#shown = false;
    try {
      await this.#o.rpc.presenceUpdate({ projectId: this.#o.projectId, branch: this.#o.branch, state: {} });
    } catch {
      // gone with the connection: the server drops the state with it
    }
  }

  #open(): void {
    if (this.#closed) throw finError("PREVIEW_SESSION_CLOSED", "presence is closed", {}, "start a new Presence");
  }

  #handle(): S | undefined {
    try {
      return this.#o.session.current();
    } catch {
      return undefined;
    }
  }

  #notify(): void {
    for (const l of [...this.#listeners]) {
      try {
        l();
      } catch (e) {
        queueMicrotask(() => {
          throw e;
        });
      }
    }
  }

  // ---- publishing ----

  /** The state to send now: `{}` when there is nothing to show. */
  #state(): PresenceUpdateParams["state"] {
    const h = this.#handle();
    const out: { -readonly [K in keyof PresenceUpdateParams["state"]]: PresenceUpdateParams["state"][K] } = {};
    if (this.#playhead !== null) {
      const { timeline, time, rate } = this.#playhead;
      out.timeline = timeline;
      out.playhead = rate === undefined ? { time } : { time, rate };
    }
    if (this.#selection !== null) {
      out.selection = this.#selection.slice(0, PRESENCE_LIMITS.selectionMax);
      if (this.#selection.length > PRESENCE_LIMITS.selectionMax) out.selectionTotal = this.#selection.length;
    }
    const at = h?.generation === undefined ? undefined : { generation: JSON.parse(h.generation) as { incarnation: string; n: number }, rev: h.rev };
    const d = this.#drag;
    if (d !== null && at !== undefined && d.ops.length <= PRESENCE_LIMITS.dragOpsMax && !namesPending(d.ops)) out.drag = { branch: this.#o.branch, ops: d.ops as never };
    if (Object.keys(out).length === 0 || at === undefined) return {};
    return { at, ...out };
  }

  /** Marks the state changed: sent now when `urgent` (a clear), else within the throttle. */
  #schedule(urgent: boolean): void {
    if (this.#closed || this.error !== undefined) return;
    this.#dirty = true;
    this.#urgent ||= urgent;
    if (this.#inflight) return;
    const wait = this.#urgent ? 0 : this.#lastSent + 1000 / PRESENCE_LIMITS.publishPerS - this.#now();
    if (wait <= 0) return this.#send();
    this.#sendTimer ??= this.#timers.set(() => {
      this.#sendTimer = undefined;
      if (this.#dirty && !this.#inflight) this.#send();
    }, wait);
  }

  #send(): void {
    if (this.#sendTimer !== undefined) this.#timers.clear(this.#sendTimer);
    this.#sendTimer = undefined;
    this.#dirty = false;
    this.#urgent = false;
    const state = this.#state();
    const empty = Object.keys(state).length === 0;
    // Nothing shown and nothing to show (no snapshot yet, say): nothing to say. A snapshot sends it.
    if (empty && !this.#shown) return;
    this.#inflight = true;
    this.#lastSent = this.#now();
    this.#shown = !empty;
    this.#sentDrag = state.drag !== undefined;
    if (this.#refreshTimer !== undefined) this.#timers.clear(this.#refreshTimer);
    this.#refreshTimer = empty ? undefined : this.#timers.set(() => ((this.#refreshTimer = undefined), this.#schedule(false)), PRESENCE_LIMITS.refreshMs);
    let answer: Promise<PresenceUpdateResult>;
    try {
      answer = Promise.resolve(this.#o.rpc.presenceUpdate({ projectId: this.#o.projectId, branch: this.#o.branch, state }));
    } catch (e) {
      answer = Promise.reject(e);
    }
    answer
      .then(
        (r) => {
          this.refused = undefined;
          // Over the server's rate: the latest is sent again after the throttle (never queued there).
          if (!r.accepted && r.reason === "rate") this.#dirty = true;
        },
        (e: unknown) => {
          // A lost update, or a busy or stopping server (class `unavailable`: a presence update is
          // latest-wins, so unlike a tx it is safe to send again): the refresh, or the republish
          // after a resubscribe, sends it again. A refusal would be refused again: that state is
          // not sent on the refresh until it changes (a snapshot still republishes it).
          if (transport(e) || unavailable(e)) return;
          this.refused = e as FinErrorLike;
          if (this.#refreshTimer !== undefined) this.#timers.clear(this.#refreshTimer);
          this.#refreshTimer = undefined;
        },
      )
      .finally(() => {
        this.#inflight = false;
        if (this.#dirty) this.#schedule(false);
      });
  }

  // ---- receiving ----

  async #loop(): Promise<void> {
    const sleep = this.#o.sleep ?? sleepFor;
    const { signal } = this.#abort;
    let short = 0;
    let first = true;
    while (!this.#closed) {
      if (short > 1) await sleep(Math.min(BACKOFF_FIRST_MS * 2 ** (short - 2), BACKOFF_MAX_MS), signal);
      if (this.#closed) return;
      // The server dropped the state with the old connection, if it went: send it again.
      if (!first && (this.#drag !== null || this.#playhead !== null || this.#selection !== null)) this.#schedule(true);
      first = false;
      const opened = this.#now();
      try {
        for await (const item of this.#o.rpc.presenceSubscribe({ projectId: this.#o.projectId }, signal)) {
          if (this.#closed) return;
          this.#item(item);
        }
      } catch (e) {
        if (this.#closed) return;
        if (!transport(e)) {
          this.error = e as FinErrorLike;
          for (const t of [this.#sendTimer, this.#refreshTimer]) if (t !== undefined) this.#timers.clear(t);
          this.#sendTimer = this.#refreshTimer = undefined;
          this.#dropAll();
          this.#notify();
          return;
        }
      }
      if (this.#closed) return;
      short = this.#now() - opened < HEALTHY_STREAM_MS ? short + 1 : 0;
      this.#dropAll();
    }
  }

  #item(raw: PresenceItemWire): void {
    const now = this.#now();
    const read = readItem(raw, now, this.#entries);
    if (read === undefined) return; // a type this client does not know (D39)
    if (read.left) this.#entries.delete(read.connection);
    else this.#entries.set(read.entry.connection, read.entry);
    this.#sweep();
    this.#redraw();
    this.#notify();
  }

  /** Removes senders not heard of for the TTL; arms itself for the next expiry. */
  #sweep(): void {
    if (this.#sweepTimer !== undefined) this.#timers.clear(this.#sweepTimer);
    this.#sweepTimer = undefined;
    const now = this.#now();
    let gone = false;
    for (const [c, e] of this.#entries) if (now - e.heardAt >= PRESENCE_LIMITS.ttlMs) gone = this.#entries.delete(c) || gone;
    if (gone) {
      this.#redraw();
      this.#notify();
    }
    const next = Math.min(...[...this.#entries.values()].map((e) => e.heardAt + PRESENCE_LIMITS.ttlMs));
    if (Number.isFinite(next) && !this.#closed) this.#sweepTimer = this.#timers.set(() => this.#sweep(), Math.max(0, next - now));
  }

  #dropAll(): void {
    if (this.#entries.size === 0) return;
    this.#entries.clear();
    this.#redraw();
    this.#notify();
  }

  // ---- drawing ----

  /**
   * Sets the overlays the handle should draw now: others' drags under the frame rule, by rank,
   * then the local one. `strictSelf`: the local drag's refusal is thrown (the caller's own).
   */
  #redraw(strictSelf = false): boolean {
    const h = this.#handle();
    if (h === undefined) return false;
    if (this.#on !== h) {
      // A new handle holds none of them.
      this.#on = h;
      this.#set.clear();
      this.#selfOn = null;
    }
    let changed = false;
    const gen = h.generation === undefined ? undefined : (JSON.parse(h.generation) as { incarnation: string; n: number });
    const live = [...this.#entries.values()]
      .filter((e) => e.drag !== undefined && e.branch === this.#branchId && e.at !== undefined && sameGeneration(e.at.generation, gen) && h.rev >= e.at.rev)
      .sort((a, b) => a.dragSince! - b.dragSince! || (a.connection < b.connection ? -1 : a.connection > b.connection ? 1 : 0));
    // One of the core's slots is always the local drag's, set or not (Fable ruling, 2026-11-27).
    const shown = live.slice(Math.max(0, live.length - (PRESENCE_LIMITS.overlaysMax - 1)));
    const want = new Map<string, Entry>(shown.map((e, i) => [`${KEY_PREFIX}${i}`, e] as const));
    for (const key of [...this.#set.keys()]) {
      if (want.has(key)) continue;
      h.clearTransient(key);
      this.#set.delete(key);
      changed = true;
    }
    this.#drawn = new Set();
    for (const [key, e] of want) {
      const json = e.drag!.json;
      if (this.#set.get(key) !== json) {
        changed = true;
        try {
          h.setTransient(key, json);
          this.#set.set(key, json);
        } catch {
          // Refused (malformed, over a bound): nothing of it is drawn, and the key's old ops go too.
          h.clearTransient(key);
          this.#set.delete(key);
          continue;
        }
      }
      this.#drawn.add(e.connection);
    }
    changed = this.#drawSelf(h, strictSelf) || changed;
    if (changed) this.#o.session.changed();
    return changed;
  }

  /** The local drag on `h`; whether it changed. */
  #drawSelf(h: S, strict: boolean): boolean {
    const d = this.#drag;
    if (d === null) {
      if (this.#selfOn === null) return false;
      h.clearTransient("self");
      this.#selfOn = null;
      return true;
    }
    if (this.#selfOn === h && this.#selfJson === d.json) return false;
    try {
      h.setTransient("self", d.json);
      this.#selfOn = h;
      this.#selfJson = d.json;
      return true;
    } catch (e) {
      if (strict) throw e;
      // It named what this handle does not hold: it goes, as PendingQueue's do (the caller hears
      // it on `on`, and the snapshot that brought the handle clears it for everyone).
      this.#drag = null;
      this.#selfOn = null;
      return true;
    }
  }
}
