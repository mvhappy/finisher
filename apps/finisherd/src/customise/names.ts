// The name resolver and the provider default (8I Task 6; plugins-first-class §4.4, §4.5, §4.8).
// Pure over a `Snapshot`, as the value resolver is.
//
// A short name resolves in fc §4.4's six steps, and install order is never an input:
//   1. a person's alias, `local` → `user` → `server`;
//   2. a person's definition: `@local/user:<n>`, a saved prompt in `settings.json`, `@local/server:<n>`;
//   3. an alias from a switched-on profile, a later `profiles.active` entry winning;
//   4. a trusted project's alias (project-settable kinds only; the project file's own before the
//      profile it names), then the project's own definition (today its `prompts/*.json`);
//   5. the kernel's, or the one pack a bare name reaches (`shortName`: a bundled pack's);
//   6. `NAME_UNQUALIFIED {kind, name, candidates}`.
// So a person's alias or definition always beats a project's (owner answer 4), and an installed
// registry pack is reached only by its qualified id or an alias.

import type { FinError } from "@finisher/contracts";
import { ALIAS_KINDS } from "@finisher/contracts/customise-keys";
import type { AliasKind, CustomiseDoc } from "@finisher/core-types";
import { finError } from "../errors.ts";
import { findProfile, splitId } from "./packs.ts";
import { aliasOk } from "./refs.ts";
import { resolveValues } from "./resolve.ts";
import type { Audience, CustomiseLayer, Snapshot, SnapshotPack } from "./types.ts";

/** Which step answered: 0 a qualified id, 1–5 fc §4.4's steps. */
export type NameStep = 0 | 1 | 2 | 3 | 4 | 5;

export interface NameHit {
  /** The qualified id (a kernel definition, a saved prompt or a project prompt keeps its bare name). */
  readonly id: string;
  readonly step: NameStep;
  readonly layer?: CustomiseLayer;
  /** The profile whose alias answered (step 3, or a project-named profile at step 4). */
  readonly profile?: string;
}

const PERSON_ALIAS_LAYERS = ["local", "user", "server"] as const;

function kindRow(kind: AliasKind) {
  return ALIAS_KINDS.find((k) => k.kind === kind);
}

/** An alias of `kind` for `short` in `names`, own properties only (`constructor` is no alias). */
function aliasIn(names: CustomiseDoc["names"], kind: AliasKind, short: string): string | undefined {
  const map = names?.[kind];
  return map !== undefined && Object.hasOwn(map, short) ? map[short] : undefined;
}

const defines = (p: SnapshotPack, kind: AliasKind, local: string): boolean => p.definitions?.[kind]?.includes(local) === true;

/** Whether `id` (qualified, or a bare kernel name or prompt name) is defined in the snapshot. */
function exists(s: Snapshot, kind: AliasKind, id: string): boolean {
  const parts = splitId(id);
  if (parts !== undefined) return s.packs.some((p) => p.id === parts.owner && defines(p, kind, parts.local));
  if (s.kernelNames?.[kind]?.includes(id) === true) return true;
  return kind === "prompt" && (s.savedPrompts?.includes(id) === true || s.project?.prompts?.includes(id) === true);
}

/** The profiles that apply, later entries last (`current` only). */
function activeDefs(s: Snapshot) {
  return s.activeProfiles.flatMap((a) => {
    const found = a.current ? findProfile(s.packs, a.id) : undefined;
    return found === undefined ? [] : [{ id: a.id, ...found }];
  });
}

/** The qualified ids of the packs a bare name does not reach that define `local`: what step 6 lists. */
function candidates(s: Snapshot, kind: AliasKind, local: string): string[] {
  return s.packs
    .filter((p) => p.person !== true && p.shortName !== true && defines(p, kind, local))
    .map((p) => `${p.id}:${local}`)
    .sort();
}

function unqualified(kind: AliasKind, name: string, found: ReadonlyArray<string>): FinError {
  return finError(
    "NAME_UNQUALIFIED",
    found.length === 0 ? `nothing defines the ${kind} ${name}` : `${name} is not a ${kind} on its own: name one qualified`,
    { kind, name, candidates: [...found] },
    found.length === 0 ? `name a ${kind} by its qualified id (@publisher/name:<local>)` : `use one of ${found.join(", ")}, or set an alias`,
  );
}

