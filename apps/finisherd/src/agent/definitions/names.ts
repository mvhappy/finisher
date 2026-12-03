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
// - **Two definitions of one local name that may take a short name** (the host's, a bundled
//   pack's: `PackDefinition.shortName`, from `provenance.ts`) are a build error (`shortIndex`),
//   never a choice made at run time.
// - A **disabled** pack's definitions are not listed (`PackContent`), so they resolve nothing
//   ("no kernel fallback hides a disabled pack", §2.5).
import { finError } from "../../errors.ts";

/** A definition as the name steps see it. */
export interface Named {
  /** The qualified id, `@pub/pack:<local>`. */
  readonly id: string;
  /** The local name. */
  readonly local: string;
  /** Whether a bare name may reach it (step 5): the kernel's, or a bundled plugin's. */
  readonly shortName: boolean;
}

/** Whether `ref` is a qualified id (`@pub/pack:<local>`) rather than a short name. */
export const isQualified = (ref: string): boolean => ref.startsWith("@") && ref.includes(":");

/** The local name of a qualified id (the part after `:`), or `ref` itself. */
export const localOf = (ref: string): string => (isQualified(ref) ? ref.slice(ref.indexOf(":") + 1) : ref);

/** The pack of a qualified id (`@pub/pack`), or none for a short name. */
export const packOf = (ref: string): string | undefined => (isQualified(ref) ? ref.slice(0, ref.indexOf(":")) : undefined);

/**
 * The definitions a short name may reach, by local name (step 5's table). Two with one local
 * name call `clash` (a build error: it throws).
 */
export function shortIndex<T extends Named>(defs: readonly T[], clash: (name: string, ids: readonly string[]) => never): ReadonlyMap<string, T> {
  const out = new Map<string, T>();
  for (const d of defs) {
    if (!d.shortName) continue;
    const seen = out.get(d.local);
    if (seen !== undefined && seen.id !== d.id) clash(d.local, [seen.id, d.id].sort());
    out.set(d.local, d);
  }
  return out;
}

/**
 * Steps 5 and 6 for a short `name` of `kind`: the one definition a short name reaches, else
 * `NAME_UNQUALIFIED` whose candidates are every enabled pack's qualified id of that local name
 * (sorted); with none, the fix names a disabled bundled pack that holds it (`heldOff`).
 */
export function resolveShort<T extends Named>(kind: string, name: string, short: ReadonlyMap<string, T>, all: readonly T[], heldOff: (name: string) => readonly string[] = () => []): T {
  const found = short.get(name);
  if (found !== undefined) return found;
  const candidates = [...new Set(all.filter((d) => d.local === name).map((d) => d.id))].sort();
  throw unqualified(kind, name, candidates, candidates.length === 0 ? heldOff(name) : []);
}

/**
 * `NAME_UNQUALIFIED {kind, name, candidates}` (step 6). With no candidate and a disabled pack that
 * would serve the bare name (`off`: bundled packs installed but off, from the installed rows,
 * `PackContent.heldOff`), the fix names that pack to enable: no kernel fallback hides a disabled
 * pack (fc §2.5, P0 Decision 8).
 */
export function unqualified(kind: string, name: string, candidates: readonly string[], off: readonly string[] = []) {
  const fix =
    candidates.length > 0
      ? `name it qualified: ${candidates.join(", ")}`
      : off.length > 0
        ? `an owner can enable ${off.join(" or ")} (fin plugin enable ${off[0]}), or name a ${kind} by its qualified id`
        : `name a ${kind} by its qualified id (@publisher/pack:${name})`;
  return finError("NAME_UNQUALIFIED", `no ${kind} is called ${name} without its pack`, { kind, name, candidates: [...candidates] }, fix);
}
