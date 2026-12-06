// Developer mode (sp8b plan Task 11, Decision 19; spec §5.5): `finisherd --plugin-dir <dir>`,
// started by a person on the console, serves one unpacked code plugin `@dev/<name>` from its
// own folder, for that server run only:
// - the folder is validated with source class `dev` (8A's `validate`); its id must be
//   `@dev/<name>`, it must be a code plugin, and it may not declare models (8C's, Decision 18);
// - its permissions are shown and approved on the console before the server starts
//   (`console/dev-plugin.ts`); nothing is installed without that answer;
// - the folder is loaded again at activation and the row and grants are written from that load;
//   a plugin that changed since the person approved it is asked again (#437);
// - the row (`source: dev`, `dir` = the folder's real path, enabled) and its grants are written
//   at start and deleted when the server stops; a start deletes any a crash left, so a
//   developer plugin never outlives its run;
// - its command names are its manifest's own, never recorded (`command-names.ts`, #550);
// - it is never re-hashed (it is meant to change; Decision 16), never listed to nor run by an
//   `agent` or `mcp` principal (`commands.ts`), and its Node process reads only its folder
//   (`program.ts`, `node-runtime.ts`);
// - it runs unconfined until 7C's `plugin` profile applies, with `PLUGINS_UNCONFINED` shown.
import { statSync } from "node:fs";
import { isAbsolute, join, relative, resolve } from "node:path";
import type { Manifest, ValidationReport } from "@finisher/core-types";
import { sandboxPluginPackageCheck, validateManifest } from "@finisher/fin-node";
import { Effect } from "effect";
import { canonicalJson } from "../../agent/approvals/index.ts";
import type { Audit } from "../../control/audit.ts";
import { safe } from "../../console/safe.ts";
import { finError, finErrorRaw } from "../../errors.ts";
import { currentSandboxStatus, profileWarning, type SandboxStatus, type SandboxWarning } from "../../sandbox/status.ts";
import { canonical } from "../plans.ts";
import { devAgentsUnasked } from "../agent-access.ts";
import { commandNamesOf } from "../command-names.ts";
import type { PluginTables } from "../tables.ts";
import { publisherScopes, removable, whatItIs } from "../provenance.ts";
import { LEGACY_DATA, PLUGIN_DATA } from "./plugin-data.ts";
import { realPathNative } from "../../real-path.ts";

/** Who approved a developer plugin's grants: the person at the console that started the server. */
export const DEV_GRANTED_BY = "console:console";
const DEV_PRINCIPAL = { kind: "console", id: "console" } as const;

/** A validated developer plugin folder: its real path and its manifest. */
export interface DevPlugin {
  readonly dir: string;
  readonly manifest: Manifest;
}

/**
 * A developer plugin the person approved on the console, with what activation needs: the server
 * data it was checked against, and how to ask the person again about a plugin that changed since.
 * `reapprove` answers the plugin the person approved last, or throws their refusal.
 */
export interface ApprovedDevPlugin extends DevPlugin {
  readonly serverData: string;
  readonly reapprove: (changed: DevPlugin) => Promise<DevPlugin>;
}

/** Whether `a` and `b` are the same plugin: one real path and one validated manifest (key order aside). */
export const sameDevPlugin = (a: DevPlugin, b: DevPlugin): boolean => a.dir === b.dir && canonicalJson(a.manifest) === canonicalJson(b.manifest);

/** Why activation refused a developer plugin: `refusal` is reported as the console reports it. */
export class DevRefusal extends Error {
  readonly refusal: unknown;
  constructor(refusal: unknown) {
    super("the developer plugin was refused at activation");
    this.refusal = refusal;
  }
}

/** The plugin to activate: `dev` loaded again from its real path, asked again when it changed. */
export async function activationLoad(dev: ApprovedDevPlugin): Promise<DevPlugin> {
  const now = await loadDevPlugin(dev.dir, dev.serverData);
  return sameDevPlugin(now, dev) ? now : dev.reapprove(now);
}

const NOT_A_FOLDER_FIX = "Name the folder that holds your plugin's finisher-plugin.json.";

/** `path` resolved through its links where it exists (server data may not yet). */
const realOrResolved = (path: string): string => {
  try {
    return realPathNative(resolve(path));
  } catch {
    return resolve(path);
  }
};

