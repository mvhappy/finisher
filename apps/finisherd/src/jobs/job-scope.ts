// A job's crash-loop scope (8J Task 1, Decision 1; fc §6.5): one function the counter, the
// refusal at dispatch and the process stop all use. The job's project as `projectOfJob` reads
// it (a `media.look` job's `params.projectId` too: the warm key's project), else
// `library:<id>` for a library-only job (its `library`, else rights that reach no project and
// exactly the libraries named), else `SERVER_SCOPE` for a system job (no project, no library),
// whose loop is the plugin row's server-wide `crashLoop` state.
import { isJobRights, type JobView } from "@finisher/contracts";
import { projectOfJob } from "./kinds.ts";

/** The server-wide scope: a job with no project and no library. */
export const SERVER_SCOPE = "";
const LIBRARY = "library:";

/** `library:<id>` (several libraries: their ids sorted, joined by `,`). */
export const libraryScope = (ids: ReadonlyArray<string>): string => `${LIBRARY}${[...ids].sort().join(",")}`;

/** The library ids of a `library:` scope, or `undefined` for a project's or the server's. */
export function librariesOfScope(scope: string): readonly string[] | undefined {
  return scope.startsWith(LIBRARY) ? scope.slice(LIBRARY.length).split(",") : undefined;
}

/** The project of a scope, or `undefined` for a library's or the server's. */
export const projectOfScope = (scope: string): string | undefined => (scope === SERVER_SCOPE || scope.startsWith(LIBRARY) ? undefined : scope);

export function scopeOfJob(job: Pick<JobView, "project" | "params" | "library" | "rights">): string {
  const project = projectOfJob(job as JobView);
  if (project !== undefined) return project;
  if (job.library !== undefined) return libraryScope([job.library]);
  const r = job.rights;
  if (isJobRights(r) && Array.isArray(r.projects) && r.projects.length === 0 && Array.isArray(r.libraries) && r.libraries.length > 0) return libraryScope(r.libraries);
  return SERVER_SCOPE;
}

/** The details naming a scope in an error or an audit row: `projectId` or `libraryId`. */
export function scopeDetails(scope: string): { readonly projectId?: string; readonly libraryId?: string } {
  const project = projectOfScope(scope);
  if (project !== undefined) return { projectId: project };
  const libs = librariesOfScope(scope);
  return libs === undefined ? {} : { libraryId: libs.join(",") };
}
