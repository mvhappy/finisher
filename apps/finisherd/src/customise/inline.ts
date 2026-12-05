// Inline values (sub-project 9 Task 46, plan decision P6): what a personal kernel key holds, kept
// in the `user` layer as it was sent. The server checks that the value is of its row's kind and
// within its row's bounds, and reads nothing else into it: an arrangement is the client's.
//
// - A `document` is a JSON object: only what JSON holds (no lone surrogate in a string or a key,
//   which Rust refuses when it decodes the layer's file; finite numbers), nested at most
//   `maxDepth` deep. Walked level by level, never recursively.
// - A `languageTag` is a well-formed RFC 5646 `langtag`, ported from fin-plugin-api's
//   `is_language_tag` (`customise/names.rs`) and pinned against its vectors
//   (`customise-refs.test.ts`): its form only, never a list of languages.
// - The size is the value's JSON indented by two spaces, in UTF-8 (`inlineBytes`), against the
//   row's `maxBytes`: the form the `user` layer's file holds it in (`settings-write.ts`
//   `patchSection`), so the cap bounds what a personal value takes of that shared file. Compact
//   JSON would not: indentation can multiply a deeply nested value many times over.

import type { KernelKey } from "@finisher/core-types";

/** An inline key's type, as the kernel table carries it. */
export type InlineType = Extract<KernelKey["type"], { readonly shape: "inline" }>;

/** A lone UTF-16 surrogate: what Rust refuses when it decodes the JSON. */
export const LONE_SURROGATE = /[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/;

const sized = (p: string | undefined, min: number, max: number, of: RegExp): p is string => p !== undefined && p.length >= min && p.length <= max && of.test(p);
const alpha = (p: string | undefined, min: number, max: number) => sized(p, min, max, /^[A-Za-z]+$/);
const alnum = (p: string | undefined, min: number, max: number) => sized(p, min, max, /^[A-Za-z0-9]+$/);
const digits = (p: string | undefined, n: number) => sized(p, n, n, /^[0-9]+$/);
const isX = (p: string | undefined) => p === "x" || p === "X";

/** A well-formed language tag (`pt-BR`, `sr-Latn-RS`), in any case; never private-use-only or grandfathered. */
export function isLanguageTag(s: string): boolean {
  const parts = s.split("-");
  let i = 1;
  // language: 2 or 3 letters with up to three extended subtags, or 4 to 8 letters.
  if (alpha(parts[0], 2, 3)) {
    const extended = i + 3;
    while (i < extended && alpha(parts[i], 3, 3)) i++;
  } else if (!alpha(parts[0], 4, 8)) return false;
  // script, then region.
  if (alpha(parts[i], 4, 4)) i++;
  if (alpha(parts[i], 2, 2) || digits(parts[i], 3)) i++;
  // variants: 5 to 8 characters, or 4 starting with a digit.
  while (alnum(parts[i], 5, 8) || (alnum(parts[i], 4, 4) && digits(parts[i]?.slice(0, 1), 1))) i++;
  // extensions: a singleton other than `x`, then one or more subtags of 2 to 8.
  while (alnum(parts[i], 1, 1) && !isX(parts[i])) {
    const first = ++i;
    while (alnum(parts[i], 2, 8)) i++;
    if (i === first) return false;
  }
  // private use: `x`, then one or more subtags of 1 to 8.
  if (isX(parts[i])) {
    const first = ++i;
    while (alnum(parts[i], 1, 8)) i++;
    if (i === first) return false;
  }
  return i === parts.length;
}

/** Whether `v` is JSON every reader of a layer file reads back, nested at most `max` deep (a scalar is 0, `{}` is 1). */
function jsonWithin(v: unknown, max: number): boolean {
  let level: unknown[] = [v];
  for (let depth = 0; level.length > 0; depth++) {
    const next: unknown[] = [];
    for (const x of level) {
      if (x === null || typeof x === "boolean") continue;
      if (typeof x === "number") {
        if (!Number.isFinite(x)) return false;
      } else if (typeof x === "string") {
        if (LONE_SURROGATE.test(x)) return false;
      } else if (typeof x !== "object" || depth >= max) {
        return false;
      } else if (Array.isArray(x)) {
        for (const item of x) next.push(item);
      } else {
        const proto = Object.getPrototypeOf(x);
        if (proto !== Object.prototype && proto !== null) return false;
        for (const [k, item] of Object.entries(x)) {
          if (LONE_SURROGATE.test(k)) return false;
          next.push(item);
        }
      }
    }
    level = next;
  }
  return true;
}

/** Whether `v` is what inline type `type` takes: its kind and its depth, not its size. */
export function inlineOk(type: InlineType, v: unknown): boolean {
  if (type.of === "languageTag") return typeof v === "string" && isLanguageTag(v);
  return v !== null && typeof v === "object" && !Array.isArray(v) && jsonWithin(v, type.maxDepth);
}

/** The value's size as its row counts it: JSON indented by two spaces, in UTF-8. One that cannot be measured is over every cap. */
export function inlineBytes(v: unknown): number {
  try {
    return Buffer.byteLength(JSON.stringify(v, null, 2) ?? "", "utf8");
  } catch {
    return Number.MAX_SAFE_INTEGER;
  }
}
