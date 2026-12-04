// A plugin's reveals and toasts (plan 8K Task 9; first-class spec §5.9, §5.15, §6.4): `ui.reveal`
// and `ui.notify` from its running code, `plugin.ui.reveal` from an agent or a person, and the
// open of a reveal (`plugin.ui.render` with `reveal`). A reveal, in order:
// 1. is bound to its caller's reach: the project and branch must lie in the caller's rights (a
//    job's narrowed rights; an RPC caller's own, an agent's within its session's subtree):
//    `PROJECT_NOT_FOUND` or `BRANCH_NOT_ALLOWED` otherwise, and the branch resolves to its id;
// 2. names a plugin installed, enabled and active (`PLUGIN_NOT_FOUND`) and offered in the project
//    (`PLUGIN_NOT_ENABLED_FOR_PROJECT`), and one of its panes or panels that is revealable
//    (`UI_SURFACE_UNKNOWN`, `{reason: notRevealable}` for one that is not);
// 3. carries ids only (`fin_plugin_api` `check_args`), each resolving on that branch, which is
//    read (`NOT_FOUND {id, branch}`; an unknown project or branch is refused there): an id of
//    another branch reveals nothing;
// 4. collapses into an identical one sent within `REVEAL_COLLAPSE_MS` (answered, nothing sent,
//    no budget spent), then spends the plugin's notice budget (`budget.ts`: `UI_RATE_LIMITED
//    {retryAfterMs}`, dropped and counted);
// 5. is sent to the subscribers viewing that project and branch now (`subscribe.ts`), never to
//    anyone its caller names. A person's reveal opens the surface (`mode: open`); anyone else's
//    (an agent's, a job an agent ran) is a host-drawn suggestion that never takes focus
//    (`suggest`). The caller is answered `{}`: nothing of who saw it, or of the surface, returns.
// The checks that read (the plugin's manifest, the branch's ids) run before the budget; the
// plugin's enablement is read again in the same synchronous step that spends it and sends.
// Opening a reveal checks it all again for the opener: it was sent to this connection for this
// project, branch, plugin and surface (`NOT_FOUND {kind: reveal}` otherwise, as for an unknown or
// expired one), the plugin is still enabled and offered, the surface still revealable, the
// opener still reaches the project and branch, and every id still resolves there; the
// enablement once more just before the render. Nothing opens after any of those changed.
// A toast names one of the plugin's declared toasts (`ui.surfaces.toasts`, `UI_SURFACE_UNKNOWN`
// otherwise), spends the same budget, and goes to every person watching the job's project,
// labelled with its plugin and origin; never into an agent's session.
import { randomBytes } from "node:crypto";
import { type FinError, type Principal, RULE_WHO, type Session } from "@finisher/contracts";
import type { JobRights, Pane, Permission, PluginUiStreamItem, RevealArg, UiContributions, UiPanel } from "@finisher/core-types";
import { pluginUiMissingIds } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import { checkBranch, type ReachDeps } from "../host/reach.ts";
import { type Invoker, type SessionReach, sessionReach } from "../host/rights.ts";
import type { InstalledFull } from "../tables.ts";
import type { UiBudgets } from "./budget.ts";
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

/** Who asks: a person's or agent's RPC (its principal), or a plugin job (its narrowed rights and owner). */
export type NoticeCaller = { readonly principal: Principal } | { readonly rights: JobRights; readonly owner: { readonly kind: string; readonly id: string } };

export interface RevealAsk {
  readonly projectId: string;
  readonly branch: string;
  readonly plugin: string;
  readonly surface: string;
  readonly args?: RevealArgs | undefined;
  /** The method the budget's refusal names (`ui.reveal`, `plugin.ui.reveal`). */
  readonly method: string;
}

