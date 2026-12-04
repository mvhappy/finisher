// A plugin job's rights (sp8 spec §3.7; sp8b plan Decision 8): the invoker's principal
// intersected with the plugin's grants, computed once when the job is submitted (stored as the
// job's `rights`) and narrowed again on every host call against the invoker as it is now, so a
// revoked credential fails the next call and a narrowed one narrows it.
//
// Mapping (spec §3.7): `project:read` → `project.read`; `project:write` → `project.write`
// (only the `tx.commit` of a command's returned transaction, Task 9); `media:read` →
// `library.read` (and asset reads); `jobs:submit` → `jobs.submit` (the plugin's own kinds,
// 8C). A plugin holds a scope only when the invoker holds it **and** the plugin was granted
// its permission; the other permissions (`net`, `fs`, …) are the plugin's own and are read
// from `grants`. No other scope is representable (`PluginScope` is a closed set of four), so
// no plugin ever holds a human-only scope, `branch.protected`, `review.decide`,
// `project.admin`, `auth.admin` or `diagnostics.*`.
import { createHash } from "node:crypto";
import type { FinError, JobOwner, Principal, Scope, Session } from "@finisher/contracts";
import { HUMAN_ONLY, isAgentSession, samePrincipal, SCOPES } from "@finisher/contracts";
import type { HostMethod, JobRights, Permission, PluginScope, Reach } from "@finisher/core-types";
import { finError } from "../../errors.ts";
import { CONSOLE, LOCAL } from "../../principal.ts";

/** The permissions that map to a sub-project 5 scope, and that scope (spec §3.7). */
export const SCOPE_OF_PERMISSION = {
  "project:read": "project.read",
  "project:write": "project.write",
  "media:read": "library.read",
  "jobs:submit": "jobs.submit",
} as const satisfies Record<string, PluginScope & Scope>;

export type ScopedPermission = keyof typeof SCOPE_OF_PERMISSION;

/** Every scope a plugin may hold, in a fixed order. */
export const PLUGIN_SCOPES: ReadonlyArray<PluginScope> = Object.values(SCOPE_OF_PERMISSION);

/**
 * Host methods `fin-plugin-api` types whose host side a later batch serves: `calls.ts` answers
 * them `INVALID_REQUEST {method, feature: "call:<method>", reason: featureMissing}` before
 * decoding, their ids are `fin-plugin-api`'s `PENDING_FEATURES` (not announced or validated
 * against, arch D39), and they have no permission row. None since 8C Task 16 served the
 * analysis calls (`media.pcm`, `analysis.get|find`, `job.submit`).
 */
export const PENDING_METHODS = [] as const satisfies ReadonlyArray<HostMethod>;

/** The host methods this host serves. */
export type ServedMethod = Exclude<HostMethod, (typeof PENDING_METHODS)[number]>;

/**
 * The permission each served host method needs (`log` needs none). A method of
 * `EITHER_PERMISSION` takes any one of its row there instead (this row is its first).
 */
export const METHOD_PERMISSION: Readonly<Record<ServedMethod, Permission["perm"] | undefined>> = {
  "project.snapshot": "project:read",
  "project.view": "project:read",
  "net.fetch": "net",
  "net.read": "net",
  log: undefined,
  "media.pcm": "media:read",
  "analysis.get": "project:read",
  "analysis.find": "project:read",
  "job.submit": "jobs:submit",
  // 8K Task 9: a plugin's own surfaces, on its job's project (`plugins/ui/host-calls.ts`).
  "ui.state.set": undefined,
  "ui.notify": undefined,
  "ui.reveal": undefined,
};

/** Methods either of whose permissions is enough (spec 8 §3.6: `project:read` or `media:read`). */
export const EITHER_PERMISSION: Readonly<Partial<Record<ServedMethod, ReadonlyArray<Permission["perm"]>>>> = {
  "analysis.get": ["project:read", "media:read"],
  "analysis.find": ["project:read", "media:read"],
};

