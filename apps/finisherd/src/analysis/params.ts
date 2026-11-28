// An analysis's params (plan 8C Task 17-run, Decision 19; fc §8.2's settings adoption): the one
// place they are resolved. `resolveAnalyzerParams(analyzer, request)` merges the request over
// the contribution's `defaults` (objects merged key by key at every level, anything else
// replaced) and checks the result against the contribution's `params` schema subset (8B's
// `schema_subset`, fin-node's `PluginCommandArgs`). The recipe hashes these resolved values,
// never where they came from, so a moved default re-keys and 8I's settings, plugged in here,
// change no artifact id by themselves. A request that is not an object, or a result outside
// the schema, is `INVALID_REQUEST {field: params, reason: schema, problems?}`; a float anywhere
// is refused when the recipe is made (`reason: float`: recipes carry integers only).
import type { FinError } from "@finisher/contracts";
import { PluginCommandArgs } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, toFinError } from "../errors.ts";
import type { AnalyzerRow } from "./choose.ts";

/** Resolved params: a plain object, defaults included. */
export type CanonicalParams = Readonly<Record<string, unknown>>;

const isPlain = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);

/** `over` merged onto `base`: objects key by key, anything else replaced. */
function merge(base: unknown, over: unknown): unknown {
  if (!isPlain(base) || !isPlain(over)) return over === undefined ? structuredClone(base) : structuredClone(over);
  const out: Record<string, unknown> = structuredClone(base);
  for (const [k, v] of Object.entries(over)) out[k] = Object.hasOwn(out, k) ? merge(out[k], v) : structuredClone(v);
  return out;
}

const refused = (message: string, problems?: unknown): FinError =>
  finError("INVALID_REQUEST", message, { field: "params", reason: "schema", ...(problems === undefined ? {} : { problems }) }, "send params the analyzer's schema accepts (its plugin's manifest declares it; the problems say what differs)");

/** Checkers per analyzer and its schema (compiled once each). */
const checkers = new WeakMap<object, PluginCommandArgs>();

/** Decision 19's resolution of `request` for `a` (module docs; frozen interface). */
export function resolveAnalyzerParams(a: AnalyzerRow, request: unknown): Effect.Effect<CanonicalParams, FinError> {
  return Effect.gen(function* () {
    if (request !== undefined && !isPlain(request)) return yield* Effect.fail(refused("the params are not an object"));
    const defaults = a.contribution.defaults ?? {};
    const resolved = merge(isPlain(defaults) ? defaults : {}, request ?? {}) as Record<string, unknown>;
    const schema = a.contribution.params as object;
    let checker = checkers.get(schema);
    if (checker === undefined) {
      checker = yield* Effect.try({ try: () => new PluginCommandArgs(schema), catch: toFinError });
      checkers.set(schema, checker);
    }
    const checked = checker.validate(resolved);
    if (!checked.ok) return yield* Effect.fail(refused(`the params do not match ${a.id}'s schema`, checked.problems));
    return resolved;
  });
}