interface Sent {
  readonly plugin: string;
  readonly surface: string;
  readonly projectId: string;
  readonly branch: string;
  readonly args: RevealArgs;
  readonly to: ReadonlySet<string>;
  readonly at: number;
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

/** A person's call opens; anyone else's suggests. */
const isPerson = (who: { readonly kind: string }): boolean => RULE_WHO.people.test(who as Principal);

export function makeUiNotices(d: NoticeDeps) {
  const sent = new Map<string, Sent>();
  /** Each identical reveal's last send: when. */
  const recent = new Map<string, number>();

  const rightsOf = (c: NoticeCaller, plugin: string): JobRights => ("rights" in c ? c.rights : d.host.rightsOf(invokerOf(c.principal), d.grants(plugin), sessionReach(d.sessionOf?.(c.principal))));

  /** The branch id of `projectId`'s `branch` when `rights` reach it. */
  const reachOf = (rights: JobRights, projectId: string, branch: string): Effect.Effect<string, FinError> =>
    Effect.gen(function* () {
      const reach = d.reach();
      if (reach === undefined) return yield* Effect.fail(finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not run plugins", {}));
      const checked = yield* checkBranch(rights, projectId, branch, reach);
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

  /**
   * Every id of `args` resolves on `projectId`'s `branch` (an id): `NOT_FOUND {id, branch}` for the
   * first that does not. The branch is read whatever the ids: an unknown project or branch is
   * refused here (`main` resolves without the project).
   */
  const resolves = (projectId: string, branch: string, args: RevealArgs): Effect.Effect<void, FinError> =>
    Effect.gen(function* () {
      const snap = yield* d.projects.snapshot(projectId, branch);
      const ids = Object.values(args).flatMap((a) => (typeof a === "string" ? [a] : [...a]));
      if (ids.length === 0) return;
      const missing = yield* Effect.try({ try: () => pluginUiMissingIds(JSON.stringify(snap.project), ids), catch: toFinError });
      const first = missing[0];
      if (first !== undefined) return yield* Effect.fail(finError("NOT_FOUND", `${first} is not on this branch`, { id: first, branch }));
    });

  /** Still enabled, read in the synchronous step that acts. */
  const stillUsable = (plugin: string): FinError | undefined => (usable(d.installed(plugin)) ? undefined : notFound(plugin));

  const keep = (id: string, s: Sent): void => {
    const now = d.clock();
    for (const [k, v] of sent) if (now - v.at > REVEAL_OPEN_MS) sent.delete(k);
    while (sent.size >= REVEALS_KEPT) sent.delete(sent.keys().next().value as string);
    sent.set(id, s);
    for (const [k, at] of recent) if (now - at >= REVEAL_COLLAPSE_MS) recent.delete(k);
  };

  /** `ui.reveal` and `plugin.ui.reveal` (module docs): `{}`, whoever saw it. */
  const reveal = (c: NoticeCaller, a: RevealAsk): Effect.Effect<Record<string, never>, FinError> =>
    Effect.gen(function* () {
      const branch = yield* reachOf(rightsOf(c, a.plugin), a.projectId, a.branch);
      const row = yield* offered(a.plugin, a.projectId);
      yield* revealable(row, a.surface);
      const args = a.args ?? {};
      yield* resolves(a.projectId, branch, args);
      const who = "principal" in c ? c.principal : c.owner;
      const mode = isPerson(who) ? "open" : "suggest";
      // One synchronous step: enabled still, collapsed, budget, sent.
      const gone = stillUsable(a.plugin);
      if (gone !== undefined) return yield* Effect.fail(gone);
      const same = JSON.stringify([a.plugin, a.surface, a.projectId, branch, mode, contextDigest(args)]);
      const last = recent.get(same);
      if (last !== undefined && d.clock() - last < REVEAL_COLLAPSE_MS) return {};
      const wait = d.budgets.notice(a.plugin);
      if (wait !== undefined) return yield* Effect.fail(rateLimited(a.plugin, a.method, wait));
      const id = randomBytes(16).toString("hex");
      const item: PluginUiStreamItem = { kind: "reveal", reveal: id, plugin: a.plugin, surface: a.surface, projectId: a.projectId, branch, ...(Object.keys(args).length === 0 ? {} : { args }), mode, origin: mode === "open" ? "person" : "agent" };
      const to = d.hub.reveal(a.projectId, branch, item);
      keep(id, { plugin: a.plugin, surface: a.surface, projectId: a.projectId, branch, args, to, at: d.clock() });
      recent.set(same, d.clock());
      return {};
    });

  /** `ui.notify` (module docs): `{}`. */
  const notify = (c: Extract<NoticeCaller, { rights: JobRights }>, a: { readonly projectId: string; readonly plugin: string; readonly toast: string }): Effect.Effect<Record<string, never>, FinError> =>
    Effect.gen(function* () {
      const row = yield* offered(a.plugin, a.projectId);
      const ui = yield* d.uiOf(row);
      if (!(ui?.surfaces?.toasts ?? []).some((t) => t.id === a.toast)) return yield* Effect.fail(unknownSurface(a.plugin, a.toast));
      const gone = stillUsable(a.plugin);
      if (gone !== undefined) return yield* Effect.fail(gone);
      const wait = d.budgets.notice(a.plugin);
      if (wait !== undefined) return yield* Effect.fail(rateLimited(a.plugin, "ui.notify", wait));
      d.hub.toast(a.projectId, { kind: "toast", plugin: a.plugin, toast: a.toast, projectId: a.projectId, origin: isPerson(c.owner) ? "person" : "agent" });
      return {};
    });

  /**
   * The open of reveal `id` on connection `conn` by `principal`, for `projectId`'s `branch`,
   * `plugin`'s `surface` (module docs): the reveal's ids, every check passed; the render follows
   * at once (it reads the plugin's enablement first, synchronously).
   */
  const open = (conn: string, principal: Principal, id: string, q: { readonly projectId: string; readonly branch: string; readonly plugin: string; readonly surface: string }): Effect.Effect<RevealArgs, FinError> =>
    Effect.gen(function* () {
      const s = sent.get(id);
      if (s === undefined || d.clock() - s.at > REVEAL_OPEN_MS || !s.to.has(conn) || s.projectId !== q.projectId || s.plugin !== q.plugin || s.surface !== q.surface) return yield* Effect.fail(noReveal(id));
      const branch = yield* reachOf(rightsOf({ principal }, s.plugin), q.projectId, q.branch);
      if (branch !== s.branch) return yield* Effect.fail(noReveal(id));
      const row = yield* offered(s.plugin, s.projectId);
      yield* revealable(row, s.surface);
      yield* resolves(s.projectId, s.branch, s.args);
      const gone = stillUsable(s.plugin);
      if (gone !== undefined) return yield* Effect.fail(gone);
      return s.args;
    });

  return { reveal, notify, open, sentCount: () => sent.size };
}

export type UiNotices = ReturnType<typeof makeUiNotices>;
