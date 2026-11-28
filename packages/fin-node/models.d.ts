// The model store (8C Task 13): `crates/fin-node/src/models`.
import type { ModelEvent, ModelFile, ModelPath, ModelRef } from "@finisher/core-types";

/**
 * A model to fetch: a manifest `ModelRef` with its files spelled out (fin-node's own value,
 * passed back to it unchanged; not part of fin-core's schema).
 */
export interface ModelSpec {
  id: string;
  sha256: string;
  bytes: number;
  files: ModelFile[];
  licence: string;
  attribution?: string;
  provenance?: string;
  /** Picks the fetch policy's origins; any other source is refused. */
  source: "bundled" | "registry" | "dev";
  plugin: string;
}

export interface ModelStoreOptions {
  /** The models still being fetched: their temp directories survive the start sweep. */
  keep?: string[];
  /** The server data folder: its journal gets a `model.fetch` entry per fetch (none when absent). */
  serverData?: string;
  /** `test-hooks` builds only (refused otherwise): `[host, address]` pairs, the test CA, the backoff. */
  testHooks?: { resolve?: Array<[string, string]>; caPem?: string; backoffMs?: number[] };
}

/**
 * `<server-data>/plugins/models/`: models fetched under the model policy, placed by SHA-256,
 * read-only, their identities checked before and after jobs. Failures carry their code
 * (`MODEL_HASH_MISMATCH`, `MODEL_DOWNLOAD_FAILED`, `MODEL_MISSING`, `ANALYSIS_FAILED`, …).
 */
export declare class ModelStore {
  private constructor();
  static open(root: string, options?: ModelStoreOptions): ModelStore;
  static specOf(modelRef: ModelRef, plugin: string, source: string): ModelSpec;
  /** Every status change. */
  onEvent(callback: (event: ModelEvent) => void): void;
  /** Fetches (or joins the fetch of, or verifies a placed) model: `ready` or `failed`. */
  fetch(spec: ModelSpec): Promise<ModelEvent>;
  /**
   * Checks a placed model against its recorded identities (or joins its running fetch or
   * check; `status()` shows it at once); a failed digest deletes its files, an I/O error keeps them.
   */
  reverify(spec: ModelSpec, verified?: string | null): Promise<ModelEvent>;
  /** Throws `ANALYSIS_FAILED {stage: model}` when a file changed while a job used it. */
  afterJob(spec: ModelSpec, verified: string): void;
  /** Stops a model's running download, keeping what arrived so the next fetch resumes (8C Task 29); whether one ran. */
  cancel(sha256: string): boolean;
  /** The bytes a stopped download kept in its temp folder for resume (8C Task 29); 0 when none. */
  partialBytes(sha256: string): number;
  remove(sha256: string): void;
  status(): ModelEvent[];
  grants(shas: Iterable<string>): Array<{ path: string; mode: "read" }>;
  paths(spec: ModelSpec): ModelPath;
  modelJson(sha256: string): Record<string, unknown> | null;
}
