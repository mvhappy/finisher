// The analyzer job's parts the runtime and `Host` share (plan 8C Task 26; Decisions 13 and 14),
// `fin_plugin_sdk::analyzer`'s twin: the `plugin.analyze` v1 run decoded as an `AnalyzerCall`,
// `media.pcm`'s request check, the capped whole-file read, the output written whole with its
// declared size, and the artifact's kind, size and BLAKE3. `analyzer.ts` is the entry
// (`defineAnalyzer`); this module imports no runtime so both can use it.
//
// Errors (held to the Rust SDK's by `crates/fin-plugin-sdk/tests/fixtures/analyzer-contract.json`):
// an analyzer the code lacks is `PLUGIN_PROTOCOL {reason: unknownAnalyzer, analyzer}`; a run
// that is not an analyze run `{reason: params}`; a `media.pcm` request that is not well formed
// `{reason: params, method: media.pcm}` before anything is sent (the host's refusals arrive as
// they are); a read over its cap `{reason: size, handle, path, cap}`; an output name that is not
// plain `PLUGIN_OUTPUT_INVALID {reason: name, file}`, one over `MAX_OUTPUT_BYTES` `{reason: size,
// file, bytes, max}`.
import type { AnalyzeResult, AnalyzeRun, ArtifactOut, MediaPcm } from "@finisher/core-types";
import { blake3Hex } from "./blake3.ts";
import { codes, PluginError, protocolError } from "./errors.ts";
import type { Host } from "./host.ts";

/** The job kind of an analysis and its version (`fin_plugin_api::protocol::ANALYZE_KIND`). */
export const ANALYZE_KIND = "plugin.analyze";
export const ANALYZE_KIND_VERSION = 1;
/** The largest output the host copies (its `commitArtifact` cap, Decision 14): 64 MiB. */
export const MAX_OUTPUT_BYTES = 64 << 20;

/** Windows device names (`fin_plugin_api::manifest::RESERVED_DEVICE_NAMES`): no output's stem. */
export const DEVICE_NAMES: ReadonlySet<string> = new Set(["con", "prn", "aux", "nul", ...[1, 2, 3, 4, 5, 6, 7, 8, 9].flatMap((n) => [`com${n}`, `lpt${n}`])]);

/**
 * Whether `name` is a plain output name (`fin_plugin_api::protocol::output_name_ok`):
 * `[a-z0-9][a-z0-9._-]{0,63}`, not ending in `.`, its stem no Windows device name.
 */
export function outputNameOk(name: string): boolean {
  const stem = name.split(".")[0] ?? "";
  return /^[a-z0-9][a-z0-9._-]{0,63}$/.test(name) && !name.endsWith(".") && !DEVICE_NAMES.has(stem.toLowerCase());
}

/** Why `req` is not a well-formed `media.pcm` request (`MediaPcm::check`), or `undefined`. */
export function mediaPcmProblem(req: MediaPcm): string | undefined {
  if (typeof req !== "object" || req === null) return "the request is not an object";
  if ((req.fingerprint !== undefined) === (req.asset !== undefined)) return "name exactly one of fingerprint and asset";
  const r = req.range;
  if (r !== undefined && !(r.fromMs < r.toMs)) return "range: fromMs must be below toMs";
  return undefined;
}

/** `ar:<kind>:<hex16>`, the kind parsed from both ends (a pack kind holds a `:`). */
const ARTIFACT_REF = /^ar:(.+):[0-9a-f]{16}$/;

/** An analyzer the code lacks: `PLUGIN_PROTOCOL {reason: unknownAnalyzer, analyzer}`. */
export const unknownAnalyzer = (id: string): PluginError => protocolError(`the plugin does not implement the analyzer ${JSON.stringify(id)}`, { reason: "unknownAnalyzer", analyzer: id });

const outputError = (reason: string, file: string, message: string, more: { [k: string]: unknown } = {}): PluginError =>
  new PluginError(codes.PLUGIN_OUTPUT_INVALID, message, { reason, file, ...more });

/** One analysis: the host-built `AnalyzeRun` (the analyzer's id, artifact, recipe, input, params, models). */
export class AnalyzerCall {
  readonly run: AnalyzeRun;
  /** The artifact's kind, from `run.artifact`. */
  readonly kind: string;

