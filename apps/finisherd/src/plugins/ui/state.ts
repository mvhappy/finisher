// State documents (plan 8K Task 8, Decision 6; first-class spec §5.4): the last state a surface's
// render answered, kept per surface, viewer and context. A key names the plugin version, the
// surface, the **authority** the render ran under (`<class>.<rightsHash>.<generation>`,
// `host/authority.ts`), the project, the branch and the digest of the render's context, so a
// state made under one authority (an agent's) is never another's (a person's) answer, and a
// declared dependency that changed misses. Kept in memory only (never persisted: a restart
// renders again), at most `UI_STATES_KEPT`, least recently used first out; errors are never kept.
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

/** What a state is kept under. */
export interface UiStateKeyParts {
  /** `@publisher/name`. */
  readonly plugin: string;
  readonly version: string;
  readonly surface: string;
  /** The authority key the render runs under. */
  readonly authority: string;
  readonly project: string;
  /** A branch id. */
  readonly branch: string;
}

/** The viewer a render is paced for (Decision 6): one surface of one plugin version, under one authority, on one branch. */
export const viewerKey = (p: UiStateKeyParts): string => JSON.stringify([p.plugin, p.version, p.surface, p.authority, p.project, p.branch]);

/** The key of the state the viewer's render of `context` answers. */
export const stateKey = (p: UiStateKeyParts, context: Readonly<Record<string, unknown>>): string => `${viewerKey(p)}#${contextDigest(context)}`;

/** The kept state documents. */
export interface UiStates {
  /** The state kept under `key` (`undefined`: none), now the most recently used. */
  get(key: string): unknown;
  has(key: string): boolean;
  set(key: string, state: unknown): void;
  readonly size: () => number;
}

export function makeUiStates(keep = UI_STATES_KEPT): UiStates {
  const kept = new Map<string, unknown>();
  return {
    get(key) {
      if (!kept.has(key)) return undefined;
      const v = kept.get(key);
      kept.delete(key);
      kept.set(key, v);
      return v;
    },
    has: (key) => kept.has(key),
    set(key, state) {
      kept.delete(key);
      kept.set(key, state);
      while (kept.size > keep) kept.delete(kept.keys().next().value as string);
    },
    size: () => kept.size,
  };
}