/** An alias's answer: its target, checked to exist; a dangling alias is refused, never skipped. */
function viaAlias(s: Snapshot, kind: AliasKind, short: string, hit: NameHit): NameHit | FinError {
  if (exists(s, kind, hit.id)) return hit;
  return finError(
    "NAME_UNQUALIFIED",
    `the ${kind} alias ${short} names ${hit.id}, which nothing defines`,
    { kind, name: short, candidates: candidates(s, kind, short) },
    `set the alias ${short} again (${hit.layer ?? "its"} layer), or remove it`,
  );
}

/** Resolve `short` (or a qualified id, checked to exist) of `kind` for the snapshot's project. */
export function resolveName(s: Snapshot, kind: AliasKind, short: string): NameHit | FinError {
  if (splitId(short) !== undefined) return exists(s, kind, short) ? { id: short, step: 0 } : unqualified(kind, short, []);
  // 1. A person's alias, strongest person layer first.
  for (const layer of PERSON_ALIAS_LAYERS) {
    const id = aliasIn(s[layer]?.names, kind, short);
    if (id !== undefined) return viaAlias(s, kind, short, { id, step: 1, layer });
  }
  // 2. A person's own definition.
  const personal = (home: CustomiseLayer) => s.packs.find((p) => p.person === true && p.home === home && defines(p, kind, short));
  const userPack = personal("user");
  if (userPack !== undefined) return { id: `${userPack.id}:${short}`, step: 2, layer: "user" };
  if (kind === "prompt" && s.savedPrompts?.includes(short) === true) return { id: short, step: 2, layer: "user" };
  const serverPack = personal("server");
  if (serverPack !== undefined) return { id: `${serverPack.id}:${short}`, step: 2, layer: "server" };
  // 3. A switched-on profile's alias, the later entry winning.
  for (const p of activeDefs(s).reverse()) {
    const id = aliasIn(p.def.names, kind, short);
    if (id !== undefined) return viaAlias(s, kind, short, { id, step: 3, layer: p.layer, profile: p.id });
  }
  // 4. A trusted project file's alias of a project-settable kind (its own before its named
  // profile's), then the project's own definition (its prompts, under their own trust).
  for (const a of projectAliases(s, kind)) {
    const id = aliasIn(a.names, kind, short);
    // A target that is no ref of the kind (a path, a malformed id) is ignored: the next step answers.
    if (id !== undefined && aliasOk(kind, short, id)) return viaAlias(s, kind, short, { id, step: 4, layer: "project", ...(a.profile === undefined ? {} : { profile: a.profile }) });
  }
  if (kind === "prompt" && s.project?.prompts?.includes(short) === true) return { id: short, step: 4, layer: "project" };
  // 5. The kernel's, or the one pack a bare name reaches.
  if (s.kernelNames?.[kind]?.includes(short) === true) return { id: short, step: 5, layer: "kernel" };
  const reached = s.packs.filter((p) => p.shortName === true && defines(p, kind, short));
  if (reached.length === 1 && reached[0] !== undefined) return { id: `${reached[0].id}:${short}`, step: 5, layer: reached[0].home };
  // Two bundled definitions are a build error (`customise-names.test.ts` over the bundled tree);
  // should a snapshot hold two anyway, the name is not guessed.
  const found = [...reached.map((p) => `${p.id}:${short}`), ...candidates(s, kind, short)].sort();
  return unqualified(kind, short, found);
}

/** A trusted project file's alias maps for `kind`: its own, then its named profile's (project-settable kinds only). */
function projectAliases(s: Snapshot, kind: AliasKind): ReadonlyArray<{ names: CustomiseDoc["names"]; profile?: string }> {
  const trusted = s.project?.trusted;
  if (trusted === null || trusted === undefined || kindRow(kind)?.projectSettable !== true) return [];
  const named = trusted.profile === undefined ? undefined : findProfile(s.packs, trusted.profile);
  return [{ names: trusted.names }, ...(named === undefined || trusted.profile === undefined ? [] : [{ names: named.def.names, profile: trusted.profile }])];
}

export interface ProviderCandidate {
  /**
   * The provider's qualified contribution id, `@publisher/pack:<local>` (fin-plugin-api's key table
   * types a provider default as that ref; `analysis/choose.ts` `pickAnalyzer` matches the same named
   * form), never a plugin id.
   */
  readonly id: string;
  /** fc §2.3 "Fallback when a capability has several providers" (`plugins/provenance.ts` `fallback`): a bundled provider. */
  readonly fallback: boolean;
}

export interface ProviderChoice {
  /** `defaults.provider.<capability>`'s value (a contribution id, or `{provider: <that id>, model}` for generation), or the fallback's id. */
  readonly provider: unknown;
  readonly layer: CustomiseLayer;
}

