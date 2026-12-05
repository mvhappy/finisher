// The plugin UI service of one server (plan 8K Tasks 8, 9): the surfaces' renders (`render.ts`),
// their kept states (`state.ts`), the stream's subscribers (`subscribe.ts`), the calls' budgets
// (`budget.ts`), reveals and toasts (`notices.ts`) and the UI host calls (`host-calls.ts`), over
// one set of states and one manifest cache, so a state a plugin sets is the one its viewer's
// render answers, and a reveal's checks read the manifest the render reads. Task 10: the action
// references its renders mint (`action-ref.ts`, `actions.ts`) and the one gate of surface writes
// (`confirm.ts`) over them, with the surfaces-edit records (`edit-record.ts`).
import type { FinError, Principal, Session } from "@finisher/contracts";
import type { Permission } from "@finisher/core-types";
import { PluginCommandArgs } from "@finisher/fin-node";
import type { Effect } from "effect";
import { grantsDigest } from "../../agent/egress-authorization.ts";
import { authorityKey } from "../host/authority.ts";
import type { CommandEntry } from "../host/commands.ts";
import type { ReachDeps } from "../host/reach.ts";
import type { Invoker } from "../host/rights.ts";
import type { JobEngine } from "../../jobs/api.ts";
import { type ActionRefs, makeActionRefs } from "./action-ref.ts";
import { type ActionMint, makeActionMint } from "./actions.ts";
import { makeUiBudgets, type UiBudgets } from "./budget.ts";
import { makeUiGate, type UiGate } from "./confirm.ts";
import type { UiEdits } from "./edit-record.ts";
import { makeUiHostCalls, type UiHostCalls, type UiHostCallsDeps } from "./host-calls.ts";
import { makeUiNotices, type NoticeDeps, type UiNotices } from "./notices.ts";
import { makeUiRender, type UiRenderDeps, type UiRenderService } from "./render.ts";
import { makeUiHub, type UiHub } from "./subscribe.ts";

export interface UiServiceDeps extends Omit<UiRenderDeps, "projects" | "grants" | "host" | "engine"> {
  readonly host: NoticeDeps["host"];
  readonly engine: UiRenderDeps["engine"] & Pick<JobEngine, "get">;
  /** A snapshot's revision and history generation too: what an action reference is minted at. */
  readonly projects: Omit<NoticeDeps["projects"], "snapshot"> & {
    snapshot(projectId: string, branch: string): Effect.Effect<{ readonly rev: number; readonly project: unknown; readonly generation?: unknown }, FinError>;
  };
  /** The plugin's granted permissions as stored (one JSON text each). */
  readonly grantRows: (id: string) => ReadonlyArray<string>;
  /** The host calls' branch reach (`PluginHost.reach`). */
  readonly reach: () => Pick<ReachDeps, "subtree"> | undefined;
  /** An agent principal's session (its branch reach). */
  readonly sessionOf?: (p: Principal) => Session | undefined;
  /** The budgets' and reveals' clock (default `Date.now`; the renders' pace has its own, `clock`). */
  readonly noticeClock?: () => number;
  /** The command rules an agent's job's reveal meets (`host-calls.ts`); absent, none. */
  readonly rules?: UiHostCallsDeps["rules"];
  /** The surfaces-edit records and the command registry: absent, no surface write is served (`gate` is `undefined`). */
  readonly writes?: {
    readonly edits: UiEdits;
    readonly resolve: (principal: Principal, name: string) => Effect.Effect<CommandEntry, FinError>;
    /** The gate's clock (tokens' life; default `Date.now`). */
    readonly clock?: () => number;
  };
  /** The action references' ids (tests); default 128 random bits. */
  readonly mintId?: () => string;
}

export interface UiService {
  readonly render: UiRenderService;
  readonly hub: UiHub;
  readonly budgets: UiBudgets;
  readonly notices: UiNotices;
  readonly hostCalls: UiHostCalls;
  readonly installed: UiServiceDeps["installed"];
  readonly resolveBranch: UiServiceDeps["projects"]["resolveBranch"];
  /** `grantsDigest` of `plugin`'s grants now (a reveal's decided plugin, `egress-authorization.ts`). */
  readonly grantsDigestOf: (plugin: string) => string;
  readonly refs: ActionRefs;
  readonly mint: ActionMint;
  /** `undefined` without `writes`. */
  readonly gate: UiGate | undefined;
  readonly edits: UiEdits | undefined;
}

const invokerOf = (p: Principal): Invoker => ({ kind: p.kind, id: p.id, scopes: p.scopes, projects: p.projects });

export function makeUiService(d: UiServiceDeps): UiService {
  const grants = (id: string): ReadonlyArray<Permission> => d.grantRows(id).map((g) => JSON.parse(g) as Permission);
  const render = makeUiRender({ ...d, grants, projects: d.projects as UiRenderDeps["projects"] });
  const clock = d.noticeClock ?? Date.now;
  const hub = makeUiHub();
  const budgets = makeUiBudgets({ clock });
  const notices = makeUiNotices({
    host: d.host,
    projects: d.projects,
    installed: d.installed,
    grants,
    uiOf: render.uiOf,
    ...(d.offer === undefined ? {} : { offer: d.offer }),
    reach: d.reach,
    ...(d.sessionOf === undefined ? {} : { sessionOf: d.sessionOf }),
    hub,
    budgets,
    clock,
  });
  const hostCalls = makeUiHostCalls({
    installed: d.installed,
    uiOf: render.uiOf,
    projects: d.projects,
    states: render.states,
    notices,
    hub,
    budgets,
    ...(d.offer === undefined ? {} : { offer: d.offer }),
    ...(d.rules === undefined ? {} : { rules: d.rules }),
    // As a render keys its viewer (`render.ts`): the person's own rights for the plugin.
    authorityOf: (p, plugin) => {
      const r = d.host.rightsOf(invokerOf(p), grants(plugin));
      return authorityKey(r.class, r.rightsHash, r.generation);
    },
  });
  const grantsDigestOf = (plugin: string): string => grantsDigest(d.grantRows(plugin));
  const refs = makeActionRefs(d.mintId === undefined ? {} : { mintId: d.mintId });
  // A card's state schema's checker, one per declaration (the manifest cache keeps them alive).
  const checkers = new WeakMap<object, PluginCommandArgs>();
  const stateProblems = (schema: unknown, value: unknown) => {
    const key = schema as object;
    let c = checkers.get(key);
    if (c === undefined) checkers.set(key, (c = new PluginCommandArgs(schema)));
    const r = c.validate(value);
    return r.ok ? [] : r.problems;
  };
  const offer = d.offer === undefined ? {} : { offer: d.offer };
  const mint = makeActionMint({ refs, installed: d.installed, uiOf: render.uiOf, grantsDigestOf, resolveBranch: d.projects.resolveBranch, snapshot: d.projects.snapshot, engine: d.engine, stateProblems, ...offer });
  const w = d.writes;
  const gate = w === undefined ? undefined : makeUiGate({ refs, edits: w.edits, installed: d.installed, grantsDigestOf, snapshot: d.projects.snapshot, resolve: w.resolve, ...offer, ...(w.clock === undefined ? {} : { clock: w.clock }) });
  return { render, hub, budgets, notices, hostCalls, installed: d.installed, resolveBranch: d.projects.resolveBranch, grantsDigestOf, refs, mint, gate, edits: w?.edits };
}
