// The one `plugin` family (sp8b plan Decisions 2, 3, 9; Task 4): every code plugin's process
// is a 5C worker of this family (`Program::Path`, profile `plugin`), whatever plugin it runs.
// `program(job)` resolves the job's plugin (`program.ts`); `warmKey` keeps one process per
// (plugin@version, project, authority key) (`keys.ts`, `authority.ts`); the process gets
// `childEnv()`, `ORT_DISABLE_TELEMETRY=1` (#157), the plugin protocol version (`FIN_PLUGIN_PROTOCOL=1.0`), the roots of its
// handles (`FIN_PLUGIN_ROOT_PKG|TMP|DATA`, arch D46: each one a sandbox grant in the mode
// `contextOf` lists the handle with) and its key's private temp and nothing else (no
// `FamilySpec.env`, no credential, no socket to finisherd: 5C passes only stdio), its caller's
// holder's `pluginData` directory when `fs pluginData` is granted (`plugin-data.ts`), 2 GiB of memory, 8 processes and
// 1,024 open files. 5C's worker codes become the plugin codes of spec §13 when a job fails.
import { type FinErrorData, JOB_ERROR_CODES } from "@finisher/contracts";
import { ERROR_CLASS } from "@finisher/contracts/errors";
import { type AuthorityGenerations, memoryGenerations } from "./authority.ts";
import { holderOfClass, jobDataDir } from "./plugin-data.ts";
import { childEnv } from "../../env.ts";
import { finError } from "../../errors.ts";
import type { FamilySpec, KindRegistry, MemoryRule, ProgramSpec } from "../../jobs/kinds.ts";
import { bareKey, keyTmpDir, keyTmpReady, pluginWarmKey, principalClass, type RootSessionOf, sweepPluginTmp } from "./keys.ts";
import { rightsHash } from "./rights.ts";
import { scrubLogText } from "./log.ts";
import { pluginAnswerError } from "./plugin-errors.ts";
import { nodeRuntimeEnv } from "./node-runtime.ts";
import { type EgressRecordsOf, type HeldOf, type InstalledOf, jobRow, type LoopedOf, resolveRuntime, type StageReachOf } from "./program.ts";
import { coldRootEnv, coldSpawnOf, coldWorkerError } from "./cold.ts";
import { join } from "node:path";

export const PLUGIN_FAMILY = "plugin";
/** The plugin protocol a process speaks (`FIN_PLUGIN_PROTOCOL`, informational; `fin_jobs::plugin_wire::PLUGIN_PROTOCOL`). */
export const PLUGIN_PROTOCOL = "1.0";
/** fin-sandbox's `spawner::grants::PACKAGE_ENV`: the spawner's, never the plugin's. */
export const PLUGIN_PACKAGE_ENV = "FIN_PLUGIN_PACKAGE";
/** Warm processes per key: 5 minutes idle (spec §3.3); up to 16 keys at once (Decision 3a). */
export const PLUGIN_WARM = { idleS: 300, slots: 16 } as const;
/** Decision 9 (before 7C's profile supplies them). */
export const PLUGIN_MEMORY: MemoryRule = { fixedMiB: 2048 };
export const PLUGIN_LIMITS = { processes: 8, openFiles: 1024 } as const;
/**
 * ONNX Runtime's telemetry switch (#157, owner 2026-11-25), in every plugin process: read by
 * ORT's 1DS builds (Linux, macOS, some Windows) before they initialise, so it is set at spawn,
 * not per job (a warm process outlives the job that names `runtime:onnxruntime`, and a plugin
 * may ship its own ORT). The Rust SDK checks the same pair before loading ORT and also calls
 * `DisableTelemetryEvents` (`fin-plugin-sdk/src/onnx_telemetry.rs`, sources there).
 */
export const ORT_TELEMETRY_ENV = { name: "ORT_DISABLE_TELEMETRY", value: "1" } as const;

