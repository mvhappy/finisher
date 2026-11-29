// A plugin job's program (sp8b plan Task 4): `job.via.plugin` (`<id>@<version>`) → its
// installed row, which must be enabled and `active` (not revoked, not in a crash loop) at that
// exact version → its store directory → the manifest's runtime: `native` runs the package's
// executable for this platform with no arguments, `node` runs finisherd's own Node with the
// permission flags of `node-runtime.ts`. The store is trusted as 8A installed it: nothing is
// re-hashed before a start (Decision 16; until 7C's profile makes the store read-only, a
// user-level process can change an installed package unnoticed: the recorded residual).
import { readFileSync } from "node:fs";
import { isAbsolute, join, relative, sep } from "node:path";
import { type FinError, isAgentSession, type JobView } from "@finisher/contracts";
import type { Manifest } from "@finisher/core-types";
import { finError, toFinError } from "../../errors.ts";
import { SERVER_SCOPE, scopeDetails, scopesOfJob } from "../../jobs/job-scope.ts";
import { egressOfJob, pluginChanged } from "../../agent/egress-authorization.ts";
import type { PluginRecord } from "../../agent/rules-plugin-holds.ts";
import type { InstalledFull } from "../tables.ts";
import { viaPlugin } from "./keys.ts";
import { type NodeArgv, nodeArgs } from "./node-runtime.ts";
import { whatItIs } from "../provenance.ts";

/** The manifest's file name in a package (`fin_plugin_api::MANIFEST_FILE`). */
export const MANIFEST_FILE = "finisher-plugin.json";

/** What the family reads the installed plugins through (`PluginTables.installedFull`). */
export type InstalledOf = (id: string) => InstalledFull | undefined;

/** Whether a plugin is in a crash loop in a project's or a library's scope (`CrashLoops.looped`). */
export type LoopedOf = (id: string, scope: string) => boolean;

/** `<id>@<version>` split at its last `@` (an id starts with `@`). */
export function splitVia(plugin: string): { readonly id: string; readonly version: string } {
  const at = plugin.lastIndexOf("@");
  if (at <= 0 || at === plugin.length - 1) throw finError("PLUGIN_NOT_FOUND", "a plugin job names no version", { reason: "noVersion" });
  return { id: plugin.slice(0, at), version: plugin.slice(at + 1) };
}

/**
 * `PLUGIN_CRASH_LOOP {plugin, projectId | libraryId}` for a loop in `scope` (the server's: `{plugin}`).
 * A project's loop ends by `plugin enable <id> --project <projectId>`; a library's has no
 * enable of its own (8J Task 1): only the server-wide `plugin enable <id>` ends it, which also
 * ends the plugin's crash loop in every project and library, so its fix says so.
 */
export function crashLoopError(plugin: string, scope: string = SERVER_SCOPE): ReturnType<typeof finError> {
  const where = scopeDetails(scope);
  const fix =
    where.projectId !== undefined
      ? `fix the plugin's crash and enable it again for the project (finisherd plugin enable ${plugin} --project ${where.projectId})`
      : where.libraryId !== undefined
        ? `fix the plugin's crash and enable it again (finisherd plugin enable ${plugin}); this also ends its crash loop in every project and library`
        : `fix the plugin's crash and enable it again (finisherd plugin enable ${plugin})`;
  const in_ = where.projectId !== undefined ? ` in project ${where.projectId}` : where.libraryId !== undefined ? ` for library ${where.libraryId}` : "";
  return finError("PLUGIN_CRASH_LOOP", `${plugin} kept crashing${in_} and is stopped there until a person enables it`, { plugin, ...where }, fix);
}

/**
 * Why `row` may not start a process for a job of `scopes` (`scopesOfJob`), as the error its job
 * fails with, or `undefined`. The server-wide crash loop is the row's state; a project's or a
 * library's is `looped` (8J Task 1): any one of the job's scopes in a loop refuses it.
 */
export function unusable(row: InstalledFull, scopes: readonly string[] = [SERVER_SCOPE], looped?: LoopedOf): ReturnType<typeof finError> | undefined {
  const plugin = row.id;
  if (row.kind !== "code") return finError("PLUGIN_RUNTIME_UNAVAILABLE", `${plugin} is not a code plugin`, { plugin, reason: "notCode" });
  if (row.state === "revoked") return finError("PLUGIN_REVOKED", `${plugin} is revoked`, { plugin });
  if (row.state === "crashLoop") return crashLoopError(plugin);
  if (!row.enabled || row.state !== "active") return finError("PLUGIN_DISABLED", `${plugin} is disabled`, { plugin });
  const hit = looped === undefined ? undefined : scopes.find((scope) => scope !== SERVER_SCOPE && looped(plugin, scope));
  if (hit !== undefined) return crashLoopError(plugin, hit);
  return undefined;
}

