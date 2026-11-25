// A job view's open values as the wire types them (#571: a key has one JSON type, so `params`,
// `result` and an error's `details` are objects). A row keeps the value it was stored with
// (stored shapes never change): one written before #571 as a string, a number or a list leaves
// as `{value: x}`, as `calls.ts` wraps a host call error's details, and an error stored without
// details (`null`, as `fin-jobs`' `JobError` stores one) leaves with `{}`. Every view the store
// hands out is wrapped (`store.ts` `viewOf`): the RPCs and streams, and the engine's own views
// too (host calls' `job`, item events, hooks, a kind's `memory`). A kind's params and result are
// objects (each kind decodes its params at submit), so there the wrap changes only an error's
// `details`; a worker's input is the row's stored `params`, never a view (`runner.ts`).
import type { FinErrorData, JobItemError, JobView } from "@finisher/contracts";

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** `v` when it is an object, else `{value: v}` (`{}` when absent). */
export const objectOf = (v: unknown): Record<string, unknown> => (isObj(v) ? v : v === undefined ? {} : { value: v });

const errorObjects = (e: FinErrorData): FinErrorData => (isObj(e.details) ? e : { ...e, details: e.details == null ? {} : objectOf(e.details) });

/** `view` with its `params`, `result` and errors' `details` objects. */
export function withObjects(view: JobView): JobView {
  const out: { -readonly [K in keyof JobView]: JobView[K] } = { ...view, params: objectOf(view.params) };
  if (view.result !== undefined) out.result = objectOf(view.result);
  if (view.error !== undefined) out.error = errorObjects(view.error);
  if (view.itemErrors !== undefined) out.itemErrors = view.itemErrors.map((e): JobItemError => ({ item: e.item, error: errorObjects(e.error) }));
  return out;
}