export interface PluginFamilyDeps {
  /** Server data with links resolved (the grants are canonical, plan 7C Task 7). */
  readonly serverData: string;
  readonly installed: InstalledOf;
  /** A project's or a library's crash loops (8J Task 1): its jobs there are refused. */
  readonly looped?: LoopedOf;
  /** The plugins' egress records: an agent's job is checked against them at dispatch (`program.ts` `egressRefusal`). */
  readonly records?: EgressRecordsOf;
  /** Whether a library stage's enabler reaches its library: a stage's job is checked at dispatch (`program.ts` `stageHeld`). */
  readonly stageReach?: StageReachOf;
  /** A further refusal of an installed row's jobs (`advisoriesHold`). */
  readonly held?: HeldOf;
  /** Told each job's warm key as the pool computes it: the stop of a scope's loop goes by it. */
  readonly onJobKey?: (key: string, job: Parameters<typeof pluginWarmKey>[0]) => void;
  readonly rootSessionOf?: RootSessionOf;
  /** The classes' policy generations (`storedGenerations` in the server; all 0 when omitted). */
  readonly generations?: AuthorityGenerations;
  /** Whether a holder's `pluginData` directory is refused (an ended holder, an unmoved one; `plugin-data.ts`). */
  readonly refuseData?: (holder: string, path: string) => boolean;

  /**
   * Told every key a process is started for (its temp directory is removed once it stops);
   * `coldJob`: the job a cold process was started for (its calls check that key, Task 7).
   */
  readonly onKey?: (key: string, cold?: { readonly job: string; readonly plugin: string }) => void;
  /** Host calls (Task 7). */
  readonly onCall?: FamilySpec["onCall"];
  /** A job's result before the engine records it (8K Task 8: a `plugin.ui` render's document, `plugins/ui/documents.ts`). */
  readonly workerResult?: FamilySpec["workerResult"];
  /** The processes' stderr (Task 7): scrubbed and capped into the server log. */
  readonly onStderr?: FamilySpec["onStderr"];
  /** Tests: the runtime's Node, platform and versions (`process.*` otherwise). */
  readonly execPath?: string;
  readonly platform?: string;
  readonly versions?: Readonly<Record<string, string | undefined>>;
}

/** Codes the host knows: the error catalogue's and 5C's job codes. */
const HOST_CODES: ReadonlySet<string> = new Set([...Object.keys(ERROR_CLASS), ...Object.keys(JOB_ERROR_CODES)]);

/**
 * 5C's codes as a plugin job's (spec §13; `WORKER_OOM` and the rest are kept). A code the host
 * does not know is the plugin's own: free text that must not reach `job.done`, `plugin.command`
 * or `plugin.stats` (nor fail them for its pattern), so it becomes `PLUGIN_COMMAND_FAILED` and is
 * not kept in `details` (sp8b Task 15 review).
 */
export function mapPluginError(raw: FinErrorData): FinErrorData {
  const given = raw.details !== null && typeof raw.details === "object" ? (raw.details as Record<string, unknown>) : {};
  // A crash's `stderrTail` is the plugin's own text: scrubbed like its stderr lines before it is
  // stored or answered (review of Task 7: paths otherwise reach control.db and non-human callers).
  const details = typeof given["stderrTail"] === "string" ? { ...given, stderrTail: scrubLogText(given["stderrTail"]) } : given;
  const e: FinErrorData = details === given ? raw : { ...raw, details };
  const as = (code: string): FinErrorData => ({ ...e, code, details: { ...details, cause: e.code } });
  switch (e.code) {
    case "WORKER_CRASHED":
      // A broken envelope is the plugin's protocol, not a crash.
      return as(details["protocol"] === undefined ? "PLUGIN_CRASHED" : "PLUGIN_PROTOCOL");
    case "WORKER_HUNG":
    // The kind's own `timeoutS` (a command's 60 s ceiling); Task 9 cancels a command at its
    // manifest timeout and answers `PLUGIN_TIMEOUT` itself (Decision 7).
    case "JOB_TIMEOUT":
      return as("PLUGIN_TIMEOUT");
    case "WORKER_PROTOCOL_MISMATCH":
      return as("PLUGIN_PROTOCOL");
    default:
      return HOST_CODES.has(e.code) ? e : { code: "PLUGIN_COMMAND_FAILED", message: "the plugin's job failed", details: { cause: "plugin" } };
  }
}

