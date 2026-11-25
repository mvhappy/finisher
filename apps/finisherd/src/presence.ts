// The presence hub (arch D50, #321; control-plane §9): one latest state per connection and
// project, in memory only. Nothing here is written anywhere: not the op log, the agent store, the
// audit log or the journal (arch D34). It is per `finisherd` (per cell, arch D38): presence does
// not cross servers that share a project folder.
//
// - **Key.** A sender is the server's connection (`<transport>:<clientId>`) with the project; the
//   `connection` items carry is a random id the hub mints per key, so one person's two windows are
//   two senders and the transport's numbering never leaks.
// - **Rate.** `update` is a token bucket per server connection, across projects
//   (`PRESENCE_UPDATES_PER_S` a second); one more is
//   `{accepted: false, reason: "rate"}`, never queued. At most `PRESENCE_SENDERS_MAX` senders per
//   project (`reason: "full"`).
// - **Delivery.** A subscriber holds, per sender, only the latest of *state or left* (`pending`);
//   it is woken and takes what is sendable: a sender's next item at most `PRESENCE_SENDS_PER_S`
//   times a second, later ones replacing it. A slow subscriber skips states and is never ended; a
//   removal (clear, expiry, close) is never coalesced away. `age` (how long the hub has held the
//   state) is computed when an item is taken, the initial states' included.
// - **Lifetime.** A state expires `PRESENCE_TTL_MS` after its last update and is removed when its
//   connection closes (`closeConnection`, from `Connections.close`, which a revoked credential's
//   ending reaches too).
// - **Server-authored states** (an agent session's, plan Task 8): `author` holds one per session
//   under a key no connection has (`agent\u0001<sessionId>`; a connection's is
//   `<transport>:<clientId>`), without the connections' update bucket, with the same TTL (its
//   author refreshes it); `retract` ends it (`left`). An empty state is held, not cleared.
// - **Visibility.** A subscriber is never sent its own connection's states. It sees the states
//   of the branches it may read (`sees`); a sender that moves to a branch it may not read is
//   `left` to it.
import { randomUUID } from "node:crypto";
import type { PresenceItem, PresenceSender, PresenceState, PresenceUpdateSuccess } from "@finisher/contracts";
import { PRESENCE_SENDERS_MAX, PRESENCE_SENDS_PER_S, PRESENCE_TTL_MS, PRESENCE_UPDATES_PER_S } from "@finisher/contracts";

/** The hub's clock and timers (tests drive a fake one). */
export interface PresenceTimers {
  now(): number;
  set(f: () => void, ms: number): unknown;
  clear(h: unknown): void;
}

const REAL: PresenceTimers = {
  now: Date.now,
  set: (f, ms) => setTimeout(f, ms).unref(),
  clear: (h) => clearTimeout(h as NodeJS.Timeout),
};

/** One sender's latest state, as accepted. */
interface Held {
  /** The server connection that published it (`<transport>:<clientId>`): never sent to itself. */
  readonly owner: string;
  readonly sender: PresenceSender;
  readonly connection: string;
  readonly branch: string;
  readonly state: PresenceState;
  readonly acceptedAt: number;
}

interface Entry {
  held: Held;
  expiry: unknown;
}

/** What a subscriber is owed of one sender. */
type Owed = { readonly type: "state"; readonly held: Held } | { readonly type: "left"; readonly sender: PresenceSender; readonly connection: string };

/** A subscriber's handle. */
export interface PresenceSubscription {
  /** The items sendable now; a later wake follows for the ones held back by the send rate. */
  take(): PresenceItem[];
  close(): void;
  readonly closed: boolean;
}

class Subscriber implements PresenceSubscription {
  readonly pending = new Map<string, Owed>();
  /** Senders this subscriber was sent a state of and no `left` since. */
  readonly known = new Set<string>();
  readonly lastSent = new Map<string, number>();
  timer: unknown;
  closed = false;
  readonly projectId: string;
  readonly sees: (branch: string, sender: PresenceSender) => boolean;
  readonly wake: () => void;
  /** The subscriber's own server connection: its own states are not echoed to it. */
  readonly self: string | undefined;
  readonly #hub: PresenceHub;
  readonly #timers: PresenceTimers;

  constructor(hub: PresenceHub, timers: PresenceTimers, projectId: string, sees: (branch: string, sender: PresenceSender) => boolean, wake: () => void, self?: string) {
    this.self = self;
    this.#hub = hub;
    this.#timers = timers;
    this.projectId = projectId;
    this.sees = sees;
    this.wake = wake;
  }