/** The invoker as rights read it: a principal's kind, id, scopes and project reach. */
export type Invoker = Pick<Principal, "id" | "scopes" | "projects"> & { readonly kind: string };

/**
 * Work the host starts itself (`system` owner): every scope a plugin can map to, every project.
 * It is no person, so it never holds a human-only scope either.
 */
export function systemInvoker(id: string): Invoker {
  return { kind: "system", id, scopes: SCOPES.filter((s) => !HUMAN_ONLY.has(s)), projects: "*" };
}

const toReach = (r: "*" | ReadonlyArray<string>): Reach => (r === "*" ? "all" : [...r]);

const intersect = (a: Reach, b: Reach): Reach => (a === "all" ? (b === "all" ? "all" : [...b]) : b === "all" ? [...a] : a.filter((x) => b.includes(x)));

/** Whether `reach` includes `id`. */
export function reaches(reach: Reach, id: string): boolean {
  return reach === "all" || reach.includes(id);
}

/** The rights an authority key hashes (spec §3.3): everything plugin-relevant but the principal. */
export type HashedRights = Pick<JobRights, "class" | "scopes" | "projects" | "branch" | "libraries" | "grants">;

/**
 * Canonical JSON of `v`: object keys sorted, `undefined` members left out; with `sortLists`,
 * an array whose items are all strings is deduplicated and sorted. Any other array (objects,
 * numbers, mixed) keeps its order and duplicates: callers that need those order-insensitive
 * canonicalise and sort the items themselves (as `rightsHash` does for grants).
 */
function canonical(v: unknown, sortLists: boolean): string {
  if (Array.isArray(v)) {
    const items = sortLists && v.every((x) => typeof x === "string") ? [...new Set(v as string[])].sort() : v;
    return `[${items.map((x) => canonical(x, sortLists)).join(",")}]`;
  }
  if (v !== null && typeof v === "object") {
    const o = v as Record<string, unknown>;
    return `{${Object.keys(o)
      .filter((k) => o[k] !== undefined)
      .sort()
      .map((k) => `${JSON.stringify(k)}:${canonical(o[k], sortLists)}`)
      .join(",")}}`;
  }
  return JSON.stringify(v);
}

/**
 * The hash of the rights' authority (spec §3.3, Decision 28): the class, the scopes, the
 * project, branch and library reach and the grants, order-insensitive, without the principal,
 * so two callers of one class with identical rights hash the same and any difference splits
 * them. 32 lower-case hex characters.
 */
export function rightsHash(r: HashedRights): string {
  const core = {
    class: r.class,
    scopes: r.scopes,
    projects: r.projects,
    branch: r.branch ?? null,
    libraries: r.libraries,
    grants: r.grants.map((g) => canonical(g, true)).sort(),
  };
  return createHash("sha256").update(canonical(core, true)).digest("hex").slice(0, 32);
}

/**
 * An agent session's branch reach for its plugins: an editing session's root branch (its
 * subtree), or a `plan` session's base branch alone, read-only (owner decision 2026-11-18,
 * Gitea #21): its rights carry `branch: {root: base, subtree: false}` and never `project.write`.
 */
export type SessionReach = string | { readonly root: string; readonly readOnly: true };

/** `session`'s reach (above); none for a session that has neither (an agent credential that is no session's). */
export function sessionReach(session: Pick<Session, "mode" | "rootBranch" | "base"> | undefined): SessionReach | undefined {
  if (session === undefined) return undefined;
  if (session.rootBranch !== undefined) return session.rootBranch;
  return session.mode === "plan" ? { root: session.base.branch, readOnly: true } : undefined;
}

