// The rule RPCs (sub-project 7B Decision 7): `agent.rules.list` reads every layer;
// `agent.rules.add|remove` write the `local` layer and `agent.project.trust` trusts a project's
// `finisher.rules.json`, all three the owner's (`agent.admin`, people only, challenge code: the
// chain checked it). A rule or trust names a project or a session the caller must reach: a
// session out of reach is `SESSION_NOT_FOUND`, a local rule out of reach is not listed and its
// removal answers `removed: false`, exactly as a missing one. Listing a project gives its
// file's `rulesHash`, which trusting must send back (`expectedHash`: what the person saw).
// Changes are audited `agent.rule.add|remove` (the rule id, its layer, effect, project and
// session) and `agent.project.trust` (the project and the `rulesHash`, `promptsHash` and
// `hooksHash` trusted); never the command text. A project file's host-path rule is listed with
// `hostPath: own|foreign`, and `agent.rules.localize` moves the own ones to the `local` layer
// (`localize.ts`, #672). A project's `finisher.remembered.json` (#678) is listed with the project
// layer (`applies: false` without a trust row), and its skipped entries as `rememberedSkipped`;
// `agent.rules.remove` takes one of its rules out (this server's remembered allow by its record,
// any rule with `projectId`), its record with it (#678 review). Adoption (#687 P2, `adopt.ts`): a
// project listing gives the remembered file's hash (`rememberedHash`) and flags its lines
// `adoptable`, `declined`, or adopted (`origin: adopt`); `agent.project.trust` with
// `expectedRememberedHash` and `expectedAdopt` adopts the adoptable ones it was shown (audited `agent.project.trust` with
// `rememberedHash` and `adopted`, and one `agent.rule.add {from: adopt}` per rule); removing an
// adopted rule without `projectId` declines it on this server (`declined: true`), the file untouched.
// Root lines (#687 P5, `portable-roots.ts`): listed with `rootState` (`unmapped`, `changed`) and, to
// people, `rootPath`; a root deny not mapped here is listed though it applies to nothing; the
// listing's `rootsHash` is what `agent.project.trust`'s `expectedRootsHash` binds. `where.costOver`
// (#185, `rules-unknown-where.ts`): `agent.rules.add` refuses it (the chain's stage 4 first, before any
// challenge; here again), a listed rule naming it is flagged `unknownWhere`. The project file
// `finisher.customise.json` (8I Task 8, `customise/project-file.ts`): a project listing gives it to
// people as `projectCustomise` (its `customiseHash` covers the profile it names, read from the
// packs in reach), and `agent.project.trust`'s `expectedCustomiseHash` trusts it as shown; its
// `recommend` then becomes `pluginSuggestion` items (8I Task 11a), superseded once it no longer applies.
import { type FinError, isPerson, type ListedRule, type Principal, type Rule, type Session } from "@finisher/contracts";
import { Effect } from "effect";
import type { Audit } from "../control/audit.ts";
import { ulid } from "../control/ulid.ts";
import { finError, toFinError } from "../errors.ts";
import { adoptionOf, rootPathOf, rootsHashOf, withAdoption } from "./adopt.ts";
import { isRootCommand, rootStateOf } from "./portable-roots.ts";
import { auditRule } from "./audit-rule.ts";
import { type CommandNaming, NAMING } from "./command-of.ts";
import { hostPathFlag, localize } from "./localize.ts";
import { originOf } from "./portable-names.ts";
import { removeRemembered } from "./remember.ts";
import { refuseUnknownWhere, unknownWhereOf } from "./rules-unknown-where.ts";
import type { Clock } from "./clock.ts";
import type { LayeredRules } from "./rules.ts";
import type { LocalRule, RuleStore } from "./rule-store.ts";
import { sessionInReach } from "./session-access.ts";
import type { PromptRoleOf } from "./definitions/prompts.ts";
import { checkTrustedHooks } from "../hooks/config.ts";
import { checkTrustedPrompts } from "./saved-prompts.ts";
import { ProjectFiles } from "../customise/project-file.ts";
import type { SnapshotPack } from "../customise/types.ts";
import { loggedSuggestions, type ProjectFileSuggestions } from "../reviews/suggestions.ts";
import type { AgentStore } from "./store.ts";
import { managedRules, trustProject, userRules } from "./trust.ts";
import { REMEMBERED_FILE } from "./remembered-file.ts";
import type { HandlerCtx } from "../handler-ctx.ts";

