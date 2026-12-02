// What a stage job's end does to its rows (plan 5D Decision 40), as a pure function of the
// job's view: items → `done`; item errors → `failed` with their code (`POISON_ITEM`
// permanently for this version); a whole failed job → `failed` for its items. A failure that
// says the library was unusable (`LIBRARY_OFFLINE`, `RESOURCE_STUCK`), and a job the pump
// cancelled because the library went offline or was paused, cost no attempt: the rows go back
// to pending (`stale` at the same version, attempts kept). So does an item whose file is not
// what the catalog says (`FILE_CHANGED`, `FILE_NOT_FOUND`, `FILE_CLOUD_ONLY`): the file is not
// to blame, and its directory is listed again (`rescanItems`), as for a hash. Except a file whose
// library has no folder on this machine (`FILE_NOT_FOUND {reason: "unmapped"}`, #674): a rescan
// would find it and queue it again without end, so it is failed and spends an attempt; a later
// attempt binds the library afresh and succeeds once its folder is there. A plugin stage's job
// that ends because its plugin went (`PLUGIN_AUTHORITY_RETIRED`, `PLUGIN_DISABLED`,
// `PLUGIN_REVOKED`: 8C Decision 21) is not the file's fault either, nor one held at dispatch
// (`STAGE_HELD`, `stage-hold.ts`): its rows wait until a person turns the stage on.
import type { JobView } from "@finisher/contracts";
import { MAX_ATTEMPTS } from "./stages.ts";

/** Codes that blame the library (or a plugin stage's plugin), not the file: no attempt is spent. */
export const FREE_CODES: ReadonlySet<string> = new Set(["LIBRARY_OFFLINE", "RESOURCE_STUCK", "PLUGIN_AUTHORITY_RETIRED", "PLUGIN_DISABLED", "PLUGIN_REVOKED", "STAGE_HELD"]);
/** Item codes that say the catalog is behind the file: no attempt, and its directory is rescanned. */
export const RESCAN_CODES: ReadonlySet<string> = new Set(["FILE_CHANGED", "FILE_NOT_FOUND", "FILE_CLOUD_ONLY"]);
export const POISON = "POISON_ITEM";
/** Whole-job codes no retry can change (a name the worker sandbox cannot grant): spent at once. */
export const PERMANENT_CODES: ReadonlySet<string> = new Set([POISON, "INVALID_PATH"]);

export type ItemFate =
  | { readonly fate: "done" }
  | { readonly fate: "failed"; readonly code: string; readonly permanent: boolean }
  | { readonly fate: "pending"; readonly code: string };

const isObj = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);

/** `FILE_NOT_FOUND {reason: "unmapped"}`: the library has no folder on this machine (#674). */
const isUnmapped = (e: { readonly code: string; readonly details?: unknown }): boolean =>
  e.code === "FILE_NOT_FOUND" && isObj(e.details) && e.details.reason === "unmapped";

/**
 * The fate of each of `items` after `job` ended. `free`: the pump cancelled the job itself
 * (offline, paused). Items a succeeded job neither answered nor failed are failed
 * (`STAGE_ITEM_UNANSWERED`): the kind broke the batch contract.
 */
export function itemFates(job: Pick<JobView, "state" | "result" | "error" | "itemErrors">, items: ReadonlyArray<string>, free: boolean): Map<string, ItemFate> {
  const out = new Map<string, ItemFate>();
  const errors = new Map<string, string>();
  const unmapped = new Set<string>();
  const listed = job.itemErrors ?? (isObj(job.result) && Array.isArray(job.result.itemErrors) ? (job.result.itemErrors as JobView["itemErrors"]) : []);
  for (const e of listed ?? []) {
    errors.set(e.item, e.error.code);
    if (isUnmapped(e.error)) unmapped.add(e.item);
  }
  const values = isObj(job.result) && isObj(job.result.items) ? job.result.items : {};
  const jobCode = job.error?.code ?? (job.state === "cancelled" ? "JOB_CANCELLED" : "JOB_FAILED");
  const wholeFree = free || FREE_CODES.has(jobCode);
  for (const item of items) {
    const code = errors.get(item);
    if (job.state === "succeeded" && code === undefined && Object.hasOwn(values, item)) {
      out.set(item, { fate: "done" });
    } else if (code !== undefined) {
      if (FREE_CODES.has(code) || (RESCAN_CODES.has(code) && !unmapped.has(item))) out.set(item, { fate: "pending", code });
      else out.set(item, { fate: "failed", code, permanent: PERMANENT_CODES.has(code) });
    } else if (job.state === "succeeded") {
      out.set(item, { fate: "failed", code: "STAGE_ITEM_UNANSWERED", permanent: false });
    } else if (wholeFree) {
      out.set(item, { fate: "pending", code: jobCode });
    } else {
      out.set(item, { fate: "failed", code: jobCode, permanent: PERMANENT_CODES.has(jobCode) });
    }
  }
  return out;
}

/** The stage row a fate writes (`attempts`: the stored count before this job). */
export function rowOf(
  fate: ItemFate,
  base: { readonly fp: string; readonly stage: string; readonly version: string; readonly at: number },
  attempts: number,
): { fp: string; stage: string; version: string; state: "done" | "failed" | "stale"; code: string | null; jobId: null; attempts: number; at: number } {
  switch (fate.fate) {
    case "done":
      return { ...base, state: "done", code: null, jobId: null, attempts };
    case "pending":
      return { ...base, state: "stale", code: fate.code, jobId: null, attempts };
    case "failed":
      return { ...base, state: "failed", code: fate.code, jobId: null, attempts: fate.permanent ? Math.max(MAX_ATTEMPTS, attempts + 1) : attempts + 1 };
  }
}

/** The items of `fates` whose files must be listed again (`RESCAN_CODES`). */
export function rescanItems(fates: ReadonlyMap<string, ItemFate>): string[] {
  return [...fates].filter(([, f]) => f.fate === "pending" && RESCAN_CODES.has(f.code)).map(([item]) => item);
}
