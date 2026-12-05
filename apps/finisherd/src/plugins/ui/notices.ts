// A plugin's reveals and toasts (plan 8K Task 9; first-class spec §5.7, §5.9, §5.15, §6.4):
// `ui.reveal` and `ui.notify` from its running code, `plugin.ui.reveal` from an agent or a
// person, and the open of a reveal (`plugin.ui.render` with `reveal`). A reveal, in order:
// 1. is bound to its caller's reach: the project must be known to the server and, with the
//    branch, lie in the caller's rights (a job's narrowed rights; an RPC caller's own, an agent's
//    within its session's subtree): `PROJECT_NOT_FOUND` or `BRANCH_NOT_ALLOWED` otherwise, and the
//    branch resolves to its id;
// 2. names a plugin installed, enabled and active (`PLUGIN_NOT_FOUND`) and offered in the project
//    (`PLUGIN_NOT_ENABLED_FOR_PROJECT`), and one of its panes or panels that is revealable
//    (`UI_SURFACE_UNKNOWN`, `{reason: notRevealable}` for one that is not);
// 3. collapses into an identical one (same caller, plugin, surface, project, branch and ids) sent
//    within `REVEAL_COLLAPSE_MS` (answered, nothing sent, no budget spent), or is refused when the
//    plugin's notice budget is spent (`budget.ts`, peeked: `UI_RATE_LIMITED {retryAfterMs}`,
//    dropped and counted), before anything costly is read;
// 4. carries ids only (`fin_plugin_api` `check_args`), each resolving on that branch, which is
//    read only when there are ids (`NOT_FOUND {id, branch}`): an id of another branch reveals
//    nothing;
// 5. in one synchronous step: the plugin is still the version and tree that was checked
//    (`PLUGIN_NOT_FOUND` when gone, `CONFLICT {reason: pluginChanged}` when updated), the collapse
//    is read again, the budget is spent, and it is sent to the subscribers viewing that project
//    and branch now (`subscribe.ts`), never to anyone its caller names.
// A person's reveal opens the surface on that person's own connections (`mode: open`); every other
// viewer gets a host-drawn suggestion that never takes focus (`suggest`): a plugin cannot raise
// itself on anyone else's screen (§5.7). Anyone else's reveal (an agent's, a job an agent ran,
// `fin`'s) is a suggestion to everyone. Its `origin` is the server's record of the caller (`person`,
// `agent`, or `other`), kept with the reveal. The caller is answered `{}`: nothing of who saw it,
// or of the surface, returns.
// Opening a reveal checks it all again for the opener: it was sent to this connection for this
// project, branch, plugin and surface (`NOT_FOUND {kind: reveal}` otherwise, as for an unknown or
// expired one), the plugin is still enabled and offered, the surface still revealable, the
// opener still reaches the project and branch, and every id still resolves there; the plugin's
// version and tree once more at the end, and the render refuses any other (`render.ts`).
// A toast names one of the plugin's declared toasts (`ui.surfaces.toasts`, `UI_SURFACE_UNKNOWN`
// otherwise), spends the same budget, and goes to every person watching the job's project,
// labelled with its plugin and origin; never into an agent's session.
import { randomBytes } from "node:crypto";
import { type FinError, isAgentSession, type Principal, RULE_WHO, samePrincipal, type Session } from "@finisher/contracts";
import type { JobRights, Pane, Permission, PluginUiStreamItem, RevealArg, UiContributions, UiOrigin, UiPanel } from "@finisher/core-types";
import { pluginUiMissingIds } from "@finisher/fin-node";
import { Effect } from "effect";
import { outOfReach } from "../../chain/fixes.ts";
import { finError, toFinError } from "../../errors.ts";
import { checkBranch, type ReachDeps } from "../host/reach.ts";
import { type Invoker, type SessionReach, sessionReach } from "../host/rights.ts";
import type { InstalledFull } from "../tables.ts";
import type { UiBudgets } from "./budget.ts";
import { pluginChanged } from "./render.ts";
import { contextDigest } from "./state.ts";
import type { UiHub } from "./subscribe.ts";

/** A reveal's arguments: name → an id or ids (`fin_plugin_api` `RevealArgs`). */
type RevealArgs = Readonly<Record<string, RevealArg>>;

