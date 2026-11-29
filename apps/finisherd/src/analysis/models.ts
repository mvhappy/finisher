// The model manager (plan 8C Decisions 10, 11 and 21; Task 13): which models the enabled
// plugins name, their rows in control.db (`models`, `model_uses`, plugins 0007), fetching on
// demand and the `analysis.models.autoFetch` switch, the `models.watch` stream, removal (refused
// while a registered stage or a running job uses the model, or while it is fetched or checked)
// and the start-up checks (each `ready` model the first time this process sees it). The model
// choice (Task 29, `model_choices`, plugins 0009): a person chooses a plugin's models
// (`choose`); nothing is fetched until chosen (`need` and `fetch` refuse an unchosen model with
// the picker's fix, whatever `autoFetch` says), choosing fetches it, and unchoosing stops its
// use (its files stay until `models.rm`). Downloads,
// hashes and file identities are fin-node's `ModelStore`, inside this process (Decision 10:
// never a job). A row's `verified` is fin-node's JSON text, stored and handed back unparsed.
import type { DatabaseSync, StatementSync } from "node:sqlite";
import { join } from "node:path";
import type { FinError, ModelWatchEvent } from "@finisher/contracts";
import type { ModelEvent, ModelInfo, ModelRef, ModelState } from "@finisher/core-types";
import { type ModelSpec, ModelStore } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, toFinError } from "../errors.ts";
import { PICKER_FIX } from "./model-choice.ts";

/** What uses a model while a job runs (a stage's job): `models.rm` names it. */
export interface ModelUse {
  readonly stage: string;
  readonly job?: string;
}

export interface ModelManagerDeps {
  readonly db: DatabaseSync;
  readonly store: ModelStore;
  /** `analysis.models.autoFetch` now. */
  readonly autoFetch: () => boolean;
  /** The registered library stage that needs this model, if any (Decision 21; 8C Task 18). */
  readonly stageOf?: (sha256: string) => string | undefined;
  readonly clock?: () => number;
  readonly log?: (message: string) => void;
}

/** What `need` answers while models download (Decision 11): what is coming, and its terms. */
export interface MakingModels {
  readonly state: "making";
  readonly models: ReadonlyArray<{ readonly id: string; readonly bytes: number; readonly licence: string; readonly attribution?: string }>;
}

interface Row {
  sha256: string;
  id: string;
  bytes: number;
  state: ModelState;
  received: number;
  error: string | null;
  verified: string | null;
  last_used_at: number | null;
}

interface Known {
  readonly spec: ModelSpec;
  readonly plugins: Set<string>;
  /** The languages each plugin's manifest lists for it (Task 29; `null`: every language). */
  readonly languages: Map<string, ReadonlyArray<string> | null>;
}

/** A shared model's languages: every language when a plugin names it so, else the union (review optional 8). */
function languagesOf(k: Known): string[] | undefined {
  const lists = [...k.languages.values()];
  if (lists.length === 0 || lists.some((l) => l === null)) return undefined;
  return [...new Set(lists.flat() as string[])].sort();
}

/** A row's `received` is written at most every this many bytes (watchers see every event). */
const ROW_EVERY = 8 * 1024 * 1024;

/** `{partialBytes}` when a stopped download kept some (read once per row). */
const partialOf = (bytes: number): { readonly partialBytes?: number } => (bytes > 0 ? { partialBytes: bytes } : {});

export class ModelManager {
  readonly #deps: ModelManagerDeps;
  readonly #known = new Map<string, Known>();
  readonly #holds = new Map<string, Map<number, ModelUse>>();
  readonly #watchers = new Set<(e: ModelWatchEvent) => void>();
  readonly #failed = new Set<(sha256: string) => void>();
  readonly #choices = new Set<(plugin: string, sha256: string, chosen: boolean) => void>();
  /** Models whose start-up check has begun in this process. */
  readonly #checked = new Set<string>();
  /** The start-up checks still running. */
  readonly #checks = new Set<Promise<void>>();
  #started = false;
  readonly #q: Record<"get" | "all" | "upsert" | "used" | "del" | "use" | "unuse" | "chosen" | "choose" | "unchoose", StatementSync>;
  #holdSeq = 0;
  #closed = false;

