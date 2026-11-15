// The options of the engine's media calls (types only; re-exported by `index.d.ts`, which keeps
// under the file-size limit this way).

/** The optional inputs of `Engine.prepareMediaJob`. */
export interface PrepareMediaOptions {
  /** The server's font cache root, recorded in the manifest. */
  fontCache?: string | null;
  /** The job's `LookParams` as JSON: `params.json` is these with `planSamples` filled in. */
  paramsJson?: string | null;
}

/** The optional inputs of `Engine.renderFacts`: `rev`, the rev to read (the head when absent). */
export interface RenderFactsOptions {
  rev?: number | null;
}