/** The program, environment, grants and limits of a plugin job's process. */
export function pluginProgram(deps: PluginFamilyDeps, job: Parameters<typeof pluginWarmKey>[0], warmKey?: string): ProgramSpec {
  // A warm spawn's key is the one the engine tagged the worker with, so its `TMPDIR` and its
  // key can never disagree; a cold spawn computes it.
  const gens = deps.generations ?? memoryGenerations();
  // Under a sandbox the pool's tag is `<project>/<key>` (`warm.ts`): the temp directory is the
  // authority key's, as `contextOf` and the calls name it (review of Task 7).
  const key = warmKey !== undefined ? bareKey(warmKey) : pluginWarmKey(job, deps.rootSessionOf, gens);
  const tmp = keyTmpDir(deps.serverData, key);
  const data = pluginDataFor(deps, job);
  // A cold file job (8C Task 15, `cold.ts`) runs in its job directory, the `plugin` profile's
  // call directory (its `in/` read, its `out/` written), with its handles' roots.
  const cold = warmKey === undefined ? coldSpawnOf(job) : undefined;
  const jobDir = join(deps.serverData, "jobs", job.id);
  const coldFs = cold === undefined ? undefined : { read: [join(jobDir, "in"), ...Object.values(cold.roots)], write: [join(jobDir, "out")] };
  const rt = resolveRuntime({ serverData: deps.serverData, installed: deps.installed, ...(deps.looped === undefined ? {} : { looped: deps.looped }), ...(deps.records === undefined ? {} : { records: deps.records }), ...(deps.stageReach === undefined ? {} : { stageReach: deps.stageReach }), ...(deps.held === undefined ? {} : { held: deps.held }), ...(deps.execPath === undefined ? {} : { execPath: deps.execPath }), ...(deps.platform === undefined ? {} : { platform: deps.platform }) }, job, tmp, data, coldFs);
  keyTmpReady(tmp);
  deps.onKey?.(key, warmKey === undefined ? { job: job.id, plugin: job.via?.plugin ?? "" } : undefined);
  const env: Record<string, string> = {
    ...childEnv(),
    FIN_PLUGIN_PROTOCOL: PLUGIN_PROTOCOL,
    // The handles' roots (arch D46, owner option B), read only by the SDK: equal to the grants below.
    FIN_PLUGIN_ROOT_PKG: rt.storeDir,
    FIN_PLUGIN_ROOT_TMP: tmp,
    ...(data === undefined ? {} : { FIN_PLUGIN_ROOT_DATA: data.path }),
    TMPDIR: tmp,
    TEMP: tmp,
    TMP: tmp,
    // Names the package grant to the sandbox's mapping, which removes it before the plugin
    // starts (sp8b Task 16, decision G).
    [PLUGIN_PACKAGE_ENV]: rt.storeDir,
    ...(rt.runtime === "node" ? nodeRuntimeEnv(deps.versions) : {}),
    [ORT_TELEMETRY_ENV.name]: ORT_TELEMETRY_ENV.value,
    ...(cold === undefined ? {} : coldRootEnv(jobDir, cold.roots)),
  };
  return {
    path: rt.path,
    args: rt.args,
    process: {
      env,
      // One directory of server data, not the jobs root (7C's `plugin_input`).
      cwd: cold === undefined ? tmp : jobDir,
      grants: [
        { path: tmp, mode: "readWrite" },
        // The one package in the store; Node itself outside server data.
        { path: rt.storeDir, mode: "read" },
        ...(rt.runtime === "node" ? [{ path: rt.path, mode: "read" as const }] : []),
        // With `fs pluginData`, the holder's data directory in its mode (7C's `plugin_input`
        // takes exactly `plugins/pdata/@pub/name/<project|_>/<holder>`; audit PLUG-2, #310).
        ...(data === undefined ? [] : [{ path: data.path, mode: data.write ? ("readWrite" as const) : ("read" as const) }]),
      ],
      limits: PLUGIN_LIMITS,
    },
  };
}

