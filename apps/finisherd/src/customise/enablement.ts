// Per-project enablement as an intersection (8I Task 11a; plugins-first-class §4.6 part 2, §4.7).
// Pure: the inputs are already read (`offered.ts` builds them from the snapshot, the plugin rows and
// the person's records). A plugin's contributions are offered in a project when every term admits
// it, checked in this order (fin-errors' `PluginNotEnabledBy`):
//
// 1. `server`: installed, enabled on the server and not revoked;
// 2. `managed`: `managed-settings.json`'s `customise.forbid.plugins` does not name it (an
//    unreadable `managed` forbids every plugin that did not come with the app, `sources.ts`);
// 3. `profile`: every switched-on profile's `only` admits it and its `except` does not (a profile
//    whose pin no longer matches applies nothing);
// 4. `projectFile`: a trusted `finisher.customise.json` does not `disable` it, and the profile the
//    file names admits it (the project speaking, so it is this term, with the profile's id);
// 5. `person`: the person has not switched it off for the project (`plugin.project.set`).
//
// Every term only narrows what is offered: commands, content and analyzers. **None of them is
// read for hooks here**: a profile or a project file never stops a hook; a person's per-project off
// and `managed` stop them through `hook-stops.ts` (Task 11b). Pins are never read or written here.
//
// **Without a project** (Task 11b) a call is narrowed by the server's switch and `managed` alone
// (`serverInputOf`): profiles, a project file and a person's records are a project's terms.
//
// **A kind `managed` forbids** (`forbid.kinds`, Task 11c; fc §4.2) is served from no pack, bundled
// and `@local` included, with or without a project (`kindForbidden`): each surface asks for its
// kind (`offered.ts` `offeredKind`, `check(…, kind)`). It does not make a plugin unoffered: its
// other kinds still are. An entry lists `{by: managed, kind}` for each forbidden kind the plugin
// contributes, after its own terms; `offered` follows the terms without a kind.

import type { PluginFilter } from "@finisher/core-types";
import type { PluginNotEnabledBy } from "@finisher/contracts/errors";
import { findProfile } from "./packs.ts";
import type { Snapshot } from "./types.ts";
import type { PersonSwitch } from "../plugins/project-store.ts";

export type OfferTerm = PluginNotEnabledBy;

/** A plugin row as enablement reads it. */
export interface OfferRow {
  readonly id: string;
  readonly enabled: boolean;
  readonly state: string;
}

/** A profile's plugin list. */
export interface ProfileFilter {
  readonly id: string;
  readonly plugins: PluginFilter;
}

export interface EnablementInput {
  readonly rows: ReadonlyArray<OfferRow>;
  /** `managed`'s `forbid.plugins`: ids or `@publisher/*`. */
  readonly forbidden?: ReadonlyArray<string>;
  /** `managed`'s `forbid.kinds` (Task 11c). */
  readonly forbiddenKinds?: ReadonlyArray<string>;
  /** The contribution kinds each plugin's manifest contributes (the kinds its entry lists). */
  readonly kindsOf?: ReadonlyMap<string, ReadonlyArray<string>>;
  /** The switched-on profiles that narrow, in the person's order. */
  readonly profiles: ReadonlyArray<ProfileFilter>;
  /** The trusted project file's terms; absent while it does not apply. */
  readonly projectFile?: { readonly disable?: ReadonlyArray<string>; readonly profile?: ProfileFilter };
  readonly person: ReadonlyArray<PersonSwitch>;
}

/** One term that keeps a plugin out; `profileId` names the profile whose list did; `kind`, the one kind `managed` forbids (the rest is offered). */
export interface Narrowed {
  readonly by: OfferTerm;
  readonly profileId?: string;
  readonly kind?: string;
}

/** A plugin as one project sees it. */
export interface Offer {
  readonly id: string;
  readonly offered: boolean;
  /** Every term that narrowed it, in the order checked. */
  readonly narrowedBy: ReadonlyArray<Narrowed>;
  /** The person's own record, when there is one. */
  readonly person?: { readonly enabled: boolean; readonly setBy: string; readonly setAt: number };
}

/** Whether an entry of a plugin list (`@publisher/*` or a plugin id) names `id`. */
export function namesPlugin(entry: string, id: string): boolean {
  if (entry.endsWith("/*")) return id.startsWith(entry.slice(0, -1));
  return entry === id;
}

/** Whether a profile's list admits `id`: in `only` when it has one, never in `except`. */
export function admits(filter: PluginFilter, id: string): boolean {
  if (filter.only != null && !filter.only.some((e) => namesPlugin(e, id))) return false;
  return !(filter.except ?? []).some((e) => namesPlugin(e, id));
}