/**
 * `<serverData>/plugins/<row.dir>`: `dir` is `store/@pub/name/<version-dir>` with plain parts. A
 * developer plugin (Task 11) runs from its own folder: its `dir` is that folder's real path.
 */
export function storeDirOf(serverData: string, row: Pick<InstalledFull, "id" | "source" | "dir">): string {
  if (whatItIs.oneRun(row)) {
    if (!isAbsolute(row.dir)) throw finError("PLUGIN_NOT_FOUND", `${row.id} has no folder`, { plugin: row.id, reason: "devDir" });
    return row.dir;
  }
  const parts = row.dir.split("/");
  if (parts[0] !== "store" || parts.length < 4 || parts.some((p) => p === "" || p === "." || p === ".." || p.includes("\\"))) {
    throw finError("PLUGIN_NOT_FOUND", `${row.id} has no package in the store`, { plugin: row.id, reason: "storeDir" });
  }
  return join(serverData, "plugins", ...parts);
}

/** A manifest runtime's `type` as `PLUGIN_RUNTIME_UNAVAILABLE` names it: `null` when it names none as text. */
function runtimeType(rt: unknown): string | null {
  const t = (rt as { type?: unknown } | undefined)?.type;
  return typeof t === "string" ? t : null;
}

/** A package path (`/`-separated, relative, no `.`/`..` part) inside `dir`. */
function inPackage(dir: string, path: string, plugin: string): string {
  const parts = path.split("/");
  const full = join(dir, ...parts);
  const rel = relative(dir, full);
  if (path === "" || isAbsolute(path) || parts.some((p) => p === "" || p === "." || p === ".." || p.includes("\\")) || rel.startsWith(`..${sep}`) || isAbsolute(rel)) {
    throw finError("PLUGIN_MANIFEST_INVALID", `${plugin}'s runtime names a path outside its package`, { plugin, reason: "runtimePath" });
  }
  return full;
}

/** This host's platform in the manifest's spelling (`linux-x64`). */
export const hostPlatform = (): string => `${process.platform}-${process.arch}`;

/** What `program(job)` resolves before the family adds its environment and grants. */
export interface ResolvedRuntime {
  readonly row: InstalledFull;
  readonly storeDir: string;
  readonly runtime: "native" | "node";
  readonly path: string;
  readonly args: ReadonlyArray<string>;
}

export interface ResolveDeps {
  readonly serverData: string;
  readonly installed: InstalledOf;
  /** The plugins' egress records: an agent's job is checked against them (`egressRefusal`). */
  readonly records?: EgressRecordsOf;
  /** A project's or a library's crash loops (8J Task 1). */
  readonly looped?: LoopedOf;
  /** The Node that runs `node` plugins (default `process.execPath`). */
  readonly execPath?: string;
  readonly platform?: string;
}

/** The plugins' egress records (`agent/rules-plugin-holds.ts` `PluginRecords.of`), for an agent's job (`egressRefusal`). */
export type EgressRecordsOf = (id: string) => PluginRecord | undefined;

/** The kinds an agent's call runs plugin code by (`egress-authorization.ts`): a hook's job is an event's. */
const AGENT_CALL_KINDS: ReadonlySet<string> = new Set(["plugin.command", "plugin.analyze"]);

/** The entry point a job runs (`PluginAuthorization.entry`): a command's name, `analyze:<analyzer>`. */
function entryOfJob(job: JobView): string | undefined {
  const p = job.params as { command?: unknown; analyzer?: unknown } | null;
  if (job.kind === "plugin.command") return typeof p?.command === "string" ? p.command : undefined;
  return typeof p?.analyzer === "string" ? `analyze:${p.analyzer}` : undefined;
}

/**
 * Why an agent's plugin job may not run now (8J Task 4 review, `egress-authorization.ts`): its
 * decided plugin is not the installed one (other grants, another entry point; the version is
 * `jobRow`'s), or it carries no decision (queued before M5) and the egress rule would hold for
 * its plugin now (`net` or `secrets`, not unasked, or its record unreadable). Undefined: it runs.
 */
