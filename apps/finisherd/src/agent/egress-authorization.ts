// What `default.plugin-egress` decided a call may run (8J Task 4 review, finding 3; plugins-first-
// class §6.3 M5): the plugin the policy resolved, bound so that the code which runs is the code
// that was decided on.
//
// - **The authorization** is the plugin id, its installed version, the digest of its granted
//   permissions (`grantsDigest`: every grant, canonical JSON, sorted) and the entry point the
//   call names (`fetch` of `plugin:<id>/fetch`, `analyze:<analyzer>`).
//   `commandRules` makes one for an agent's call it lets through whose per-plugin name resolves
//   (`rules-plugin-holds.ts`); the chain hands it to the handler (`ChainOptions.authorization`),
//   never through a payload.
// - **The handler** resolves the plugin again (`plugin.command.run`'s registry, `analysis.run`'s
//   analyzer choice) and refuses a call whose plugin is not the decided one (`drift`): `CONFLICT
//   {reason: pluginChanged}`, retryable, so the agent's next call is decided again (and asks).
// - **The job** carries it in its host-only state (`SubmitSpec.host.egress`, persisted, never in a
//   view or a worker's start): an automatic retry of the job reuses it, and the plugin host
//   checks it at every dispatch (`plugins/host/program.ts` `jobRow`): another version or other
//   grants than the decided ones fail the job. An agent's plugin job without one (a job queued
//   before M5 and resumed) is checked again there: it runs only when the egress rule would not
//   hold for its plugin now.
// - **The admission** (`egressAdmission`) refuses an `agent` owner's `plugin.command` or
//   `plugin.analyze` job without one: every such job passed the egress check (the runtime side of
//   `test/agent-rules-plugin-egress.test.ts`' inventory). A hook's job is an event's, never an
//   agent's call (M5's residual), and a plugin's own `job.submit` copies its calling job's.
// - **A run's own commit** (finding 4): the plugin host's `tx.commit` of a command run carries a
//   host-only `RunAuthorization` (`HostCommit.authorized`, a symbol only this process sets) keyed
//   to the run's job, principal, plugin version, command, project and branch; `commandRules`
//   does not hold the egress rule again for exactly that commit. Every other rule still applies.
import { createHash } from "node:crypto";
import { type FinError, isAgentSession, type JobOwner, type Principal, samePrincipal } from "@finisher/contracts";
import { finError } from "../errors.ts";
import type { PluginReach } from "./rules-plugin-holds.ts";

/** The plugin a call was decided on (module docs). */
export interface PluginAuthorization {
  readonly plugin: string;
  readonly version: string;
  readonly grants: string;
  readonly entry: string;
}

/** What the chain decided for a handler call: the plugin decided on, and the spend of the grant it consumed (`chain.ts` `spendGrant`). */
export interface CallDecision {
  readonly authorization?: PluginAuthorization;
  readonly spend?: () => void;
}

/** The authorization of a command run's own commit (module docs): host-only. */
export interface RunAuthorization {
  readonly job: string;
  readonly principal: { readonly kind: string; readonly id: string };
  /** `<id>@<version>`, as the commit's `via`. */
  readonly plugin: string;
  readonly command: string;
  readonly projectId: string;
  readonly branch: string;
}

const plain = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);