  constructor(deps: ModelManagerDeps) {
    this.#deps = deps;
    const db = deps.db;
    this.#q = {
      get: db.prepare("SELECT * FROM models WHERE sha256 = ?"),
      all: db.prepare("SELECT * FROM models ORDER BY id, sha256"),
      upsert: db.prepare(
        `INSERT INTO models (sha256, id, bytes, state, received, error, verified, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (sha256) DO UPDATE SET id = excluded.id, bytes = excluded.bytes, state = excluded.state, received = excluded.received,
           error = excluded.error, verified = excluded.verified, updated_at = excluded.updated_at`,
      ),
      used: db.prepare("UPDATE models SET last_used_at = ? WHERE sha256 = ?"),
      del: db.prepare("DELETE FROM models WHERE sha256 = ?"),
      use: db.prepare("INSERT OR IGNORE INTO model_uses (sha256, plugin_id) VALUES (?, ?)"),
      unuse: db.prepare("DELETE FROM model_uses WHERE plugin_id = ?"),
      chosen: db.prepare("SELECT 1 AS y FROM model_choices WHERE plugin_id = ? AND sha256 = ?"),
      choose: db.prepare("INSERT OR IGNORE INTO model_choices (plugin_id, sha256, chosen_at) VALUES (?, ?, ?)"),
      unchoose: db.prepare("DELETE FROM model_choices WHERE plugin_id = ? AND sha256 = ?"),
    };
    deps.store.onEvent((e) => this.#onEvent(e));
  }

  /**
   * Opens `<server-data>/plugins/models/`: temp directories of rows still `fetching` survive the
   * start sweep, so their downloads resume.
   */
  static openStore(serverData: string, db: DatabaseSync): ModelStore {
    // A download stopped by an unchoice keeps its parts too, so choosing it again resumes (8C Task 29).
    const keep = (
      db.prepare("SELECT sha256 FROM models WHERE state IN ('fetching', 'verifying') OR (state = 'failed' AND error LIKE '%\"reason\":\"cancelled\"%')").all() as Array<{ sha256: string }>
    ).map((r) => r.sha256);
    return ModelStore.open(join(serverData, "plugins", "models"), { keep, serverData });
  }

  #now(): number {
    return (this.#deps.clock ?? Date.now)();
  }