/** Whether `inner` is `outer` or inside it. */
const within = (outer: string, inner: string): boolean => {
  const rel = relative(outer, inner);
  return rel === "" || (!rel.startsWith("..") && !isAbsolute(rel));
};

/** Where `id`'s plugin data lives, every project's and holder's (`plugin-data.ts`; #310). */
export const devDataDir = (serverData: string, id: string): string => join(serverData, ...PLUGIN_DATA, ...id.split("/"));

/** The same in the layout before #310 (`plugins/data/`), which the next start moves. */
export const legacyDevDataDir = (serverData: string, id: string): string => join(serverData, ...LEGACY_DATA, ...id.split("/"));

/**
 * Validates `dir` as a developer plugin served from `serverData`; throws the `FinError` that
 * refuses it. A folder that is server data, holds it or sits inside it is refused: the plugin
 * could read the server's keys, and server data is not the developer's to edit. Where `status`
 * says plugins are confined, a folder the profile cannot take as a package is refused too.
 */
export async function loadDevPlugin(dir: string, serverData: string, status: SandboxStatus = currentSandboxStatus()): Promise<DevPlugin> {
  let real: string;
  try {
    real = realPathNative(resolve(dir));
  } catch {
    throw finError("PLUGIN_NOT_FOUND", `${dir} does not exist`, { path: dir, reason: "devDir" }, NOT_A_FOLDER_FIX);
  }
  if (!statSync(real).isDirectory()) throw finError("PLUGIN_NOT_FOUND", `${dir} is not a folder`, { path: dir, reason: "devDir" }, NOT_A_FOLDER_FIX);
  const data = realOrResolved(serverData);
  if (within(real, data) || within(data, real)) {
    throw finError("USAGE", "the plugin folder is the server's data folder, holds it or sits inside it", { path: real, reason: "devDirServerData" }, "Keep the plugin in a folder of its own, outside the server's data.");
  }
  // Where plugins are confined the folder is the plugin's package, read-only to it: never a
  // personal or sensitive folder of the home directory (sp8b Task 16, decision G).
  if (status.plugin.kind === "enforced") {
    const why = sandboxPluginPackageCheck(real, data);
    if (why !== null) {
      throw finError("USAGE", "the plugin folder cannot be a confined plugin's folder", { path: real, reason: "devDirConfined", why }, "Keep the plugin in a folder of its own, outside Documents, Desktop, Downloads and the like and outside hidden folders such as ~/.ssh.");
    }
  }
  // Node's permission flags name the folder: `*` would widen the grant, `,` is refused.
  if (real.includes("*") || real.includes(",")) {
    throw finError("PLUGIN_RUNTIME_UNAVAILABLE", "the plugin folder's path holds a character Node's permission flags cannot take", { path: real, reason: "pathCharacter" }, "Move the folder to a path without * or ,.");
  }
  const report = JSON.parse(await validateManifest(real, "dev", serverData)) as ValidationReport;
  const errors = report.errors ?? [];
  if (!report.ok || report.manifest == null) {
    // The host-dependent refusals first (platform, host API, Node), as `plugin.enable` does.
    const first = errors.find((x) => x.code !== "PLUGIN_MANIFEST_INVALID") ?? errors[0];
    throw finErrorRaw(first?.code ?? "PLUGIN_MANIFEST_INVALID", first?.message ?? "the plugin's manifest does not validate", { ...(first?.details as object | undefined), dir: real, problems: errors });
  }
  const manifest = report.manifest;
  const id = String(manifest.id);
  if (!publisherScopes.devId(id)) {
    throw finError("PLUGIN_MANIFEST_INVALID", `developer mode loads @dev/<name> plugins, not ${id}`, { path: "/id", reason: "devPublisherRequired", id }, "Give the manifest the id @dev/<name> while you develop it.");
  }
  if (manifest.kind !== "code") {
    throw finError("PLUGIN_MANIFEST_INVALID", `${id} is a content pack; developer mode serves code plugins`, { path: "/kind", reason: "devCodeOnly", id });
  }
  if ((manifest.models ?? []).length > 0) {
    throw finError("PLUGIN_CONTRIBUTION_UNSUPPORTED", `${id} needs models, which this version of Finisher cannot provide yet`, { plugin: id, kind: "models" });
  }
  return { dir: real, manifest };
}

