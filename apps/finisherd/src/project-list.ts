// `project.list` and the by-id half of `project.open` (arch D50, control-plane §9; #318).
//
// The list is the `app.db` index (`project-index.ts`) and the registry's open state, filtered
// by the caller's reach (`principal.projects`); the rule has no resolver, so the filter is here.
// A project not open is `available` when its folder's `finisher.project.json` still names it
// (read as the chain reads it, a few at a time; an open one is read only for a name not yet
// recorded); the name the file gives is shown, and recorded for when the folder cannot be
// read. Nothing is opened, nothing removed. The duration and the poster (#1148) are the ones
// recorded while the project was open (`project-poster.ts`); the list only hands the caller the
// poster's capability URL, when the cache still holds the frame. The URLs come from the tokens'
// poster budget: the newest `postersAList` projects with a poster get one, so every URL answered
// is live and stays so when the caller lists again; a longer list's older cards show the name.
import type { FinError, Principal, ProjectListEntry } from "@finisher/contracts";
import { Effect } from "effect";
import { projectFileIn } from "./chain/resolve.ts";
import { projectIdMoved, projectIdUnknown } from "./chain/fixes.ts";
import { requireAbsolute } from "./paths.ts";
import type { ProjectIndex } from "./project-index.ts";
import { posterUrl, type PosterUrlDeps } from "./project-poster.ts";
export { createProject } from "./project-place.ts";

type Guard = <A, R>(tag: string, self: Effect.Effect<A, FinError, R>) => Effect.Effect<A, FinError, R>;

/** Folders read at once by one list. */
const READS_AT_ONCE = 8;

export interface ProjectListDeps {
  readonly guard: Guard;
  readonly registry: { readonly listing: () => { index: ProjectIndex; live: (id: string) => boolean } | undefined };
  /** The posters' capability URLs. */
  readonly posters: PosterUrlDeps;
  /** The caller: the list is its reach, and the URLs are minted for it. */
  readonly principalOf: (options: object) => Principal;
}

export function projectListHandlers({ guard, registry, posters, principalOf }: ProjectListDeps) {
  return {
    "project.list": (_req: object, options: object) => guard("project.list", listProjects(registry, principalOf(options), posters)),
  };
}

function listProjects(
  registry: ProjectListDeps["registry"],
  principal: Principal,
  posters: PosterUrlDeps,
): Effect.Effect<{ projects: ProjectListEntry[] }, FinError> {
  return Effect.gen(function* () {
    const listing = registry.listing();
    if (listing === undefined) return { projects: [] };
    const { index, live } = listing;
    const reach = principal.projects;
    const rows = index.list().filter((r) => reach === "*" || reach.includes(r.id));
    const drawn = rows.filter((r) => r.poster !== undefined).slice(0, posters.tokens.postersAList);
    const withPoster = new Set(drawn.map((r) => r.id));
    const projects = yield* Effect.forEach(
      rows,
      (r) =>
        Effect.promise(async (): Promise<ProjectListEntry> => {
          // `open`: an engine runs now (one closed here is not open, whatever reopens it later).
          const open = live(r.id);
          const file = open && r.name !== undefined ? undefined : await projectFileIn(r.dir);
          const available = open || file?.id === r.id;
          const name = file?.id === r.id && file.name !== undefined ? file.name : r.name;
          if (name !== undefined && name !== r.name) index.setName(r.id, name);
          const poster = r.poster === undefined || !withPoster.has(r.id) ? undefined : await posterUrl(posters, principal, r.poster);
          const entry = { projectId: r.id, ...(name === undefined ? {} : { name }), open, available, lastOpenedAt: r.lastOpened, dir: r.dir };
          return { ...entry, ...(poster === undefined ? {} : { poster }), ...(r.duration === undefined ? {} : { duration: r.duration }) };
        }),
      { concurrency: READS_AT_ONCE },
    );
    return { projects };
  });
}

/**
 * A by-id open's own refusals (#318): its folder was resolved and checked, so a project the
 * store or the registry then does not find there (the folder changed or went; their answers
 * name it) is told as `projectIdMoved`, naming no folder.
 */
export function byIdAnswer<A, R>(projectId: string | undefined, self: Effect.Effect<A, FinError, R>): Effect.Effect<A, FinError, R> {
  if (projectId === undefined) return self;
  return Effect.mapError(self, (e) => (e.code === "PROJECT_NOT_FOUND" ? projectIdMoved(projectId) : e));
}

/**
 * The folder `project.open` opens: the resolved `dir`, by folder or by id. By id the chain
 * resolved the recorded folder (none for an unknown id) and `openedProject` only when that
 * folder still names the project.
 */
export function openTarget(dir: string | undefined, projectId: string | undefined, openedProject: string | undefined): Effect.Effect<string, FinError> {
  if (projectId === undefined) return requireAbsolute("dir", dir ?? "");
  if (dir === undefined) return Effect.fail(projectIdUnknown(projectId));
  if (openedProject !== projectId) return Effect.fail(projectIdMoved(projectId));
  return Effect.succeed(dir);
}