/** How long an identical reveal collapses into the one sent (`fin_plugin_api` `REVEAL_COLLAPSE_MS`). */
export const REVEAL_COLLAPSE_MS = 60_000;
/** How long a sent reveal may be opened. */
export const REVEAL_OPEN_MS = 10 * 60_000;
/** The most sent reveals kept for their open (oldest first out). */
export const REVEALS_KEPT = 1024;

export interface NoticeDeps {
  readonly host: { rightsOf(invoker: Invoker, grants: ReadonlyArray<Permission>, sessionRoot?: SessionReach): JobRights };
  readonly projects: {
    /** Whether the server knows the project, open or indexed (`main` resolves without it). */
    known(projectId: string): boolean;
    resolveBranch(projectId: string, branch: string): Effect.Effect<string, FinError>;
    snapshot(projectId: string, branch: string): Effect.Effect<{ readonly project: unknown }, FinError>;
  };
  readonly installed: (id: string) => InstalledFull | undefined;
  readonly grants: (id: string) => ReadonlyArray<Permission>;
  /** The plugin's `contributes.ui` (`render.ts`' cache). */
  readonly uiOf: (row: InstalledFull) => Effect.Effect<UiContributions | undefined, FinError>;
  readonly offer?: (projectId: string, pluginId: string) => Effect.Effect<void, FinError>;
  /** The host calls' branch reach (`PluginHost.reach`); `undefined` until the host serves them. */
  readonly reach: () => Pick<ReachDeps, "subtree"> | undefined;
  /** An agent principal's session (its branch reach). */
  readonly sessionOf?: (p: Principal) => Session | undefined;
  readonly hub: UiHub;
  readonly budgets: UiBudgets;
  readonly clock: () => number;
}

/** Who calls: kind and id. */
type Who = { readonly kind: string; readonly id: string };

/** Who asks: a person's or agent's RPC (its principal), or a plugin job (its narrowed rights and owner). */
export type NoticeCaller = { readonly principal: Principal } | { readonly rights: JobRights; readonly owner: Who };

export interface RevealAsk {
  readonly projectId: string;
  readonly branch: string;
  readonly plugin: string;
  readonly surface: string;
  readonly args?: RevealArgs | undefined;
  /** The method the budget's refusal names (`ui.reveal`, `plugin.ui.reveal`). */
  readonly method: string;
}

/** A sent reveal, as the server keeps it for its open (and for what later tasks read: its origin). */
interface Sent {
  readonly plugin: string;
  readonly surface: string;
  readonly projectId: string;
  readonly branch: string;
  readonly args: RevealArgs;
  readonly origin: UiOrigin;
  readonly by: Who;
  readonly to: ReadonlySet<string>;
  readonly at: number;
}

/** What an open checked: the reveal's ids, and the plugin version and tree its checks read. */
export interface Opened {
  readonly args: RevealArgs;
  readonly checked: Pick<InstalledFull, "version" | "treeHash">;
}

const invokerOf = (p: Principal): Invoker => ({ kind: p.kind, id: p.id, scopes: p.scopes, projects: p.projects });
const notFound = (id: string): FinError => finError("PLUGIN_NOT_FOUND", `${id} is not installed and enabled`, { plugin: id });
const noReveal = (id: string): FinError => finError("NOT_FOUND", "there is no such reveal to open", { kind: "reveal", id });
const unknownSurface = (plugin: string, surface: string, notRevealable = false): FinError =>
  finError("UI_SURFACE_UNKNOWN", notRevealable ? `${plugin}'s surface ${surface} cannot be revealed` : `${plugin} has no surface ${surface}`, { plugin, surface, ...(notRevealable ? { reason: "notRevealable" } : {}) });
export const rateLimited = (plugin: string, method: string, retryAfterMs: number): FinError =>
  finError("UI_RATE_LIMITED", `${plugin} called ${method} too often; try again in ${Math.ceil(retryAfterMs / 1000)} s`, { plugin, method, retryAfterMs });

/** Whether the plugin is installed, enabled and active. */
const usable = (row: InstalledFull | undefined): row is InstalledFull => row !== undefined && row.enabled && row.state === "active";

/** The server's record of a caller: a person (the console, a paired device), an agent session, or anyone else. */
export const originOf = (who: Who): UiOrigin => (RULE_WHO.people.test(who as Principal) ? "person" : isAgentSession(who) ? "agent" : "other");