type Guard = <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;

export interface RulesRpcDeps {
  readonly guard: Guard;
  readonly store: AgentStore;
  readonly rules: LayeredRules;
  readonly ruleStore: RuleStore;
  readonly audit: Audit;
  readonly clock: Clock;
  /** The role a person's or a project's saved prompt names (`RoleCatalogue.promptRoleOf`). */
  readonly roleOf: PromptRoleOf;
  /** The folder of a project (open, else indexed). */
  readonly dirOf: (projectId: string) => string | undefined;
  readonly principalOf: (options: object) => Principal;
  /** How a rule's command is reported among old names (default the exported registry's; the server's knows plugin commands, #550). */
  readonly naming?: CommandNaming;
  /** The packs in reach, for the profile a project file names (8I Task 8); absent: none is (it hashes as `missing`). */
  readonly packs?: () => Promise<ReadonlyArray<SnapshotPack>>;
  /** The project file's `recommend` as review items (8I Task 11a), and whether a plugin is installed (never suggested then). */
  readonly recommendations?: { readonly suggestions: ProjectFileSuggestions; readonly installed: (id: string) => boolean };
}

const inReach = (p: Principal, projectId: string) => p.projects === "*" || p.projects.includes(projectId);
const sync = <A>(f: () => A) => Effect.try({ try: f, catch: toFinError });

/**
 * A rule as listed: its own fields only, whether it applies now, whether it is a proven
 * remembered allow, and what its command names among old command names (arch D54).
 */
export function listed(r: Rule | LocalRule, applies: boolean, remembered = false, naming: CommandNaming = NAMING): ListedRule {
  const l = r as LocalRule;
  const unknownWhere = unknownWhereOf(r.where);
  return {
    id: r.id,
    effect: r.effect,
    command: r.command,
    ...(r.where === undefined ? {} : { where: r.where }),
    layer: r.layer,
    source: r.source,
    ...(r.createdBy === undefined ? {} : { createdBy: r.createdBy }),
    createdAt: r.createdAt,
    ...(l.projectId === undefined ? {} : { projectId: l.projectId }),
    ...(l.sessionId === undefined ? {} : { sessionId: l.sessionId }),
    ...(l.refused === undefined ? {} : { refused: l.refused }),
    ...(unknownWhere === undefined ? {} : { unknownWhere }),
    applies,
    ...(remembered ? { remembered: true as const } : {}),
    ...naming.renameOf(r.command),
  };
}