  #row(sha256: string): Row | undefined {
    return this.#q.get.get(sha256) as Row | undefined;
  }

  #write(e: Pick<ModelEvent, "sha256" | "id" | "bytes" | "state" | "received"> & { readonly error?: ModelEvent["error"] | undefined }, verified: string | null): void {
    this.#q.upsert.run(e.sha256, e.id, e.bytes, e.state, e.received, e.error === undefined ? null : JSON.stringify(e.error), verified, this.#now());
  }

  #onEvent(e: ModelEvent): void {
    if (this.#closed) return;
    const row = this.#row(e.sha256);
    // A fetch or a check writes its row before it starts: any event with no row left is of a
    // model removed meanwhile (a check's queued `verifying` too), and must not bring its row back.
    if (row === undefined) return;
    const moved = row?.state !== e.state || e.received - row.received >= ROW_EVERY || e.received === e.bytes;
    if (moved) this.#write(e, e.state === "ready" ? (e.verified ?? null) : null);
    const { verified: _verified, ...wire } = e;
    for (const w of this.#watchers) w({ event: "state", ...wire });
    // A download a person's unchoice stopped (8C Task 29): not a failure (re-check O3); chosen
    // again meanwhile, it starts again (re-check N1).
    if (e.state === "failed" && cancelledError(e.error)) {
      const k = this.#known.get(e.sha256);
      if (k !== undefined && this.#chosenByAny(k)) this.#start(k);
      return;
    }
    if (e.state === "failed" && row?.state !== "failed") {
      this.#deps.log?.(`finisherd: model ${e.id} failed: ${e.error?.code ?? "?"} ${e.error?.message ?? ""}`);
      for (const f of this.#failed) f(e.sha256);
    }
  }

  /** An enabled plugin's models (replacing what it named before). */
  register(plugin: string, source: string, refs: ReadonlyArray<ModelRef>): void {
    this.unregister(plugin);
    for (const r of refs) {
      const spec = ModelStore.specOf(r, plugin, source);
      const k = this.#known.get(spec.sha256) ?? { spec, plugins: new Set<string>(), languages: new Map() };
      k.plugins.add(plugin);
      k.languages.set(plugin, r.languages == null ? null : [...r.languages]);
      this.#known.set(spec.sha256, k);
      this.#q.use.run(spec.sha256, plugin);
      if (this.#started) this.#check(k);
    }
  }

  /** The start-up check of a model this process has not checked yet, if its row is `ready`. */
  #check(k: Known): void {
    const sha = k.spec.sha256;
    if (this.#checked.has(sha)) return;
    this.#checked.add(sha);
    const row = this.#row(sha);
    if (row?.state !== "ready") return;
    // fin-node registers the check before `reverify` returns: a fetch joins it, `need` waits for
    // it and `models.rm` is refused meanwhile. Its events update the row.
    const p: Promise<void> = this.#deps.store.reverify(k.spec, row.verified).then(
      () => {},
      (e: unknown) => this.#deps.log?.(`finisherd: model check of ${k.spec.id} failed: ${toFinError(e).message}`),
    );
    this.#checks.add(p);
    void p.finally(() => this.#checks.delete(p));
  }

  /** A plugin disabled, revoked or removed: its models are no longer named by it. */
  unregister(plugin: string): void {
    this.#q.unuse.run(plugin);
    for (const [sha, k] of this.#known) {
      k.plugins.delete(plugin);
      k.languages.delete(plugin);
      if (k.plugins.size === 0) this.#known.delete(sha);
    }
  }

  /** Called with a model's SHA-256 when it turns `failed` (its stages unregister, Decision 21). */
  onFailed(f: (sha256: string) => void): () => void {
    this.#failed.add(f);
    return () => this.#failed.delete(f);
  }

  /** Every model event as it happens, and every choice made or taken back by any client (`models.watch`); returns the unsubscribe. */
  watch(f: (e: ModelWatchEvent) => void): () => void {
    this.#watchers.add(f);
    return () => this.#watchers.delete(f);
  }

  #info(sha256: string, k: Known | undefined, row: Row | undefined): ModelInfo | undefined {
    const mj = k === undefined ? (this.#deps.store.modelJson(sha256) as Record<string, unknown> | null) : null;
    const id = k?.spec.id ?? row?.id;
    if (id === undefined || (k === undefined && mj === null)) return undefined;
    const licence = k?.spec.licence ?? String(mj?.licence ?? "");
    const attribution = k?.spec.attribution ?? (typeof mj?.attribution === "string" ? mj.attribution : undefined);
    const provenance = k?.spec.provenance ?? (typeof mj?.provenance === "string" ? mj.provenance : undefined);
    return {
      id,
      sha256,
      bytes: k?.spec.bytes ?? row?.bytes ?? 0,
      licence,
      ...(attribution === undefined ? {} : { attribution }),
      ...(provenance === undefined ? {} : { provenance }),
      plugins: [...(k?.plugins ?? [])].sort(),
      ...(k === undefined || languagesOf(k) === undefined ? {} : { languages: languagesOf(k)! }),
      chosen: k !== undefined && this.#chosenByAny(k),
      chosenBy: k === undefined ? [] : [...k.plugins].filter((p) => this.isChosen(p, sha256)).sort(),
      ...(row === undefined ? {} : { state: row.state }),
      received: row?.received ?? 0,
      ...(row?.error == null ? {} : { error: JSON.parse(row.error) }),
      ...(row?.last_used_at == null ? {} : { lastUsedAt: row.last_used_at }),
      // What a stopped download kept for resume (re-check O5); `models.rm` deletes it.
      ...partialOf(row?.state === "failed" ? this.#partial(sha256) : 0),
    };
  }

  /** Every model an enabled plugin names, and any other the store still holds, by id. */
  list(): ModelInfo[] {
    const rows = new Map((this.#q.all.all() as unknown as Row[]).map((r) => [r.sha256, r]));
    const out: ModelInfo[] = [];
    for (const [sha, k] of this.#known) {
      const i = this.#info(sha, k, rows.get(sha));
      if (i !== undefined) out.push(i);
    }
    for (const [sha, row] of rows) {
      if (this.#known.has(sha)) continue;
      const i = this.#info(sha, undefined, row);
      if (i !== undefined) out.push(i);
    }
    return out.sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : a.sha256 < b.sha256 ? -1 : 1));
  }

  /** The known models named (ids or SHA-256s), else `MODEL_UNKNOWN {model}`. */
  #resolve(names: ReadonlyArray<string>, plugin?: string): Effect.Effect<Known[], FinError> {
    return Effect.suspend(() => {
      const out: Known[] = [];
      for (const n of names) {
        const k = this.#known.get(n) ?? [...this.#known.values()].find((x) => x.spec.id === n && (plugin === undefined || x.plugins.has(plugin)));
        if (k === undefined || (plugin !== undefined && !k.plugins.has(plugin))) {
          return Effect.fail(finError("MODEL_UNKNOWN", `no enabled plugin names a model ${n}`, { model: n }, "finisherd models ls"));
        }
        out.push(k);
      }
      return Effect.succeed(out);
    });
  }

  #partial(sha256: string): number {
    const f = (this.#deps.store as Partial<Pick<ModelStore, "partialBytes">>).partialBytes;
    return typeof f === "function" ? f.call(this.#deps.store, sha256) : 0;
  }

  /** Whether a person chose `sha256` for `plugin` on this server (Task 29). */
  isChosen(plugin: string, sha256: string): boolean {
    return this.#q.chosen.get(plugin, sha256) !== undefined;
  }

  #chosenByAny(k: Known): boolean {
    return [...k.plugins].some((p) => this.isChosen(p, k.spec.sha256));
  }

  /** Whether `sha256` is usable now: its row `ready` and nothing fetching or checking it. */
  isReady(sha256: string): boolean {
    return this.#row(sha256)?.state === "ready" && this.#inFlight(sha256) === undefined;
  }

  /** Called with each choice made or taken back (the stages sync); watchers get it as a `ModelChoiceEvent`. */
  onChosen(f: (plugin: string, sha256: string, chosen: boolean) => void): () => void {
    this.#choices.add(f);
    return () => this.#choices.delete(f);
  }

  /**
   * `models.choose` (a person's): chooses `plugin`'s model `name` (an id or a SHA-256), which
   * starts its fetch when it is not ready, or takes the choice back (its files stay). Its row.
   */
  choose(plugin: string, name: string, chosen: boolean): Effect.Effect<ModelInfo, FinError> {
    if (this.#closed) return Effect.fail(closedError());
    return Effect.map(this.#resolve([name], plugin), ([k]) => {
      const sha = k!.spec.sha256;
      const was = this.isChosen(plugin, sha);
      if (chosen) this.#q.choose.run(plugin, sha, this.#now());
      else this.#q.unchoose.run(plugin, sha);
      if (chosen) this.#start(k!);
      // No plugin chooses it any more: a running download stops, what arrived kept (review optional 6).
      else if (!this.#chosenByAny(k!) && this.#inFlight(sha) === "fetching") this.#deps.store.cancel(sha);
      if (was !== chosen) {
        // Every watcher sees it, whichever client chose (review optional 5).
        for (const w of this.#watchers) w({ event: "choice", sha256: sha, id: k!.spec.id, plugin, chosen });
        for (const f of this.#choices) f(plugin, sha, chosen);
      }
      return this.list().find((r) => r.sha256 === sha)!;
    });
  }

  /** What fin-node is doing with it now, if anything (a row left `fetching` by a restart is idle). */
  #inFlight(sha256: string): "fetching" | "verifying" | undefined {
    const s = this.#deps.store.status().find((x) => x.sha256 === sha256);
    return s === undefined ? undefined : s.state === "verifying" ? "verifying" : "fetching";
  }

  #start(k: Known): void {
    // Closed with the server's scope: nothing more is fetched.
    if (this.#closed) return;
    const row = this.#row(k.spec.sha256);
    const now = this.#inFlight(k.spec.sha256);
    // A download already running is joined: fin-node takes back a cancel it has not seen yet (re-check N1).
    if (now === "fetching") void this.#deps.store.fetch(k.spec).catch(() => {});
    if (row?.state === "ready" || now !== undefined) return;
    this.#write({ sha256: k.spec.sha256, id: k.spec.id, bytes: k.spec.bytes, state: "fetching", received: 0, error: undefined }, null);
    this.#deps.store.fetch(k.spec).catch((e: unknown) => {
      const err = toFinError(e);
      this.#onEvent({ sha256: k.spec.sha256, id: k.spec.id, bytes: k.spec.bytes, state: "failed", received: 0, error: { code: err.code, message: err.message, details: typeof err.details === "object" && err.details !== null ? (err.details as { [k: string]: unknown }) : {} } });
    });
  }

  /** `models.fetch`: starts fetching the named models that are not ready; their rows. A model no plugin's choice names is refused. */
  fetch(names: ReadonlyArray<string>): Effect.Effect<ModelInfo[], FinError> {
    if (this.#closed) return Effect.fail(closedError());
    return Effect.flatMap(this.#resolve(names), (ks) => {
      const unchosen = ks.filter((k) => !this.#chosenByAny(k)).map((k) => k.spec.id);
      if (unchosen.length > 0) return Effect.fail(notChosen(unchosen));
      for (const k of ks) this.#start(k);
      const rows = this.list();
      return Effect.succeed(ks.map((k) => rows.find((r) => r.sha256 === k.spec.sha256)!));
    });
  }

  /**
   * What an analysis of `plugin` needs before it runs (Decision 11): `ready`; or, with
   * `autoFetch` on, the fetch starts and the answer names what downloads; off, `MODEL_MISSING`
   * with the fetch command. A model fetched or checked now is waited for (`making`), whatever
   * `autoFetch` says. `fetch: false` (a plan session's run, owner 2026-11-27) starts nothing:
   * any model not ready is `MODEL_MISSING {models}`. A model not chosen for `plugin` (Task 29) is
   * `MODEL_MISSING` with the picker's fix, before anything else.
   */
  need(plugin: string, ids: ReadonlyArray<string>, opts: { readonly fetch?: boolean } = {}): Effect.Effect<{ readonly state: "ready" } | MakingModels, FinError> {
    type Need = { readonly state: "ready" } | MakingModels;
    if (this.#closed) return Effect.fail(closedError());
    return Effect.flatMap(this.#resolve(ids, plugin), (ks): Effect.Effect<Need, FinError> => {
      const unchosen = ks.filter((k) => !this.isChosen(plugin, k.spec.sha256)).map((k) => k.spec.id);
      if (unchosen.length > 0) return Effect.fail(notChosen(unchosen));
      // A `ready` model being checked again is waited for too (its check may yet fail).
      const missing = ks.filter((k) => this.#row(k.spec.sha256)?.state !== "ready" || this.#inFlight(k.spec.sha256) !== undefined);
      // A row left `fetching` by a restart restarts here (fin-node resumes from part.json).
      if (missing.length === 0) return Effect.succeed({ state: "ready" as const });
      if (opts.fetch === false) {
        const ids = missing.map((k) => k.spec.id);
        return Effect.fail(finError("MODEL_MISSING", `models ${ids.join(", ")} are not ready on this server`, { models: ids }, `fetch them: finisherd models fetch ${ids.join(" ")}`));
      }
      const absent = missing.filter((k) => this.#inFlight(k.spec.sha256) === undefined);
      const names = absent.map((k) => k.spec.id);
      if (absent.length > 0 && !this.#deps.autoFetch()) {
        return Effect.fail(
          finError(
            "MODEL_MISSING",
            `models ${names.join(", ")} are not on this server and fetching them is switched off`,
            { models: names },
            `fetch them: finisherd models fetch ${names.join(" ")} (or set analysis.models.autoFetch to true in settings.json)`,
          ),
        );
      }
      for (const k of absent) this.#start(k);
      return Effect.succeed({
        state: "making" as const,
        models: missing.map((k) => ({ id: k.spec.id, bytes: k.spec.bytes, licence: k.spec.licence, ...(k.spec.attribution === undefined ? {} : { attribution: k.spec.attribution }) })),
      });
    });
  }

  /** A running job's use of a model, until the returned release; `models.rm` refuses it meanwhile. */
  hold(sha256: string, use: ModelUse): () => void {
    const n = ++this.#holdSeq;
    const m = this.#holds.get(sha256) ?? new Map<number, ModelUse>();
    m.set(n, use);
    this.#holds.set(sha256, m);
    this.#q.used.run(this.#now(), sha256);
    return () => {
      m.delete(n);
      if (m.size === 0) this.#holds.delete(sha256);
    };
  }

  /** `models.rm` (a person's): deletes the named models' files and rows. */
  remove(names: ReadonlyArray<string>): Effect.Effect<{ removedModels: string[] }, FinError> {
    return Effect.suspend(() => {
      const rows = this.#q.all.all() as unknown as Row[];
      const targets: Array<{ sha256: string; id: string }> = [];
      for (const n of names) {
        const k = this.#known.get(n) ?? [...this.#known.values()].find((x) => x.spec.id === n);
        const row = rows.find((r) => r.sha256 === n || r.id === n);
        const sha256 = k?.spec.sha256 ?? row?.sha256;
        if (sha256 === undefined) return Effect.fail(finError("MODEL_UNKNOWN", `no model ${n} on this server`, { model: n }, "finisherd models ls"));
        targets.push({ sha256, id: k?.spec.id ?? row!.id });
      }
      for (const t of targets) {
        const stage = this.#deps.stageOf?.(t.sha256) ?? [...(this.#holds.get(t.sha256)?.values() ?? [])][0]?.stage;
        if (stage !== undefined) {
          return Effect.fail(finError("MODEL_IN_USE", `model ${t.id} is in use by ${stage}`, { stage, model: t.id }, "wait for its jobs to end, or disable the plugin that runs the stage, then remove it"));
        }
        const reason = this.#inFlight(t.sha256);
        if (reason !== undefined) {
          return Effect.fail(finError("MODEL_IN_USE", `model ${t.id} is being ${reason === "verifying" ? "checked" : "fetched"}`, { model: t.id, reason }, "wait for it to end (finisherd models ls), then remove it"));
        }
      }
      for (const t of targets) {
        this.#deps.store.remove(t.sha256);
        this.#q.del.run(t.sha256);
      }
      return Effect.succeed({ removedModels: targets.map((t) => t.id) });
    });
  }

  /**
   * Starts the start-up checks: each `ready` model a plugin names, now or when `register` first
   * sees it in this process, is checked against its recorded identities (hashed again only when
   * one changed); a failed digest turns it `failed` and deletes its files, an I/O error turns it
   * `failed` and keeps them. Resolves when the checks of the models named so far end.
   */
  start(): Promise<void> {
    this.#started = true;
    for (const k of this.#known.values()) this.#check(k);
    return this.checks();
  }

  /** Resolves when the start-up checks running now end. */
  async checks(): Promise<void> {
    await Promise.all([...this.#checks]);
  }

  /** The server's scope ends: no fetch starts after, events are dropped, `need` and `fetch` refuse. */
  close(): void {
    this.#closed = true;
    this.#watchers.clear();
    this.#failed.clear();
    this.#choices.clear();
  }
}

/** Whether `e` is a download stopped by an unchoice (`MODEL_DOWNLOAD_FAILED {reason: cancelled}`). */
const cancelledError = (e: ModelEvent["error"] | null | undefined): boolean => (e?.details as { reason?: unknown } | undefined)?.reason === "cancelled";

/** Models no choice names (Task 29): `MODEL_MISSING {models}`, the fix the picker. */
const notChosen = (ids: ReadonlyArray<string>): FinError => finError("MODEL_MISSING", `models ${ids.join(", ")} are not chosen on this server`, { models: [...ids] }, PICKER_FIX);

const closedError = (): FinError => finError("SERVER_UNAVAILABLE", "the server is shutting down: its model manager is closed", {});

/** Whether a person chose model `sha256` for `plugin` (8C Task 29), read from control.db (the analyze kind's `prepare`). */
export function chosenModels(db: DatabaseSync): (plugin: string, sha256: string) => boolean {
  const q = db.prepare("SELECT 1 AS y FROM model_choices WHERE plugin_id = ? AND sha256 = ?");
  return (plugin, sha256) => q.get(plugin, sha256) !== undefined;
}

/**
 * Each of `models`' folder when its row is `ready` (8C Task 15: an analyze job's `model:<id>`
 * handles): `<server-data>/plugins/models/<sha256>` (fin-node `ModelStore::dir`), read from the
 * control store's `models` rows, so the job needs no model store open. Any other state, or no
 * row, is `MODEL_MISSING` with the fetch command.
 */
export function readyModelDirs(serverData: string, db: DatabaseSync) {
  const state = db.prepare("SELECT state FROM models WHERE sha256 = ?");
  return (models: ReadonlyArray<{ readonly id: string; readonly sha256: string }>): Effect.Effect<ReadonlyArray<{ readonly id: string; readonly dir: string }>, FinError> =>
    Effect.suspend(() => {
      const missing = models.filter((m) => (state.get(m.sha256) as { state?: string } | undefined)?.state !== "ready").map((m) => m.id);
      if (missing.length > 0) return Effect.fail(finError("MODEL_MISSING", `models ${missing.join(", ")} are not ready on this server`, { models: missing }, `fetch them: finisherd models fetch ${missing.join(" ")}`));
      return Effect.succeed(models.map((m) => ({ id: m.id, dir: join(serverData, "plugins", "models", m.sha256) })));
    });
}
