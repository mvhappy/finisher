// What a short name means (plugins-first-class §4.4), steps 5 and 6, for the kinds 8J consumes
// from packs. 8J builds only these two: a name is the kernel's or the one bundled plugin's
// definition of it (step 5), else `NAME_UNQUALIFIED {kind, name, candidates}` (step 6). Steps
// 1–4 (a person's alias or own definition, a profile's alias, a trusted project's) are 8I's,
// which replaces this file with its resolver; the saved prompts' own order (owner settings over
// project over bundle, `saved-prompts.ts`) is steps 2, 4 and 5 already.
//
// - **A registry or developer plugin never gets a short name** by being installed: its
//   definition is reached by its qualified id only, so installing a pack that ships an `editor`
//   changes nothing about what `editor` means, and a second such pack cannot turn a working
//   name into an error. Install order is never an input.
// - **Two bundled definitions of one local name** are a build error (`bundledIndex`), never a
//   choice made at run time.
// - A **disabled** bundled pack's definitions resolve no short name ("no kernel fallback hides a
//   disabled pack", §2.5): the name is unqualified, its candidates spell the pack's ids.
import { finError } from "../../errors.ts";

/** A definition as the name steps see it. */
export interface Named {
  /** The qualified id, `@pub/pack:<local>`. */
  readonly id: string;
  /** The local name. */
  readonly name: string;
  /** The kernel's, or a bundled plugin's (step 5). */
  readonly bundled: boolean;
  /** Whether it may be used now (its pack enabled). */
  readonly enabled: boolean;
}

/** Whether `ref` is a qualified id (`@pub/pack:<local>`) rather than a short name. */
export const isQualified = (ref: string): boolean => ref.startsWith("@") && ref.includes(":");

/** The local name of a qualified id (the part after `:`), or `ref` itself. */
export const localOf = (ref: string): string => (isQualified(ref) ? ref.slice(ref.indexOf(":") + 1) : ref);

/** The pack of a qualified id (`@pub/pack`), or none for a short name. */
export const packOf = (ref: string): string | undefined => (isQualified(ref) ? ref.slice(0, ref.indexOf(":")) : undefined);

/**
 * The bundled definitions by local name (step 5's table), built once. Two with one local name
 * call `clash` (a build error: it throws).
 */
export function bundledIndex<T extends Named>(defs: readonly T[], clash: (name: string, ids: readonly string[]) => never): ReadonlyMap<string, T> {
  const out = new Map<string, T>();
  for (const d of defs) {
    if (!d.bundled) continue;
    const seen = out.get(d.name);
    if (seen !== undefined && seen.id !== d.id) clash(d.name, [seen.id, d.id].sort());
    out.set(d.name, d);
  }
  return out;
}

/**
 * Steps 5 and 6 for a short `name` of `kind`: the enabled bundled definition of it, else
 * `NAME_UNQUALIFIED` whose candidates are every installed definition's qualified id of that
 * local name (enabled or not, sorted).
 */
export function resolveShort<T extends Named>(kind: string, name: string, bundled: ReadonlyMap<string, T>, all: readonly T[]): T {
  const found = bundled.get(name);
  if (found !== undefined && found.enabled) return found;
  const candidates = [...new Set(all.filter((d) => d.name === name).map((d) => d.id))].sort();
  throw finError(
    "NAME_UNQUALIFIED",
    `no ${kind} is called ${name} without its pack`,
    { kind, name, candidates },
    candidates.length === 0 ? `name a ${kind} by its qualified id (@publisher/pack:${name})` : `name it qualified: ${candidates.join(", ")}`,
  );
}
