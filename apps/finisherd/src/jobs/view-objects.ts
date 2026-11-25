// A job view's open values as the wire types them (#571: a key has one JSON type, so `params`,
// `result` and an error's `details` are objects). A row keeps the value it was stored with
// (stored shapes never change): one written before #571 as a string, a number, a list or `null`
// leaves the server as `{value: x}`, as `calls.ts` wraps a host call error's details. Only the
// public view is wrapped (`store.ts` `viewOf`); the engine's own reads of the row keep the stored
// value, so a worker's input is the one it was submitted with.
import type { FinErrorData, JobItemError, JobView } from "@finisher/contracts";

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/** `v` when it is an object, else `{value: v}` (`{}` when absent). */
export const objectOf = (v: unknown): Record<string, unknown> => (isObj(v) ? v : v === undefined ? {} : { value: v });

const errorObjects = (e: FinErrorData): FinErrorData => (isObj(e.details) ? e : { ...e, details: objectOf(e.details) });

/** `view` with its `params`, `result` and errors' `details` objects. */
export function withObjects(view: JobView): JobView {
  const out: { -readonly [K in keyof JobView]: JobView[K] } = { ...view, params: objectOf(view.params) };
  if (view.result !== undefined) out.result = objectOf(view.result);
  if (view.error !== undefined) out.error = errorObjects(view.error);
  if (view.itemErrors !== undefined) out.itemErrors = view.itemErrors.map((e): JobItemError => ({ item: e.item, error: errorObjects(e.error) }));
  return out;
}
