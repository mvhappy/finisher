// The expression form of declarative surfaces' `when` clauses (first-class spec §5.4; plan 8K
// Decision 3): the TypeScript twin of `fin-plugin-api`'s `manifest::ui::expr`, held to the same
// golden table (`crates/fin-plugin-api/tests/data/ui-expr.json`). Operators and limits come from
// the schema export (`generated/ui-tables.ts`), never copied here.
//
// A node is a literal (`null`, a boolean, a number or a string, never parsed), `{path}`, a
// comparison `{eq|ne|lt|le|gt|ge: [a, b]}`, `{and|or: [e, …]}` (at least one operand) or
// `{not: e}`. Evaluation is total and pure: a missing path reads `null`; `eq`/`ne` compare JSON
// values, numbers by value; `lt`/`le`/`gt`/`ge` order numbers only (anything else is `false`);
// `and`/`or`/`not` read operands by `truthy` and answer a boolean; a malformed node is `null`.
// `checkExpr` checks the form and the limits; which paths are host context is install
// validation's (Rust), since an expression a client meets has passed it.
import type { ExprOp, ExprProblem } from "@finisher/core-types";
import { UI_TABLES } from "./generated/ui-tables.ts";

export type ExprJson = null | boolean | number | string | ExprJson[] | { [key: string]: ExprJson };

/** What an expression reads: a host context by path (a missing path is `undefined`). */
export type ExprHostContext = Readonly<Record<string, ExprJson>> | ((path: string) => ExprJson | undefined);

/**
 * The first problem of an expression's form, pre-order; `at` is a JSON pointer into it. The
 * problems are Rust's `ExprProblem` but the two about paths, which install validation answers.
 */
export type ExprCheck = { problem: Exclude<ExprProblem, "path" | "liveSource">; at: string; message: string };

const OPS: ReadonlySet<string> = new Set<ExprOp>(UI_TABLES.expr.ops);

const isObject = (v: ExprJson): v is { [key: string]: ExprJson } => typeof v === "object" && v !== null && !Array.isArray(v);

/** The one `[key, value]` of a node object; `undefined` unless it has exactly one. */
function single(o: { [key: string]: ExprJson }): [string, ExprJson] | undefined {
  const entries = Object.entries(o);
  return entries.length === 1 ? entries[0] : undefined;
}

const esc = (k: string) => k.replaceAll("~", "~0").replaceAll("/", "~1");

/** The form and the limits of `expr`: `null` when valid, else its first problem. */
export function checkExpr(expr: ExprJson): ExprCheck | null {
  const { maxNodes, maxDepth } = UI_TABLES.expr;
  let nodes = 0;
  const fail = (problem: ExprCheck["problem"], at: string, message: string): ExprCheck => ({ problem, at, message });
  const walk = (v: ExprJson, at: string, depth: number): ExprCheck | null => {
    if (depth > maxDepth) return fail("depth", at, `an expression nests at most ${maxDepth} deep`);
    if (++nodes > maxNodes) return fail("nodes", at, `an expression has at most ${maxNodes} nodes`);
    if (Array.isArray(v)) return fail("shape", at, "a list is not an expression");
    if (!isObject(v)) return null;
    const one = single(v);
    if (!one) return fail("shape", at, "an expression object has exactly one operator");
    const [key, arg] = one;
    if (!OPS.has(key)) return fail("operator", at, `${JSON.stringify(key)} is not an operator`);
    const here = `${at}/${esc(key)}`;
    if (key === "path") return typeof arg === "string" ? null : fail("shape", here, "a path is a string");
    if (key === "not") return walk(arg, here, depth + 1);
    const pair = key !== "and" && key !== "or";
    if (!Array.isArray(arg) || (pair ? arg.length !== 2 : arg.length === 0)) {
      return fail("shape", here, pair ? `${key} takes a list of two` : `${key} takes a non-empty list`);
    }
    for (const [i, e] of arg.entries()) {
      const p = walk(e, `${here}/${i}`, depth + 1);
      if (p) return p;
    }
    return null;
  };
  return walk(expr, "", 1);
}

/** `null`, `false`, `0`, `""`, `[]` and `{}` are false; every other value is true. */
export function truthy(v: ExprJson): boolean {
  if (v === null) return false;
  if (Array.isArray(v)) return v.length > 0;
  if (typeof v === "object") return Object.keys(v).length > 0;
  if (typeof v === "string") return v.length > 0;
  if (typeof v === "number") return v !== 0;
  return v;
}

/** JSON equality with numbers compared by value. */
function same(a: ExprJson, b: ExprJson): boolean {
  if (Array.isArray(a) || Array.isArray(b)) {
    return Array.isArray(a) && Array.isArray(b) && a.length === b.length && a.every((x, i) => same(x, b[i] as ExprJson));
  }
  if (isObject(a) || isObject(b)) {
    if (!isObject(a) || !isObject(b)) return false;
    const ka = Object.keys(a);
    return ka.length === Object.keys(b).length && ka.every((k) => Object.hasOwn(b, k) && same(a[k] as ExprJson, b[k] as ExprJson));
  }
  return a === b;
}

/** Evaluates `expr` against `ctx` (module comment); never throws. */
export function evalExpr(expr: ExprJson, ctx: ExprHostContext): ExprJson {
  const read = (p: string): ExprJson => {
    const v = typeof ctx === "function" ? ctx(p) : Object.hasOwn(ctx, p) ? ctx[p] : undefined;
    return v === undefined ? null : v;
  };
  const value = (v: ExprJson): ExprJson => {
    if (Array.isArray(v)) return null;
    if (!isObject(v)) return v;
    const one = single(v);
    if (!one || !OPS.has(one[0])) return null;
    const [op, arg] = one;
    const list = Array.isArray(arg) ? arg : [];
    const pair = (): [ExprJson, ExprJson] | undefined => {
      const [a, b] = list;
      return list.length === 2 && a !== undefined && b !== undefined ? [value(a), value(b)] : undefined;
    };
    const order = (f: (a: number, b: number) => boolean): ExprJson => {
      const p = pair();
      if (!p) return null;
      return typeof p[0] === "number" && typeof p[1] === "number" ? f(p[0], p[1]) : false;
    };
    switch (op as ExprOp) {
      case "path":
        return typeof arg === "string" ? read(arg) : null;
      case "eq": {
        const p = pair();
        return p ? same(p[0], p[1]) : null;
      }
      case "ne": {
        const p = pair();
        return p ? !same(p[0], p[1]) : null;
      }
      case "lt":
        return order((a, b) => a < b);
      case "le":
        return order((a, b) => a <= b);
      case "gt":
        return order((a, b) => a > b);
      case "ge":
        return order((a, b) => a >= b);
      case "and":
        return list.length ? list.every((e) => truthy(value(e))) : null;
      case "or":
        return list.length ? list.some((e) => truthy(value(e))) : null;
      case "not":
        return !truthy(value(arg));
    }
  };
  return value(expr);
}
