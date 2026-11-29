// The analysis cache (plan 8C Task 14) over crates/fin-node/src/analysis: every call runs on the
// cache's own thread; JSON answers are parsed here.
import { call, native, toFinError } from "./native.js";

/** A native call as a promise: an argument it refuses synchronously rejects too (mapped by `call`). */
const start = async (f) => f();

const json = async (p) => {
  const text = await call(p);
  return text == null ? null : JSON.parse(text);
};

/** `ar:<kind>:<hex16>` of a recipe (fin-core's canonical JSON and BLAKE3; the one implementation). */
export function analysisArtifactRef(recipe, kind) {
  try {
    return native.analysisArtifactRef(JSON.stringify(recipe), kind);
  } catch (e) {
    throw toFinError(e);
  }
}

/** `tag` in its canonical BCP 47 spelling (fin-core's `canonical_language`; 8C Task 17-run). */
export function analysisLanguage(tag) {
  try {
    return native.analysisLanguage(tag);
  } catch (e) {
    throw toFinError(e);
  }
}

/** An `analyze` job's answer decoded and checked by fin-plugin-api's `AnalyzeResult` (8C Task 15). */
export function analyzeResultCheck(result) {
  try {
    return JSON.parse(native.analyzeResultCheck(JSON.stringify(result ?? null)));
  } catch (e) {
    throw toFinError(e);
  }
}

/**
 * Frames `[startFrame, startFrame + frames)` of the PCM cache entry `key` in `entryDir`, clipped
 * to its end, copied into `inDir/name` through fin-media's checked reader (8C Task 16).
 */
export async function copyPcmRange(entryDir, key, inDir, name, startFrame, frames) {
  return json(start(() => native.copyPcmRange(entryDir, key, inDir, name, startFrame, frames)));
}

export class AnalysisCache {
  #native;

  /** @internal Use `AnalysisCache.open`. */
  constructor(nativeCache) {
    if (!(nativeCache instanceof native.AnalysisCache)) throw new TypeError("use AnalysisCache.open");
    this.#native = nativeCache;
  }

  static async open(serverData, capBytes) {
    let opened;
    try {
      opened = await native.analysisCacheOpen(serverData, capBytes ?? null);
    } catch (e) {
      throw toFinError(e);
    }
    return new AnalysisCache(opened);
  }

  openReport() {
    return JSON.parse(this.#native.openReport());
  }

  close() {
    return call(this.#native.close());
  }

  fileOf(ref) {
    return this.#native.fileOf(ref) ?? null;
  }

  commit(args) {
    return json(this.#native.commit(JSON.stringify({ ...args, projects: [...(args.projects ?? [])] })));
  }

  get(ref, projectId) {
    return json(this.#native.get(ref, projectId ?? null));
  }

  find(fingerprint, kind, options = {}) {
    const runtime = options.runtime === undefined ? null : JSON.stringify(options.runtime);
    return json(this.#native.find(fingerprint, kind, runtime, options.projectId ?? null));
  }

  serve(projectId, ref) {
    return call(this.#native.serve(projectId, ref));
  }

  projectsOf(ref) {
    return call(this.#native.projectsOf(ref));
  }

  pin(ref, holder) {
    return call(this.#native.pin(ref, holder));
  }

  pinFingerprint(fingerprint, holder) {
    return call(this.#native.pinFingerprint(fingerprint, holder));
  }

  unpin(ref, holder) {
    return call(this.#native.unpin(ref, holder));
  }

  release(holder) {
    return call(this.#native.release(holder));
  }

  pinsOf(ref) {
    return call(this.#native.pinsOf(ref));
  }

  status() {
    return json(this.#native.status());
  }

  transcriptPage(ref, cursor, maxBytes, expect) {
    return json(start(() => this.#native.transcriptPage(ref, cursor, maxBytes, expect ?? null)));
  }

  transcriptMarks(ref, set, fromMs, toMs, maxMarks) {
    return json(start(() => this.#native.transcriptMarks(ref, set, fromMs, toMs, maxMarks)));
  }

  listing(fingerprints, projectId) {
    return json(this.#native.listing([...fingerprints], projectId ?? null));
  }

  gc(targetBytes) {
    return json(start(() => this.#native.gc(targetBytes ?? null)));
  }

  setCap(capBytes) {
    return json(start(() => this.#native.setCap(capBytes ?? null)));
  }
}
