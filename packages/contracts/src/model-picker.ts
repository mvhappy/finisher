// The models picker's view model (plan 8C Task 29; owner, 2026-11-28: headless, framework-free):
// what the client's settings panel shows and does, built on the models RPCs. Its input is
// `models.list` and then `models.watch`'s events; its output is one row per model (the languages
// it serves, its size, licence and attribution, its download state) and the choose action
// (`models.choose`, a person's: one call per plugin naming the model). Nothing here renders;
// wiring it into the web client is for whoever lands that client.
import type { ModelInfo } from "@finisher/core-types";
import type { ModelWatchEvent, ModelsChoose, ModelsList } from "./analysis-models.ts";

/** A row's download state: never fetched here, downloading, being checked, usable, or failed. */
export type PickerState = "notDownloaded" | "downloading" | "checking" | "ready" | "failed";

export interface PickerRow {
  readonly id: string;
  readonly sha256: string;
  /** The plugins whose manifests name it (a choice is made for each). */
  readonly plugins: ReadonlyArray<string>;
  /** The languages it serves; `all`: every language its analyzers cover. */
  readonly languages: ReadonlyArray<string> | "all";
  readonly bytes: number;
  /** `bytes` for people (`2.34 GiB`, `2.2 MiB`). */
  readonly size: string;
  readonly licence: string;
  readonly attribution?: string;
  readonly chosen: boolean;
  readonly state: PickerState;
  /** Downloaded so far, 0 to 1. */
  readonly progress: number;
  /** The code of the last failure, while failed. */
  readonly error?: string;
  /** A choice of it is on its way to the server. */
  readonly pending: boolean;
}

export interface PickerModel {
  readonly models: ReadonlyMap<string, ModelInfo>;
  readonly pending: ReadonlySet<string>;
}

const MIB = 2 ** 20;
const sizeOf = (bytes: number): string => (bytes >= 1024 * MIB ? `${(bytes / (1024 * MIB)).toFixed(2)} GiB` : `${(bytes / MIB).toFixed(1)} MiB`);

const STATES: Readonly<Record<string, PickerState>> = { fetching: "downloading", verifying: "checking", ready: "ready", failed: "failed" };

/** The picker over `models.list`'s answer. */
export function pickerInit(list: ModelsList): PickerModel {
  return { models: new Map(list.models.map((m) => [m.sha256, m])), pending: new Set() };
}

/** A `models.watch` event applied (a model not listed is left out: list again to see it). */
export function pickerApply(s: PickerModel, e: ModelWatchEvent): PickerModel {
  const m = s.models.get(e.sha256);
  if (m === undefined) return s;
  const { error: _old, ...rest } = m;
  const next: ModelInfo = { ...rest, state: e.state, received: e.received, ...(e.error == null ? {} : { error: e.error }) };
  return { ...s, models: new Map(s.models).set(e.sha256, next) };
}

/** The rows, by id. */
export function pickerRows(s: PickerModel): PickerRow[] {
  return [...s.models.values()]
    .sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : a.sha256 < b.sha256 ? -1 : 1))
    .map((m) => ({
      id: m.id,
      sha256: m.sha256,
      plugins: m.plugins,
      languages: m.languages == null ? ("all" as const) : m.languages,
      bytes: m.bytes,
      size: sizeOf(m.bytes),
      licence: m.licence,
      ...(m.attribution == null ? {} : { attribution: m.attribution }),
      chosen: m.chosen === true,
      state: m.state == null ? "notDownloaded" : (STATES[m.state] ?? "notDownloaded"),
      progress: m.bytes === 0 ? 0 : Math.min(1, m.received / m.bytes),
      ...(m.state === "failed" && m.error != null ? { error: (m.error as { code: string }).code } : {}),
      pending: s.pending.has(m.sha256),
    }));
}

/** The `models.choose` requests that choose `row` (or take it back), one per plugin naming it. */
export function chooseRequests(row: Pick<PickerRow, "sha256" | "plugins">, chosen: boolean): Array<{ plugin: string; model: string; chosen: boolean }> {
  return row.plugins.map((plugin) => ({ plugin, model: row.sha256, chosen }));
}

/** A `models.choose` reply applied: the server's row. */
export function pickerChosen(s: PickerModel, reply: ModelsChoose): PickerModel {
  const pending = new Set(s.pending);
  pending.delete(reply.model.sha256);
  return { models: new Map(s.models).set(reply.model.sha256, reply.model), pending };
}

export interface ModelPickerDeps {
  /** Sends `models.choose` (rejects with the server's error). */
  readonly choose: (req: { plugin: string; model: string; chosen: boolean }) => Promise<ModelsChoose>;
  /** Called after every change of the rows. */
  readonly onChange?: () => void;
}

/** The picker as a client holds it: `load` the list, feed it `event`s, `choose` a model. */
export function makeModelPicker(d: ModelPickerDeps) {
  let s: PickerModel = { models: new Map(), pending: new Set() };
  const set = (next: PickerModel) => {
    s = next;
    d.onChange?.();
  };
  return {
    load: (list: ModelsList) => set(pickerInit(list)),
    event: (e: ModelWatchEvent) => {
      const next = pickerApply(s, e);
      if (next !== s) set(next);
    },
    rows: () => pickerRows(s),
    /** Chooses the model (or takes it back) for every plugin naming it; a refusal leaves its row as it was. */
    async choose(sha256: string, chosen: boolean): Promise<void> {
      const row = pickerRows(s).find((r) => r.sha256 === sha256);
      if (row === undefined) return;
      set({ ...s, pending: new Set(s.pending).add(sha256) });
      try {
        for (const req of chooseRequests(row, chosen)) set(pickerChosen(s, await d.choose(req)));
      } finally {
        if (s.pending.has(sha256)) {
          const pending = new Set(s.pending);
          pending.delete(sha256);
          set({ ...s, pending });
        }
      }
    },
  };
}

export type ModelPicker = ReturnType<typeof makeModelPicker>;