/** Each installed plugin's offer, by id. */
export function enablementOf(input: EnablementInput): ReadonlyMap<string, Offer> {
  const people = new Map(input.person.map((p) => [p.pluginId, p]));
  const out = new Map<string, Offer>();
  for (const r of input.rows) {
    const narrowed: Narrowed[] = [];
    if (!r.enabled || r.state === "revoked") narrowed.push({ by: "server" });
    if ((input.forbidden ?? []).some((e) => namesPlugin(e, r.id))) narrowed.push({ by: "managed" });
    for (const p of input.profiles) if (!admits(p.plugins, r.id)) narrowed.push({ by: "profile", profileId: p.id });
    const file = input.projectFile;
    if (file?.disable?.includes(r.id) === true) narrowed.push({ by: "projectFile" });
    if (file?.profile !== undefined && !admits(file.profile.plugins, r.id)) narrowed.push({ by: "projectFile", profileId: file.profile.id });
    const mine = people.get(r.id);
    if (mine?.enabled === false) narrowed.push({ by: "person" });
    const whole = narrowed.length === 0;
    for (const kind of input.kindsOf?.get(r.id) ?? []) if ((input.forbiddenKinds ?? []).includes(kind)) narrowed.push({ by: "managed", kind });
    out.set(r.id, {
      id: r.id,
      offered: whole,
      narrowedBy: narrowed,
      ...(mine === undefined ? {} : { person: { enabled: mine.enabled, setBy: mine.by, setAt: mine.at } }),
    });
  }
  return out;
}

/** Whether `managed` forbids contribution kind `kind` (a ContributionKind key: `commands`, `captionStyles`, …); an unreadable file forbids none. */
export function kindForbidden(snapshot: Pick<Snapshot, "managed">, kind: string): boolean {
  const m = snapshot.managed;
  return m.unreadable !== true && (m.forbid?.kinds ?? []).includes(kind);
}

/**
 * Whether `managed` keeps `pluginId`'s contributions of `kind` from a surface served without an
 * offer (font catalogs, the agents' pack content): the kind, or the plugin itself, forbidden. An
 * unreadable file forbids neither here.
 */
export function managedForbids(managed: Snapshot["managed"], kind: string, pluginId: string): boolean {
  return kindForbidden({ managed }, kind) || (managed.unreadable !== true && (managed.forbid?.plugins ?? []).some((e) => namesPlugin(e, pluginId)));
}

/** `managed`'s kind terms over the snapshot's packs and its switched-off or revoked plugins (`kindsOf` from each manifest). */
function kindTerms(snapshot: Snapshot): Pick<EnablementInput, "forbiddenKinds" | "kindsOf"> {
  const kinds = snapshot.managed.unreadable === true ? undefined : snapshot.managed.forbid?.kinds;
  if (kinds === undefined || kinds.length === 0) return {};
  return { forbiddenKinds: kinds, kindsOf: new Map([...Object.entries(snapshot.offKinds ?? {}), ...snapshot.packs.map((p) => [p.id, p.kinds ?? []] as const)]) };
}

/** The profile `id` names, as a filter, when it is in reach and has a plugin list. */
function filterOf(snapshot: Snapshot, id: string): ProfileFilter | undefined {
  const plugins = findProfile(snapshot.packs, id)?.def.plugins;
  return plugins == null ? undefined : { id, plugins };
}

/**
 * The terms a snapshot holds: `managed`'s forbidden plugins, the switched-on profiles whose pin
 * still matches (`current`), and the project file while it is trusted (`project.trusted`), with
 * the profile it names.
 */
export function inputOf(snapshot: Snapshot, rows: ReadonlyArray<OfferRow>, person: ReadonlyArray<PersonSwitch>): EnablementInput {
  const forbidden = snapshot.managed.forbid?.plugins;
  const profiles = snapshot.activeProfiles.flatMap((a) => {
    const f = a.current ? filterOf(snapshot, a.id) : undefined;
    return f === undefined ? [] : [f];
  });
  const trusted = snapshot.project?.trusted ?? null;
  const named = trusted?.profile === undefined ? undefined : filterOf(snapshot, trusted.profile);
  const disable = trusted?.plugins?.disable;
  const projectFile = trusted === null ? undefined : { ...(disable === undefined ? {} : { disable }), ...(named === undefined ? {} : { profile: named }) };
  return { rows, ...(forbidden === undefined ? {} : { forbidden }), ...kindTerms(snapshot), profiles, ...(projectFile === undefined ? {} : { projectFile }), person };
}

/** The terms that apply where a call names no project: the server's switch and `managed` (module docs). */
export function serverInputOf(snapshot: Snapshot, rows: ReadonlyArray<OfferRow>): EnablementInput {
  const forbidden = snapshot.managed.forbid?.plugins;
  return { rows, ...(forbidden === undefined ? {} : { forbidden }), ...kindTerms(snapshot), profiles: [], person: [] };
}
