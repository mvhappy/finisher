// The expression form's TypeScript twin (plan 8K Task 2, Decision 3), held to the golden table
// fin-plugin-api's evaluator is held to (`crates/fin-plugin-api/tests/data/ui-expr.json`).
import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import { UI_TABLES } from "./generated/ui-tables.ts";
import { checkExpr, evalExpr, type ExprJson, truthy } from "./ui-expr.ts";

type Golden = {
  context: Record<string, ExprJson>;
  eval: Array<{ expr: ExprJson; value: ExprJson }>;
  check: Array<{ expr: ExprJson; problem: string | null; at: string }>;
};

const golden = JSON.parse(readFileSync(new URL("../../../crates/fin-plugin-api/tests/data/ui-expr.json", import.meta.url), "utf8")) as Golden;

test("expr_eval_golden", () => {
  expect(golden.eval.length).toBeGreaterThanOrEqual(40);
  for (const c of golden.eval) {
    expect(checkExpr(c.expr), JSON.stringify(c.expr)).toBeNull();
    expect(evalExpr(c.expr, golden.context), JSON.stringify(c.expr)).toEqual(c.value);
    // A lookup function is a host context too.
    expect(evalExpr(c.expr, (p) => golden.context[p]), JSON.stringify(c.expr)).toEqual(c.value);
  }
});

test("expr_check_golden", () => {
  for (const c of golden.check) {
    const got = checkExpr(c.expr);
    if (c.problem === null) expect(got, JSON.stringify(c.expr)).toBeNull();
    else expect(got && { problem: got.problem, at: got.at }, JSON.stringify(c.expr)).toEqual({ problem: c.problem, at: c.at });
  }
});

test("expr_tables_come_from_the_export", () => {
  expect(UI_TABLES.expr.maxNodes).toBe(32);
  expect(UI_TABLES.expr.maxDepth).toBe(8);
  expect(UI_TABLES.expr.ops).toEqual(["path", "eq", "ne", "lt", "le", "gt", "ge", "and", "or", "not"]);
  expect(UI_TABLES.liveSources).toContain("transport.time");
  expect(UI_TABLES.contextPaths).toContain("selection.count");
  expect(UI_TABLES.elements).toContain("meter");
  expect(UI_TABLES.reservedElements).toEqual(["view"]);
  expect(UI_TABLES.themeTokens.some((t) => t.name === "bg-canvas")).toBe(true);
  expect(UI_TABLES.lockedTokens.some((t) => t.name === "focus-ring")).toBe(true);
  expect(UI_TABLES.dockZones).toContain("floating");
  expect(UI_TABLES.dockZones).toContain("window:secondary");
  expect(UI_TABLES.baseThemes.dark["bg-canvas"]).toBeTypeOf("string");
  expect(UI_TABLES.baseThemes.light["bg-canvas"]).toBeTypeOf("string");
});

test("expr_twin_truthiness", () => {
  const cases: Array<[ExprJson, boolean]> = [
    [null, false],
    [false, false],
    [0, false],
    ["", false],
    [[], false],
    [{}, false],
    [true, true],
    [-1, true],
    [" ", true],
    [[0], true],
    [{ a: null }, true],
  ];
  for (const [v, t] of cases) expect(truthy(v), JSON.stringify(v)).toBe(t);
});

test("expr_twin_is_total", () => {
  // A malformed expression evaluates to null rather than throwing: the client never runs one
  // install validation refused, but a stale cache must not crash it.
  expect(evalExpr({ add: [1, 2] } as ExprJson, {})).toBeNull();
  expect(evalExpr([1, 2], {})).toBeNull();
  expect(evalExpr({ eq: [1] } as ExprJson, {})).toBeNull();
  // An unknown path reads null.
  expect(evalExpr({ path: "selection.count" }, {})).toBeNull();
});
