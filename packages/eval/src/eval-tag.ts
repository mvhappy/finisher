// The eval tag a session starts with (plan 7H Decision 12): `agent.session.start` takes
// `eval {runId, taskId, variant}`, checked by `@finisher/contracts`' `EvalTag`
// (`packages/contracts/src/agent.ts`). This private package takes no runtime dependency on
// contracts, so the patterns are kept here; `eval-tag.test.ts` checks they are the contract's.
//
// The variant is built from a model the user names (`--cli local:<model>`, `claude:<model>`)
// and the candidate `fin`'s suffix, so `pnpm eval plan`, `run` and `resume` check it before a
// run starts (`run.ts` `prepare`): a bad one fails the plan up front rather than each session
// with `INVALID_REQUEST`, or the first result's append, mid-run.

/** A run id: a plain name (`archive/evals/<date>/<runId>/`). */
export const RUN_ID = /^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}$/;
/** A task id (`evals/tasks/<id>/`): lower-case words joined by dashes. */
export const TASK_ID = /^[a-z0-9-]{1,64}$/;
/** `<harness>:<model>[+fin=<hash>]`: a bounded token without whitespace, control, zero-width or bidi characters. */
export const VARIANT = /^[A-Za-z0-9][^\s\u0000-\u001f\u007f-\u009f\u200b-\u200f\u202a-\u202e\u2066-\u2069]{0,255}$/;

/** The variants `runs.jsonl` stores (`results.ts` `checkEntry`): stricter than the tag's. */
export const STORED_VARIANT = /^[A-Za-z0-9][A-Za-z0-9_.:+=/-]{0,159}$/;

/** The variant suffix of a candidate `fin`: `+fin=` and the first 12 hex digits of its BLAKE3. */
export const finSuffix = (blake3: string): string => `+fin=${blake3.slice(0, 12)}`;

/** Why `variant` cannot run (the server's eval tag or `runs.jsonl` refuses it), or `undefined`. */
export function variantProblem(variant: string): string | undefined {
  // STORED_VARIANT is the stricter of the two, so the first check only picks the message: one
  // the tag refuses is named for the tag; the second catches what the tag takes but runs.jsonl does not.
  if (!VARIANT.test(variant)) return `variant ${JSON.stringify(variant)} is not an eval tag variant (up to 256 characters, no whitespace or control characters)`;
  if (!STORED_VARIANT.test(variant)) return `variant ${JSON.stringify(variant)} is not one runs.jsonl stores (up to 160 of A-Z a-z 0-9 _ . : + = / -)`;
  return undefined;
}