  /** @internal Built by the runtime from a checked run (`decodeAnalyzeRun`). */
  constructor(run: AnalyzeRun) {
    this.run = run;
    this.kind = ARTIFACT_REF.exec(run.artifact)?.[1] ?? "";
  }

  /** The analyzer's id in the manifest. */
  get analyzer(): string {
    return this.run.analyzer;
  }

  /** The answer to an analyzer this plugin does not implement. */
  unknown(): PluginError {
    return unknownAnalyzer(this.run.analyzer);
  }

  /**
   * Writes `out/<file>` (`host.writeOutput`; a string as UTF-8) and describes it for the result:
   * the run's artifact kind, its size and BLAKE3.
   */
  artifact(host: Host, file: string, bytes: Uint8Array | string): ArtifactOut {
    const data = typeof bytes === "string" ? new TextEncoder().encode(bytes) : bytes;
    host.writeOutput(file, data);
    return { kind: this.kind, file, bytes: data.length, contentBlake3: blake3Hex(data) };
  }
}

/** The job's params as an analyze run; `PLUGIN_PROTOCOL {reason: params}` when they are not one. */
export function decodeAnalyzeRun(params: unknown): AnalyzerCall {
  const run = params as Partial<AnalyzeRun> | null;
  const input = typeof run === "object" && run !== null ? run.input : undefined;
  const ok =
    typeof run === "object" &&
    run !== null &&
    typeof run.analyzer === "string" &&
    typeof run.artifact === "string" &&
    ARTIFACT_REF.test(run.artifact) &&
    typeof run.recipe === "object" &&
    run.recipe !== null &&
    typeof input === "object" &&
    input !== null &&
    typeof input.fingerprint === "string" &&
    Number.isSafeInteger(input.durationMs) &&
    input.durationMs >= 0 &&
    Array.isArray(run.models);
  if (!ok) throw protocolError("an analyze job's params are not an analyze run", { reason: "params" });
  return new AnalyzerCall(run as AnalyzeRun);
}

/** What an analyzer returned as the job's `AnalyzeResult`: `{artifacts: [...]}` or `PLUGIN_PROTOCOL {reason: badResult}`. */
export function toAnalyzeOut(r: unknown): AnalyzeResult {
  if (typeof r === "object" && r !== null && Array.isArray((r as AnalyzeResult).artifacts)) return { artifacts: (r as AnalyzeResult).artifacts };
  throw protocolError("an analyzer returned no {artifacts}", { reason: "badResult" });
}

/** The file API these helpers use (`Host`'s files). */
interface Files {
  open(handle: string, path: string, mode: "read" | "write", durable?: boolean): ReturnType<Host["open"]>;
  list: Host["list"];
  remove: Host["remove"];
}

/** `Host.readWhole`: all of `path` under `handle`, at most `cap` bytes. */
export function readWhole(files: Files, handle: string, path: string, cap: number): Uint8Array {
  const f = files.open(handle, path, "read");
  try {
    const size = f.size();
    if (size > cap) throw protocolError(`${handle}:${path} is over ${cap} bytes`, { reason: "size", handle, path, cap });
    return f.read(0, size);
  } finally {
    f.close();
  }
}

/** `Host.writeOutput`: `out/<name>` written whole and synced, an earlier file or a link there replaced. */
export function writeOutput(files: Files, name: string, bytes: Uint8Array): void {
  if (!outputNameOk(name)) throw outputError("name", name, `${JSON.stringify(name)} is not a plain output name`);
  if (bytes.length > MAX_OUTPUT_BYTES) throw outputError("size", name, `an output of ${bytes.length} bytes passes ${MAX_OUTPUT_BYTES}`, { bytes: bytes.length, max: MAX_OUTPUT_BYTES });
  writeWhole(files, name, bytes);
}

/** `out/<name>` written whole and synced, an earlier file or a link there replaced; the name and size are the caller's to check (a file command's own rules). */
export function writeWhole(files: Files, name: string, bytes: Uint8Array): void {
  // `out/` is the job's, not the attempt's: an earlier attempt's file is replaced, a link
  // unlinked (never followed).
  if (files.list("out", "").some((e) => e.name === name)) files.remove("out", name);
  const f = files.open("out", name, "write", true);
  try {
    f.write(0, bytes);
    f.sync();
  } finally {
    f.close();
  }
}
