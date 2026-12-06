// The directory answers the CLI trust check asks of the host (`acl.ts`'s `dsmemberutil`,
// `account-db.ts`'s `dscl` and `getent`), kept across checks. Every detection, and every spawn's
// re-check, builds a fresh check; on a loaded macOS host a `dsmemberutil` run can take seconds
// (and a stalled one is tried twice, `acl.ts`'s `retryingExec`), all of it synchronous on the event
// loop, so the answers are not asked again each time. (The ~10 s detections on macOS CI were not
// these: the tests' `HOME` lay under the autofs `/home`, `test/support/absent-home.ts`.)
//
// What is kept, and why it stays fail-closed:
// - Only an answer the command gave and the caller's `keep` accepts (a well-formed one). A run that
//   failed, stalled or printed something unexpected answers `undefined` as before and is not kept:
//   the next check asks again. A failure is never turned into an answer, and an answer never
//   outlives what `keep` allows.
// - Keyed by the whole command line, so every input that determines an answer (uid, gid, UUID,
//   group name) is in its key; one command's answer is never another's.
// - How long is `keep`'s choice per answer: an identity mapping (a uid's `GeneratedUID`, a UUID's
//   uid or gid) is kept for the process's lifetime: only root or an admin can renumber, delete or
//   reuse an account record, and both are trusted anyway (spec §25.4), so no one the check guards
//   against can make a kept mapping wrong. Group membership and the account lists change more
//   often, so they are kept briefly (`MEMBERSHIP_KEEP_MS`), which bounds how long a change goes
//   unseen (see there), and a fresh detection forgets them at once (`forgetChangeableAnswers`).

/** A command's output, else `undefined`; the same seam as the readers it wraps. */
export type Run<R extends unknown[]> = (cmd: string, args: readonly string[], ...rest: R) => string | undefined;

/**
 * How long a membership or account-list answer is reused. A change such as another account added
 * to the user's primary group, or one removed from the admin group, is seen within this time; it
 * mostly matters for an addition (a newly added account, after a new login, could write a folder
 * trusted as the user's own group's). The operating system keeps its own membership answers about
 * as long, and an account removed from admin could already replace anything while it was one.
 */
export const MEMBERSHIP_KEEP_MS = 5 * 60_000;

/** Every `keptAnswers` store, so a fresh detection can forget what can change. */
const stores = new Set<Map<string, { readonly until: number; readonly out: string }>>();

/**
 * Forgets every kept answer that can change (membership, the account lists): what a detection the
 * user asked for again (`agent.providers`, a settings change) must not reuse. Identity mappings stay.
 */
export function forgetChangeableAnswers(): void {
  for (const kept of stores) for (const [k, v] of kept) if (v.until !== Infinity) kept.delete(k);
}

/** At most this many answers are kept (a host with many ACL principals asks of many UUIDs). */
export const KEPT_ANSWERS = 4096;

/**
 * `run` with its answers kept (module docs): `keep(cmd, args, out)` is how many ms `out` may be
 * reused (`0`: not kept; `Infinity`: for the process's lifetime). `now` is a seam for tests.
 */
export function keptAnswers<R extends unknown[]>(run: Run<R>, keep: (cmd: string, args: readonly string[], out: string) => number, now: () => number = Date.now): Run<R> {
  const kept = new Map<string, { readonly until: number; readonly out: string }>();
  stores.add(kept);
  return (cmd, args, ...rest) => {
    const key = JSON.stringify([cmd, ...args]);
    const hit = kept.get(key);
    if (hit !== undefined) {
      if (now() < hit.until) return hit.out;
      kept.delete(key);
    }
    const out = run(cmd, args, ...rest);
    if (out === undefined) return undefined;
    const ms = keep(cmd, args, out);
    if (ms > 0) {
      if (kept.size >= KEPT_ANSWERS) kept.delete(kept.keys().next().value!);
      kept.set(key, { until: now() + ms, out });
    }
    return out;
  };
}
