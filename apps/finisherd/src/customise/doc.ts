// The shapes a layer is read as (8I Decision 4, fc §4.2): a layer document `{values?, names?,
// profiles?}`, and `managed`'s `customise` key `{locks?, forbid?}`. Shapes only: which keys apply
// is the resolver's (an unknown key parses and is listed `ignored` there, a newer server's).
// Anything else throws, and the layer it came from applies nothing (`sources.ts`).

import type { CustomiseDoc } from "@finisher/core-types";
import type { ManagedDoc } from "./types.ts";

const isObject = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

function strings(v: unknown, at: string): string[] {
  if (!Array.isArray(v) || !v.every((x) => typeof x === "string")) throw new Error(`${at} is not a list of strings`);
  return v as string[];
}

function object(v: unknown, at: string): Record<string, unknown> {
  if (!isObject(v)) throw new Error(`${at} is not an object`);
  return v;
}

/** A layer document; `at` names it in the error. */
export function parseDoc(json: unknown, at: string): CustomiseDoc {
  const o = object(json, at);
  const out: { values?: Record<string, unknown>; names?: Record<string, Record<string, string>>; profiles?: { active: string[] } } = {};
  if (o.values !== undefined) out.values = { ...object(o.values, `${at}.values`) };
  if (o.names !== undefined) {
    const names: Record<string, Record<string, string>> = {};
    for (const [kind, map] of Object.entries(object(o.names, `${at}.names`))) {
      const m = object(map, `${at}.names.${kind}`);
      for (const [short, id] of Object.entries(m)) if (typeof id !== "string") throw new Error(`${at}.names.${kind}.${short} is not a string`);
      names[kind] = { ...(m as Record<string, string>) };
    }
    out.names = names;
  }
  // `profiles` without `active`, or with `active: null`, sets nothing (the next layer's list
  // applies); `active: []` is a real empty choice.
  if (o.profiles !== undefined) {
    const p = object(o.profiles, `${at}.profiles`);
    if (p.active !== undefined && p.active !== null) out.profiles = { active: [...strings(p.active, `${at}.profiles.active`)] };
  }
  return out;
}

/** `managed-settings.json`'s `customise` key: `locks` become locked values, `forbid` passes through. */
export function parseManaged(json: unknown): ManagedDoc {
  const o = object(json, "customise");
  const out: { values?: Record<string, unknown>; forbid?: { plugins?: string[]; kinds?: string[]; profiles?: string[] } } = {};
  if (o.locks !== undefined) out.values = { ...object(o.locks, "customise.locks") };
  if (o.forbid !== undefined) {
    const f = object(o.forbid, "customise.forbid");
    const forbid: { plugins?: string[]; kinds?: string[]; profiles?: string[] } = {};
    for (const k of ["plugins", "kinds", "profiles"] as const) if (f[k] !== undefined) forbid[k] = [...strings(f[k], `customise.forbid.${k}`)];
    out.forbid = forbid;
  }
  return out;
}
