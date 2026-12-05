// A `plugin.ui` render's answer, taken by the `plugin` family before the engine records it (plan
// 8K Task 8; first-class spec §5.4, U7). The job's `{state}` is checked against the surface's
// `state` schema and 64 KiB (`pluginUiState`, the schema from the job's host-only state, which
// `render.ts` set at submit). Either way the outcome goes to `UiDocuments` for the render: the
// document, or every problem (a problem's path names the document's keys, its message may quote
// a value). The job keeps only `{bytes}`, or fails `UI_STATE_INVALID {plugin, surface, problems}`
// with each problem's `reason` alone (`path` and `message` empty): a job's view, list, wait or
// watch (any `jobs.read` caller's, an agent's too) carries nothing of the document.
//
// A render `expect`s its job's entry once submitted; an awaited entry is never evicted and stays
// until the render `take`s or `release`s it (on every end of its render). An entry no render
// awaits (its render already answered) goes when its job ends (`ended`, the host's `onDone`), and
// at most `UI_DOCUMENTS_HELD` of those are held.
import type { JobError } from "@finisher/core-types";
import type { JobView } from "@finisher/contracts";
import { pluginUiState } from "@finisher/fin-node";
import { UI_KIND } from "../../jobs/kinds/plugin.ui.ts";
import type { StateAt } from "./state.ts";

/** How many checked documents no render awaits are held (each ≤ 64 KiB) until their jobs end. */
export const UI_DOCUMENTS_HELD = 64;

/**
 * What `render.ts` puts in a `plugin.ui` job's host-only state: the surface and its schema, and
 * `at`, the head read before the render was asked (where a state it puts before it reads is made).
 */
export interface UiJobHost {
  readonly ui: { readonly plugin: string; readonly surface: string; readonly schema: unknown; readonly at?: StateAt };
}

/** One problem of a refused document (fin-node `pluginUiState`). */
export interface UiStateProblem {
  readonly path: string;
  readonly reason: string;
  readonly message: string;
}

/** A job's checked outcome: its document, or why it was refused. */
/** A checked outcome; an accepted state with where its job read (`at`, absent: it read nothing). */
export type UiDocument = { readonly ok: true; readonly state: unknown; readonly at?: StateAt } | { readonly ok: false; readonly problems: ReadonlyArray<UiStateProblem> };

/** Checked outcomes by job, until their render takes them. */
export interface UiDocuments {
  /** A render waits for `job`'s outcome: never evicted until taken or released. */
  expect(job: string): void;
  put(job: string, doc: UiDocument): void;
  /** The job's outcome, once (`undefined`: none); the render no longer waits. */
  take(job: string): UiDocument | undefined;
  /** The render ended without the outcome: whatever is held for `job` goes. */
  release(job: string): void;
  /** `job` ended: its outcome goes unless a render waits for it. */
  ended(job: string): void;
  readonly size: () => number;
}

export function makeUiDocuments(keep = UI_DOCUMENTS_HELD): UiDocuments {
  const held = new Map<string, UiDocument>();
  const awaited = new Set<string>();
  return {
    expect: (job) => void awaited.add(job),
    put(job, doc) {
      held.delete(job);
      held.set(job, doc);
      // Only outcomes no render waits for are evicted, oldest first.
      // A reservation counts only once its outcome is held.
      let over = held.size - [...awaited].filter((k) => held.has(k)).length - keep;
      for (const k of held.keys()) {
        if (over <= 0) break;
        if (!awaited.has(k)) {
          held.delete(k);
          over -= 1;
        }
      }
    },
    take(job) {
      const v = held.get(job);
      held.delete(job);
      awaited.delete(job);
      return v;
    },
    release(job) {
      held.delete(job);
      awaited.delete(job);
    },
    ended(job) {
      if (!awaited.has(job)) held.delete(job);
    },
    size: () => held.size,
  };
}

const uiHost = (host: unknown): UiJobHost["ui"] | undefined => {
  const ui = (host as Partial<UiJobHost> | null | undefined)?.ui;
  return ui !== null && typeof ui === "object" && typeof ui.plugin === "string" && typeof ui.surface === "string" ? ui : undefined;
};

/**
 * The `plugin` family's `workerResult`: a `plugin.ui` job's answer checked and taken, with where
 * the job read (`pinAt`, `HostCalls.pinAt`); any other kind's as it is.
 */
export function uiWorkerResult(docs: Pick<UiDocuments, "put">, pinAt: (job: string) => StateAt | undefined = () => undefined) {
  return (value: unknown, job: JobView & { readonly host?: unknown }): { readonly value: unknown } | { readonly error: JobError } => {
    if (job.kind !== UI_KIND) return { value };
    const ui = uiHost(job.host);
    if (ui === undefined) return { error: { code: "INTERNAL", message: "a render job without its surface's schema", details: { job: job.id } } };
    const state = (value as { state?: unknown } | null | undefined)?.state ?? null;
    const checked = pluginUiState(ui.schema, state);
    if (!checked.ok) {
      docs.put(job.id, { ok: false, problems: checked.problems });
      // The reasons only: a path names the document's keys, a message may quote its values.
      const problems = checked.problems.map((p) => ({ path: "", reason: p.reason, message: "" }));
      return { error: { code: "UI_STATE_INVALID", message: `${ui.plugin}'s surface ${ui.surface} answered a state its schema does not allow`, details: { plugin: ui.plugin, surface: ui.surface, problems } } };
    }
    const at = pinAt(job.id);
    docs.put(job.id, { ok: true, state, ...(at === undefined ? {} : { at }) });
    return { value: { bytes: Buffer.byteLength(JSON.stringify(state)) } };
  };
}
