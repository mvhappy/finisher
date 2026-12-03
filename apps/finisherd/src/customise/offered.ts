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
// **Stale recommendations:** each read that finds the project's folder tells `stale` (the project
// file's `pluginSuggestion` items, `reviews/suggestions.ts`), so the items a file made are
// superseded once its `customiseHash` is no longer trusted. A failure there is logged, never the
// read's: a review-store error does not fail a command run or a render.

import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError, toFinError } from "../errors.ts";
import { bareId } from "../plugins/offer-filter.ts";
import type { PersonSwitch } from "../plugins/project-store.ts";
import { enablementOf, inputOf, type Offer, type OfferRow } from "./enablement.ts";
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

/** One project's offer. */
export interface ProjectOffer {
  readonly projectId: string;
  /** Every installed plugin's entry, by id. */
  readonly all: () => ReadonlyArray<Offer>;
  readonly get: (pluginId: string) => Offer | undefined;
  /** Whether `pluginId`'s contributions are offered (a plugin no row holds is not narrowed here). */
  readonly offered: (pluginId: string) => boolean;
}

/** Why a project refuses a plugin's call: a term of the project's narrows it (the server's switch is the surface's to answer). */
export function refusal(projectId: string, offer: Offer | undefined): FinError | undefined {
  return offer === undefined || offer.offered || offer.narrowedBy.some((n) => n.by === "server") ? undefined : notEnabled(projectId, offer);
}

/** `PLUGIN_NOT_ENABLED_FOR_PROJECT {plugin, projectId, by}`: the first term that narrowed it. */
export function notEnabled(projectId: string, offer: Offer): FinError {
  const by = offer.narrowedBy[0]?.by ?? "server";
  const fix =
    by === "person"
      ? `switch it on for the project: finisherd plugin project ${projectId} ${offer.id} on`
      : by === "projectFile"
        ? "the project's finisher.customise.json disables it: edit the file, or trust it again without the entry"
        : by === "profile"
          ? "a switched-on profile leaves it out: switch the profile off, or change its plugin list"
          : by === "managed"
            ? "managed-settings.json forbids it: ask whoever manages this machine"
            : "an owner can enable it on the server";
  return finError("PLUGIN_NOT_ENABLED_FOR_PROJECT", `${offer.id} is not enabled for this project (${by})`, { plugin: offer.id, projectId, by }, fix);
}

/** `EnablementDeps.stale` over the project file's trust: the items a file made, against the hash trusted now. */
export function staleRecommendations(rec: Pick<ProjectFileSuggestions, "stale">, files: Pick<ProjectFiles, "trustedHash">): NonNullable<EnablementDeps["stale"]> {
  return (projectId, dir, snapshot) => rec.stale(projectId, files.trustedHash(projectId, snapshot.packs, dir));
}

export class Enablement {
  readonly #d: EnablementDeps;

  constructor(d: EnablementDeps) {
    this.#d = d;
  }

  /** `projectId`'s offer, its project file read from `where`. */
  async forProject(projectId: string, where: Where): Promise<ProjectOffer> {
    const folder = where === "open" ? this.#d.dirOf?.(projectId) : where.captured;
    const { snapshot } = await this.#d.sources.build(projectId, folder === undefined ? {} : { dir: folder });
    if (folder !== undefined) {
      try {
        this.#d.stale?.(projectId, folder, snapshot);
      } catch (e) {
        this.#d.log?.(`finisherd: the project file's recommendations of ${projectId} were not updated: ${e instanceof Error ? e.message : String(e)}`);
      }
    }
    const by = enablementOf(inputOf(snapshot, this.#d.rows(), this.#d.people.rows(projectId)));
    return {
      projectId,
      all: () => [...by.values()].sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0)),
      get: (id) => by.get(bareId(id)),
      offered: (id) => by.get(bareId(id))?.offered !== false,
    };
  }

  /** The offer as an effect (a build that fails is the caller's error). */
  offer(projectId: string, where: Where): Effect.Effect<ProjectOffer, FinError> {
    return Effect.tryPromise({ try: () => this.forProject(projectId, where), catch: toFinError });
  }

  /**
   * Fails `PLUGIN_NOT_ENABLED_FOR_PROJECT` when a project's term keeps `pluginId` out of
   * `projectId`. The server's own switch is not answered here: each surface answers it with its
   * own code, as without a project (`PLUGIN_DISABLED`, `PLUGIN_REVOKED`, `PLUGIN_NOT_FOUND`).
   */
  check(projectId: string, pluginId: string, where: Where): Effect.Effect<void, FinError> {
    return Effect.flatMap(this.offer(projectId, where), (o) => {
      const why = refusal(projectId, o.get(pluginId));
      return why === undefined ? Effect.void : Effect.fail(why);
    });
  }
}