/** JSON with every object's keys sorted. */
function canonical(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map((x) => canonical(x ?? null)).join(",")}]`;
  if (plain(v)) {
    const keys = Object.keys(v).filter((k) => v[k] !== undefined).sort();
    return `{${keys.map((k) => `${JSON.stringify(k)}:${canonical(v[k])}`).join(",")}}`;
  }
  return JSON.stringify(v ?? null);
}

/**
 * The digest of a plugin's granted permissions: each grant (an object, or its JSON as
 * `plugin_grants` stores it) in canonical JSON, sorted. A grant that is not an object with a
 * string `perm` throws: a record that cannot be read is never a plugin without egress.
 */
export function grantsDigest(grants: ReadonlyArray<unknown>): string {
  const parsed = grants.map(parseGrant);
  return `sha256:${createHash("sha256").update(parsed.map(canonical).sort().join("\n")).digest("hex")}`;
}

/** A grant as stored or held: an object with a string `perm` (else it throws). */
export function parseGrant(g: unknown): Record<string, unknown> & { readonly perm: string } {
  const v = typeof g === "string" ? (JSON.parse(g) as unknown) : g;
  if (!plain(v) || typeof v.perm !== "string" || v.perm === "") throw new Error(`a plugin grant without its permission: ${typeof g === "string" ? g.slice(0, 80) : typeof g}`);
  return v as Record<string, unknown> & { readonly perm: string };
}

/**
 * The egress a plugin's grants reach, as sorted tokens: `net:<origin>` and `secrets:<name>`
 * (`net` or `secrets` with none listed: `net:` / `secrets:`). A remembered lift is bound to these
 * (`rules.ts`): a plugin whose tokens are not all among the approved ones is asked again.
 */
export function egressTokens(grants: ReadonlyArray<unknown>): string[] {
  const out = new Set<string>();
  for (const g of grants.map(parseGrant)) {
    if (g.perm !== "net" && g.perm !== "secrets") continue;
    const list = g.perm === "net" ? g.origins : g.names;
    const items = Array.isArray(list) ? list.filter((x): x is string => typeof x === "string") : [];
    if (items.length === 0) out.add(`${g.perm}:`);
    for (const x of items) out.add(`${g.perm}:${x}`);
  }
  return [...out].sort();
}

/** The entry point of a per-plugin name (`plugin:<id>/<entry>`), else undefined. */
export function entryOf(name: string, pluginId: string): string | undefined {
  const prefix = `plugin:${pluginId}/`;
  return name.startsWith(prefix) && name.length > prefix.length ? name.slice(prefix.length) : undefined;
}

/** The authorization of a call named `name` whose plugin resolved to `reach` (module docs). */
export function authorizationOf(name: string, reach: PluginReach | undefined): PluginAuthorization | undefined {
  if (reach?.kind !== "plugin") return undefined; // kind-check: a PluginReach, not a principal
  const entry = entryOf(name, reach.id);
  return entry === undefined ? undefined : { plugin: reach.id, version: reach.record.version, grants: reach.record.grants, entry };
}

/** `CONFLICT {reason: pluginChanged}`: the plugin the handler resolved is not the one decided on. */
export function pluginChanged(decided: PluginAuthorization, what: string): FinError {
  return finError(
    "CONFLICT",
    `this call was not run: plugin ${decided.plugin} changed after the call was decided (${what})`,
    { reason: "pluginChanged", name: `plugin:${decided.plugin}/${decided.entry}`, why: what },
    "Retry this call: it is decided again for the plugin as it is now (an agent's call into a plugin that can send data out may ask a person first).",
  );
}

/** Why `actual` is not the decided plugin, or undefined when it is (the same id, version, grants and entry point). */
export function drift(decided: PluginAuthorization | undefined, actual: PluginAuthorization): FinError | undefined {
  if (decided === undefined) return undefined;
  if (decided.plugin !== actual.plugin) return pluginChanged(decided, `the call now runs ${actual.plugin}`);
  if (decided.version !== actual.version) return pluginChanged(decided, `version ${actual.version}, decided on ${decided.version}`);
  if (decided.grants !== actual.grants) return pluginChanged(decided, "its granted permissions changed");
  if (decided.entry !== actual.entry) return pluginChanged(decided, `the call now runs ${actual.entry}, decided on ${decided.entry}`);
  return undefined;
}

/**
 * The refusal of a job of `<id>@<version>` while `installed` is another version (`jobRow`, and the
 * analyze kind's `prepare` and commit, which read the manifest before the runtime is resolved): a
 * job an agent's call was decided for says the plugin changed (its retry after an update too), so
 * the call is decided again; any other job's plugin is not found.
 */
export function versionRefusal(job: object, id: string, version: string, installed: string): FinError {
  const decided = egressOfJob(job);
  if (decided !== undefined) return pluginChanged(decided, `version ${installed}, decided on ${decided.version}`);
  return finError("PLUGIN_NOT_FOUND", `${id}@${version} is not the installed version`, { plugin: id, version, installed });
}

/** The decided plugin of an analyzer row (`analysis/choose.ts` `AnalyzerRow`): `analyze:<analyzer>`. */
export const analyzerAuthorization = (row: { readonly plugin: { readonly id: string; readonly version: string }; readonly grants: ReadonlyArray<unknown>; readonly contribution: { readonly id: string } }): PluginAuthorization => ({
  plugin: row.plugin.id,
  version: row.plugin.version,
  grants: grantsDigest(row.grants),
  entry: `analyze:${row.contribution.id}`,
});

/** The chain's authorization of a handler call (`ChainOptions.authorization`), if any. */
export function authorizationIn(options: object): PluginAuthorization | undefined {
  const a = (options as { authorization?: unknown }).authorization;
  return isAuthorization(a) ? a : undefined;
}

export function isAuthorization(a: unknown): a is PluginAuthorization {
  return plain(a) && typeof a.plugin === "string" && typeof a.version === "string" && typeof a.grants === "string" && typeof a.entry === "string";
}

/** A job's host-only state carrying `authorization` (module docs). */
export const egressHost = (authorization: PluginAuthorization | undefined): { readonly host?: { readonly egress: PluginAuthorization } } => (authorization === undefined ? {} : { host: { egress: authorization } });

/** The authorization a job's host-only state carries, if any. */
export function egressOfHost(host: unknown): PluginAuthorization | undefined {
  const e = plain(host) ? host.egress : undefined;
  return isAuthorization(e) ? e : undefined;
}

/** The authorization a job row carries (`JobRow.host`; a view has none). */
export const egressOfJob = (job: object): PluginAuthorization | undefined => egressOfHost((job as { host?: unknown }).host);

/** Whether `owner` is an agent principal whose plugin jobs need an authorization. */
export const agentOwned = (owner: Pick<JobOwner | Principal, "kind">): boolean => isAgentSession(owner);

/** Whether a run authorization is exactly for this commit (module docs). */
export function authorizesCommit(a: RunAuthorization | undefined, c: { readonly principal: Principal; readonly via: { readonly plugin: string; readonly command: string }; readonly payload: unknown }): boolean {
  if (a === undefined) return false;
  const p = plain(c.payload) ? c.payload : {};
  const tx = plain(p.tx) ? p.tx : {};
  return samePrincipal(a.principal, c.principal) && a.plugin === c.via.plugin && a.command === c.via.command && p.projectId === a.projectId && tx.branch === a.branch;
}

/** The kinds an agent's call runs plugin code by: a hook's job is an event's (module docs). */
const CALL_KINDS: ReadonlySet<string> = new Set(["plugin.command", "plugin.analyze"]);

/**
 * The admission's refusal of an `agent` owner's `plugin.command` or `plugin.analyze` job that
 * carries no decision of its plugin (module docs): `INTERNAL`, a site that submits plugin code
 * for an agent without the egress check. Undefined: admitted.
 */
export function egressAdmission(owner: Pick<JobOwner, "kind">, job: { readonly kind: string; readonly via?: { readonly plugin: string }; readonly host?: unknown }): FinError | undefined {
  if (!agentOwned(owner) || job.via === undefined || !CALL_KINDS.has(job.kind)) return undefined;
  const decided = egressOfHost(job.host);
  if (decided !== undefined && `${decided.plugin}@${decided.version}` === job.via.plugin) return undefined;
  return finError("INTERNAL", `an agent's ${job.kind} job of ${job.via.plugin} was submitted without its plugin's egress check`, { reason: "egressUnchecked", kind: job.kind, plugin: job.via.plugin });
}