/** `PLUGINS_UNCONFINED` while the `plugin` profile is not enforced here (every host before 7C). */
export function devUnconfined(status: SandboxStatus = currentSandboxStatus()): SandboxWarning | undefined {
  const w = profileWarning("plugin", status.os, status.plugin);
  return w?.code === "PLUGINS_UNCONFINED" ? w : undefined;
}

/** Deletes every developer plugin's row and grants; answers the ids. */
export function clearDevPlugins(tables: PluginTables): string[] {
  const ids = tables
    .installed()
    .filter((r) => removable.goneAtStop(r))
    .map((r) => r.id);
  if (ids.length > 0) tables.store.tx(() => ids.forEach((id) => (tables.deletePlugin(id), tables.crashLoops.dropPlugin(id))));
  for (const id of ids) commandNamesOf(tables.store).dropDev(id);
  return ids;
}

/** Installs `dev` enabled, with every permission its manifest asks for granted, at `at`. */
export function installDevPlugin(tables: PluginTables, dev: DevPlugin, at: number): void {
  const { manifest } = dev;
  const id = String(manifest.id);
  tables.store.tx(() => {
    tables.deletePlugin(id);
    // Agents are asked before calling a developer plugin that can send data out (8J Task 2).
    const agentsUnasked = devAgentsUnasked(manifest.permissions ?? []);
    tables.addPlugin({ id, version: manifest.version, source: whatItIs.dev, treeHash: whatItIs.devTreeHash, dir: dev.dir, kind: "code", enabled: true, state: "active", agentsUnasked, installedBy: DEV_GRANTED_BY, installedAt: at });
    tables.setGrants(id, manifest.version, (manifest.permissions ?? []).map(canonical), DEV_GRANTED_BY, at);
  });
  // Its command names are its manifest's own, never recorded (#550).
  commandNamesOf(tables.store).useDev(id, [...(manifest.contributes?.commands ?? []), ...(manifest.contributes?.fileCommands ?? []).map((c) => ({ name: c.name }))]);
}

/**
 * The start's developer-mode step (before anything serves): rows an earlier run left go; `dev`,
 * when the person approved one, is loaded again (and asked again when it changed: #437) and
 * installed from that load until the scope closes, and warned about. A refusal fails the step
 * with a `DevRefusal`. The load and any question run before the (uninterruptible) acquire, so a
 * stop signal is not held up by an unanswered prompt.
 */
export const devPluginForRun = (tables: PluginTables, dev: ApprovedDevPlugin | undefined, log: (message: string) => void, audit?: Pick<Audit, "append">, clock: () => number = Date.now) =>
  Effect.gen(function* () {
    const fresh = dev === undefined ? undefined : yield* Effect.tryPromise({ try: () => activationLoad(dev), catch: (e) => new DevRefusal(e) });
    yield* Effect.acquireRelease(
      Effect.sync(() => {
        clearDevPlugins(tables);
        if (fresh === undefined) return;
        installDevPlugin(tables, fresh, clock());
        const id = String(fresh.manifest.id);
        const permissions = (fresh.manifest.permissions ?? []).length;
        // Audited as the console's install and grant, like an approved plan's (`plugins/rpc.ts`).
        const base = { pluginId: id, version: fresh.manifest.version, source: whatItIs.dev };
        audit?.append({ kind: "plugin.install", principal: DEV_PRINCIPAL, outcome: "ok", details: { ...base, permissionsAdded: permissions } });
        if (permissions > 0) audit?.append({ kind: "plugin.grant", principal: DEV_PRINCIPAL, outcome: "ok", details: { ...base, permissionsAdded: permissions } });
        log(`finisherd: developer plugin ${safe(id)} ${safe(fresh.manifest.version)} is served from ${safe(fresh.dir)} for this run only; agents and MCP clients cannot reach it`);
        const w = devUnconfined();
        if (w !== undefined) log(`finisherd: ${w.code} (${safe(id)}): ${w.message}`);
      }),
      () =>
        Effect.sync(() => {
          try {
            clearDevPlugins(tables);
          } catch {
            // The control store is busy or closing: the next start removes the row.
          }
        }),
    );
  });
