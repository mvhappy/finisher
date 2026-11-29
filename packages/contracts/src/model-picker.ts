// The models picker's view model (plan 8C Task 29; owner, 2026-11-28: headless, framework-free):
// what the client's settings panel shows and does, built on the models RPCs. Its input is
// `models.list` and then `models.watch`'s events (state changes, and choices made by any client);
// its output is one row per plugin and model (a choice is a plugin's: a model two plugins name
// has two rows), with the languages it serves, its size, licence and attribution, whether that
// plugin chose it and its download state, and the choose action (`models.choose`, a person's:
// one call per row). Nothing here renders;
// wiring it into the web client is for whoever lands that client.
import type { ModelInfo } from "@finisher/core-types";
import { isChoiceEvent, type ModelWatchEvent, type ModelsChoose, type ModelsList } from "./analysis-models.ts";

/** A row's download state: never fetched here, downloading, being checked, usable, or failed. */
export type PickerState = "notDownloaded" | "downloading" | "checking" | "ready" | "failed";

export interface PickerRow {
  readonly id: string;
  readonly sha256: string;
  /** The plugin this row stands for (its choice is this plugin's). */
  readonly plugin: string;
  /** Every plugin whose manifest names it. */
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
  /** Downloaded so far, 0 to 1 (a stopped download's kept bytes). */
  readonly progress: number;
  /** The bytes a download stopped by an unchoice kept for resume (8C Task 29 re-check O5). */
  readonly partialBytes?: number;
  /** The code of the last failure, while failed. */
  readonly error?: string;
  /** This row's choice is on its way to the server. */
  readonly pending: boolean;
}

export interface PickerModel {
  readonly models: ReadonlyMap<string, ModelInfo>;
  readonly pending: ReadonlySet<string>;
}

const MIB = 2 ** 20;
const sizeOf = (bytes: number): string => (bytes >= 1024 * MIB ? `${(bytes / (1024 * MIB)).toFixed(2)} GiB` : `${(bytes / MIB).toFixed(1)} MiB`);

/** The key of a row, and of its pending request: the plugin and the model. */
const keyOf = (plugin: string, sha256: string): string => `${plugin}\u0000${sha256}`;

const STATES: Readonly<Record<string, PickerState>> = { fetching: "downloading", verifying: "checking", ready: "ready", failed: "failed" };

/** The picker over `models.list`'s answer. */
export function pickerInit(list: ModelsList): PickerModel {
  return { models: new Map(list.models.map((m) => [m.sha256, m])), pending: new Set() };
}

/** A `models.watch` event applied (a model not listed is left out: list again to see it). */
export function pickerApply(s: PickerModel, e: ModelWatchEvent): PickerModel {
  const m = s.models.get(e.sha256);
  if (m === undefined) return s;
  if (isChoiceEvent(e)) {
    // A choice, from this client or another (8C Task 29 review optional 5).
    const by = new Set(m.chosenBy ?? []);
    if (e.chosen) by.add(e.plugin);
    else by.delete(e.plugin);
    const chosenBy = [...by].sort();
    return { ...s, models: new Map(s.models).set(e.sha256, { ...m, chosenBy, chosen: chosenBy.length > 0 }) };
  }
  const { error: _old, ...rest } = m;
  const next: ModelInfo = { ...rest, state: e.state, received: e.received, ...(e.error == null ? {} : { error: e.error }) };
  return { ...s, models: new Map(s.models).set(e.sha256, next) };
}

/** Whether `m` failed only because its choice was taken back while it downloaded (its part kept). */
const stopped = (m: ModelInfo): boolean => m.state === "failed" && (m.error as { details?: { reason?: unknown } } | undefined)?.details?.reason === "cancelled";

/** The rows, by id, then plugin (a model no enabled plugin names has none). */
export function pickerRows(s: PickerModel): PickerRow[] {
  return [...s.models.values()]
    .sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : a.sha256 < b.sha256 ? -1 : 1))
    .flatMap((m) => [...m.plugins].sort().map((plugin) => [m, plugin] as const))
    .map(([m, plugin]) => ({
      id: m.id,
      sha256: m.sha256,
      plugin,
      plugins: m.plugins,
      languages: m.languages == null ? ("all" as const) : m.languages,
      bytes: m.bytes,
      size: sizeOf(m.bytes),
      licence: m.licence,
      ...(m.attribution == null ? {} : { attribution: m.attribution }),
      chosen: (m.chosenBy ?? []).includes(plugin),
      state: m.state == null || stopped(m) ? "notDownloaded" : (STATES[m.state] ?? "notDownloaded"),
      progress: m.bytes === 0 ? 0 : Math.min(1, (stopped(m) ? (m.partialBytes ?? m.received) : m.received) / m.bytes),
      ...(m.partialBytes == null ? {} : { partialBytes: m.partialBytes }),
      ...(m.state === "failed" && m.error != null && !stopped(m) ? { error: (m.error as { code: string }).code } : {}),
      pending: s.pending.has(keyOf(plugin, m.sha256)),
    }));
}

/** The `models.choose` request that chooses `row` (or takes it back): its plugin's alone. */
export function chooseRequests(row: Pick<PickerRow, "sha256" | "plugin">, chosen: boolean): Array<{ plugin: string; model: string; chosen: boolean }> {
  return [{ plugin: row.plugin, model: row.sha256, chosen }];
}

/** A `models.choose` reply applied: the server's row. */
export function pickerChosen(s: PickerModel, reply: ModelsChoose): PickerModel {
  return { ...s, models: new Map(s.models).set(reply.model.sha256, reply.model) };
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
    /** Chooses `plugin`'s model (or takes it back); a refusal leaves its row as it was. */
    async choose(plugin: string, sha256: string, chosen: boolean): Promise<void> {
      const row = pickerRows(s).find((r) => r.plugin === plugin && r.sha256 === sha256);
      if (row === undefined) return;
      const key = keyOf(plugin, sha256);
      set({ ...s, pending: new Set(s.pending).add(key) });
      try {
        // The reply applies to the state when it arrives (re-check N2): events meanwhile stay.
        for (const req of chooseRequests(row, chosen)) {
          const reply = await d.choose(req);
          set(pickerChosen(s, reply));
        }
      } finally {
        const pending = new Set(s.pending);
        pending.delete(key);
        set({ ...s, pending });
      }
    },
  };
}

export type ModelPicker = ReturnType<typeof makeModelPicker>;
