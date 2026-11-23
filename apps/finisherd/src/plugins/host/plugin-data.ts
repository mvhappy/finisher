// Plugin data (sp8 spec §3.3, §5.1; arch D53, #310): a plugin's `pluginData` is keyed by
// plugin + project + **holder**, not by the caller's rights. The directory is
// `<serverData>/plugins/pdata/@pub/name/<projectId|_>/<holder>/`, created on first use and only
// with `fs pluginData`. The holder is a function of the process key's class (`principalClass`),
// so one warm process always serves one holder:
// - `owner`: every person principal (`local`, `console`, `device`; a local server has one
//   person) and `system` work, which shared one directory before #310 too. Once principals
//   carry a `subject` (#309), a person other than the owner maps to `subject-<id>`; the
//   owner's subject stays `owner`, as D44 makes records written before a subject the owner's;
// - `session-<root session id>`: an agent session's tree. A child narrower than its root reads
//   and writes its tree's data (it still runs in its own process, and every host call is
//   narrowed to its rights): persistent state is not separated by rights (D53);
// - `cred-<kind>-<id>`: any other principal (an MCP credential);
// - a class that is not a plain `<kind>:<id>` gets a hashed name (`x<hex>`).
// A generation bump (`authority.ts`) never touches data. Nothing is removed while the server
// runs: a `session-`/`cred-` holder no live credential maps to gets no directory, and its
// directories go in the start's sweep (`sweepHolderData`), before any plugin process exists,
// and the start logs how many it removed and their size. The disk an ended holder keeps until
// then is an accepted cost (#336: no runtime removal can prove no plugin process still uses it);
// `owner` goes only with `plugin rm --purge-data`.
// The layout before #310 (`data/`, shared; `authdata/<authorityKey>/`, per rights) is moved at
// host start (`migratePluginData`).
import { createHash } from "node:crypto";
import { chmodSync, existsSync, lstatSync, mkdirSync, readdirSync, renameSync, rmdirSync, rmSync } from "node:fs";
import { dirname, join, sep } from "node:path";
import type { JobView } from "@finisher/contracts";
import { isJobRights } from "@finisher/contracts";
import type { Permission } from "@finisher/core-types";
import { finError } from "../../errors.ts";
import { projectOfJob } from "../../jobs/kinds.ts";
import { principalClass, type RootSessionOf } from "./keys.ts";

export const PLUGIN_DATA = ["plugins", "pdata"] as const;
/** The layouts before #310, moved at start. */
export const LEGACY_DATA = ["plugins", "data"] as const;
export const LEGACY_AUTHDATA = ["plugins", "authdata"] as const;
/** The holder of person principals and `system` work. */
export const OWNER_HOLDER = "owner";

const PLAIN_ID = /^[A-Za-z0-9_]+$/;
const SAFE_PART = /^[A-Za-z0-9_][A-Za-z0-9._-]*$/;

/** The holder of a class (`principalClass`): `owner`, `session-<root>`, `cred-<kind>-<id>`, else hashed. */
export function holderOfClass(cls: string): string {
  if (cls === "person" || cls === "system") return OWNER_HOLDER;
  const m = /^([a-z]+):(.+)$/.exec(cls);
  if (m !== null && PLAIN_ID.test(m[2] as string)) return m[1] === "agent" ? `session-${m[2]}` : `cred-${m[1]}-${m[2]}`;
  return `x${createHash("sha256").update(cls).digest("hex").slice(0, 16)}`;
}

/**
 * What the holders need of the credentials: the live ones, when they can be listed, and every
 * change (a cached view is dropped).
 */
/** A live credential as `Credentials.list` gives it: its clock fields bound a cached view. */
export interface LiveCredential {
  readonly kind: string;
  readonly id: string;
  readonly createdAt?: number | undefined;
  readonly lastUsedAt?: number | undefined;
  readonly idleExpiryS?: number | undefined;
  readonly absoluteExpiryAt?: number | undefined;
}

export interface LiveCredentials {
  list?(): ReadonlyArray<LiveCredential>;
  onChange?(f: (c: { readonly kind: string; readonly id: string; readonly change: "minted" | "ended" }) => void): () => void;
}

/** The holders of the live credentials, at one moment. */
export interface HolderView {
  readonly holders: ReadonlySet<string>;
  /** Every agent credential's root was looked up: whether a `session-*` holder is live is known. */
  readonly sessionsKnown: boolean;
  /**
   * When the first of them may expire by the clock (no change is told then): a cached view is
   * stale from that moment (a use since only moves an idle expiry later, never earlier).
   */
  readonly validUntil: number;
}

/** When `c` expires by the clock, as far as its fields tell (`Infinity` when they do not). */
function expiryOf(c: LiveCredential): number {
  const idle = c.idleExpiryS === undefined ? Infinity : (c.lastUsedAt ?? c.createdAt ?? 0) + c.idleExpiryS * 1000;
  return Math.min(idle, c.absoluteExpiryAt ?? Infinity);
}