export function egressRefusal(job: JobView, id: string, records: EgressRecordsOf): FinError | undefined {
  if (!isAgentSession(job.owner) || !AGENT_CALL_KINDS.has(job.kind)) return undefined;
  let record: PluginRecord | undefined;
  try {
    record = records(id);
  } catch {
    record = undefined;
  }
  const decided = egressOfJob(job);
  if (decided !== undefined) {
    if (record === undefined) return pluginChanged(decided, "its record cannot be read");
    if (decided.plugin !== id || decided.grants !== record.grants) return pluginChanged(decided, "its granted permissions changed");
    const entry = entryOfJob(job);
    return entry === undefined || entry === decided.entry ? undefined : pluginChanged(decided, `the job runs ${entry}`);
  }
  if (record !== undefined && (record.unasked || !record.perms.some((p) => p === "net" || p === "secrets"))) return undefined;
  return finError(
    "CONFLICT",
    `job ${job.id} was not run: it calls ${id}, which can send data out, and was queued before an agent's call into it was checked`,
    { reason: "egressUnchecked", job: job.id, name: id },
    "Run the call again: an agent's call into a plugin that can send data out asks a person first.",
  );
}

/** The job's installed row, or the error it fails with (not installed, another version, unusable, an agent's undecided egress). */
export function jobRow(installed: InstalledOf, job: JobView, looped?: LoopedOf, records?: EgressRecordsOf): { readonly row: InstalledFull } | { readonly error: FinError } {
  try {
    const { id, version } = splitVia(viaPlugin(job));
    const row = installed(id);
    if (row === undefined) return { error: finError("PLUGIN_NOT_FOUND", `${id} is not installed`, { plugin: id }) };
    // Jobs of another version (an update switched the row) never start the new one's code. A job
    // an agent's call was decided for (its retry after the update too) says the plugin changed:
    // the call is decided again for the plugin as it is now (8J Task 4 review).
    if (row.version !== version) {
      const decided = egressOfJob(job);
      if (decided !== undefined) return { error: pluginChanged(decided, `version ${row.version}, decided on ${decided.version}`) };
      return { error: finError("PLUGIN_NOT_FOUND", `${id}@${version} is not the installed version`, { plugin: id, version, installed: row.version }) };
    }
    const refused = unusable(row, scopesOfJob(job), looped) ?? (records === undefined ? undefined : egressRefusal(job, id, records));
    return refused === undefined ? { row } : { error: refused };
  } catch (e) {
    return { error: toFinError(e) };
  }
}

/**
 * The job's plugin, its package and its runtime's program; `tmp` is the key's temp, `data` the
 * caller's `pluginData` directory when `fs pluginData` is granted (a `node` plugin's flags name it).
 */
export function resolveRuntime(deps: ResolveDeps, job: JobView, tmp: string, data?: { readonly path: string; readonly write: boolean }, cold?: NodeArgv["cold"]): ResolvedRuntime {
  const found = jobRow(deps.installed, job, deps.looped, deps.records);
  if ("error" in found) throw found.error;
  const { row } = found;
  const id = row.id;
  const storeDir = storeDirOf(deps.serverData, row);
  let manifest: Manifest;
  try {
    manifest = JSON.parse(readFileSync(join(storeDir, MANIFEST_FILE), "utf8")) as Manifest;
  } catch {
    throw finError("PLUGIN_NOT_FOUND", `${id}'s package cannot be read`, { plugin: id, reason: "manifest" });
  }
  const rt = manifest.runtime;
  if (rt?.type === "native") {
    const platform = deps.platform ?? hostPlatform();
    const exec = (rt.exec as Readonly<Record<string, string | undefined>>)[platform];
    if (exec === undefined) throw finError("PLUGIN_PLATFORM", `${id} has no executable for ${platform}`, { plugin: id, platform });
    return { row, storeDir, runtime: "native", path: inPackage(storeDir, exec, id), args: [] };
  }
  if (rt?.type === "node") {
    const main = inPackage(storeDir, rt.main, id);
    return { row, storeDir, runtime: "node", path: deps.execPath ?? process.execPath, args: nodeArgs({ pluginDir: storeDir, main, tmp, ...(data === undefined ? {} : { data }), ...(cold === undefined ? {} : { cold }) }) };
  }
  throw finError("PLUGIN_RUNTIME_UNAVAILABLE", `${id} has no runtime this host runs`, { plugin: id, runtime: runtimeType(rt) });
}