  /** `held` changed (`undefined`: removed); what this subscriber is owed of it. */
  offer(connection: string, sender: PresenceSender, held: Held | undefined): void {
    if (held !== undefined && held.owner === this.self) return;
    if (held !== undefined && this.sees(held.branch, held.sender)) this.pending.set(connection, { type: "state", held });
    else if (this.known.has(connection)) this.pending.set(connection, { type: "left", sender, connection });
    else {
      // Never sent: whatever was owed is dropped, nothing announced.
      this.pending.delete(connection);
      return;
    }
    this.wake();
  }

  take(): PresenceItem[] {
    if (this.closed) return [];
    const now = this.#timers.now();
    const gap = 1000 / PRESENCE_SENDS_PER_S;
    const out: PresenceItem[] = [];
    let wait: number | undefined;
    for (const [connection, owed] of [...this.pending]) {
      const last = this.lastSent.get(connection);
      if (last !== undefined && now - last < gap) {
        wait = Math.min(wait ?? gap, gap - (now - last));
        continue;
      }
      this.pending.delete(connection);
      if (owed.type === "left") {
        this.known.delete(connection);
        this.lastSent.delete(connection);
        out.push({ type: "left", sender: owed.sender, connection });
        continue;
      }
      const h = owed.held;
      this.known.add(connection);
      this.lastSent.set(connection, now);
      out.push({ type: "state", sender: h.sender, connection, branch: h.branch, age: Math.max(0, now - h.acceptedAt), state: h.state });
    }
    if (wait !== undefined && this.timer === undefined) {
      this.timer = this.#timers.set(() => {
        this.timer = undefined;
        if (!this.closed) this.wake();
      }, wait);
    }
    return out;
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    if (this.timer !== undefined) this.#timers.clear(this.timer);
    this.#hub.forget(this);
  }
}

const keyOf = (connKey: string, projectId: string) => `${connKey}\u0000${projectId}`;
/** A session's authored key: `\u0001` is in no connection's (`<transport>:<clientId>`). */
const authoredKey = (sessionId: string) => `agent\u0001${sessionId}`;

/** Whether a state says nothing: it clears its sender. */
const isEmpty = (s: PresenceState) => Object.values(s).every((v) => v === undefined);

export class PresenceHub {
  readonly #timers: PresenceTimers;
  /** Per project: the entries by key. */
  readonly #entries = new Map<string, Map<string, Entry>>();
  readonly #subscribers = new Map<string, Set<Subscriber>>();
  /** Per key: its minted connection id, until the connection closes. */
  readonly #keys = new Map<string, { readonly connection: string }>();
  /** Per server connection: its update bucket (one for all the projects it publishes on). */
  readonly #buckets = new Map<string, { tokens: number; at: number }>();
  /** Per server connection: its keys (one per project it published on). */
  readonly #byConn = new Map<string, Set<string>>();

  constructor(timers: PresenceTimers = REAL) {
    this.#timers = timers;
  }

  /** Takes `state` as the latest of `key` (`<transport>:<clientId>`) on `projectId`; `branch` is a branch id. */
  update(input: { readonly key: string; readonly projectId: string; readonly sender: PresenceSender; readonly branch: string; readonly state: PresenceState }): PresenceUpdateSuccess {
    const { projectId, state } = input;
    const key = keyOf(input.key, projectId);
    const now = this.#timers.now();
    const b = this.#buckets.get(input.key) ?? { tokens: PRESENCE_UPDATES_PER_S, at: now };
    b.tokens = Math.min(PRESENCE_UPDATES_PER_S, b.tokens + ((now - b.at) * PRESENCE_UPDATES_PER_S) / 1000);
    b.at = now;
    this.#buckets.set(input.key, b);
    if (b.tokens < 1) return { accepted: false, reason: "rate" };
    const old = this.#entries.get(projectId)?.get(key);
    if (isEmpty(state)) {
      b.tokens -= 1;
      this.#remember(input.key, key, this.#keys.get(key) ?? { connection: randomUUID() });
      if (old !== undefined) this.#remove(projectId, key, old);
      return { accepted: true };
    }
    const held = this.#hold(input.key, input, now);
    if (held.accepted) b.tokens -= 1;
    return held;
  }

