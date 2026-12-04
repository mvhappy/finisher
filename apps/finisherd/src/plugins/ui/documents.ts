// A `plugin.ui` render's answer, taken by the `plugin` family before the engine records it (plan
// 8K Task 8; first-class spec §5.4, U7). The job's `{state}` is checked against the surface's
// `state` schema and 64 KiB (`pluginUiState`, the schema from the job's host-only state, which
// `render.ts` set at submit); a document that fails ends the job `UI_STATE_INVALID {plugin,
// surface, problems}`. One that passes is handed to the render through `UiDocuments`, and the job
// keeps only `{bytes}`: a document is the surface's alone, never in a job's view, list, wait or
// watch (a `jobs.read` credential reads job views), and an invalid one never shows as a success.
import type { JobError } from "@finisher/core-types";
import type { JobView } from "@finisher/contracts";
import { pluginUiState } from "@finisher/fin-node";
import { UI_KIND } from "../../jobs/kinds/plugin.ui.ts";

/** How many checked documents wait for their render (each ≤ 64 KiB; one a render that timed out never takes). */
export const UI_DOCUMENTS_HELD = 64;

/** What `render.ts` puts in a `plugin.ui` job's host-only state. */
export interface UiJobHost {
  readonly ui: { readonly plugin: string; readonly surface: string; readonly schema: unknown };
}

/** Checked documents by job, until their render takes them. */
export interface UiDocuments {
  put(job: string, state: unknown): void;
  /** The job's document, once (`undefined`: none). */
  take(job: string): unknown;
}

export function makeUiDocuments(keep = UI_DOCUMENTS_HELD): UiDocuments {
  const held = new Map<string, unknown>();
  return {
    put(job, state) {
      held.delete(job);
      held.set(job, state);
      while (held.size > keep) held.delete(held.keys().next().value as string);
    },
    take(job) {
      if (!held.has(job)) return undefined;
      const v = held.get(job);
      held.delete(job);
      return v;
    },
  };
}

const uiHost = (host: unknown): UiJobHost["ui"] | undefined => {
  const ui = (host as Partial<UiJobHost> | null | undefined)?.ui;
  return ui !== null && typeof ui === "object" && typeof ui.plugin === "string" && typeof ui.surface === "string" ? ui : undefined;
};

/** The `plugin` family's `workerResult`: a `plugin.ui` job's answer checked and taken; any other kind's as it is. */
export function uiWorkerResult(docs: UiDocuments) {
  return (value: unknown, job: JobView & { readonly host?: unknown }): { readonly value: unknown } | { readonly error: JobError } => {
    if (job.kind !== UI_KIND) return { value };
    const ui = uiHost(job.host);
    if (ui === undefined) return { error: { code: "INTERNAL", message: "a render job without its surface's schema", details: { job: job.id } } };
    const state = (value as { state?: unknown } | null | undefined)?.state ?? null;
    const checked = pluginUiState(ui.schema, state);
    if (!checked.ok) {
      return { error: { code: "UI_STATE_INVALID", message: `${ui.plugin}'s surface ${ui.surface} answered a state its schema does not allow`, details: { plugin: ui.plugin, surface: ui.surface, problems: checked.problems } } };
    }
    docs.put(job.id, state);
    return { value: { bytes: Buffer.byteLength(JSON.stringify(state)) } };
  };
}