export function rulesHandlers(deps: RulesRpcDeps) {
  /** `listed` through the server's naming (plugin commands' old names too, #550). */
  const listedAs = (r: Rule | LocalRule, applies: boolean, remembered = false) => listed(r, applies, remembered, deps.naming ?? NAMING);
  const { guard, store, rules, ruleStore } = deps;
  const by = deps.principalOf;
  const projectFiles = new ProjectFiles({ dirOf: deps.dirOf, trustOf: (id) => ruleStore.trustOf(id) });
  // Synchronous without a customise service (no packs to read): the handler stays runnable with `Effect.runSync`.
  const packs = deps.packs;
  const packsInReach: Effect.Effect<ReadonlyArray<SnapshotPack>, FinError> = packs === undefined ? Effect.succeed([]) : Effect.tryPromise({ try: () => packs(), catch: toFinError });
  /** A local rule is in reach when its project (or its session's) is. */
  const ruleInReach = (p: Principal, r: LocalRule) => {
    const projectId = r.projectId ?? (r.sessionId === undefined ? undefined : store.get(r.sessionId)?.projectId);
    return projectId === undefined ? r.sessionId === undefined : inReach(p, projectId);
  };
  const audited = (kind: "agent.rule.add" | "agent.rule.remove" | "agent.project.trust", p: Principal, details: Record<string, string | number | boolean>): void =>
    deps.audit.append({ kind, principal: { kind: p.kind, id: p.id }, outcome: "ok", details });
  const ruleDetails = (rpc: string, r: LocalRule) => ({
    rpc,
    ...auditRule(r.id),
    layer: r.layer,
    value: r.effect,
    ...(r.projectId === undefined ? {} : { projectId: r.projectId }),
    ...(r.sessionId === undefined ? {} : { sessionId: r.sessionId }),
  });

  return {
    "agent.rules.list": ({ projectId, sessionId }: { projectId?: string; sessionId?: string }, options: object) =>
      guard("agent.rules.list", Effect.gen(function* () {
        const p = by(options);
        const session: Session | undefined = sessionId === undefined ? undefined : yield* sessionInReach(store, p, sessionId);
        const project = session?.projectId ?? projectId;
        if (session === undefined && project === undefined) {
          // The server's layers and every local rule the caller reaches.
          const serverData = rules.serverData;
          return {
            rules: [...managedRules(serverData), ...ruleStore.all().filter((r) => ruleInReach(p, r)), ...userRules(serverData)].map((r) => listedAs(r, true, r.layer === "local" && ruleStore.proves(r, undefined))),
          };
        }
        const layered = yield* sync(() => rules.layers({ ...(session === undefined ? {} : { session }), ...(project === undefined ? {} : { projectIds: [project] }) }));
        const file = project === undefined ? undefined : layered.projects.get(project);
        // What adoption says of the remembered file's lines (#687 P2).
        const roots = layered.roots ?? [];
        const adoption = project === undefined || file === undefined ? undefined : adoptionOf(ruleStore, project, file.remembered.rules, roots);
        const adopted = project === undefined ? new Set<string>() : ruleStore.adoptedIds(project);
        // A root line's state here, and its root's folder for people (#687 P5).
        const rootFlags = (r: Rule): Partial<ListedRule> => {
          if (project === undefined || !isRootCommand(r.command)) return {};
          const rec = ruleStore.recordOf(project, r.id);
          const rootState = rootStateOf(roots, r, rec?.command === r.command ? rec.rootBinding : undefined);
          const rootPath = isPerson(p) ? rootPathOf(roots, r.command) : undefined;
          return { ...(rootState === undefined ? {} : { rootState }), ...(rootPath === undefined ? {} : { rootPath }) };
        };
        // A project file's host-path rule says whether this server's `remember` wrote it (#672).
        const flagged = (r: Rule, l: ListedRule): ListedRule => {
          const hostPath = project === undefined ? undefined : hostPathFlag(ruleStore, r, project);
          const a = { ...(r.source === REMEMBERED_FILE ? withAdoption(l, r, adoption, adopted) : l), ...rootFlags(r) };
          return hostPath === undefined ? a : { ...a, hostPath };
        };
        // The project file (8I Task 8), to people: what the trust screen prints and binds; the items
        // its `recommend` made are superseded once it no longer applies as trusted (Task 11a).
        const projectCustomise = project === undefined || !isPerson(p) ? undefined : projectFiles.listing(project, yield* packsInReach);
        if (project !== undefined && projectCustomise !== undefined) deps.recommendations?.suggestions.stale(project, projectCustomise.status === "trusted" ? projectCustomise.customiseHash : undefined);
        return {
          ...(projectCustomise === undefined ? {} : { projectCustomise }),
          rules: [
            // A remembered portable deny as its file holds it, not as expanded here (#687 P1).
            ...layered.rules.map((r) => flagged(originOf(r), listedAs(originOf(r), true, layered.lifts?.remembered.has(r) === true))),
            // A root deny not mapped here: held, applying to nothing (#687 P5).
            ...(layered.inert ?? []).map((r) => flagged(r, listedAs(r, true))),
            ...[...(file?.ignored ?? []), ...(file?.remembered.applies === false ? file.remembered.rules : [])].map((r) => flagged(r, listedAs(r, false))),
          ],
          ...(file === undefined ? {} : { projectRules: file.status }),
          ...(file?.rulesHash === undefined ? {} : { rulesHash: file.rulesHash }),
          ...(file?.remembered.hash === undefined ? {} : { rememberedHash: file.remembered.hash, rootsHash: rootsHashOf(file.remembered.rules, roots) }),
          ...(file?.reason === undefined ? {} : { projectRulesReason: file.reason }),
          ...(file === undefined || file.remembered.skipped.length === 0 ? {} : { rememberedSkipped: file.remembered.skipped }),
        };
      })),
    "agent.rules.add": (
      req: { effect: Rule["effect"]; command: string; where?: Rule["where"]; projectId?: string; sessionId?: string },
      options: object,
    ) =>
      guard("agent.rules.add", Effect.gen(function* () {
        const p = by(options);
        yield* sync(() => refuseUnknownWhere(req.where));
        const session = req.sessionId === undefined ? undefined : yield* sessionInReach(store, p, req.sessionId);
        if (session !== undefined && req.projectId !== undefined && req.projectId !== session.projectId) {
          return yield* Effect.fail(finError("INVALID_REQUEST", "the session is not in that project", { field: "projectId", reason: "otherProject" }, "name the session alone, or its own project"));
        }
        const projectId = session?.projectId ?? req.projectId;
        const now = deps.clock.now();
        const rule = yield* sync(() =>
          ruleStore.add({
            id: ulid(now),
            effect: req.effect,
            command: req.command,
            ...(req.where === undefined ? {} : { where: req.where }),
            ...(projectId === undefined ? {} : { projectId }),
            ...(session === undefined ? {} : { sessionId: session.id }),
            source: "agent.rules.add",
            createdBy: `${p.kind}:${p.id}`,
            createdAt: now,
          }),
        );
        audited("agent.rule.add", p, ruleDetails("agent.rules.add", rule));
        return { rule: listedAs(rule, true) };
      })),
    "agent.rules.remove": ({ id, projectId }: { id: string; projectId?: string }, options: object) =>
      guard("agent.rules.remove", sync(() => {
        const p = by(options);
        const rule = ruleStore.get(id);
        if (rule !== undefined) {
          if (!ruleInReach(p, rule) || !ruleStore.remove(id)) return { removed: false };
          audited("agent.rule.remove", p, ruleDetails("agent.rules.remove", rule));
          return { removed: true };
        }
        // A project remembered rule (#678 review): this server's by its record, any by its project.
        const project = projectId ?? ruleStore.projectOfRecord(id);
        if (project === undefined || !inReach(p, project)) return { removed: false };
        // An adopted allow named without its project is declined here, the file left for everyone (#687 P2).
        if (projectId === undefined && ruleStore.decline(project, id, `${p.kind}:${p.id}`, deps.clock.now())) {
          audited("agent.rule.remove", p, { rpc: "agent.rules.remove", ...auditRule(id), layer: "project", projectId: project, declined: true });
          return { removed: false, declined: true as const };
        }
        // A rules-file record's id is refused with its hint (`inRulesFile`); an unreadable file forgets the record alone.
        const r = removeRemembered({ dirOf: deps.dirOf, ruleStore }, project, id);
        if (r.removed || r.forgotten === true) audited("agent.rule.remove", p, { rpc: "agent.rules.remove", ...auditRule(id), layer: "project", projectId: project });
        return r;
      })),
    "agent.rules.localize": (
      { projectId, dryRun, expectedHash, expectedRememberedHash }: { projectId: string; dryRun?: boolean; expectedHash?: string; expectedRememberedHash?: string },
      options: object,
    ) =>
      guard("agent.rules.localize", sync(() => localize({ ruleStore, dirOf: deps.dirOf, audit: deps.audit, clock: deps.clock, ...(deps.naming === undefined ? {} : { naming: deps.naming }) }, projectId, by(options), {
        dryRun: dryRun === true,
        ...(expectedHash === undefined ? {} : { expectedHash }),
        ...(expectedRememberedHash === undefined ? {} : { expectedRememberedHash }),
      }))),
    "agent.project.trust": (
      { projectId, expectedHash, expectedPromptsHash, expectedHooksHash, expectedRememberedHash, expectedAdopt, expectedRootsHash, expectedCustomiseHash }: { projectId: string; expectedHash: string; expectedPromptsHash?: string; expectedHooksHash?: string; expectedRememberedHash?: string; expectedAdopt?: readonly string[]; expectedRootsHash?: string; expectedCustomiseHash?: string },
      options: object,
    ) =>
      guard("agent.project.trust", Effect.flatMap(expectedCustomiseHash === undefined ? Effect.succeed([]) : packsInReach, (packs) => sync(() => {
        const p = by(options);
        const dir = deps.dirOf(projectId);
        if (dir === undefined) throw finError("PROJECT_NOT_FOUND", "no such project on this server", { projectId }, "open the project first");
        // The hooks file (7F), the saved prompts (Task 10) and the project file (8I Task 8) are checked first, so a refusal changes nothing.
        const hooksHash = expectedHooksHash === undefined ? undefined : checkTrustedHooks(dir, projectId, expectedHooksHash);
        const promptsHash = expectedPromptsHash === undefined ? undefined : checkTrustedPrompts(dir, projectId, expectedPromptsHash, deps.roleOf);
        const customiseHash = expectedCustomiseHash === undefined ? undefined : projectFiles.check(projectId, expectedCustomiseHash, packs);
        // One transaction: the trust, the remembered allows it adopts (#687 P2), the prompts' and hooks' hashes.
        const { trust, rules: count, adopted, rememberedHash } = trustProject(ruleStore, projectId, dir, expectedHash, `${p.kind}:${p.id}`, deps.clock.now(), {
          ...(expectedRememberedHash === undefined ? {} : { expectedRememberedHash }),
          ...(expectedAdopt === undefined ? {} : { expectedAdopt }),
          ...(expectedRootsHash === undefined ? {} : { expectedRootsHash }),
          roots: rules.roots(),
          also: () => {
            if (promptsHash !== undefined) ruleStore.trustPrompts(projectId, promptsHash);
            if (hooksHash !== undefined) ruleStore.trustHooks(projectId, hooksHash);
            if (customiseHash !== undefined) ruleStore.trustCustomise(projectId, customiseHash);
          },
        });
        const hashes = { ...(promptsHash === undefined ? {} : { promptsHash }), ...(hooksHash === undefined ? {} : { hooksHash }), ...(customiseHash === undefined ? {} : { customiseHash }) };
        const remembered = rememberedHash === undefined ? {} : { rememberedHash };
        audited("agent.project.trust", p, { rpc: "agent.project.trust", projectId, rulesHash: trust.rulesHash, ...hashes, ...remembered, adopted: adopted.length });
        for (const r of adopted) audited("agent.rule.add", p, { rpc: "agent.project.trust", ...auditRule(r.id), layer: "project", value: "allow", projectId, from: "adopt" });
        // A person trusted the project file as shown: its `recommend` becomes review items, never a plan
        // (Task 11a). After the audit, and logged on failure (`loggedSuggestions`): never the trust's.
        const rec = deps.recommendations;
        if (customiseHash !== undefined && rec !== undefined) rec.suggestions.record(projectId, projectFiles.suggestions(projectId, packs).map((x) => x.id), customiseHash, rec.installed);
        return { projectId, rulesHash: trust.rulesHash, rulesTotal: count, ...hashes, ...remembered, adoptedTotal: adopted.length, trustedAt: trust.trustedAt };
      }))),
  };
}

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) =>
  rulesHandlers({ guard: ctx.guard, store: ctx.agents.store, rules: ctx.agentRuntime.rules, ruleStore: ctx.agentRuntime.ruleStore, audit: ctx.audit, clock: ctx.agents.clock, roleOf: (pack, name, viewer) => ctx.agentRuntime.roleCatalogue.promptRoleOf(pack, name, viewer), dirOf: (id) => ctx.registry.dirOf(id) ?? ctx.registry.indexedDirOf(id), principalOf: ctx.principalOf, naming: ctx.agentRuntime.naming, ...(ctx.customise === undefined ? {} : { packs: ctx.customise.packs }), ...(ctx.customise?.recommendations === undefined ? {} : { recommendations: { suggestions: loggedSuggestions(ctx.customise.recommendations, (m) => void process.stderr.write(`${m}\n`)), installed: (id: string) => ctx.plugins.tables.installedFull(id) !== undefined } }) });
