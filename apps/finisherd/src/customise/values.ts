// Whether a layer's value is what its key takes (8I Task 8 review; plugins-first-class §3.12, §4.3).
// Pure, and never recursive: a value is checked one level deep against its key's shape, so a value
// nested past any shape (a 12,000-deep array in a project file) is refused, never walked.
//
// - **A plugin's own setting** is checked against its declaration at every layer, as fin-plugin-api
//   checks its default (`validate/customise.rs` `default_ok`, which has no binding here): `bool`;
//   `int` a safe integer, `number` a finite one, each within `min`/`max`; `string` at most
//   `maxLength` characters (Unicode scalar values); `enum` one of `values`; `secretRef` a non-empty
//   string. Task 10's write-side check (`customise.set`) is this one too.
// - **A project-layer value is never a path** (§4.3): a string that reads as one (`/`, `\`, a leading
//   `.` or `~`, a drive letter: fin-plugin-api `looks_like_path` without its `@` exemption) is
//   refused, except a well-formed qualified id `@publisher/pack:name` where the key takes a ref, and
//   a declared `enum` value (the declaration check above admits it).

import type { KernelKey, SettingContribution } from "@finisher/core-types";

/** Why a value does not apply. */
export type ValueProblem = "invalidValue" | "pathValue";

/** A qualified content id (fin-plugin-api `ContentRef::parse`: a plugin id, `:`, a content name). */
const QUALIFIED = /^@[a-z0-9][a-z0-9-]{1,38}\/[a-z0-9][a-z0-9-]{1,63}:[a-z0-9][a-z0-9-]{0,63}$/;
/** A plugin id's segment has no `--` and does not end with `-` (`manifest/id.rs` `segment_ok`). */
const isQualified = (s: string): boolean => QUALIFIED.test(s) && s.slice(1, s.indexOf(":")).split("/").every((seg) => !seg.includes("--") && !seg.endsWith("-"));

/** Whether a string reads as a filesystem path. */
export function pathLike(s: string): boolean {
  return s.includes("/") || s.includes("\\") || s.startsWith(".") || s.startsWith("~") || /^[A-Za-z]:/.test(s);
}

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
      return typeof v === "string" && [...v].length <= (s.maxLength ?? 0);
    case "enum":
      return typeof v === "string" && (s.values ?? []).includes(v);
    case "secretRef":
      return typeof v === "string" && v.length > 0;
    default:
      return false;
  }
}

/** A ref at the project layer: a qualified id passes, a path does not, a bare name is the name resolver's. */
const refProblem = (v: unknown): ValueProblem | undefined => (typeof v !== "string" ? "invalidValue" : isQualified(v) || !pathLike(v) ? undefined : "pathValue");

/** What is wrong with kernel key `row`'s value at the project layer, if anything (its shape, one level; a path). */
export function kernelProjectProblem(row: KernelKey, v: unknown): ValueProblem | undefined {
  switch (row.type.shape) {
    case "ref":
      return refProblem(v);
    case "refList":
      if (!Array.isArray(v)) return "invalidValue";
      for (const item of v) {
        const p = refProblem(item);
        if (p !== undefined) return p;
      }
      return undefined;
    case "provider": {
      if (typeof v === "string") return refProblem(v);
      if (v === null || typeof v !== "object" || Array.isArray(v)) return "invalidValue";
      // `{provider, model}`: a model id is the catalogue's own spelling (`openai/gpt-image-1`).
      const pair = v as { provider?: unknown; model?: unknown };
      return typeof pair.model !== "string" ? "invalidValue" : refProblem(pair.provider);
    }
    default:
      return "invalidValue";
  }
}

/** What is wrong with a declared-valid setting value at the project layer: a free string that reads as a path. */
export function settingProjectProblem(s: SettingContribution, v: unknown): ValueProblem | undefined {
  return (s.type === "string" || s.type === "secretRef") && typeof v === "string" && pathLike(v) ? "pathValue" : undefined;
}
