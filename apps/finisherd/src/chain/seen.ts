// The seen-rev stamp (arch D41, #303; plan `2026-11-23-arch-seen-rev.md` Task 4): an `agent` or
// `mcp` principal's `tx.commit` (a dry run too) carries the `seenRev` the server keeps for its
// author on the tx's branch, whatever the client sent, as its `author` does. Every other
// principal (a person's `fin`, the console, a device, the app) keeps the `seenRev` it sent.
//
// - The cursor is the one the plugin host pinned when the command was invoked (`HostCommit.seen`,
//   Task 5), else the author's row (`agent/read-cursors.ts`) for the branch id.
// - No row (an author's first write on a branch) is a blind write: the stamp is the tx's
//   `baseRev` at the payload's generation, and nothing is written here. The handler seeds the row
//   with that stamp only after the commit succeeded (`first`); a dry run, a refusal or a failure
//   seeds nothing.
// - The tx carries the stamp's `seenRev`; its generation travels in the handler's options
//   (`ChainOptions.seen`) into the commit's meta (`seenGeneration`), for the store to compare
//   under its write lock and judge the write over what other authors did since (Task 3, #634).
// - Fail closed: a chain built without read cursors (`deps.seen` unset) stamps nothing and still
//   drops a kept principal's own `seenRev` (`dropSeenRev`): an agent never chooses its window.
import { actsForAgent, type FinError, type Principal } from "@finisher/contracts";
import { Effect } from "effect";
import type { Cursor, Generation } from "../agent/read-cursors.ts";

/** What the chain stamped on a write, for its handler. */
export interface SeenStamp {
  readonly author: string;
  readonly projectId: string;
  /** The branch id the cursor is kept under. */
  readonly branch: string;
  readonly seenRev: number;
  readonly seenGeneration: Generation;
  /** No cursor yet: the stamp is the tx's base, and a committed write seeds the row with it. */
  readonly first: boolean;
}

export interface SeenDeps {
  /** The author's cursor on a branch id of a project. */
  readonly cursorOf: (author: string, projectId: string, branch: string) => Cursor | undefined;
  /** A branch reference (a name, an id or `name#id`) as its id, through the store. */
  readonly resolveBranch: (projectId: string, branch: string) => Effect.Effect<string, FinError>;
}

const isGeneration = (g: unknown): g is Generation =>
  g !== null && typeof g === "object" && typeof (g as Generation).incarnation === "string" && typeof (g as Generation).n === "number";

/** `payload` (a `tx.commit`'s) without the `seenRev` a kept principal sent; any other's as it is. */
export function dropSeenRev(principal: Principal, payload: unknown): unknown {
  const tx = (payload as { readonly tx?: unknown } | null)?.tx;
  if (!actsForAgent(principal) || tx === null || typeof tx !== "object" || !("seenRev" in tx)) return payload;
  const { seenRev: _sent, ...rest } = tx as Record<string, unknown>;
  return { ...(payload as object), tx: rest };
}

/**
 * `payload` (a `tx.commit`'s, its author stamped) with the server's `tx.seenRev` for a kept
 * principal, and the stamp; `undefined` for any other principal or a payload with no tx to stamp
 * (the store refuses it; the chain then drops a kept principal's `seenRev` itself, `dropSeenRev`).
 * A client's `seenRev` is dropped even when no stamp can be made (a blind write without a base or
 * a generation, which the store refuses). `pinned`: the plugin host's
 * cursor for its command's commit.
 */
export function stampSeen(
  deps: SeenDeps,
  principal: Principal,
  author: string | undefined,
  payload: unknown,
  pinned?: { readonly branch: string; readonly cursor: Cursor | undefined },
): Effect.Effect<{ readonly payload: unknown; readonly seen?: SeenStamp } | undefined, FinError> {
  if (!actsForAgent(principal) || author === undefined || payload === null || typeof payload !== "object") return Effect.succeed(undefined);
  const p = payload as { readonly projectId?: unknown; readonly tx?: unknown; readonly generation?: unknown };
  const tx = p.tx as { readonly branch?: unknown; readonly baseRev?: unknown } | null | undefined;
  if (typeof p.projectId !== "string" || tx === null || typeof tx !== "object" || typeof tx.branch !== "string") return Effect.succeed(undefined);
  const [projectId, ref, baseRev, generation] = [p.projectId, tx.branch, tx.baseRev, p.generation];
  const branchId = pinned === undefined ? deps.resolveBranch(projectId, ref) : Effect.succeed(pinned.branch);
  return Effect.map(branchId, (branch) => {
    const cursor = pinned === undefined ? deps.cursorOf(author, projectId, branch) : pinned.cursor;
    const { seenRev: _sent, ...rest } = tx as Record<string, unknown>;
    if (cursor === undefined && (typeof baseRev !== "number" || !isGeneration(generation))) return { payload: { ...p, tx: rest } };
    const seen: SeenStamp =
      cursor === undefined
        ? { author, projectId, branch, seenRev: baseRev as number, seenGeneration: generation as Generation, first: true }
        : { author, projectId, branch, seenRev: cursor.rev, seenGeneration: cursor.generation, first: false };
    return { payload: { ...p, tx: { ...rest, seenRev: seen.seenRev } }, seen };
  });
}
