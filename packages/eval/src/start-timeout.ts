// How long the eval server may take to start (#1051 review). The wait is for its `finisherd.json`
// or its exit (`scripts/e2e/lib.mjs` has no limit of its own), so a server that stays up and never
// becomes ready would hang a run, holding the ledger lock. A real run gives up after
// `EVAL_START_TIMEOUT_MS` (10 min, far beyond a loaded host's tens of seconds and any test's own
// timeout), or `FIN_EVAL_START_TIMEOUT_MS` when set; `E2E_START_TIMEOUT_MS` (the e2e lib's test
// hook) and a caller's `startTimeoutMs` win over both.

export const EVAL_START_TIMEOUT_MS = 10 * 60_000;

/** A limit in ms from `value`: a positive number, else an error naming `name`. */
function positiveMs(name: string, value: string): number {
  const ms = Number(value);
  if (!Number.isFinite(ms) || ms <= 0) throw new Error(`${name} must be a positive number of milliseconds, not ${JSON.stringify(value)}`);
  return ms;
}

/** The start limit: `own` (the caller's), else `E2E_START_TIMEOUT_MS`, else `FIN_EVAL_START_TIMEOUT_MS`, else 10 min. */
export function startTimeoutMs(own: number | undefined, env: Readonly<Record<string, string | undefined>> = process.env): number {
  if (own !== undefined) return own;
  if (env.E2E_START_TIMEOUT_MS) return positiveMs("E2E_START_TIMEOUT_MS", env.E2E_START_TIMEOUT_MS);
  if (env.FIN_EVAL_START_TIMEOUT_MS) return positiveMs("FIN_EVAL_START_TIMEOUT_MS", env.FIN_EVAL_START_TIMEOUT_MS);
  return EVAL_START_TIMEOUT_MS;
}