/**
 * The provider for `capability` when a request names none (fc §4.5): `defaults.provider.<capability>`
 * of the strongest layer (a value that is no contribution id is ignored there, `values.ts`), else the one bundled candidate (the key table's named default where
 * several cover it), else `PROVIDER_AMBIGUOUS`; a single non-bundled candidate is still ambiguous.
 */
export function resolveProvider(s: Snapshot, capability: string, cands: ReadonlyArray<ProviderCandidate>): ProviderChoice | FinError {
  const key = `defaults.provider.${capability}`;
  const set = resolveValues(s, { keys: [key], audience: "person" }).values[key];
  if (set !== undefined && set.value !== null && set.layer !== "kernel") return { provider: set.value, layer: set.layer };
  const bundled = cands.filter((c) => c.fallback);
  if (bundled.length === 1 && bundled[0] !== undefined) return { provider: bundled[0].id, layer: "bundled" };
  // Several bundled providers: the one the kernel key table names as the capability's default.
  const named = set?.layer === "kernel" ? bundled.find((c) => c.id === set.value) : undefined;
  if (named !== undefined) return { provider: named.id, layer: "kernel" };
  const ids = cands.map((c) => c.id).sort();
  return finError(
    "PROVIDER_AMBIGUOUS",
    `no provider is chosen for ${capability}`,
    { capability, candidates: ids },
    ids.length === 0 ? `install a provider for ${capability}` : `set ${key} to one of ${ids.join(", ")}, or name one in the request`,
  );
}

export interface NameDefinition {
  readonly id: string;
  /** Its title's message key, where the pack gives one. */
  readonly title?: string;
  /** Where it is defined (a person's view only). */
  readonly layer?: CustomiseLayer;
}

export interface ShortName {
  readonly name: string;
  readonly resolves: NameHit | { readonly candidates: ReadonlyArray<string> };
}

export interface NameListing {
  readonly definitions: ReadonlyArray<NameDefinition>;
  /** How each short name in reach resolves (a person's view only). */
  readonly shorts?: ReadonlyArray<ShortName>;
}

/**
 * `customise.names {kind}` for an alias kind: every definition of `kind` in reach and how each
 * short name resolves. An agent sees only kinds it can use in a command, as ids and titles, with
 * no layer and no alias provenance. Effects and LUTs, which fc §4.8 also lists for agents, have
 * no alias kind and no short-name step here: Task 10 lists them from their own registries.
 */
export function listNames(s: Snapshot, kind: AliasKind, audience: Audience): NameListing {
  if (audience === "agent" && kindRow(kind)?.agentVisible !== true) return { definitions: [] };
  const defs: NameDefinition[] = [];
  for (const name of s.kernelNames?.[kind] ?? []) defs.push({ id: name, layer: "kernel" });
  for (const p of s.packs) {
    for (const local of p.definitions?.[kind] ?? []) {
      const title = p.titles?.[kind]?.[local];
      defs.push({ id: `${p.id}:${local}`, ...(title === undefined ? {} : { title }), layer: p.home });
    }
  }
  if (kind === "prompt") {
    for (const name of s.savedPrompts ?? []) defs.push({ id: name, layer: "user" });
    for (const name of s.project?.prompts ?? []) defs.push({ id: name, layer: "project" });
  }
  if (audience === "agent") return { definitions: defs.map((d) => (d.title === undefined ? { id: d.id } : { id: d.id, title: d.title })) };
  const shorts = new Set<string>();
  for (const d of defs) shorts.add(splitId(d.id)?.local ?? d.id);
  for (const layer of PERSON_ALIAS_LAYERS) for (const n of Object.keys(s[layer]?.names?.[kind] ?? {})) shorts.add(n);
  for (const p of activeDefs(s)) for (const n of Object.keys(p.def.names?.[kind] ?? {})) shorts.add(n);
  // An ignored project alias (a target that is no ref of the kind) names nothing of its own.
  for (const a of projectAliases(s, kind)) for (const [n, target] of Object.entries(a.names?.[kind] ?? {})) if (aliasOk(kind, n, target)) shorts.add(n);
  const listing: ShortName[] = [...shorts].sort().map((name) => {
    const r = resolveName(s, kind, name);
    return { name, resolves: "code" in r ? { candidates: (r.details as { candidates?: string[] }).candidates ?? [] } : r };
  });
  return { definitions: defs, shorts: listing };
}
