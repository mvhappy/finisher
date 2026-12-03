// What a project offers (8I Task 11a; plugins-first-class §4.6): the enablement intersection
// (`enablement.ts`) over the project's snapshot (`sources.ts`: `managed`, the switched-on profiles,
// the trusted project file), the plugin rows and the person's own records (`plugins/project-store.ts`).
// The commands (`plugin.commands`, `plugin.command.run`), content (`plugin.content.get`, a pack
// template) and analyzers (`analysis/choose.ts`) of a project ask here; hooks never do.
//
// **Where the project file is read** (`Where`): a call that resolves `projectReach` reads it from
// the folder the chain captured (`{captured}`, `RuleFacts.projectDirs`); none captured, none read.
// A call that resolves the open project (`project`: a command run, a render's pack template, an
// analysis) reads it from the open folder (`"open"`, `dirOf`); not open, none read. A file not read
// narrows nothing (it is not a guard, §4.6 part 3).
//
// **Without a project** (Task 11b): `forProject(undefined, …)` is the server-wide offer, `managed`'s
// `forbid.plugins` alone (`enablement.ts` `serverInputOf`); a call that names no project
// (`plugin.commands`, `plugin.content.get`, `media.templates`, an analysis of a library file) asks it,
// and a refusal is `PLUGIN_NOT_ENABLED_FOR_PROJECT {plugin, by: managed}` with no `projectId`.
//
// **A forbidden kind** (`managed`'s `forbid.kinds`, Task 11c) is asked by kind: `offeredKind(id,
// kind)` and `check(…, kind)` refuse every pack's (`{by: managed, kind}`), a person's own and
// one no row holds included, whatever else the plugin offers.
//
// **Stale recommendations:** each read that finds the project's folder tells `stale` (the project
// file's `pluginSuggestion` items, `reviews/suggestions.ts`), so the items a file made are
// superseded once its `customiseHash` is no longer trusted. A failure there is logged, never the
// read's: a review-store error does not fail a command run or a render.

import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError, toFinError } from "../errors.ts";
import { bareId } from "../plugins/offer-filter.ts";
import type { PersonSwitch } from "../plugins/project-store.ts";
import { enablementOf, inputOf, kindForbidden, type Offer, type OfferRow, serverInputOf } from "./enablement.ts";
import type { BuildAt, Built } from "./sources.ts";
import type { ProjectFileSuggestions } from "../reviews/suggestions.ts";
import type { ProjectFiles } from "./project-file.ts";
import type { Snapshot } from "./types.ts";

export interface EnablementDeps {
  readonly sources: { build(projectId?: string, at?: BuildAt): Promise<Built> };
  /** Every installed plugin. */
  readonly rows: () => ReadonlyArray<OfferRow>;
  readonly people: { rows(projectId: string): ReadonlyArray<PersonSwitch> };
  /** The project's open folder (`"open"`). */
  readonly dirOf?: (projectId: string) => string | undefined;
  /** The project file's recommendations against its trust now (read from `dir`). */
  readonly stale?: (projectId: string, dir: string, snapshot: Snapshot) => void;
  /** Where a failure that is not the read's goes (`stale`). */
  readonly log?: (message: string) => void;
}

/** Where a project file is read from: the folder the chain captured (none: not read), or the open folder. */
export type Where = { readonly captured: string | undefined } | "open";

/** One project's offer (`projectId` absent: the server-wide one). */
export interface ProjectOffer {
  readonly projectId?: string;
  /** Every installed plugin's entry, by id. */
  readonly all: () => ReadonlyArray<Offer>;
  readonly get: (pluginId: string) => Offer | undefined;
  /** Whether `pluginId`'s contributions are offered (a plugin no row holds is not narrowed here). */
  readonly offered: (pluginId: string) => boolean;
  /** Whether `managed` forbids contribution kind `kind` (Task 11c). */
  readonly kindForbidden: (kind: string) => boolean;
  /** Whether `pluginId`'s contributions of `kind` are offered: the kind not forbidden, and the plugin offered. */
  readonly offeredKind: (pluginId: string, kind: string) => boolean;
}

/** Why a project (none: the server) refuses a plugin's call: a term of the project's narrows it (the server's switch is the surface's to answer). */
export function refusal(projectId: string | undefined, offer: Offer | undefined): FinError | undefined {
  return offer === undefined || offer.offered || offer.narrowedBy.some((n) => n.by === "server") ? undefined : notEnabled(projectId, offer);
}

