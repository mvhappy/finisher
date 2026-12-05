// Inline values (sub-project 9 Task 46, plan decision P6): what a personal kernel key holds, kept
// in the `user` layer as it was sent. The server checks that the value is of its row's kind and
// within its row's bounds, and reads nothing else into it: an arrangement is the client's.
//
// - A `document` is a JSON object: only what JSON holds (no lone surrogate in a string or a key,
//   which Rust refuses when it decodes the layer's file; finite numbers), nested at most
//   `maxDepth` deep. Walked level by level, never recursively.
// - A `languageTag` is a well-formed BCP 47 tag that begins with a language, ported from
//   fin-plugin-api's `is_language_tag` (`customise/names.rs`, which asks fin-core's one grammar;
//   no binding reaches it from here) and pinned against its vectors (`customise-refs.test.ts`):
//   its form only, never a list of languages, and at most 64 bytes (its row's `maxBytes`, which
//   for a tag counts the tag itself).
// - A document's size is its JSON indented by two spaces, in UTF-8, against the row's `maxBytes`:
//   the form the `user` layer's file holds it in (`settings-write.ts` `patchSection`), so the cap
//   bounds what a personal value takes of that shared file. Compact JSON would not: indentation
//   can multiply a deeply nested value many times over. The measure is contracts'
//   `inlineValueBytes`, which a client calls too, so it is not kept here.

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

/** The longest language tag, in bytes: fin-plugin-api's `LANGUAGE_TAG_MAX_BYTES`, which the row's `maxBytes` carries (pinned by the shared vectors and `customise-refs.test.ts`). */
export const LANGUAGE_TAG_MAX_BYTES = 64;
/** RFC 5646's legacy tags that begin with a language, lower-cased: fin-core takes them whole (its `IRREGULAR`, less the `i-` ones). */
const LEGACY: ReadonlySet<string> = new Set(["en-gb-oed", "sgn-be-fr", "sgn-be-nl", "sgn-ch-de"]);
/** A variant: 5 to 8 characters, or 4 starting with a digit. */
const variant = (p: string | undefined): boolean => p !== undefined && /^(?:[A-Za-z0-9]{5,8}|[0-9][A-Za-z0-9]{3})$/.test(p);

/**
 * A well-formed language tag that names a language (`pt-BR`, `sr-Latn-RS`), in any case: never
 * private-use-only (`x-...`) or an `i-...` legacy tag, and a variant or an extension singleton once.
 */
export function isLanguageTag(s: string): boolean {
  // ASCII only, so its length is its bytes.
  if (s.length > LANGUAGE_TAG_MAX_BYTES || !/^[A-Za-z0-9-]+$/.test(s)) return false;
  if (LEGACY.has(s.toLowerCase())) return true;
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
  // variants, each once: 5 to 8 characters, or 4 starting with a digit.
  const once = new Set<string>();
  const repeated = (p: string) => once.size === once.add(p.toLowerCase()).size;
  for (; variant(parts[i]); i++) if (repeated(`v:${parts[i]}`)) return false;
  // extensions, each singleton once: one other than `x`, then one or more subtags of 2 to 8.
  while (alnum(parts[i], 1, 1) && !isX(parts[i])) {
    if (repeated(`s:${parts[i]}`)) return false;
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