export interface RightsInput {
  readonly invoker: Invoker;
  /** The plugin's permissions as granted for the version the job runs (`plugin_grants`). */
  readonly grants: ReadonlyArray<Permission>;
  /** The process key's principal class (`principalClass`). */
  readonly class: string;
  /** An agent session's reach (`sessionReach`): its root's subtree (7A-2), or a plan session's base read-only (#21). */
  readonly sessionRoot?: SessionReach | undefined;
  /** The class's policy generation now (`AuthorityGenerations.of`); 0 when omitted. */
  readonly generation?: number | undefined;
}

/** Decision 8: invoker ∩ grants, as the job stores it. */
export function rightsFor(input: RightsInput): JobRights {
  const granted = new Set(input.grants.map((g) => g.perm));
  const held = new Set<string>(input.invoker.scopes);
  const reach = input.sessionRoot;
  const readOnly = typeof reach === "object";
  const scopes = (Object.entries(SCOPE_OF_PERMISSION) as Array<[ScopedPermission, PluginScope]>)
    .filter(([perm, scope]) => granted.has(perm) && held.has(scope) && !(readOnly && scope === "project.write"))
    .map(([, scope]) => scope);
  // An `agent` credential that is no session's (no root branch) reaches no project: an agent's
  // reads are bounded by its session's subtree, and without one there is nothing to bound them.
  const sessionless = isAgentSession(input.invoker) && reach === undefined;
  // v1 library reach (`library/reach.ts`): `library.read` reaches every library of this server.
  const libraries: Reach = scopes.includes("library.read") && !sessionless ? "all" : [];
  const hashed: HashedRights = {
    class: input.class,
    scopes,
    projects: sessionless ? [] : toReach(input.invoker.projects),
    ...(reach === undefined ? {} : { branch: readOnly ? { root: reach.root, subtree: false } : { root: reach, subtree: true } }),
    libraries,
    grants: input.grants.map((g) => structuredClone(g)),
  };
  return { principal: { kind: input.invoker.kind, id: input.invoker.id }, ...hashed, rightsHash: rightsHash(hashed), generation: input.generation ?? 0 };
}

/**
 * `rights` narrowed by the invoker as it is now (`live`): scopes, projects and libraries are
 * each intersected, so nothing the job was given at submit widens; a revoked or expired
 * invoker (`live` undefined) is `CREDENTIAL_REVOKED`. The grants are the job's own (an update
 * runs a new version under new rights; a revocation stops the plugin, Task 5). `rightsHash`
 * and `generation` stay the job's: they name the authority (and process) the job runs under,
 * not what one call may do now.
 */
export function narrowRights(rights: JobRights, live: Invoker | undefined): JobRights | FinError {
  if (live === undefined || !samePrincipal(live, rights.principal)) {
    return finError(
      "CREDENTIAL_REVOKED",
      `the ${rights.principal.kind} this plugin acts for is no longer allowed to act`,
      { principal: rights.principal.kind },
      "Run the command again with a live credential.",
    );
  }
  // `subtree: false` is only ever a plan session's read-only base (`rightsFor`).
  const b = rights.branch ?? undefined;
  const now = rightsFor({ invoker: live, grants: rights.grants, class: rights.class, sessionRoot: b === undefined ? undefined : b.subtree ? b.root : { root: b.root, readOnly: true } });
  const scopes = rights.scopes.filter((s) => now.scopes.includes(s));
  return {
    ...rights,
    scopes,
    projects: intersect(rights.projects, now.projects),
    libraries: scopes.includes("library.read") ? intersect(rights.libraries, now.libraries) : [],
  };
}

/**
 * `rights` with library reach only (8C Task 17-run's `analysis.runLibrary`; Task 18's
 * `StageSpec.job` reuses it, Decision 21, pl §3.7): no project, no branch, no project scope,
 * the libraries (narrowed to `only` when given) and grants kept, hashed again at the same generation. A job with these rights
 * reaches a library file by its catalogue row alone (`calls-analysis.ts`).
 */