/**
 * The holders of every live credential (pass `sessionRootsStrict`: a root lookup that throws
 * leaves the `session-*` holders unknown, never another's); `undefined` when the credentials
 * cannot be listed.
 */
export function holderView(creds: LiveCredentials, rootSessionOf: RootSessionOf): HolderView | undefined {
  if (creds.list === undefined) return undefined;
  let live: ReadonlyArray<LiveCredential>;
  try {
    live = creds.list();
  } catch {
    return undefined;
  }
  const holders = new Set<string>();
  let sessionsKnown = true;
  let validUntil = Infinity;
  for (const c of live) {
    validUntil = Math.min(validUntil, expiryOf(c));
    try {
      holders.add(holderOfClass(principalClass({ kind: c.kind, id: c.id } as never, rootSessionOf)));
    } catch {
      sessionsKnown = false;
    }
  }
  return { holders, sessionsKnown, validUntil };
}

/**
 * Whether `holder` has a live credential: `true` (also for `owner`, subjects and other names,
 * which never end with a credential), `false`, or `undefined` when `view` cannot tell.
 */
export function holderLive(view: HolderView | undefined, holder: string): boolean | undefined {
  if (!endsWithCredential(holder)) return true;
  if (view === undefined) return undefined;
  if (view.holders.has(holder)) return true;
  return holder.startsWith("session-") && !view.sessionsKnown ? undefined : false;
}

/** The `fs pluginData` grant's access, if granted. */
export function pluginDataAccess(grants: ReadonlyArray<Permission>): "read" | "readWrite" | undefined {
  let access: "read" | "readWrite" | undefined;
  for (const g of grants) if (g.perm === "fs" && g.scope === "pluginData") access = access === "readWrite" || g.access === "readWrite" ? "readWrite" : "read";
  return access;
}

/** `@pub/name@version` → `["@pub", "name"]`, or `@pub/name`. */
function idParts(plugin: string): [string, string] {
  const id = plugin.lastIndexOf("@") > 0 ? plugin.slice(0, plugin.lastIndexOf("@")) : plugin;
  const [pub, name, ...rest] = id.split("/");
  if (pub === undefined || !pub.startsWith("@") || !SAFE_PART.test(pub.slice(1)) || name === undefined || !SAFE_PART.test(name) || rest.length > 0) {
    throw finError("PLUGIN_NOT_FOUND", "a plugin job names no valid plugin id", { reason: "pluginId" });
  }
  return [pub, name];
}

/** `<projectId|_>` as one path part. */
function projectPart(project: string | undefined): string {
  if (project === undefined) return "_";
  if (!SAFE_PART.test(project)) throw finError("INVALID_REQUEST", "a plugin job's project is not a plain id", { field: "project" });
  return project;
}

/** `holder`'s `pluginData` directory for `plugin` (`<id>` or `<id>@<version>`) in `project`. */
export function pluginDataPath(serverData: string, plugin: string, project: string | undefined, holder: string): string {
  const [pub, name] = idParts(plugin);
  if (!SAFE_PART.test(holder)) throw finError("INTERNAL", "a plugin data holder is not a plain name", { holder });
  return join(serverData, ...PLUGIN_DATA, pub, name, projectPart(project), holder);
}

/**
 * The `data` handle's root (`FIN_PLUGIN_ROOT_DATA`) for `job` as `holder`: created (0700) on this first use;
 * `undefined` unless the job's grants hold `fs pluginData`, and when `refuse` holds for the
 * holder or the path (an ended holder, a destination the start could not move into).
 */
export function jobDataDir(serverData: string, job: JobView, holder: string, refuse: (holder: string, path: string) => boolean = () => false): { readonly path: string; readonly write: boolean; readonly holder: string } | undefined {
  if (!isJobRights(job.rights) || job.via === undefined) return undefined;
  const access = pluginDataAccess(job.rights.grants as ReadonlyArray<Permission>);
  if (access === undefined) return undefined;
  const path = pluginDataPath(serverData, job.via.plugin, projectOfJob(job), holder);
  if (refuse(holder, path)) return undefined;
  mkdirSync(path, { recursive: true, mode: 0o700 });
  if (process.platform !== "win32") chmodSync(path, 0o700);
  return { path, write: access === "readWrite", holder };
}

/** `dir`'s entries that are directories; none when it is absent. */
function subdirs(dir: string): string[] {
  try {
    return readdirSync(dir, { withFileTypes: true })
      .filter((d) => d.isDirectory())
      .map((d) => d.name);
  } catch {
    return [];
  }
}

