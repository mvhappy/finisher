// `plugin.file` v1 (8L Task 8, Decision 8): one diagnostics entry per `plugin.file.run` whose
// command resolved, whatever its outcome (a run refused before, an unknown command or a chain
// refusal, has none). The plugin and the command go to fin-node raw (`recordPlugin`): it names the plugin
// by its `PluginRef` (named in the clear only when bundled, else keyed hash), keys the command as
// the hash of `<plugin id>/<command>`, turns `txId` into an `IdRef`, and sizes go as log₂ buckets
// (`log2Bucket`). No file names, no paths, no receipt text and no arguments ever reach the
// journal. No entry is built while the journal is off (the run's summary is, cheaply, by the caller); a refused entry is logged, never thrown.
import type { PluginFileDirection, PluginFileOutcome } from "@finisher/core-types";
import type { Journal } from "@finisher/fin-node";
import { log2Bucket, pluginIdOf } from "../host/stats.ts";

export type FileJournal = Pick<Journal, "enabled" | "recordPlugin">;

/** One finished file-command run, as the journal records it (no file names or receipt text). */
export interface PluginFileRun {
  /** `<id>@<version>` or the bare id; the version is dropped. */
  readonly plugin: string;
  /** The file command's name in the manifest. */
  readonly command: string;
  readonly direction: PluginFileDirection;
  readonly outcome: PluginFileOutcome;
  /** The error code of a run that did not succeed (`CONFLICT`, `FILE_TYPE_REFUSED`, ...). */
  readonly code?: string;
  /** Input bytes (import or publish), recorded as `bytesInLog2`. */
  readonly bytesIn?: number;
  /** Total exported bytes (export), recorded as `bytesOutLog2`. */
  readonly bytesOut?: number;
  /** Count of placed files (export). */
  readonly filesOut?: number;
  /** The committed transaction's id (import). */
  readonly txId?: string;
  readonly dryRun?: boolean;
  /** From the RPC's start to its answer, in milliseconds. */
  readonly durationMs: number;
}

/** The outcome of a file-command run that ended with error `code`. */
export function fileOutcome(code: string): PluginFileOutcome {
  switch (code) {
    case "CONFLICT":
      return "conflict";
    case "PLUGIN_COMMAND_ARGS":
    case "PLUGIN_TX_INVALID":
    case "PLUGIN_OUTPUT_INVALID":
    case "FILE_OUTPUT_INVALID":
      return "invalid";
    case "PLUGIN_TIMEOUT":
      return "timeout";
    case "PLUGIN_CRASHED":
    case "PLUGIN_PROTOCOL":
    case "PLUGIN_COMMAND_FAILED":
    case "JOB_CANCELLED":
    case "JOB_INTERRUPTED":
    case "JOB_QUEUE_FULL":
    case "WORKER_UNAVAILABLE":
    case "PLUGIN_RUNTIME_UNAVAILABLE":
    case "INTERNAL":
    case "IO_ERROR":
      return "failed";
    default:
      return "refused";
  }
}

/** A finished `plugin.file.run` event passed to `onRun` (`rpc.ts`). */
export interface FileRunEventLike {
  readonly plugin: string;
  readonly command: string;
  readonly direction: PluginFileDirection;
  readonly outcome: "ok" | "accepted" | "rebased" | "conflict" | "error";
  readonly code?: string;
  readonly bytesIn?: number;
  readonly bytesOut?: number;
  readonly filesOut?: number;
  readonly txId?: string;
  readonly dryRun?: boolean;
  readonly ms: number;
}

/** `e` (`rpc.ts`'s `onRun` event) as a `PluginFileRun`. */
export function fileRunOf(e: FileRunEventLike): PluginFileRun {
  const outcome: PluginFileOutcome = e.outcome === "error" ? fileOutcome(e.code ?? "INTERNAL") : e.outcome;
  return {
    plugin: e.plugin,
    command: e.command,
    direction: e.direction,
    outcome,
    ...(e.code === undefined ? {} : { code: e.code }),
    ...(e.bytesIn === undefined ? {} : { bytesIn: e.bytesIn }),
    ...(e.bytesOut === undefined ? {} : { bytesOut: e.bytesOut }),
    ...(e.filesOut === undefined ? {} : { filesOut: e.filesOut }),
    ...(e.txId === undefined ? {} : { txId: e.txId }),
    ...(e.dryRun === true ? { dryRun: true } : {}),
    durationMs: e.ms,
  };
}

/** Records `run` as `plugin.file` v1; returns whether an entry was handed to the journal. */
export function journalPluginFile(journal: FileJournal | undefined, run: PluginFileRun, log?: (message: string) => void): boolean {
  if (journal?.enabled !== true) return false;
  const payload = {
    command: run.command,
    direction: run.direction,
    outcome: run.outcome,
    ...(run.code === undefined ? {} : { code: run.code }),
    ...(run.bytesIn === undefined ? {} : { bytesInLog2: log2Bucket(run.bytesIn) }),
    ...(run.bytesOut === undefined ? {} : { bytesOutLog2: log2Bucket(run.bytesOut) }),
    ...(run.filesOut === undefined ? {} : { filesOut: run.filesOut }),
    ...(run.txId === undefined ? {} : { txId: run.txId }),
    ...(run.dryRun === true ? { dryRun: true } : {}),
    micros: Math.max(0, Math.round(run.durationMs * 1000)),
  };
  try {
    journal.recordPlugin("plugin.file", 1, pluginIdOf(run.plugin), JSON.stringify(payload));
    return true;
  } catch (e) {
    log?.(`plugin files: the journal refused a plugin.file: ${(e as Error).message}`);
    return false;
  }
}
