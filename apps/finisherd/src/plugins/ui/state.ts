// State documents (plan 8K Task 8, Decision 6; first-class spec §5.4): the last state a surface's
// render answered, kept per surface and viewer for its latest context only. A key names the
// plugin version, the surface and the digest of its declaration (`state` schema and `dependsOn`:
// a developer plugin edited in place under one version misses), the **authority** the render ran
// under (`<class>.<rightsHash>.<generation>`, `host/authority.ts`), the project, the branch and
// the digest of the render's context, so a state made under one authority (an agent's) is never
// another's (a person's), and a declared dependency that changed misses. A viewer keeps one
// state: another context's replaces it (A, B, then A renders A again). Kept in memory only (never
// persisted: a restart renders again), at most `UI_STATES_KEPT` viewers, least recently used
// first out; errors are never kept. A plugin's own `ui.state.set` (8K Task 9) puts a state for a
// viewer whatever its context: it answers the context the viewer asked last, or, when it has
// asked none, its next ask. Each kept state carries the revision and history generation it was
// made at (`StateAt`, plan 8K Task 10): a render's is the head read before it was asked (every
// read of its job is at or after it), a put's the setting job's snapshot; unknown, none. The
// action references a state's buttons mint are minted there, never at a later head.
import { createHash } from "node:crypto";

/** How many state documents the server keeps (each ≤ 64 KiB). */
export const UI_STATES_KEPT = 1024;

/** `v` as JSON with every object's keys sorted, at any depth (the context's canonical form). */
function canonical(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(canonical).join(",")}]`;
  if (v !== null && typeof v === "object") {
    const o = v as Record<string, unknown>;
    return `{${Object.keys(o)
      .sort()
      .filter((k) => o[k] !== undefined)
      .map((k) => `${JSON.stringify(k)}:${canonical(o[k])}`)
      .join(",")}}`;
  }
  return JSON.stringify(v) ?? "null";
}

/** A render context's digest: the same paths and values in any order are the same digest. */
export function contextDigest(context: Readonly<Record<string, unknown>>): string {
  return createHash("sha256").update(canonical(context)).digest("hex").slice(0, 32);
}

/** A surface declaration's digest: its `state` schema and `dependsOn`. */
export const surfaceDigest = (s: { readonly state?: unknown; readonly dependsOn?: ReadonlyArray<string> | null }): string => contextDigest({ state: s.state ?? null, dependsOn: s.dependsOn ?? [] });

/** What a state is kept under. */
export interface UiStateKeyParts {
  /** `@publisher/name`. */
  readonly plugin: string;
  readonly version: string;
  readonly surface: string;
  /** `surfaceDigest` of the surface's declaration now. */
  readonly schema: string;
  /** The authority key the render runs under. */
  readonly authority: string;
  readonly project: string;
  /** A branch id. */
  readonly branch: string;
}

/** The viewer a render is paced for (Decision 6): one surface of one plugin version, under one authority, on one branch. */
export const viewerKey = (p: UiStateKeyParts): string => JSON.stringify([p.plugin, p.version, p.surface, p.schema, p.authority, p.project, p.branch]);

/** The key of the state the viewer's render of `context` answers. */
export const stateKey = (p: UiStateKeyParts, context: Readonly<Record<string, unknown>>): string => `${viewerKey(p)}#${contextDigest(context)}`;

/** The viewer part of a state key (`stateKey`'s, before the context's digest). */
const viewerOf = (key: string): string => key.slice(0, Math.max(0, key.lastIndexOf("#")));

/** A put state's key before its viewer asks a context: the next ask's. */
const anyContext = (viewer: string): string => `${viewer}#*`;

/** Where a state was made: the branch's revision and history generation (`null`: none). */
export interface StateAt {
  readonly rev: number;
  readonly generation: unknown;
}

/** A kept state and where it was made (`at` absent: unknown). */
export interface KeptState {
  readonly state: unknown;
  readonly at?: StateAt;
}

