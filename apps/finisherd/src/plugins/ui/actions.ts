// Minting action references where the server renders actions to a connection (plan 8K Task 10;
// first-class spec §5.4, §5.15), each through `action-bind.ts` and into `action-ref.ts`:
// - **a pane's or status item's render** (`plugin.ui.render`): its answer gains `actions`, bound
//   from the document it answers and the context it was asked with. The branch's head is read
//   before the render is asked, only for a surface whose declaration names a command, and given
//   to the render as where a new state is made (`render.ts` point 7): a state its job made is
//   made where the job read, else at that head. The references are minted where the answered
//   state was made, never past the head read after the render (`seenOf`): a kept state, or one
//   the plugin put, may be older than the head; a state made where nothing says (a command's put by a job
//   that read no snapshot; a render's own put before it read is its ask's head's) mints none. The origin is the person's, or the reveal's when it opens one
//   (`reveal`): an agent's reveal, or any reveal that supplied ids (the plugin's code passed
//   them; they carry no provenance), mints references of agent origin;
// - **the plugin's menu entries, tools' commits and keybindings** (`plugin.ui.actions`): their
//   contributions are cached per digest with no branch, so the client asks for references on the
//   branch it shows, with its context;
// - **a conversation card** (`plugin.ui.card {projectId, branch, job}`): a `plugin.command` job
//   of the project that succeeded with data, viewed by its owner or a holder of `jobs.read` (any
//   other is `NOT_FOUND`, as for an unknown job), on the branch it ran on, with the plugin's
//   version that ran it; its result is the card's state, checked against the card's schema
//   (`UI_STATE_INVALID`), and the references' origin is whoever ran the command: a person, or an
//   agent through the card (fc §5.15: always confirmed). They are minted where its result was
//   made: the run's revision and history generation (`CommandRun.rev` and `generation`, the
//   snapshot the host read at submit); a run that names no generation, or whose generation the
//   branch has left (a rewind since), mints none: its buttons could only ever end.
import { type FinError, type Principal, samePrincipal } from "@finisher/contracts";
import type { CommandRun, Pane, PluginUiActions, PluginUiActionsRequest, PluginUiCard, PluginUiCardRequest, PluginUiRenderRequest, PluginUiRenderResult, StatusItem, UiContributions } from "@finisher/core-types";
import { Effect } from "effect";
import { canonicalJson } from "../../agent/approvals.ts";
import { finError } from "../../errors.ts";
import type { JobEngine } from "../../jobs/api.ts";
import { COMMAND_KIND } from "../../jobs/kinds/plugin.command.ts";
import type { InstalledFull } from "../tables.ts";
import { type BindContext, menuActions, statusItemActions, treeActions } from "./action-bind.ts";
import type { ActionOrigin, ActionRefs, ActionSite } from "./action-ref.ts";
import { originOf } from "./notices.ts";
import type { Rendered } from "./render.ts";
import type { StateAt } from "./state.ts";

type Problem = { readonly path: string; readonly reason: string; readonly message: string };

export interface ActionMintDeps {
  readonly refs: ActionRefs;
  readonly installed: (id: string) => InstalledFull | undefined;
  readonly uiOf: (row: InstalledFull) => Effect.Effect<UiContributions | undefined, FinError>;
  readonly grantsDigestOf: (id: string) => string;
  readonly resolveBranch: (projectId: string, branch: string) => Effect.Effect<string, FinError>;
  readonly snapshot: (projectId: string, branch: string) => Effect.Effect<{ readonly rev: number; readonly generation?: unknown }, FinError>;
  readonly engine: Pick<JobEngine, "get">;
  readonly offer?: (projectId: string, pluginId: string) => Effect.Effect<void, FinError>;
  /** A card's result against its declared state schema: the problems (none: it fits). */
  readonly stateProblems: (schema: unknown, value: unknown) => ReadonlyArray<Problem>;
}

/** Who asks, on which connection. */
export interface Viewer {
  readonly conn: string;
  readonly principal: Principal;
}

const notFound = (id: string): FinError => finError("PLUGIN_NOT_FOUND", `${id} is not installed and enabled`, { plugin: id });
const noCard = (job: string): FinError => finError("NOT_FOUND", "there is no such card", { kind: "card", id: job });
const usable = (row: InstalledFull | undefined): row is InstalledFull => row !== undefined && row.enabled && row.state === "active";