/** Every `<plugin>/<project>/<holder>` directory under `root`, with its holder. */
function eachHolderDir(root: string, f: (dir: string, holder: string) => void): void {
  for (const pub of subdirs(root)) for (const name of subdirs(join(root, pub))) for (const proj of subdirs(join(root, pub, name))) for (const h of subdirs(join(root, pub, name, proj))) f(join(root, pub, name, proj, h), h);
}

/** Whether a holder ends with a credential (`session-*`, `cred-*`); `owner`, subjects and others never do. */
export const endsWithCredential = (holder: string): boolean => holder.startsWith("session-") || holder.startsWith("cred-");

/**
 * At start: removes the `session-*` and `cred-*` directories whose holder `view` knows has no
 * live credential. Fails closed: what the view cannot tell is kept. A directory that cannot be
 * removed is warned about and left for a later start, never a reason not to start. How many
 * were removed; `report` hears it once with their size, when any were (#336).
 */
export function sweepHolderData(serverData: string, view: HolderView | undefined, warn: (message: string) => void = () => {}, report?: (removed: number, bytes: number) => void): number {
  let n = 0;
  let bytes = 0;
  eachHolderDir(join(serverData, ...PLUGIN_DATA), (dir, h) => {
    if (holderLive(view, h) !== false) return;
    const size = report === undefined ? 0 : sizeOf(dir);
    try {
      rmSync(dir, { recursive: true, force: true });
      n++;
      bytes += size;
    } catch (e) {
      warn(`cannot remove the plugin data of an ended holder ${dir}: ${String(e)}`);
    }
  });
  if (n > 0) report?.(n, bytes);
  return n;
}

/**
 * The bytes of the files under `path`, links not followed, names kept as raw bytes (a name that
 * is not UTF-8 is still counted); what cannot be read counts 0. It runs at the start, before
 * any plugin process exists, and only feeds the start's log line.
 */
function sizeOf(path: string | Buffer): number {
  try {
    const st = lstatSync(path);
    if (!st.isDirectory()) return st.isFile() ? st.size : 0;
    const dir = Buffer.isBuffer(path) ? path : Buffer.from(path);
    return readdirSync(dir, { encoding: "buffer" }).reduce((sum, name) => sum + sizeOf(Buffer.concat([dir, Buffer.from(sep), name])), 0);
  } catch {
    return 0;
  }
}

/** The start's sweep line (#336), per directory (a holder has one per project): `removed 2 plugin data directories of ended holders (1.5 MiB)`. */
export function sweepReport(removed: number, bytes: number): string {
  return `removed ${removed} plugin data director${removed === 1 ? "y" : "ies"} of ended holders (${(bytes / (1024 * 1024)).toFixed(1)} MiB)`;
}

/** Removes `dir` and its parents up to (not including) `stop` while they are empty. */
function pruneEmpty(dir: string, stop: string): void {
  for (let d = dir; d.length > stop.length && d.startsWith(stop); d = dirname(d)) {
    try {
      rmdirSync(d);
    } catch {
      return;
    }
  }
}

/**
 * Moves the layout before #310 (run at host start, before any job): each
 * `data/@pub/name/<project>/` becomes `pdata/@pub/name/<project>/owner/` (one rename each; a
 * target that exists is kept and the source left, with a warning), `authdata/` is removed (it
 * was deleted at every generation change already), and emptied `data/` levels go. Answers how
 * many directories moved and the destinations a move failed for: they must not be used (and
 * so created empty) before a later start moves them (review of #310).
 */
export function migratePluginData(serverData: string, warn: (message: string) => void): { readonly moved: number; readonly blocked: ReadonlySet<string> } {
  const plugins = join(serverData, "plugins");
  const old = join(serverData, ...LEGACY_DATA);
  const blocked = new Set<string>();
  let n = 0;
  for (const pub of subdirs(old))
    for (const name of subdirs(join(old, pub)))
      for (const proj of subdirs(join(old, pub, name))) {
        const from = join(old, pub, name, proj);
        const to = join(serverData, ...PLUGIN_DATA, pub, name, proj, OWNER_HOLDER);
        if (existsSync(to)) {
          warn(`plugin data ${join(pub, name, proj)} exists in both layouts; the new one is kept and ${from} is left in place`);
          continue;
        }
        try {
          mkdirSync(dirname(to), { recursive: true, mode: 0o700 });
          renameSync(from, to);
          n++;
        } catch (e) {
          blocked.add(to);
          warn(`cannot move plugin data ${from}: ${String(e)}`);
        }
      }
  for (const pub of subdirs(old)) for (const name of subdirs(join(old, pub))) pruneEmpty(join(old, pub, name), plugins);
  pruneEmpty(old, plugins);
  try {
    rmSync(join(serverData, ...LEGACY_AUTHDATA), { recursive: true, force: true });
  } catch (e) {
    warn(`cannot remove the plugin data layout before #310 (${join(serverData, ...LEGACY_AUTHDATA)}): ${String(e)}`);
  }
  return { moved: n, blocked };
}
