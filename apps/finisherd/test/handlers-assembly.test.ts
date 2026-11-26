// The handler modules assemble into one table (#230, XCUT-8 Task 6): each tag of `FinRpcs` is
// answered by exactly one module, checked on each module's own table before anything is merged,
// so a duplicate cannot hide behind an object spread; and `assembleHandlers` refuses one.
import { FinRpcs } from "@finisher/contracts";
import { expect, test } from "vitest";
import { analysisHandlers } from "../src/analysis/rpc.ts";
import { modelRpcs } from "../src/analysis/wiring.ts";
import { assembleHandlers, type HandlerCtx } from "../src/handler-ctx.ts";
import { HANDLER_MODULES } from "../src/generated/handlers-index.ts";

/**
 * A stand-in context: every property, call and construction gives another stand-in. Building a
 * table only closes over its dependencies (the handlers run per call), so the stand-in is enough
 * to read each table's tags. `ctx.models` and `ctx.analysis` are tables themselves (made in
 * `makeHandlerCtx`): the real ones, over no control store and a stand-in cache.
 */
function standIn(): never {
  const target = function () {};
  return new Proxy(target, {
    get: (_, key) => (key === "then" ? undefined : key === Symbol.toPrimitive ? () => "" : standIn()),
    apply: () => standIn(),
    construct: () => standIn(),
  }) as never;
}
const models = modelRpcs({ serverData: undefined, db: undefined, guard: (_tag, self) => self });
const analysis = analysisHandlers({ analyses: standIn(), assets: standIn(), reach: standIn(), guard: (_tag, self) => self });
// `ctx.admin.control.serverData` is read when a table is built (`jobs/rpc.ts`'s held-frames roots, #365): no server data here.
const tables: Record<string | symbol, unknown> = { models, analysis, admin: { control: { serverData: undefined } } };
const ctx: HandlerCtx = new Proxy(standIn() as object, { get: (target, key) => (Object.hasOwn(tables, key) ? tables[key] : Reflect.get(target, key)) }) as never;

test("handler_tags_are_disjoint_and_complete", () => {
  const owner = new Map<string, string>();
  const duplicates: string[] = [];
  for (const [path, rpcHandlers] of HANDLER_MODULES) {
    for (const tag of Object.keys(rpcHandlers(ctx))) {
      const first = owner.get(tag);
      if (first !== undefined) duplicates.push(`${tag}: ${first} and ${path}`);
      else owner.set(tag, path);
    }
  }
  expect(duplicates).toEqual([]);
  expect([...owner.keys()].sort()).toEqual([...FinRpcs.requests.keys()].sort());
  expect(Object.keys(assembleHandlers(HANDLER_MODULES, ctx)).sort()).toEqual([...owner.keys()].sort());
});

test("handlers_ts_holds_no_handler", () => {
  const paths = HANDLER_MODULES.map(([p]) => p);
  expect(paths).not.toContain("handlers.ts");
  expect(new Set(paths).size).toBe(paths.length);
  expect(paths.length).toBeGreaterThan(15);
});

test("duplicate_tag_is_refused", () => {
  const modules = [
    ["a/rpc.ts", () => ({ "x.one": 1, "x.both": 2 })],
    ["b/rpc.ts", () => ({ "x.two": 3 })],
    ["c-rpc.ts", () => ({ "x.both": 4 })],
  ] as const;
  expect(() => assembleHandlers(modules, ctx)).toThrow(/x\.both.*a\/rpc\.ts.*c-rpc\.ts/);
  expect(assembleHandlers(modules.slice(0, 2), ctx)).toEqual({ "x.one": 1, "x.both": 2, "x.two": 3 });
});