type Located = { readonly kind: "pane"; readonly index: number; readonly decl: Pane } | { readonly kind: "statusItem"; readonly index: number; readonly decl: StatusItem };

/**
 * Where the actions of a state made at `at` are minted: there, never after `head` (read now); in
 * another history generation, that generation's (the gate ends it). Unknown: none (fail closed).
 */
export const seenOf = (head: StateAt, at: StateAt | undefined): StateAt | undefined =>
  at === undefined ? undefined : canonicalJson(head.generation ?? null) === canonicalJson(at.generation ?? null) ? { rev: Math.min(head.rev, at.rev), generation: head.generation } : at;

const locate = (ui: UiContributions | undefined, id: string): Located | undefined => {
  const panes = ui?.surfaces?.panes ?? [];
  const p = panes.findIndex((s) => s.id === id);
  if (p >= 0) return { kind: "pane", index: p, decl: panes[p]! };
  const items = ui?.surfaces?.statusItems ?? [];
  const s = items.findIndex((x) => x.id === id);
  return s >= 0 ? { kind: "statusItem", index: s, decl: items[s]! } : undefined;
};

export function makeActionMint(d: ActionMintDeps) {
  const headOf = (projectId: string, requested: string) =>
    Effect.gen(function* () {
      const branch = yield* d.resolveBranch(projectId, requested);
      const snap = yield* d.snapshot(projectId, branch);
      return { branch, rev: snap.rev, generation: snap.generation ?? null };
    });
  const pluginOf = (row: InstalledFull) => ({ id: row.id, version: row.version, treeHash: row.treeHash, grants: d.grantsDigestOf(row.id) });
  const who = (p: Principal) => ({ kind: p.kind, id: p.id });

  return {
    /**
     * A surface's render (`rendered`, given the head read before it) with its actions' references
     * (module docs); a viewer with no connection (`undefined`) gets none, though its render is
     * given the head all the same, so its kept state says where it was made.
     */
    surface(v: Viewer | undefined, req: PluginUiRenderRequest, origin: ActionOrigin, rendered: (at: StateAt | undefined) => Effect.Effect<Rendered, FinError>): Effect.Effect<PluginUiRenderResult, FinError> {
      return Effect.gen(function* () {
        const row = d.installed(req.plugin);
        const ui = usable(row) ? yield* Effect.orElseSucceed(d.uiOf(row), () => undefined) : undefined;
        const found = locate(ui, req.surface);
        // Read before the render is asked; only a surface that can run a command needs it.
        const head = row !== undefined && found !== undefined && JSON.stringify(found.decl).includes('"command"') ? yield* headOf(req.projectId, req.branch ?? "main") : undefined;
        const { out, at } = yield* rendered(head === undefined ? undefined : { rev: head.rev, generation: head.generation });
        if (v === undefined || head === undefined || row === undefined || found === undefined) return out;
        // Bounded by the head now (the render's job may have read a later one); the earlier if that read fails.
        const now = yield* Effect.orElseSucceed(headOf(req.projectId, req.branch ?? "main"), () => head);
        const seen = seenOf(now.branch === head.branch ? now : head, at);
        if (seen === undefined) return out;
        const doc: unknown = out.documentJson === undefined ? undefined : JSON.parse(out.documentJson);
        const ctx: BindContext = { projectId: req.projectId, branch: head.branch, client: (req.context ?? {}) as Record<string, unknown> };
        const specs = found.kind === "pane" ? treeActions(row.id, `/surfaces/panes/${found.index}/tree`, found.decl.tree, doc, ctx) : statusItemActions(row.id, found.index, found.decl as unknown as Record<string, unknown>, doc, ctx);
        const site: ActionSite = { kind: found.kind, id: req.surface };
        const actions = d.refs.mint({ conn: v.conn, principal: who(v.principal), origin, plugin: pluginOf(row), site, projectId: req.projectId, branch: head.branch, ...seen, ...(req.clientContext == null ? {} : { clientContext: req.clientContext }) }, specs);
        return actions.length === 0 ? out : { ...out, actions };
      });
    },

    /** `plugin.ui.actions`: the plugin's menu entries, tools' commits and keybindings on the branch. */
    menus(v: Viewer, req: PluginUiActionsRequest): Effect.Effect<PluginUiActions, FinError> {
      return Effect.gen(function* () {
        const row = d.installed(req.plugin);
        if (!usable(row)) return yield* Effect.fail(notFound(req.plugin));
        if (d.offer !== undefined) yield* d.offer(req.projectId, row.id);
        const ui = yield* d.uiOf(row);
        const head = yield* headOf(req.projectId, req.branch ?? "main");
        const specs = menuActions(row.id, ui as Record<string, unknown> | undefined, { projectId: req.projectId, branch: head.branch, client: {} });
        const actions = d.refs.mint({ conn: v.conn, principal: who(v.principal), origin: { kind: "person" }, plugin: pluginOf(row), site: { kind: "menus" }, projectId: req.projectId, ...head, ...(req.clientContext == null ? {} : { clientContext: req.clientContext }) }, specs);
        return { actions };
      });
    },

    /** `plugin.ui.card`: a command run's card, its result and its buttons' references. */
    card(v: Viewer, req: PluginUiCardRequest): Effect.Effect<PluginUiCard, FinError> {
      return Effect.gen(function* () {
        const job = yield* d.engine.get(req.job).pipe(Effect.catchIf((e) => e.code === "JOB_NOT_FOUND", () => Effect.fail(noCard(req.job))));
        const mine = samePrincipal(job.owner, v.principal);
        if (!mine && !v.principal.scopes.includes("jobs.read")) return yield* Effect.fail(noCard(req.job));
        const out = job.result as { readonly kind?: unknown; readonly value?: unknown } | undefined;
        if (job.kind !== COMMAND_KIND || job.state !== "succeeded" || job.project !== req.projectId || out?.kind !== "data") return yield* Effect.fail(noCard(req.job));
        const ran = job.via?.plugin ?? "";
        const at = ran.lastIndexOf("@");
        const row = d.installed(ran.slice(0, at));
        // The card of the version that ran it, or none.
        if (!usable(row) || at <= 0 || row.version !== ran.slice(at + 1)) return yield* Effect.fail(noCard(req.job));
        if (d.offer !== undefined) yield* d.offer(req.projectId, row.id);
        const params = job.params as unknown as CommandRun;
        const head = yield* headOf(req.projectId, req.branch ?? "main");
        if (head.branch !== params.branch) return yield* Effect.fail(noCard(req.job));
        const ui = yield* d.uiOf(row);
        const cards = ui?.surfaces?.cards ?? [];
        const i = cards.findIndex((c) => c.for === params.command);
        if (i < 0) return yield* Effect.fail(finError("UI_SURFACE_UNKNOWN", `${row.id} has no card for ${params.command}`, { plugin: row.id, surface: `card:${params.command}` }));
        const card = cards[i]!;
        const problems = d.stateProblems(card.state, out.value);
        if (problems.length > 0) return yield* Effect.fail(finError("UI_STATE_INVALID", `${row.id}'s result does not fit its card`, { plugin: row.id, surface: `card:${params.command}`, problems: [...problems] }));
        const origin: ActionOrigin = originOf(job.owner) === "person" ? { kind: "person" } : { kind: "agent", via: "card" };
        const ctx: BindContext = { projectId: req.projectId, branch: head.branch, client: {} };
        const documentJson = JSON.stringify(out.value ?? null);
        // Made in a history the branch has left, or nothing says which: no references (module docs).
        if (params.generation == null || canonicalJson(params.generation) !== canonicalJson(head.generation ?? null)) return { plugin: row.id, command: params.command, documentJson, actions: [] };
        const specs = treeActions(row.id, `/surfaces/cards/${i}/tree`, card.tree, out.value, ctx);
        const actions = d.refs.mint({ conn: v.conn, principal: who(v.principal), origin, plugin: pluginOf(row), site: { kind: "card", job: req.job }, projectId: req.projectId, branch: head.branch, rev: Math.min(params.rev, head.rev), generation: head.generation, ...(req.clientContext == null ? {} : { clientContext: req.clientContext }) }, specs);
        return { plugin: row.id, command: params.command, documentJson, actions };
      });
    },
  };
}

export type ActionMint = ReturnType<typeof makeActionMint>;
