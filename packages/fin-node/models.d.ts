// The model store (8C Task 13): `crates/fin-node/src/models`.
import type { ModelEvent, ModelFile, ModelRef } from "@finisher/core-types";

/** A model to fetch: a manifest `ModelRef` with its files spelled out. */
export interface ModelSpec {
  id: string;
  sha256: string;
  bytes: number;
  files: ModelFile[];
  licence: string;
  attribution?: string;
  provenance?: string;
  /** `bundled`, `registry` or `dev`: picks the fetch policy's origins. */
  source: string;
  plugin: string;
}

export interface ModelStoreOptions {
  /** The models still being fetched: their temp directories survive the start sweep. */
  keep?: string[];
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
  /** Checks a placed model against its recorded identities; a failure deletes its files. */
  reverify(spec: ModelSpec, verified?: string | null): Promise<ModelEvent>;
  /** Throws `ANALYSIS_FAILED {stage: model}` when a file changed while a job used it. */
  afterJob(spec: ModelSpec, verified: string): void;
  remove(sha256: string): void;
  status(): ModelEvent[];
  grants(shas: Iterable<string>): Array<{ path: string; mode: "read" }>;
  paths(spec: ModelSpec): { id: string; sha256: string; dir: string; files: string[] };
  modelJson(sha256: string): Record<string, unknown> | null;
}
