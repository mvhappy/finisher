// Which agent is working where (arch D50, #321; plan Task 8; control-plane §9): the server
// authors an agent session's presence, the session never publishes it (`presence.update` answers
// an agent `serverAuthored`). Nothing here is stored.
//
// - **While a run is live** (`running`, `waitingApproval`; the runtime's own transitions,
//   `RuntimeEngine.observeRuns`) the session holds one state on the hub (`PresenceHub.author`),
//   sender `{kind: "agent", id, sessionId}`, refreshed every `PRESENCE_REFRESH_MS`; when the run
//   ends (or is interrupted, or the session ends) it is retracted: `left`.
// - **Branch:** its latest commit's branch in the run, else its default branch.
// - **Focus:** `{}` until the run commits ("working, nowhere yet"); then the items its latest
//   committed record changed (an effect counts as its item; at most `PRESENCE_FOCUS_MAX`), and
//   `timeline` when every one of them resolves, through its track, to one timeline (the branch
//   head's tracks, read at most twice a second per session; several timelines or a track not
//   found: none). A record that changed no item (assets, bins) has `{}` again.
// - **Attribution** is the chain's: the committing principal is the session
//   (`withAgentPresence`, the after stage), never parsed from `tx.author`; a person's commit on
//   the session's branch sets nothing.
// - **No playhead, no selection:** an agent has neither (Q18 amendment).
import type { PresenceState, Session } from "@finisher/contracts";
import { isAgentSession, PRESENCE_FOCUS_MAX, PRESENCE_REFRESH_MS } from "@finisher/contracts";
import { Effect } from "effect";
import type { ChainHooks } from "../chain/hooks.ts";
import { committedOf } from "../history.ts";
import type { PresenceHub, PresenceTimers } from "../presence.ts";
import { SESSION_TX_RPCS } from "./reach.ts";

/** Timeline resolutions per session at most this often. */
const RESOLVE_GAP_MS = 500;

const REAL: PresenceTimers = {
  now: Date.now,
  set: (f, ms) => setTimeout(f, ms).unref(),
  clear: (h) => clearTimeout(h as NodeJS.Timeout),
};

export interface AgentPresenceDeps {
  readonly hub: PresenceHub;
  readonly timers?: PresenceTimers;
  readonly sessions: { get(id: string): Session | undefined; defaultBranch(id: string): string };
  /** A branch reference (name or id) to its id. */
  readonly resolveBranch: (projectId: string, ref: string) => Promise<string>;
  /** The branch head's tracks: track id to timeline id. */
  readonly tracksOf: (projectId: string, branch: string) => Promise<ReadonlyMap<string, string>>;
  readonly log?: (message: string) => void;
}

/** A session's live run, as presence holds it. */
interface Live {
  readonly runId: string;
  readonly projectId: string;
  branch: string | undefined;
  focus: NonNullable<PresenceState["focus"]>;
  /** Bumped by each commit: an answer started before it is dropped. */
  version: number;
  refresh: unknown;
  /** The latest commit's items' tracks (`undefined`: an item without one), to resolve. */
  want: { readonly branch: string; readonly tracks: ReadonlyArray<string | undefined> } | undefined;
  resolvedAt: number | undefined;
  resolveTimer: unknown;
}

type Record = { readonly rev: number; readonly tx: { readonly branch: string }; readonly diff: { readonly changes: ReadonlyArray<{ readonly kind: string; readonly id: string; readonly track?: string | undefined }> } };

const isLive = (s: Session) => s.status === "running" || s.status === "waitingApproval";

/** The items a record changed, in order (an effect `<item>/<fx>` as its item), each with its track if one names it. */
function itemsOf(r: Record): Map<string, string | undefined> {
  const items = new Map<string, string | undefined>();
  for (const c of r.diff.changes) {
    if (c.kind !== "item" && c.kind !== "effect") continue;
    const id = c.kind === "item" ? c.id : c.id.slice(0, Math.max(0, c.id.indexOf("/")));
    if (id === "") continue;
    items.set(id, items.get(id) ?? c.track);
  }
  return items;
}

export class AgentPresence {
  readonly #d: AgentPresenceDeps;
  readonly #timers: PresenceTimers;
  readonly #lives = new Map<string, Live>();
  readonly #pending = new Set<Promise<void>>();

  constructor(deps: AgentPresenceDeps) {
    this.#d = deps;
    this.#timers = deps.timers ?? REAL;
  }

