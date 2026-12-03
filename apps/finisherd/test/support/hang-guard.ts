// The one hang guard of a test's waits (owner 2026-11-30: no flaky tests). A helper that waits for
// a condition or an event (`until`, a rig's `wait`, `eventually`) asserts that it happens, not how
// fast: under load (the queue's CPU-quota scopes, a full parallel run) a step that takes 0.3 s alone
// takes tens of seconds, and a helper deadline shorter than the test's own timeout then fails a test
// that was only slow (#982–#1026). So on a loaded machine a helper waits at least as long as the
// test may run (vitest.config.ts `testTimeout`, passed as `FIN_TEST_TIMEOUT_MS`): the test's timeout
// is what catches a hang. With `FIN_STRICT_TIMING=1` (a quiet machine, the nightly strict job) the
// helper keeps the caller's own bound, so a regression in speed still shows there.
const strict = process.env.FIN_STRICT_TIMING === "1";

/** The test timeout of this run (`vitest.config.ts`), or vitest's own when run without it. */
export const TEST_TIMEOUT_MS = Number(process.env.FIN_TEST_TIMEOUT_MS) || (strict ? 5_000 : 90_000);

/** How long a wait that the caller bounded by `ms` may take: `ms` when strict, else at least the test's timeout. */
export function guardMs(ms: number): number {
  return strict ? ms : Math.max(ms, TEST_TIMEOUT_MS);
}

/** The wall time after which a wait bounded by `ms` gives up (see `guardMs`). */
export function deadline(ms: number): number {
  return Date.now() + guardMs(ms);
}

/**
 * One poll of a wait (`until`, `eventually`): calls `f` and fails when it returns the very promise (or other thenable)
 * the previous poll got. The first poll still awaits it; only reuse on two polls in a row is refused. A stored promise
 * has one settlement, so awaiting it again can't see a change and the wait would only spin until its deadline
 * (#1045); a custom thenable could settle differently, but a wait doesn't rely on that. Await a stored promise in the
 * test itself, or poll a condition that a fresh call recomputes.
 */
export function poll<A>(f: () => A, previous: { value?: unknown }): A {
  const v = f();
  if (v === previous.value && isThenable(v)) {
    throw new Error("f returns the same promise on every poll; await it instead");
  }
  previous.value = v;
  return v;
}

/** Whether `await v` would call `v.then`: an object or function with a callable `then` (never a primitive). */
function isThenable(v: unknown): boolean {
  return ((typeof v === "object" && v !== null) || typeof v === "function") && typeof (v as { then?: unknown }).then === "function";
}