/**
 * The root of `job`'s `data` handle (spec §5.1; `FIN_PLUGIN_ROOT_DATA`, listed in
 * `PluginContext.handles` by `contextOf` from this same function): its holder's
 * `pluginData` directory (the holder of the job's class, arch D53), created on this first use;
 * `undefined` without an `fs pluginData` grant or when `refuseData` refuses it.
 */
export function pluginDataFor(deps: Pick<PluginFamilyDeps, "serverData" | "rootSessionOf" | "refuseData">, job: Parameters<typeof pluginWarmKey>[0]): { readonly path: string; readonly write: boolean; readonly holder: string } | undefined {
  return jobDataDir(deps.serverData, job, holderOfClass(principalClass(job.owner, deps.rootSessionOf)), deps.refuseData);
}

export function pluginFamily(deps: PluginFamilyDeps): FamilySpec {
  const gens = deps.generations ?? memoryGenerations();
  return {
    family: PLUGIN_FAMILY,
    profile: "plugin",
    program: (job, key) => pluginProgram({ ...deps, generations: gens }, job, key),
    warmKey: (job) => {
      const key = pluginWarmKey(job, deps.rootSessionOf, gens);
      deps.onJobKey?.(key, job);
      return key;
    },
    checkRights: (owner, rights) => {
      const cls = principalClass(owner, deps.rootSessionOf);
      if (rights.class !== cls) return finError("INVALID_REQUEST", "a plugin job's rights are for its owner's principal class", { field: "rights", class: rights.class });
      // The authority the host computed: its hash names these rights, its generation is not
      // from the future (the key uses the class's generation now in any case).
      if (rights.rightsHash !== rightsHash(rights)) return finError("INVALID_REQUEST", "a plugin job's rights hash does not match its rights", { field: "rights", reason: "rightsHash" });
      if (rights.generation > gens.of(cls)) return finError("INVALID_REQUEST", "a plugin job's rights name a policy generation that has not happened", { field: "rights", reason: "generation" });
      return undefined;
    },
    usable: (job) => {
      const found = jobRow(deps.installed, job, deps.looped, deps.records, deps.stageReach, deps.held);
      return "error" in found ? found.error : undefined;
    },
    warm: PLUGIN_WARM,
    ...(deps.onCall === undefined ? {} : { onCall: deps.onCall }),
    ...(deps.onStderr === undefined ? {} : { onStderr: deps.onStderr }),
    ...(deps.workerResult === undefined ? {} : { workerResult: deps.workerResult }),
    memory: { interactive: PLUGIN_MEMORY, batch: PLUGIN_MEMORY },
    mapError: mapPluginError,
    // A cold kind reads its own answers first (8C Task 29); the rest keep only the codes a plugin may pass on.
    workerError: (e, job) => coldWorkerError(e, job) ?? pluginAnswerError(e),
  };
}

/**
 * Registers the family (the plugin layer's part of the engine's start: a restart reconciles
 * jobs against the registry, so it is registered before the engine starts) and empties the
 * keys' temp directories.
 */
export function registerPluginFamily(registry: KindRegistry, deps: PluginFamilyDeps): void {
  sweepPluginTmp(deps.serverData);
  registry.registerFamily(pluginFamily(deps));
}