/** The kept state documents: one per viewer, for the context it asked last. */
export interface UiStates {
  /** The state kept under `key` (`undefined`: none, or its viewer's latest context is another), now the most recently used. */
  get(key: string): unknown;
  /** `get`, with where the state was made. */
  kept(key: string): KeptState | undefined;
  has(key: string): boolean;
  /**
   * Keeps `state` as `key`'s viewer's one state, only while `key` is its viewer's latest ask
   * (`supersede`): a stale render's, or one whose viewer's marker was evicted meanwhile, is not
   * kept; nor a render asked (`asked`, `supersede`'s answer) before the plugin last `put` one.
   */
  set(key: string, state: unknown, asked?: number, at?: StateAt): void;
  /** `key` is its viewer's latest ask: another context's state goes, and a render of another context ending later is not kept. Answers the ask's sequence number (`set`'s `asked`). */
  supersede(key: string): number;
  /** `ui.state.set`: `state` is the viewer's (`viewerKey`) for the context it asked last, or the next it asks. */
  put(viewer: string, state: unknown, at?: StateAt): void;
  readonly size: () => number;
}

/** A viewer's entry: the key it asked last, its kept state (only ever that key's), and when the plugin last put one. */
interface Entry {
  want: string;
  doc?: { readonly key: string; readonly state: unknown; readonly at?: StateAt };
  /** The sequence number of the last `put`: a render asked before it is not kept. */
  put?: number;
}

export function makeUiStates(keep = UI_STATES_KEPT): UiStates {
  const kept = new Map<string, Entry>();
  /** Asks and puts, in order. */
  let seq = 0;
  const touch = (viewer: string, e: Entry): void => {
    kept.delete(viewer);
    kept.set(viewer, e);
    while (kept.size > keep) kept.delete(kept.keys().next().value as string);
  };
  const keptOf = (key: string): KeptState | undefined => {
    const viewer = viewerOf(key);
    const e = kept.get(viewer);
    if (e?.doc === undefined) return undefined;
    const out: KeptState = { state: e.doc.state, ...(e.doc.at === undefined ? {} : { at: e.doc.at }) };
    // A put state answers the viewer's first ask, which it is then bound to.
    if (e.doc.key === anyContext(viewer)) {
      touch(viewer, { want: key, doc: { key, ...out }, ...(e.put === undefined ? {} : { put: e.put }) });
      return out;
    }
    if (e.doc.key !== key) return undefined;
    touch(viewer, e);
    return out;
  };
  return {
    get: (key) => keptOf(key)?.state,
    kept: keptOf,
    has(key) {
      const viewer = viewerOf(key);
      const doc = kept.get(viewer)?.doc;
      return doc !== undefined && (doc.key === key || doc.key === anyContext(viewer));
    },
    set(key, state, asked = Number.POSITIVE_INFINITY, at) {
      const viewer = viewerOf(key);
      const e = kept.get(viewer);
      // Every render's ask supersedes first, so no marker means it was evicted: the viewer may have asked another context since.
      if (e?.want !== key) return;
      // The plugin set a newer state after this render was asked: the render's is older.
      if (e.put !== undefined && e.put > asked) return;
      touch(viewer, { want: key, doc: { key, state, ...(at === undefined ? {} : { at }) }, ...(e.put === undefined ? {} : { put: e.put }) });
    },
    supersede(key) {
      const n = ++seq;
      const viewer = viewerOf(key);
      const e = kept.get(viewer);
      if (e?.want !== key) touch(viewer, { want: key });
      return n;
    },
    put(viewer, state, at) {
      const key = kept.get(viewer)?.want ?? anyContext(viewer);
      touch(viewer, { want: key, doc: { key, state, ...(at === undefined ? {} : { at }) }, put: ++seq });
    },
    size: () => [...kept.values()].filter((e) => e.doc !== undefined).length,
  };
}