export function makeUiNotices(d: NoticeDeps) {
  const sent = new Map<string, Sent>();
  /** Each identical reveal's last send: when. */
  const recent = new Map<string, number>();

  const rightsOf = (c: NoticeCaller, plugin: string): JobRights => ("rights" in c ? c.rights : d.host.rightsOf(invokerOf(c.principal), d.grants(plugin), sessionReach(d.sessionOf?.(c.principal))));

  /** The branch id of `projectId`'s `branch` when the project is known and `rights` reach it. */
  const reachOf = (rights: JobRights, projectId: string, branch: string): Effect.Effect<string, FinError> =>
    Effect.gen(function* () {
      const reach = d.reach();
      if (reach === undefined) return yield* Effect.fail(finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not run plugins", {}));
      const checked = yield* checkBranch(rights, projectId, branch, reach);
      if (!d.projects.known(projectId)) return yield* Effect.fail(outOfReach(projectId));
      return yield* d.projects.resolveBranch(projectId, checked);
    });

  /** The usable row of `plugin`, offered in `projectId`. */
  const offered = (plugin: string, projectId: string): Effect.Effect<InstalledFull, FinError> =>
    Effect.gen(function* () {
      const row = d.installed(plugin);
      if (!usable(row)) return yield* Effect.fail(notFound(plugin));
      if (d.offer !== undefined) yield* d.offer(projectId, row.id);
      return row;
    });

  /** `surface` as a revealable pane or panel of `row`. */
  const revealable = (row: InstalledFull, surface: string): Effect.Effect<void, FinError> =>
    Effect.gen(function* () {
      const ui = yield* d.uiOf(row);
      const s: Pane | UiPanel | undefined = [...(ui?.surfaces?.panes ?? []), ...(ui?.panels ?? [])].find((x) => x.id === surface);
      if (s === undefined) return yield* Effect.fail(unknownSurface(row.id, surface));
      if (s.revealable !== true) return yield* Effect.fail(unknownSurface(row.id, surface, true));
    });

  /** Every id of `args` resolves on `projectId`'s `branch` (an id), read only when there are ids: `NOT_FOUND {id, branch}` for the first that does not. */
  const resolves = (projectId: string, branch: string, args: RevealArgs): Effect.Effect<void, FinError> =>
    Effect.gen(function* () {
      const ids = Object.values(args).flatMap((a) => (typeof a === "string" ? [a] : [...a]));
      if (ids.length === 0) return;
      const snap = yield* d.projects.snapshot(projectId, branch);
      const missing = yield* Effect.try({ try: () => pluginUiMissingIds(JSON.stringify(snap.project), ids), catch: toFinError });
      const first = missing[0];
      if (first !== undefined) return yield* Effect.fail(finError("NOT_FOUND", `${first} is not on this branch`, { id: first, branch }));
    });

  /** The plugin is still the version and tree `checked` read: read in the synchronous step that acts. */
  const stillChecked = (checked: InstalledFull, surface: string): FinError | undefined => {
    const now = d.installed(checked.id);
    if (!usable(now)) return notFound(checked.id);
    return now.version === checked.version && now.treeHash === checked.treeHash ? undefined : pluginChanged(checked.id, surface);
  };

  const keep = (id: string, s: Sent): void => {
    const now = d.clock();
    for (const [k, v] of sent) if (now - v.at > REVEAL_OPEN_MS) sent.delete(k);
    while (sent.size >= REVEALS_KEPT) sent.delete(sent.keys().next().value as string);
    sent.set(id, s);
    for (const [k, at] of recent) if (now - at >= REVEAL_COLLAPSE_MS) recent.delete(k);
  };

  /** Whether an identical reveal was sent within `REVEAL_COLLAPSE_MS`. */
  const collapsed = (same: string): boolean => {
    const last = recent.get(same);
    return last !== undefined && d.clock() - last < REVEAL_COLLAPSE_MS;
  };

  /** `ui.reveal` and `plugin.ui.reveal` (module docs): `{}`, whoever saw it. */
  const reveal = (c: NoticeCaller, a: RevealAsk): Effect.Effect<Record<string, never>, FinError> =>
    Effect.gen(function* () {
      const branch = yield* reachOf(rightsOf(c, a.plugin), a.projectId, a.branch);
      const row = yield* offered(a.plugin, a.projectId);
      yield* revealable(row, a.surface);
      const args = a.args ?? {};
      const by: Who = "principal" in c ? { kind: c.principal.kind, id: c.principal.id } : c.owner;
      const origin = originOf(by);
      const same = JSON.stringify([by.kind, by.id, a.plugin, a.surface, a.projectId, branch, contextDigest(args)]);
      // Before anything costly: a repeat is answered, a spent budget refused.
      if (collapsed(same)) return {};
      const early = d.budgets.notice(a.plugin, true);
      if (early !== undefined) return yield* Effect.fail(rateLimited(a.plugin, a.method, early));
      yield* resolves(a.projectId, branch, args);
      // One synchronous step: the plugin checked still, collapsed, budget, sent.
      const changed = stillChecked(row, a.surface);
      if (changed !== undefined) return yield* Effect.fail(changed);
      if (collapsed(same)) return {};
      const wait = d.budgets.notice(a.plugin);
      if (wait !== undefined) return yield* Effect.fail(rateLimited(a.plugin, a.method, wait));
      const id = randomBytes(16).toString("hex");
      const base = { kind: "reveal" as const, reveal: id, plugin: a.plugin, surface: a.surface, projectId: a.projectId, branch, ...(Object.keys(args).length === 0 ? {} : { args }), origin };
      // A person's own connections open it; every other viewer is only told (§5.7).
      const to = d.hub.reveal(a.projectId, branch, (viewer): PluginUiStreamItem => ({ ...base, mode: origin === "person" && samePrincipal(viewer, by) ? "open" : "suggest" }));
      keep(id, { plugin: a.plugin, surface: a.surface, projectId: a.projectId, branch, args, origin, by, to, at: d.clock() });
      recent.set(same, d.clock());
      return {};
    });

  /** `ui.notify` (module docs): `{}`. */
  const notify = (c: Extract<NoticeCaller, { rights: JobRights }>, a: { readonly projectId: string; readonly plugin: string; readonly toast: string }): Effect.Effect<Record<string, never>, FinError> =>
    Effect.gen(function* () {
      const row = yield* offered(a.plugin, a.projectId);
      const ui = yield* d.uiOf(row);
      if (!(ui?.surfaces?.toasts ?? []).some((t) => t.id === a.toast)) return yield* Effect.fail(unknownSurface(a.plugin, a.toast));
      const changed = stillChecked(row, a.toast);
      if (changed !== undefined) return yield* Effect.fail(changed);
      const wait = d.budgets.notice(a.plugin);
      if (wait !== undefined) return yield* Effect.fail(rateLimited(a.plugin, "ui.notify", wait));
      d.hub.toast(a.projectId, { kind: "toast", plugin: a.plugin, toast: a.toast, projectId: a.projectId, origin: originOf(c.owner) });
      return {};
    });

  /**
   * The open of reveal `id` on connection `conn` by `principal`, for `projectId`'s `branch`,
   * `plugin`'s `surface` (module docs): what it checked; the render follows at once and refuses
   * any other plugin version or tree.
   */
  const open = (conn: string, principal: Principal, id: string, q: { readonly projectId: string; readonly branch: string; readonly plugin: string; readonly surface: string }): Effect.Effect<Opened, FinError> =>
    Effect.gen(function* () {
      const s = sent.get(id);
      if (s === undefined || d.clock() - s.at > REVEAL_OPEN_MS || !s.to.has(conn) || s.projectId !== q.projectId || s.plugin !== q.plugin || s.surface !== q.surface) return yield* Effect.fail(noReveal(id));
      const branch = yield* reachOf(rightsOf({ principal }, s.plugin), q.projectId, q.branch);
      if (branch !== s.branch) return yield* Effect.fail(noReveal(id));
      const row = yield* offered(s.plugin, s.projectId);
      yield* revealable(row, s.surface);
      yield* resolves(s.projectId, s.branch, s.args);
      const changed = stillChecked(row, s.surface);
      if (changed !== undefined) return yield* Effect.fail(changed);
      return { args: s.args, checked: { version: row.version, treeHash: row.treeHash } };
    });

  /** The server's record of a sent reveal (its origin, who raised it, where): later tasks read it, never a client's word. */
  const record = (id: string): Pick<Sent, "plugin" | "surface" | "projectId" | "branch" | "origin" | "by"> | undefined => {
    const s = sent.get(id);
    return s === undefined ? undefined : { plugin: s.plugin, surface: s.surface, projectId: s.projectId, branch: s.branch, origin: s.origin, by: s.by };
  };

  return { reveal, notify, open, record, sentCount: () => sent.size };
}

export type UiNotices = ReturnType<typeof makeUiNotices>;