  /**
   * A server-authored state: session `sessionId`'s (an agent's, plan Task 8), the latest on
   * `projectId`, held under its own key (never a connection's) and never rate limited; an empty
   * state is held too. Its author refreshes it before `PRESENCE_TTL_MS`.
   */
  author(input: { readonly sessionId: string; readonly projectId: string; readonly sender: PresenceSender; readonly branch: string; readonly state: PresenceState }): PresenceUpdateSuccess {
    return this.#hold(authoredKey(input.sessionId), input, this.#timers.now());
  }

  /** Session `sessionId`'s authored states are gone: `left`, its keys forgotten. */
  retract(sessionId: string): void {
    this.closeConnection(authoredKey(sessionId));
  }

  /** Holds `state` as the latest of `owner` (a connection key or an authored one) on its project. */
  #hold(owner: string, input: { readonly projectId: string; readonly sender: PresenceSender; readonly branch: string; readonly state: PresenceState }, now: number): PresenceUpdateSuccess {
    const { projectId, sender, branch, state } = input;
    const key = keyOf(owner, projectId);
    const k = this.#keys.get(key) ?? { connection: randomUUID() };
    const entries = this.#entries.get(projectId) ?? new Map<string, Entry>();
    const old = entries.get(key);
    if (old === undefined && entries.size >= PRESENCE_SENDERS_MAX) return { accepted: false, reason: "full" };
    this.#remember(owner, key, k);
    if (old !== undefined) this.#timers.clear(old.expiry);
    const held: Held = { owner, sender, connection: k.connection, branch, state, acceptedAt: now };
    const entry: Entry = { held, expiry: undefined };
    entry.expiry = this.#timers.set(() => {
      if (this.#entries.get(projectId)?.get(key) === entry) this.#remove(projectId, key, entry);
    }, PRESENCE_TTL_MS);
    entries.set(key, entry);
    this.#entries.set(projectId, entries);
    for (const s of this.#subscribers.get(projectId) ?? []) s.offer(k.connection, sender, held);
    return { accepted: true };
  }

  /** The server connection `connKey` closed: every state it published is `left`, its keys forgotten. */
  closeConnection(connKey: string): void {
    for (const key of this.#byConn.get(connKey) ?? []) {
      const projectId = key.slice(key.indexOf("\u0000") + 1);
      const e = this.#entries.get(projectId)?.get(key);
      if (e !== undefined) this.#remove(projectId, key, e);
      this.#keys.delete(key);
    }
    this.#byConn.delete(connKey);
    this.#buckets.delete(connKey);
  }

  /**
   * Registers a subscriber and queues the current states it may see, in one synchronous step (no
   * change falls between). `wake` is called when something may be taken. `self`: the subscriber's
   * own server connection (`<transport>:<clientId>`), whose states it is never sent.
   */
  subscribe(projectId: string, sees: (branch: string, sender: PresenceSender) => boolean, wake: () => void, self?: string): PresenceSubscription {
    const sub = new Subscriber(this, this.#timers, projectId, sees, wake, self);
    const set = this.#subscribers.get(projectId) ?? new Set<Subscriber>();
    set.add(sub);
    this.#subscribers.set(projectId, set);
    for (const e of this.#entries.get(projectId)?.values() ?? []) {
      if (e.held.owner !== self && sees(e.held.branch, e.held.sender)) sub.pending.set(e.held.connection, { type: "state", held: e.held });
    }
    return sub;
  }

  /** Live subscribers of a project (tests, status). */
  subscribers(projectId: string): number {
    return this.#subscribers.get(projectId)?.size ?? 0;
  }

  /** Called by a subscription's `close`. */
  forget(sub: Subscriber): void {
    const set = this.#subscribers.get(sub.projectId);
    set?.delete(sub);
    if (set?.size === 0) this.#subscribers.delete(sub.projectId);
  }

  #remember(connKey: string, key: string, k: { readonly connection: string }): void {
    this.#keys.set(key, k);
    const keys = this.#byConn.get(connKey) ?? new Set<string>();
    keys.add(key);
    this.#byConn.set(connKey, keys);
  }

  #remove(projectId: string, key: string, e: Entry): void {
    this.#timers.clear(e.expiry);
    const entries = this.#entries.get(projectId);
    entries?.delete(key);
    if (entries?.size === 0) this.#entries.delete(projectId);
    for (const s of this.#subscribers.get(projectId) ?? []) s.offer(e.held.connection, e.held.sender, undefined);
  }
}
