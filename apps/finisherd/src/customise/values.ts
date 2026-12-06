// Whether a layer's value is what its key takes (8I Task 8 reviews; plugins-first-class §3.12, §4.3).
// Pure, and never recursive: a value is checked one level deep against its key's shape, so a value
// nested past any shape (a 12,000-deep array in a project file) is refused, never walked.
//
// - **A kernel key's value** is checked as fin-plugin-api's `check_value` checks it, at every layer
//   and for a `managed` lock: refs by its grammar (`refs.ts`, ASCII only, so no lone surrogate),
//   ref lists each once, a provider's qualified contribution id, or exactly `{provider, model}`
//   for generation with a non-empty model that holds no lone surrogate; an inline value (a
//   personal key's, sub-project 9 Task 46) by its kind and depth (`inline.ts`, which asks
//   fin-core's language grammar through the native module).
// - **A plugin's own setting** is checked against its declaration at every layer, as fin-plugin-api
//   checks its default (`validate/customise.rs` `default_ok`, which has no binding here): `bool`;
//   `int` a safe integer, `number` a finite one, each within `min`/`max`; `string` at most
//   `maxLength` characters (Unicode scalar values) and no lone surrogate (Rust refuses one when it
//   decodes); `enum` one of `values`; `secretRef` a non-empty string. Task 10's write-side check
//   (`customise.set`) is this one too. **One difference stays:** the resolver sees parsed values,
//   not their spelling, so `1.0` and `1e0` pass as an `int` here while Rust's `as_i64` refuses them;
//   the value is the same integer, so nothing resolves differently.
// - **A project-layer value is never a path** (§4.3): a ref is refused unless it is one (so a path is
//   never a valid ref); a free `string` setting that reads as a path (`/`, `\`, a leading `.` or
//   `~`, a drive letter) is refused at the project layer; a declared `enum` value is admitted by the
//   declaration check above.

import { CUSTOMISE_VALUE_JSON_MAX, inlineValueBytes } from "@finisher/contracts";
import type { AliasKind, KernelKey, SettingContribution } from "@finisher/core-types";
import { inlineOk, LONE_SURROGATE } from "./inline.ts";
import { isQualifiedRef, refLooksLikePath, refOk } from "./refs.ts";

/**
 * Longer as JSON than `customise.get` carries a value (`CUSTOMISE_VALUE_JSON_MAX`): ignored
 * `tooLarge` at its own layer, by the resolver and the snapshot alike (T10 reviews). Asked only
 * after the value's shape is checked (`kernelValueProblem`, `settingValueOk`, never recursive); a
 * value that cannot be measured counts as too large, never as a failed read.
 */
export function valueTooLarge(v: unknown): boolean {
  try {
    return (JSON.stringify(v) ?? "").length > CUSTOMISE_VALUE_JSON_MAX;
  } catch {
    return true;
  }
}

/**
 * The bytes of kernel key `row`'s value as its row's cap counts them, with the cap, when the row
 * has one counted this way: an inline document's (contracts' `inlineValueBytes`). A language
 * tag's bound is its own length, which its shape check asks (`isLanguageTag`).
 */
export function cappedBytes(row: KernelKey, v: unknown): { readonly size: number; readonly max: number } | undefined {
  return row.type.shape === "inline" && row.type.of === "document" ? { size: inlineValueBytes(v), max: row.type.maxBytes } : undefined;
}

/**
 * Whether kernel key `row`'s value is over what the key holds: longer than an answer carries
 * (`valueTooLarge`), or, for an inline document, more bytes than its row's cap. Asked after the shape.
 */
export function kernelValueTooLarge(row: KernelKey, v: unknown): boolean {
  const capped = cappedBytes(row, v);
  return valueTooLarge(v) || (capped !== undefined && capped.size > capped.max);
}

/** Why a value does not apply. */
export type ValueProblem = "invalidValue" | "pathValue";

/** Whether a free string reads as a filesystem path (no `@` exemption: a setting's string is no ref). */
export function pathLike(s: string): boolean {
  return s.includes("/") || s.includes("\\") || s.startsWith(".") || s.startsWith("~") || /^[A-Za-z]:/.test(s);
}

const textOk = (v: unknown): v is string => typeof v === "string" && !LONE_SURROGATE.test(v);

const inRange = (s: SettingContribution, x: number) => (s.min === undefined || x >= s.min) && (s.max === undefined || x <= s.max);

/** Whether `v` is of setting `s`'s type and within its bounds. */
export function settingValueOk(s: SettingContribution, v: unknown): boolean {
  switch (s.type) {
    case "bool":
      return typeof v === "boolean";
    case "int":
      return typeof v === "number" && Number.isSafeInteger(v) && inRange(s, v);
    case "number":
      return typeof v === "number" && Number.isFinite(v) && inRange(s, v);
    case "string":
      return textOk(v) && [...v].length <= (s.maxLength ?? 0);
    case "enum":
      return textOk(v) && (s.values ?? []).includes(v);
    case "secretRef":
      return textOk(v) && v.length > 0;
    default:
      return false;
  }
}

/** A ref of `kind`: refused as Rust refuses it (`pathValue` where it reads as a path, else `invalidValue`). */
const refProblem = (kind: AliasKind, v: unknown): ValueProblem | undefined => (typeof v !== "string" ? "invalidValue" : refOk(kind, v) ? undefined : refLooksLikePath(v) ? "pathValue" : "invalidValue");

const PROVIDER_GENERATE = "defaults.provider.generate:";

/**
 * A provider: its qualified contribution id `@publisher/pack:<local>`, never a bare name (decided
 * 2026-12-02: no kernel provider exists and bundled ones are qualified), as fin-plugin-api's
 * `check_value` reads it (`NotQualified`).
 */
const providerProblem = (v: unknown): ValueProblem | undefined => {
  const p = refProblem("provider", v);
  return p !== undefined ? p : isQualifiedRef(v as string) ? undefined : "invalidValue";
};

/**
 * What is wrong with kernel key `key`'s value (`row` its table row), as `check_value` reads it, at
 * any layer: a ref; a list of refs, each once; a provider ref, or exactly `{provider, model}` with
 * a non-empty model for `generate:<modality>` (a model id is the catalogue's spelling, `/` included).
 */
export function kernelValueProblem(row: KernelKey, key: string, v: unknown): ValueProblem | undefined {
  const type = row.type;
  switch (type.shape) {
    case "ref":
      return refProblem(type.of, v);
    case "refList": {
      if (!Array.isArray(v)) return "invalidValue";
      const seen = new Set<unknown>();
      for (const item of v) {
        const p = refProblem(type.of, item);
        if (p !== undefined) return p;
        if (seen.has(item)) return "invalidValue";
        seen.add(item);
      }
      return undefined;
    }
    case "provider": {
      if (!key.startsWith(PROVIDER_GENERATE)) return providerProblem(v);
      if (v === null || typeof v !== "object" || Array.isArray(v)) return "invalidValue";
      const keys = Object.keys(v);
      const pair = v as { provider?: unknown; model?: unknown };
      if (keys.length !== 2 || !textOk(pair.model) || pair.model === "") return "invalidValue";
      return providerProblem(pair.provider);
    }
    case "inline":
      return inlineOk(type, v) ? undefined : "invalidValue";
    default:
      return "invalidValue";
  }
}

/** What is wrong with a declared-valid setting value at the project layer: a free string that reads as a path. */
export function settingProjectProblem(s: SettingContribution, v: unknown): ValueProblem | undefined {
  return (s.type === "string" || s.type === "secretRef") && typeof v === "string" && pathLike(v) ? "pathValue" : undefined;
}