/** `PLUGIN_NOT_ENABLED_FOR_PROJECT {plugin, projectId?, by: managed, kind}`: `managed` forbids `kind` (Task 11c). */
export function kindRefused(projectId: string | undefined, pluginId: string, kind: string): FinError {
  const where = projectId === undefined ? "on this server" : "for this project";
  return finError(
    "PLUGIN_NOT_ENABLED_FOR_PROJECT",
    `${pluginId}'s ${kind} are not served ${where} (managed)`,
    { plugin: pluginId, ...(projectId === undefined ? {} : { projectId }), by: "managed", kind },
    `managed-settings.json forbids the ${kind} kind: ask whoever manages this machine`,
  );
}

/** `PLUGIN_NOT_ENABLED_FOR_PROJECT {plugin, projectId?, by}`: the first term that narrowed it. */
export function notEnabled(projectId: string | undefined, offer: Offer): FinError {
  const by = offer.narrowedBy.find((n) => n.kind === undefined)?.by ?? "server";
  const fix =
    by === "person"
      ? `switch it on for the project: finisherd plugin project set ${projectId ?? "<projectId>"} ${offer.id} on`
      : by === "projectFile"
        ? "the project's finisher.customise.json disables it: edit the file, or trust it again without the entry"
        : by === "profile"
          ? "a switched-on profile leaves it out: switch the profile off, or change its plugin list"
          : by === "managed"
            ? "managed-settings.json forbids it: ask whoever manages this machine"
            : "an owner can enable it on the server";
  const where = projectId === undefined ? "on this server" : "for this project";
  return finError("PLUGIN_NOT_ENABLED_FOR_PROJECT", `${offer.id} is not enabled ${where} (${by})`, { plugin: offer.id, ...(projectId === undefined ? {} : { projectId }), by }, fix);
}

/** `EnablementDeps.stale` over the project file's trust: the items a file made, against the hash trusted now. */
export function staleRecommendations(rec: Pick<ProjectFileSuggestions, "stale">, files: Pick<ProjectFiles, "trustedHash">): NonNullable<EnablementDeps["stale"]> {
  return (projectId, dir, snapshot) => rec.stale(projectId, files.trustedHash(projectId, snapshot.packs, dir));
}

function offerOf(projectId: string | undefined, by: ReadonlyMap<string, Offer>, snapshot: Snapshot): ProjectOffer {
  const offered = (id: string) => by.get(bareId(id))?.offered !== false;
  return {
    ...(projectId === undefined ? {} : { projectId }),
    all: () => [...by.values()].sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0)),
    get: (id) => by.get(bareId(id)),
    offered,
    kindForbidden: (kind) => kindForbidden(snapshot, kind),
    offeredKind: (id, kind) => !kindForbidden(snapshot, kind) && offered(id),
  };
}

export class Enablement {
  readonly #d: EnablementDeps;

  constructor(d: EnablementDeps) {
    this.#d = d;
  }

  /** `projectId`'s offer, its project file read from `where`; without a project, the server-wide offer (module docs). */
  async forProject(projectId: string | undefined, where: Where): Promise<ProjectOffer> {
    if (projectId === undefined) {
      const { snapshot } = await this.#d.sources.build();
      return offerOf(undefined, enablementOf(serverInputOf(snapshot, this.#d.rows())), snapshot);
    }
    const folder = where === "open" ? this.#d.dirOf?.(projectId) : where.captured;
    const { snapshot } = await this.#d.sources.build(projectId, folder === undefined ? {} : { dir: folder });
    if (folder !== undefined) {
      try {
        this.#d.stale?.(projectId, folder, snapshot);
      } catch (e) {
        this.#d.log?.(`finisherd: the project file's recommendations of ${projectId} were not updated: ${e instanceof Error ? e.message : String(e)}`);
      }
    }
    return offerOf(projectId, enablementOf(inputOf(snapshot, this.#d.rows(), this.#d.people.rows(projectId))), snapshot);
  }

  /** The offer as an effect (a build that fails is the caller's error). */
  offer(projectId: string | undefined, where: Where): Effect.Effect<ProjectOffer, FinError> {
    return Effect.tryPromise({ try: () => this.forProject(projectId, where), catch: toFinError });
  }

  /**
   * Fails `PLUGIN_NOT_ENABLED_FOR_PROJECT` when a project's term keeps `pluginId` out of
   * `projectId`. The server's own switch is not answered here: each surface answers it with its
   * own code, as without a project (`PLUGIN_DISABLED`, `PLUGIN_REVOKED`, `PLUGIN_NOT_FOUND`).
   * With `kind`, a kind `managed` forbids is refused first, whoever's pack it is (Task 11c).
   */
  check(projectId: string | undefined, pluginId: string, where: Where, kind?: string): Effect.Effect<void, FinError> {
    return Effect.flatMap(this.offer(projectId, where), (o) => {
      const why = kind !== undefined && o.kindForbidden(kind) ? kindRefused(projectId, bareId(pluginId), kind) : refusal(projectId, o.get(pluginId));
      return why === undefined ? Effect.void : Effect.fail(why);
    });
  }
}
