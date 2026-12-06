// Inline values (sub-project 9 Task 46, plan decision P6): what a personal kernel key holds, kept
// in the `user` layer as it was sent. The server checks that the value is of its row's kind and
// within its row's bounds, and reads nothing else into it: an arrangement is the client's.
//
// - A `document` is a JSON object: only what JSON holds (no lone surrogate in a string or a key,
//   which Rust refuses when it decodes the layer's file; finite numbers), nested at most
//   `maxDepth` deep. Walked level by level, never recursively.
// - A `languageTag` is a well-formed BCP 47 tag that begins with a language, as fin-plugin-api's
//   `is_language_tag` reads it (`customise/names.rs`): its form only, never a list of languages,
//   and at most 64 bytes (its row's `maxBytes`, which for a tag counts the tag itself). The
//   grammar is fin-core's one (`canonical_language`), asked through fin-node's `analysisLanguage`,
//   which the server loads wherever a value is checked: there is no second grammar here to drift.
//   The shared vectors hold the bound and the two conditions asked before it (`customise-refs.test.ts`).
// - A document's size is its JSON indented by two spaces, in UTF-8, against the row's `maxBytes`:
//   the form the `user` layer's file holds it in (`settings-write.ts` `patchSection`), so the cap
//   bounds what a personal value takes of that shared file. Compact JSON would not: indentation
//   can multiply a deeply nested value many times over. The measure is contracts'
//   `inlineValueBytes`, which a client calls too, so it is not kept here.

import type { KernelKey } from "@finisher/core-types";
import { analysisLanguage } from "@finisher/fin-node";

/** An inline key's type, as the kernel table carries it. */
export type InlineType = Extract<KernelKey["type"], { readonly shape: "inline" }>;

/** A lone UTF-16 surrogate: what Rust refuses when it decodes the JSON. */
export const LONE_SURROGATE = /[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]/;

/** The longest language tag, in bytes: fin-plugin-api's `LANGUAGE_TAG_MAX_BYTES`, which the row's `maxBytes` carries (pinned by the shared vectors and `customise-refs.test.ts`). */
const LANGUAGE_TAG_MAX_BYTES = 64;

/**
 * A well-formed language tag that names a language (`pt-BR`, `sr-Latn-RS`), in any case: never
 * private-use-only (`x-...`) or an `i-...` legacy tag, and a variant or an extension singleton once.
 * fin-plugin-api's `is_language_tag`, condition by condition: the bound, a first subtag of two
 * characters or more, nothing around the tag, then fin-core's grammar.
 */
export function isLanguageTag(s: string): boolean {
  // Only the characters a tag is made of: its length is then its bytes, nothing surrounds it (the
  // grammar trims what it is given), and the native call is handed nothing else.
  if (s.length > LANGUAGE_TAG_MAX_BYTES || !/^[A-Za-z0-9-]+$/.test(s)) return false;
  // The first subtag is a language: `x-...` and `i-...` are refused.
  if ((s.split("-", 1)[0] as string).length < 2) return false;
  try {
    analysisLanguage(s);
    return true;
  } catch {
    // The grammar's refusal (`INVALID_REQUEST {field: language}`); anything else thrown is no tag either.
    return false;
  }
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