  /** A session's transition (`observeRuns`): `runId` its active run after it, null for none. */
  runChanged(s: Session, runId: string | null): void {
    const live = this.#lives.get(s.id);
    if (runId === null || !isLive(s)) {
      if (live !== undefined) this.#end(s.id, live);
      return;
    }
    if (live?.runId === runId) return;
    if (live !== undefined) this.#end(s.id, live);
    const l: Live = { runId, projectId: s.projectId, branch: undefined, focus: {}, version: 0, refresh: undefined, want: undefined, resolvedAt: undefined, resolveTimer: undefined };
    this.#lives.set(s.id, l);
    const tick = () => {
      l.refresh = this.#timers.set(tick, PRESENCE_REFRESH_MS);
      this.#publish(s.id, l);
    };
    l.refresh = this.#timers.set(tick, PRESENCE_REFRESH_MS);
    this.#track(
      // Off the caller's path: a failure is logged, never the runtime's (`publishStatus`).
      Promise.resolve()
        .then(() => this.#d.resolveBranch(s.projectId, this.#d.sessions.defaultBranch(s.id)))
        .then((branch) => {
          // A commit may have named the branch meanwhile.
          if (this.#lives.get(s.id) !== l || l.version !== 0) return;
          l.branch = branch;
          this.#publish(s.id, l);
        }),
    );
  }

  /** Session `sessionId` wrote `result` (the chain's after stage); nothing outside a live run. */
  committed(sessionId: string, result: unknown): void {
    const l = this.#lives.get(sessionId);
    if (l === undefined || (result as { dryRun?: unknown } | null)?.dryRun === true) return;
    const records = committedOf(result) as ReadonlyArray<Record>;
    if (records.length === 0) return;
    const latest = records.reduce((a, b) => (b.rev > a.rev ? b : a));
    const v = ++l.version;
    const items = itemsOf(latest);
    this.#track(
      this.#d.resolveBranch(l.projectId, latest.tx.branch).then((branch) => {
        if (this.#lives.get(sessionId) !== l || l.version !== v) return;
        l.branch = branch;
        l.focus = items.size === 0 ? {} : { items: [...items.keys()].slice(0, PRESENCE_FOCUS_MAX) };
        l.want = items.size === 0 ? undefined : { branch, tracks: [...items.values()] };
        this.#publish(sessionId, l);
        this.#resolveSoon(sessionId, l);
      }),
    );
  }

  /** Every answer started so far has been applied (tests). */
  async settled(): Promise<void> {
    while (this.#pending.size > 0) await Promise.all([...this.#pending]);
  }

  #track(p: Promise<void>): void {
    const done = p.catch((e: unknown) => this.#d.log?.(`agent presence: ${e instanceof Error ? e.message : String(e)}`));
    this.#pending.add(done);
    void done.finally(() => this.#pending.delete(done));
  }

  #resolveSoon(sessionId: string, l: Live): void {
    if (l.resolveTimer !== undefined) return;
    const wait = l.resolvedAt === undefined ? 0 : Math.max(0, l.resolvedAt + RESOLVE_GAP_MS - this.#timers.now());
    if (wait === 0) return this.#resolve(sessionId, l);
    l.resolveTimer = this.#timers.set(() => {
      l.resolveTimer = undefined;
      if (this.#lives.get(sessionId) === l) this.#resolve(sessionId, l);
    }, wait);
  }

  #resolve(sessionId: string, l: Live): void {
    const want = l.want;
    if (want === undefined) return;
    l.want = undefined;
    l.resolvedAt = this.#timers.now();
    const v = l.version;
    this.#track(
      this.#d.tracksOf(l.projectId, want.branch).then((tracks) => {
        if (this.#lives.get(sessionId) !== l || l.version !== v) return;
        const timelines = new Set(want.tracks.map((t) => (t === undefined ? undefined : tracks.get(t))));
        const [timeline] = timelines;
        if (timelines.size !== 1 || timeline === undefined) return;
        l.focus = { ...l.focus, timeline };
        this.#publish(sessionId, l);
      }),
    );
  }

  #publish(sessionId: string, l: Live): void {
    if (l.branch === undefined) return;
    const state: PresenceState = { focus: l.focus };
    const r = this.#d.hub.author({ sessionId, projectId: l.projectId, sender: { kind: "agent", id: sessionId, sessionId }, branch: l.branch, state });
    if (!r.accepted) this.#d.log?.(`agent presence: session ${sessionId}'s state was not taken (${r.reason ?? "refused"})`);
  }

  #end(sessionId: string, l: Live): void {
    this.#timers.clear(l.refresh);
    if (l.resolveTimer !== undefined) this.#timers.clear(l.resolveTimer);
    this.#lives.delete(sessionId);
    this.#d.hub.retract(sessionId);
  }
}

/**
 * The RPCs whose answer is the session's own write: its records (`SESSION_TX_RPCS`) and the other
 * branch writes a session makes. A read that answers records too (`tx.get`, `fin log <txId>`) is
 * never one.
 */
const PRESENCE_WRITE_RPCS: ReadonlySet<string> = new Set([...SESSION_TX_RPCS, "history.drop", "history.checkpoint", "branch.create", "branch.set"]);

/** The chain's after stage for presence, after `hooks`' own: an agent session's write sets its focus. */
export function withAgentPresence(hooks: ChainHooks, presence: AgentPresence): ChainHooks {
  const first = hooks.after;
  const after: ChainHooks["after"] = (tag, principal, payload, result, headers, projects) =>
    Effect.andThen(first === undefined ? Effect.void : first(tag, principal, payload, result, headers, projects), () =>
      Effect.sync(() => {
        if (!PRESENCE_WRITE_RPCS.has(tag) || !isAgentSession(principal) || (payload as { dryRun?: unknown } | null)?.dryRun === true) return;
        presence.committed(principal.id, result);
      }),
    );
  return { ...hooks, after };
}

const perHub = new WeakMap<PresenceHub, AgentPresence>();

/**
 * The server's one agent presence (one hub, several transports' handler contexts): made on first
 * call and bound to the runtime's transitions there.
 */
export function agentPresenceOf(hub: PresenceHub, runtime: { observeRuns(f: (s: Session, runId: string | null) => void): void }, deps: () => Omit<AgentPresenceDeps, "hub">): AgentPresence {
  let p = perHub.get(hub);
  if (p === undefined) {
    const made = new AgentPresence({ hub, ...deps() });
    runtime.observeRuns((s, runId) => made.runChanged(s, runId));
    perHub.set(hub, made);
    p = made;
  }
  return p;
}

/** Track id to timeline id, from a project snapshot's `timelines[].tracks[]`. */
export function tracksOfProject(project: unknown): Map<string, string> {
  const out = new Map<string, string>();
  const timelines = (project as { timelines?: ReadonlyArray<{ id: string; tracks?: ReadonlyArray<{ id: string }> }> } | null)?.timelines ?? [];
  for (const tl of timelines) for (const t of tl.tracks ?? []) out.set(t.id, tl.id);
  return out;
}