export function libraryOnlyRights(rights: JobRights, only?: ReadonlyArray<string>): JobRights {
  const libraries: Reach = rights.libraries === "all" ? (only === undefined ? "all" : [...only]) : rights.libraries.filter((l) => only === undefined || only.includes(l));
  const hashed: HashedRights = {
    class: rights.class,
    scopes: rights.scopes.filter((s) => s !== "project.read" && s !== "project.write"),
    projects: [],
    libraries,
    grants: rights.grants.map((g) => structuredClone(g)),
  };
  return { principal: { ...rights.principal }, ...hashed, rightsHash: rightsHash(hashed), generation: rights.generation };
}

export function permissionDenied(perm: string, missing: "grant" | "invoker"): FinError {
  return finError(
    "PLUGIN_PERMISSION_DENIED",
    missing === "grant" ? `the plugin was not granted ${perm}` : `the plugin has ${perm}, but whoever ran it does not`,
    { perm, missing },
    missing === "grant"
      ? "A person approves a plugin's permissions when installing or updating it: update the plugin to a version that asks for this permission."
      : "Run the command as a principal that holds this right.",
  );
}

/**
 * Whether `rights` hold `perm`: a scope-mapped permission needs the grant and the invoker's
 * scope; any other permission needs the grant. `PLUGIN_PERMISSION_DENIED {perm, missing}`.
 */
export function requirePermission(rights: JobRights, perm: Permission["perm"]): FinError | undefined {
  if (!rights.grants.some((g) => g.perm === perm)) return permissionDenied(perm, "grant");
  const scope = (SCOPE_OF_PERMISSION as Record<string, PluginScope | undefined>)[perm];
  if (scope !== undefined && !rights.scopes.includes(scope)) return permissionDenied(perm, "invoker");
  return undefined;
}

/**
 * Whether `rights` hold any one of `perms` (8C Task 16 design decision 2): the first one held is
 * enough. A refusal names `missing: invoker` for a permission that is granted but whose scope the
 * invoker lacks, else the first permission with `missing: grant`.
 */
export function requireAnyPermission(rights: JobRights, perms: ReadonlyArray<Permission["perm"]>): FinError | undefined {
  const refusals = perms.map((p) => requirePermission(rights, p));
  if (refusals.some((r) => r === undefined)) return undefined;
  const invoker = refusals.find((r) => (r?.details as { missing?: unknown } | undefined)?.missing === "invoker");
  return invoker ?? permissionDenied(perms[0] ?? "", "grant");
}

/** The principal of a job's owner as it is now, or `undefined` when it has ended. */
export type LiveInvoker = (owner: JobOwner) => Invoker | undefined;

export interface LiveSources {
  /** `agent` and `mcp` credentials (`Credentials.lookup`): live ones only. */
  readonly credential?: (ref: { kind: "agent" | "mcp"; id: string }) => Principal | undefined;
  /** Devices (`Devices.get` → `principalOf`): live ones only. */
  readonly device?: (id: string) => Principal | undefined;
}

/** The live invoker of each principal kind: `console`, `local` and `system` never end. */
export function liveInvokers(src: LiveSources): LiveInvoker {
  return (owner) => {
    // kind-classifier: job owner → its live invoker
    switch (owner.kind) {
      case "console":
        return CONSOLE;
      case "local":
        return LOCAL;
      case "system":
        return systemInvoker(owner.id);
      case "agent":
      case "mcp":
        return src.credential?.({ kind: owner.kind, id: owner.id });
      case "device":
        return src.device?.(owner.id);
      default:
        return undefined;
    }
  };
}

/**
 * Who acts, for audit and the journal (spec §3.7): `plugin:<id>@<version>` acting for the
 * invoker. `via` is the job's `via.plugin`.
 */
export function pluginActor(via: string, rights: JobRights): { readonly kind: "plugin"; readonly id: string; readonly for: { readonly kind: string; readonly id: string } } {
  return { kind: "plugin", id: via, for: { kind: rights.principal.kind, id: rights.principal.id } };
}
