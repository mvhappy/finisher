// Plugin suggestions as review items (5E plan Decision 11, the 8A Task 9b follow-up):
// `plugin.suggest` writes a `pluginSuggestion` item (`subject {pluginId}`, `title` the plugin id,
// `summary` the reason, `requestedBy` the suggester); installing the plugin supersedes its open
// suggestions. A pluginSuggestion does not count toward `REVIEW_LIMIT` (the store); its own cap
// is `MAX_SUGGESTIONS` per principal and project. A trusted project file's `recommend` makes the
// same items, requested by `system:projectFile` (8I Task 11a, `projectFileSuggestions`).
import type { ReviewItem } from "@finisher/contracts";
import { finError } from "../errors.ts";
import type { ReviewStore } from "./store.ts";

/** Open suggestions one principal may have for one project (8A review M2). */
export const MAX_SUGGESTIONS = 20;

const SYSTEM = "system:plugins";

/** What the plugin lifecycle needs of the reviews. */
export interface PluginSuggestions {
  /** Records (or answers the existing) suggestion of `pluginId` by `by` for the project; throws `FinError`. */
  suggest(req: { readonly pluginId: string; readonly projectId: string; readonly reason: string }, by: { readonly kind: string; readonly id: string }): { suggestionId: string };
  /** `pluginId` was installed: its open suggestions, in every project, become `superseded`. */
  installed(pluginId: string): void;
}

const subjectPlugin = (item: ReviewItem): unknown => (item.subject as { pluginId?: unknown } | undefined)?.pluginId;

export function pluginSuggestions(store: ReviewStore): PluginSuggestions {
  return {
    suggest: (req, by) => {
      const principal = `${by.kind}:${by.id}`;
      const mine = store.list(req.projectId, { kind: "pluginSuggestion" }).filter((i) => (i.state === "open" || i.state === "changesRequested") && i.requestedBy.principal === principal);
      const same = mine.find((i) => subjectPlugin(i) === req.pluginId);
      if (same !== undefined) return { suggestionId: same.id };
      if (mine.length >= MAX_SUGGESTIONS) {
        throw finError("TOO_MANY_SUGGESTIONS", `${by.kind} principals may have ${MAX_SUGGESTIONS} suggestions per project`, { limit: MAX_SUGGESTIONS }, "Wait for the owner to look at the ones you made.");
      }
      const item = store.open({
        projectId: req.projectId,
        kind: "pluginSuggestion",
        title: req.pluginId,
        summary: req.reason,
        requestedBy: { principal },
        subject: { pluginId: req.pluginId },
      });
      return { suggestionId: item.id };
    },
    installed: (pluginId) => {
      // One already closed meanwhile (`REVIEW_CLOSED`) does not stop the rest.
      for (const item of store.openOfKind("pluginSuggestion")) {
        if (subjectPlugin(item) !== pluginId) continue;
        try {
          store.setState(item.id, "superseded", SYSTEM);
        } catch {
          // closed under us
        }
      }
    },
  };
}

/** Who a project file's suggestions are requested by (fc §4.6: labelled as the project file's). */
export const PROJECT_FILE = "system:projectFile";
const PROJECT_FILE_REASON = "recommended by the project's finisher.customise.json";

/**
 * A trusted project file's `recommend` as review items (8I Task 11a, fc §4.6 part 3): recorded when
 * a person trusts the file (`agent.project.trust` with `expectedCustomiseHash`), never a plan.
 * Each item's subject keeps the `customiseHash` it was recorded under beside its `pluginId`, so the
 * items a file made are superseded once that hash is no longer trusted.
 */
export interface ProjectFileSuggestions {
  /**
   * The file trusted as `customiseHash` recommends `ids`: opens one item per plugin not installed
   * (`installed`) and not already recorded under this hash (in any state: a dismissed one stays
   * dismissed), and supersedes the open ones an earlier file made.
   */
  record(projectId: string, ids: ReadonlyArray<string>, customiseHash: string, installed: (id: string) => boolean): void;
  /** The project file's trusted hash now (`undefined`: it does not apply): supersedes the open items made under another. */
  stale(projectId: string, trustedHash: string | undefined): void;
}

const subjectHash = (item: ReviewItem): unknown => (item.subject as { customiseHash?: unknown } | undefined)?.customiseHash;

export function projectFileSuggestions(store: ReviewStore): ProjectFileSuggestions {
  const open = (projectId: string) => store.list(projectId, { kind: "pluginSuggestion" }).filter((i) => (i.state === "open" || i.state === "changesRequested") && i.requestedBy.principal === PROJECT_FILE);
  const supersede = (items: ReadonlyArray<ReviewItem>) => {
    for (const item of items) {
      try {
        store.setState(item.id, "superseded", SYSTEM);
      } catch {
        // closed under us
      }
    }
  };
  const stale = (projectId: string, trustedHash: string | undefined) => supersede(open(projectId).filter((i) => trustedHash === undefined || subjectHash(i) !== trustedHash));
  return {
    stale,
    record: (projectId, ids, customiseHash, installed) => {
      stale(projectId, customiseHash);
      const have = new Set(open(projectId).map(subjectPlugin));
      // Any item this file made, in any state: a person's decision on it stands until the file changes.
      const made = new Set(
        store
          .list(projectId, { kind: "pluginSuggestion" })
          .filter((i) => i.requestedBy.principal === PROJECT_FILE && subjectHash(i) === customiseHash)
          .map(subjectPlugin),
      );
      for (const id of new Set(ids)) {
        if (have.size >= MAX_SUGGESTIONS) break;
        if (have.has(id) || made.has(id) || installed(id)) continue;
        store.open({ projectId, kind: "pluginSuggestion", title: id, summary: PROJECT_FILE_REASON, requestedBy: { principal: PROJECT_FILE }, subject: { pluginId: id, customiseHash } });
        have.add(id);
      }
    },
  };
}

/**
 * `s` with each failure logged instead of thrown: the items are a by-product of a trust or a read,
 * so a review-store error never fails `agent.project.trust` (after its audit) or `agent.rules.list`.
 */
export function loggedSuggestions(s: ProjectFileSuggestions, log: (message: string) => void): ProjectFileSuggestions {
  const logged = (what: string, projectId: string, f: () => void) => {
    try {
      f();
    } catch (e) {
      log(`finisherd: the project file's recommendations of ${projectId} were not ${what}: ${e instanceof Error ? e.message : String(e)}`);
    }
  };
  return {
    record: (projectId, ids, customiseHash, installed) => logged("recorded", projectId, () => s.record(projectId, ids, customiseHash, installed)),
    stale: (projectId, trustedHash) => logged("updated", projectId, () => s.stale(projectId, trustedHash)),
  };
}
