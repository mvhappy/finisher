// fin-plugin-api's reference grammar, ported to one place (8I Task 8 re-review): a plugin id
// (`manifest/id.rs` `PluginId::parse`), a qualified content id (`content_ref.rs`
// `ContentRef::parse`), a content name (`is_content_name`), a ref of an alias kind
// (`customise/names.rs` `check_ref`), an alias (`check_alias`) and what reads as a path
// (`looks_like_path`). `customise-refs.test.ts` pins it against the Rust cases; a change there is a
// change here.

import type { AliasKind } from "@finisher/core-types";

/** Windows device names (`manifest/id.rs` `RESERVED_DEVICE_NAMES`): never a plugin id's segment. */
export const RESERVED_DEVICE_NAMES: ReadonlySet<string> = new Set(["con", "prn", "aux", "nul", ...[1, 2, 3, 4, 5, 6, 7, 8, 9].flatMap((n) => [`com${n}`, `lpt${n}`])]);

/** The kernel's own qualifier per kind (`AliasKind::kernel_prefix`): caption presets are `preset:<name>`. */
const KERNEL_PREFIX: Partial<Record<AliasKind, string>> = { captionStyle: "preset:" };

/** 1 to 64 of `[a-z0-9-]`, starting with a letter or digit. */
export function isContentName(s: string): boolean {
  return /^[a-z0-9][a-z0-9-]{0,63}$/.test(s);
}

/** A segment of a plugin id: 2 to `maxRest + 1` of `[a-z0-9-]`, a letter or digit first, no `--`, no trailing `-`, no device name. */
function segmentOk(s: string, maxRest: number): boolean {
  return s.length >= 2 && s.length <= maxRest + 1 && /^[a-z0-9][a-z0-9-]*$/.test(s) && !s.includes("--") && !s.endsWith("-") && !RESERVED_DEVICE_NAMES.has(s.toLowerCase());
}

/** `@<publisher>/<name>`. */
export function isPluginId(s: string): boolean {
  if (!s.startsWith("@")) return false;
  const rest = s.slice(1);
  const slash = rest.indexOf("/");
  return slash >= 0 && segmentOk(rest.slice(0, slash), 38) && segmentOk(rest.slice(slash + 1), 63);
}

/** `@<publisher>/<pack>:<name>`. */
export function isQualifiedRef(s: string): boolean {
  if (!s.startsWith("@")) return false;
  const colon = s.indexOf(":");
  return colon > 0 && isPluginId(s.slice(0, colon)) && isContentName(s.slice(colon + 1));
}

/** A ref of `kind`: qualified, a bare content name, or the kernel's prefixed name of that kind. */
export function refOk(kind: AliasKind, s: string): boolean {
  if (isQualifiedRef(s) || isContentName(s)) return true;
  const prefix = KERNEL_PREFIX[kind];
  return prefix !== undefined && s.startsWith(prefix) && isContentName(s.slice(prefix.length));
}

/** `names.<kind>.<short> = target`: a short content name to a ref of `kind` that is not a bare name. */
export function aliasOk(kind: AliasKind, short: string, target: unknown): boolean {
  return isContentName(short) && typeof target === "string" && refOk(kind, target) && !isContentName(target);
}

/** What fin-plugin-api calls a path in a ref (`looks_like_path`: a string starting with `@` never is). */
export function refLooksLikePath(s: string): boolean {
  return !s.startsWith("@") && (s.includes("/") || s.includes("\\") || s.startsWith(".") || s.startsWith("~") || /^[A-Za-z]:/.test(s));
}
