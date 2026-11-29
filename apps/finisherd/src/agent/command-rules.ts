// The stage-5 command-rules policy (sub-project 7B Decisions 3–7; spec §7.2), appended in
// `handlers.ts`: it reads a call's layers (`rules.ts` `RuleSource`), resolves what `where` needs
// of it, decides it (`RuleSet`) and answers `deny`, the chain's `ask` (or a one-time grant's
// `allow`, `approvals.ts`) or no opinion. `rules.ts`'s module docs give the rules themselves.
//
// **The decision record of a lifted call** (#747, #758): a remembered allow that lifts an ask
// records it once (`LiftPort`, `lift-record.ts`), for the call the agent made. Not for a dry run
// (it keeps nothing, and its ask opens no card either). Not for the commit the plugin host makes
// for a command run (`input.host`) when the lift is of that plugin command: the run itself was
// lifted by the same remembered allow and recorded with its spelling, so a second node would
// only repeat it without one. A host commit lifted on another of its names (an op's command,
// `rpc:tx.commit`: names the run is never decided on) is a decision of its own and is recorded,
// also when the plugin command was lifted too (`decide` names only the first lifted name, the
// plugin's, so the commit is decided again without it, for the record alone).
//
// **The plugin a call runs** (8J Task 4 review, `egress-authorization.ts`): a call let through
// whose per-plugin name resolved carries that plugin's authorization (id, version, grants digest,
// entry point) to its handler, which refuses another; an ask carries it too, so a one-time grant
// is bound to it, and the plugin's egress, which a remembered allow of the card is bound to. A
// dry run that runs plugin code is asked by `default.plugin-egress` as any call (finding 1); the
// host's commit of a run the host authorized is not held by that one rule again (finding 4; round
// 2: every other rule, `where.pluginHolds` or not, still applies to the commit).
//
// **The egress approval stands on its own** (8J Task 4 review, round 2): `default.plugin-egress`
// is decided apart from the rule that names the card. When a higher layer's ask wins the card
// (a local ask of `rpc:plugin.command.run` over the default ask of the plugin's name), the egress
// ask still holds unless lifted or ticked: the card names both (its reason, and the plugin's
// egress beside it), a dry run is asked as for the egress rule alone, and a remembered allow of
// the card's command lifts only its own rule, so the egress ask is asked again on its own.
//
// **The egress ask is satisfied only by the plugin's tick now, or by an approval given for egress
// under the tick state now** (round 3): the card lists every asked rule and the combined reason;
// it carries the plugin's egress (which a remembered allow of it is bound to, with the tick's
// epoch) only when `default.plugin-egress` asked; and its hash, which a pending card and a
// one-time grant are matched by, covers the asked rules and the epoch, so neither survives the
// tick being set or cleared, nor covers a call that asks egress where it did not.
import { type FinError, isAgentSession, isPerson, type Rule, type Session } from "@finisher/contracts";
import { Effect } from "effect";
import type { HeadRead, Outcome, PolicyInput, PolicyRule } from "../chain/policy.ts";
import { indexedProjectDir, type OpFile, opFilePath, opFiles, resolveWrites } from "../chain/resolve.ts";
import { finError } from "../errors.ts";
import { projectRoots } from "../media/roots.ts";
import { fingerprintedSize } from "./added-bytes.ts";
import { isDryRun } from "./approvals.ts";
import type { GrantPort, LiftPort } from "./grant-port.ts";
import { type CommandCandidate, type CommandNaming, NAMING } from "./command-of.ts";
import type { Measured } from "./render-minutes.ts";
import { authorizationOf, authorizesCommit, type PluginAuthorization } from "./egress-authorization.ts";
import { isDefaultEgress } from "./default-rules.ts";
import { type PluginRecords, pluginReachesOf, pluginReachOf } from "./rules-plugin-holds.ts";
import { BUILTIN_GC_RULE, gcDeletes, managedLift } from "./rules-gc.ts";
import { type Decided, decides, type EgressBinding, holds, type Layer, type Lifts, NOTHING_RESOLVED, type Resolved, type RuleSource, RuleSet } from "./rules.ts";

/** `RULE_DENIED {rule, layer}` (exit 7: do not retry); `matchedAs`: the old name the rule matched through (arch D54). */
export function ruleDenied(command: string, rule: Rule, layer: Layer, matchedAs?: string, sibling = false): FinError {
  return finError(
    "RULE_DENIED",
    `${command} is denied by rule ${rule.id} (${layer} layer)${matchedAs === undefined ? "" : sibling ? ` through ${matchedAs}, another command its plugin's versions tied to it` : ` through its old name ${matchedAs}`}`,
    { command, rule: rule.id, layer, source: rule.source, ...(matchedAs === undefined ? {} : { matchedAs }) },
    "A person decides the rules: `finisherd agent rules ls` lists them. Do not retry this command.",
  );
}

export interface CommandRulesOptions {
  /**
   * A render's output minutes (`where.minutesOver`, `renderMinutes`; none: not known, so it does
   * not hold) and the head read they were measured at, which a call let through carries to its
   * handler (`Outcome.read`, #20).
   */
  readonly minutes?: (input: PolicyInput) => Effect.Effect<Measured>;
  /**
   * The size of an added file for `where.bytesOver` (tests): the bytes the op's fingerprint names
   * at the path, else `undefined` (#785, `added-bytes.ts`); default `fingerprintedSize`.
   */
  readonly sizeOf?: (path: string, fingerprint: unknown) => Promise<number | undefined>;
  /** One-time grants (7B Task 5): an `ask` a person allowed for exactly this call goes ahead once. */
  readonly grants?: GrantPort;
  readonly lifts?: LiftPort; // the decision record of a call a remembered allow let through (#747)
  /** How calls are named (tests: a registry with aliases); default the exported registry's. */
  readonly naming?: CommandNaming;
  /** The plugins' grants and agent-access records, for `where.pluginHolds` (8J Task 4); none: every plugin is unresolvable (it holds). */
  readonly plugins?: PluginRecords;
}

const field = (payload: unknown, key: string): unknown => (payload !== null && typeof payload === "object" ? (payload as Record<string, unknown>)[key] : undefined);

/**
 * The files a call adds: every `asset.add` op of a transaction, and every `asset.update` that
 * names a file (it relinks an asset to a new file, which then lands as an add would: #785 review),
 * each op's `location` resolved under the project's folder (a closed project's from the index,
 * never opening it: #342) and the server's roots (arch D40, `ChainProjects.assetRoots`), with the
 * op's `fingerprint`: the content the commit records, whose size is the one measured (#785).
 * `undefined` when one cannot be named (fail closed: an `asset.add` without a file, an unmapped
 * root); an `asset.update` naming no file adds none.
 */
function addedFiles(input: PolicyInput): Effect.Effect<Array<{ readonly path: string; readonly fingerprint: unknown }> | undefined> {
  return Effect.gen(function* () {
    if (input.tag !== "tx.commit") return [];
    const ops = field(field(input.payload, "tx"), "ops");
    if (!Array.isArray(ops)) return [];
    const named: Array<{ readonly file: OpFile; readonly fingerprint: unknown }> = [];
    for (const o of ops) {
      const op = field(o, "op");
      if (op !== "asset.add" && op !== "asset.update") continue;
      const [file] = opFiles([o]);
      if (file === undefined) {
        if (op === "asset.add") return undefined;
        continue;
      }
      named.push({ file, fingerprint: field(o, "fingerprint") });
    }
    if (named.length === 0) return [];
    const projectId = field(input.payload, "projectId");
    const dir = typeof projectId === "string" ? (input.projects.dirOf(projectId) ?? (yield* indexedProjectDir(input.projects, projectId))) : undefined;
    const roots = dir === undefined ? undefined : projectRoots(dir, input.projects.assetRoots?.());
    const out: Array<{ readonly path: string; readonly fingerprint: unknown }> = [];
    for (const { file, fingerprint } of named) {
      const path = opFilePath(file, roots);
      if (path === undefined) return undefined;
      out.push({ path, fingerprint });
    }
    return out;
  });
}

/**
 * What `where` needs of this call, resolved only for the conditions a rule that can decide one of
 * its `names` sets (#342: no other rule's `where` is read, so a call none of them decides opens no
 * engine). Branch references resolve only once the call names a branch, or omits one its RPC
 * defaults (`RpcRule.branchDefault`, #501): with none, no `where.branch` holds whatever they are.
 * Besides `from`, `branch` and the rule's `writes`/`targets`, the branches are its `branchFields`
 * (#533) and, for `jobs.submit`, the submitted kind's in `params` (`RuleFacts.kindBranchFields`, #534).
 * `pluginHolds` reads the plugin the call's per-plugin name stands for (8J Task 4).
 */
function resolveFor(rules: readonly Rule[], names: readonly string[], input: PolicyInput, projectId: string | undefined, o: CommandRulesOptions): Effect.Effect<{ readonly resolved: Resolved; readonly read?: HeadRead | undefined }> {
  return Effect.gen(function* () {
    const wheres = rules.flatMap((r) => (r.where === undefined || !names.some((n) => decides(r, n)) ? [] : [r.where]));
    const refNames = [...new Set(wheres.flatMap((w) => (w.branch === undefined ? [] : [w.branch])))];
    const refs = new Map<string, string>();
    const branches: string[] = [];
    if (refNames.length > 0 && projectId !== undefined) {
      const quiet = <A>(e: Effect.Effect<A, FinError>) => Effect.orElseSucceed(Effect.map(e, (v): A | undefined => v), () => undefined);
      branches.push(...((yield* quiet(resolveWrites(input.rule, input.payload, input.projects))) ?? []));
      for (const key of ["from", "branch"]) {
        const v = field(input.payload, key);
        if (typeof v !== "string") continue;
        const id = yield* quiet(input.projects.resolveBranch(projectId, v));
        if (id !== undefined) branches.push(id);
      }
      // The branch the handler reads when the call omits it (#501): only for a call that names
      // its project, as the handler does (`media.url {key, file}` reads no branch).
      const payloadProject = field(input.payload, "projectId");
      if (input.rule.branchDefault !== undefined && typeof payloadProject === "string" && typeof field(input.payload, "branch") !== "string") {
        const id = yield* quiet(input.projects.resolveBranch(payloadProject, input.rule.branchDefault));
        if (id !== undefined) branches.push(id);
      }
      // The rule's `branchFields` (#533) and a submitted kind's, in its `params` (#534): a field
      // the call omits (or gives as a non-string, as #501's check does) is its default, again
      // only for a call that names its project.
      const kindFields = input.tag === "jobs.submit" ? (input.facts?.kindBranchFields ?? []) : [];
      const reads = [
        ...(input.rule.branchFields ?? []).map((f) => ({ ...f, value: field(input.payload, f.field), project: payloadProject })),
        ...kindFields.map((f) => ({ ...f, value: field(field(input.payload, "params"), f.field), project: field(input.payload, "project") })),
      ];
      for (const r of reads) {
        const named = typeof r.value === "string";
        if (!named && (r.default === undefined || typeof r.project !== "string")) continue;
        const id = yield* quiet(named ? input.projects.resolveBranch(projectId, r.value as string) : input.projects.resolveBranch(r.project as string, r.default!));
        if (id !== undefined) branches.push(id);
      }
      // One branch may be pushed twice (the payload's `branch` and its rule's target): keep one.
      const unique = [...new Set(branches)];
      branches.length = 0;
      branches.push(...unique);
      for (const ref of branches.length === 0 ? [] : refNames) {
        const id = yield* quiet(input.projects.resolveBranch(projectId, ref));
        if (id !== undefined) refs.set(ref, id);
      }
    }
    let bytes: number | undefined = 0;
    if (wheres.some((w) => w.bytesOver !== undefined)) {
      // The bytes each added or relinked file's fingerprint names, never its size on disk now (#785).
      const added = yield* addedFiles(input);
      const sizes = added === undefined ? undefined : yield* Effect.promise(() => Promise.all(added.map((a) => (o.sizeOf ?? fingerprintedSize)(a.path, a.fingerprint))));
      bytes = sizes === undefined || sizes.some((s) => s === undefined) ? undefined : sizes.reduce<number>((a, s) => a + s!, 0);
    }
    const { minutes, read }: Measured = wheres.some((w) => w.minutesOver !== undefined) && o.minutes !== undefined ? yield* o.minutes(input) : {};
    // The plugins the call would run, each per-plugin name's own (`rules-plugin-holds.ts`).
    const reaches = wheres.some((w) => w.pluginHolds !== undefined) ? pluginReachesOf(names, o.plugins) : undefined;
    const plugin = reaches === undefined ? undefined : (names.map((n) => reaches.get(n)).find((r) => r !== undefined) ?? pluginReachOf([], undefined));
    return { resolved: { branches, refs, ...(bytes === undefined ? {} : { bytes }), ...(minutes === undefined ? {} : { minutes }), ...(plugin === undefined ? {} : { plugin }), ...(reaches === undefined ? {} : { plugins: reaches }) }, read };
  });
}

/** Whether this is the host's commit of the command run it authorized (`authorizesCommit`): `default.plugin-egress` is the run's, already decided (finding 4). */
function ownCommit(input: PolicyInput): boolean {
  const host = input.host;
  return host !== undefined && authorizesCommit(host.authorized, { principal: input.principal, via: host.via, payload: input.payload });
}

/**
 * `default.plugin-egress` decided on its own over the call's names (module docs: round 2), with
 * the remembered allows that may lift it; its ask, else undefined (lifted, ticked, or no plugin
 * that can send data out).
 */
function egressAskOf(rules: readonly Rule[], lifts: Lifts | undefined, naming: CommandNaming, candidates: readonly CommandCandidate[], session: Session | undefined, resolved: Resolved): Extract<Decided, { effect: "ask" }> | undefined {
  const own = rules.filter((r) => isDefaultEgress(r) || (r.effect === "allow" && lifts?.remembered.has(r) === true));
  if (!own.some(isDefaultEgress)) return undefined;
  const d = new RuleSet(own, lifts, naming).decide(candidates, session, resolved);
  return d.effect === "ask" ? d : undefined;
}

/** The decided plugin of a call (`egress-authorization.ts`): its first per-plugin name's, by its command's current name. */
function decidedPlugin(candidates: readonly CommandCandidate[], resolved: Resolved): { readonly authorization?: PluginAuthorization } {
  const first = candidates.find((c) => c.spelling.startsWith("plugin:"));
  if (first === undefined) return {};
  const authorization = authorizationOf(first.command ?? first.spelling, resolved.plugins?.get(first.spelling));
  return authorization === undefined ? {} : { authorization };
}

/**
 * The egress a card that asked `default.plugin-egress` for `command` asks for (a remembered allow
 * is bound to it), when its plugin resolved with a tick epoch: its egress and the tick state now.
 */
function egressOfAsk(command: string, resolved: Resolved): { readonly egress?: EgressBinding } {
  const reach = resolved.plugins?.get(command) ?? (command.startsWith("plugin:") ? resolved.plugin : undefined);
  if (reach?.kind !== "plugin" || !command.startsWith(`plugin:${reach.id}/`) || reach.record.tick === undefined) return {}; // kind-check: a PluginReach, not a principal
  return { egress: { plugin: reach.id, tokens: reach.record.egress, tick: reach.record.tick } };
}

/** The decided plugin's tick epoch (`decidedPlugin`'s plugin), which a card's hash is bound to. */
function tickOf(candidates: readonly CommandCandidate[], resolved: Resolved): { readonly tick?: string } {
  const first = candidates.find((c) => c.spelling.startsWith("plugin:"));
  const reach = first === undefined ? undefined : resolved.plugins?.get(first.spelling);
  return reach?.kind === "plugin" && reach.record.tick !== undefined ? { tick: reach.record.tick } : {}; // kind-check: a PluginReach, not a principal
}

/** What the policy reads of the agent store (`AgentStore` is one). */
export interface RuleSessions {
  get(sessionId: string): Session | undefined;
}

/**
 * The stage-5 `PolicyRule` (appended in `handlers.ts`): agent principals only; `deny` is
 * `RULE_DENIED`, `ask` the chain's ask (durable for a running session, `ChainDeps.agentAsk`),
 * `allow` no opinion (the other policies' guards stand).
 */
export function commandRules(rules: RuleSource, sessions: RuleSessions, options: CommandRulesOptions = {}): PolicyRule {
  return (input) =>
    Effect.gen(function* () {
      // A gc deletion asks every non-person (`rules-gc.ts`); the layers are an agent's alone.
      const [agent, gc] = [isAgentSession(input.principal), !isPerson(input.principal) && gcDeletes(input.tag, input.payload)];
      if (!agent && !gc) return undefined;
      const session = agent ? sessions.get(input.principal.id) : undefined;
      // Every project the call names (stage 3's), and any `projectId` besides: more projects can only add rules.
      const payloadProject = field(input.payload, "projectId");
      const projectIds = [...new Set([...(input.projectIds ?? []), ...(typeof payloadProject === "string" ? [payloadProject] : [])])];
      const projectId = session?.projectId ?? (typeof payloadProject === "string" ? payloadProject : projectIds[0]);
      // The projects' rule files read off the event loop first (#530 re-check). A non-agent principal's gc reads the managed layer alone (no project's files).
      const ctx = agent ? { ...(session === undefined ? {} : { session }), projectIds } : {};
      const files = !agent || rules.prefetch === undefined ? undefined : yield* Effect.promise(() => rules.prefetch!(ctx));
      const { rules: all, lifts, late } = yield* Effect.try({ try: () => rules.layers({ ...ctx, ...(files === undefined ? {} : { files }) }), catch: (e) => finError("INTERNAL", `command rules cannot be read: ${String(e)}`) });
      // Not read in time (a project on a mount that does not answer): denied, and the denial says retry (#676's `decisionLate`).
      if (agent && late !== undefined) {
        return {
          deny: finError("CONFLICT", "this call was not run: the project's rule files could not be read in time", { reason: "decisionLate", late: late.what }, "Retry this call. While the project's folder stays slow or unresponsive (an offline or hung mount), Finisher refuses it."),
        } satisfies Outcome;
      }
      const builtin = gc && !managedLift(all, (w) => holds(w, session, NOTHING_RESOLVED));
      if ((all.length === 0 || !agent) && !builtin) return undefined;
      const naming = options.naming ?? NAMING;
      // The host's commit of the run it authorized: the run's egress approval covers it, that one rule only (finding 4).
      const set = new RuleSet(agent ? (ownCommit(input) ? all.filter((r) => !isDefaultEgress(r)) : all) : [], lifts, naming);
      // A plugin host's commit is named by its plugin command too (`via` from the host's channel only).
      const candidates = naming.candidatesOf(input.tag, input.payload, input.host === undefined ? undefined : { via: input.host.via });
      const names = candidates.map((c) => c.spelling);
      const { resolved, read } = yield* resolveFor(set.rules, names, input, projectId, options);
      // A call let through carries the head its minutes were measured at (#20) and the plugin it was decided on (8J Task 4 review) to its handler.
      const decidedOn = decidedPlugin(candidates, resolved);
      const through: Outcome | undefined = read === undefined && decidedOn.authorization === undefined ? undefined : { allow: true, guard: { denyBranches: [] }, ...(read === undefined ? {} : { read }), ...decidedOn };
      const decided = set.decide(candidates, session, resolved);
      const outcome: Decided = builtin && decided.effect !== "deny" ? { effect: "ask", rule: BUILTIN_GC_RULE, layer: "managed", command: "workspace.gc" } : decided;
      if (outcome.effect === "deny") return { deny: ruleDenied(outcome.command ?? names[0]!, outcome.rule, outcome.layer, outcome.matchedAs, outcome.sibling === true) } satisfies Outcome;
      // A dry run keeps nothing: an ask lets it through (no card, no quota); a deny still refuses it.
      // The plugin host's dry-run commit says so beside the payload, never in it. Not M5's ask of a
      // call (not the host's commit) that runs plugin code: a dry run runs the plugin too (finding 1),
      // also when another rule's ask names the card (round 2).
      const dryRun = isDryRun(input.tag, input.payload) || input.host?.dryRun === true;
      const egress = outcome.effect === "ask" && !isDefaultEgress(outcome.rule) ? egressAskOf(set.rules, lifts, naming, candidates, session, resolved) : undefined;
      const runsCode = outcome.effect === "ask" && (outcome.rule.where?.pluginHolds !== undefined || egress !== undefined) && input.host === undefined;
      if (outcome.effect === "ask" && dryRun && !runsCode) return through;
      if (outcome.effect === "ask") {
        const command = outcome.command ?? names[0]!;
        const old = outcome.matchedAs === undefined ? "" : outcome.sibling === true ? ` (it names ${outcome.matchedAs}, another command its plugin's versions tied to ${command})` : ` (it names ${command} by its old name ${outcome.matchedAs})`;
        const stale = outcome.retiredRemembered === undefined ? "" : `; a remembered allow names ${outcome.retiredRemembered}, a retired name of ${command}, and lifts nothing`;
        // The egress approval the card carries beside its own rule (module docs: round 2).
        const also = egress === undefined ? "" : `; rule ${egress.rule.id} (${egress.layer} layer) asks too: ${egress.command ?? names[0]!} runs a plugin that can send data out`;
        // Every asked rule is on the card; its egress binding only when `default.plugin-egress` asked (round 3).
        const egressAsked = egress !== undefined || isDefaultEgress(outcome.rule);
        const rules = egress === undefined ? [outcome.rule.id] : [outcome.rule.id, egress.rule.id];
        const ask = { reason: `rule ${outcome.rule.id} (${outcome.layer} layer) asks a person first${old}${stale}${also}`, command, rule: outcome.rule.id, layer: outcome.layer, rules, ...decidedOn, ...tickOf(candidates, resolved), ...(egressAsked ? egressOfAsk(egress === undefined ? command : (egress.command ?? names[0]!), resolved) : {}) };
        const undo = options.grants === undefined ? undefined : yield* options.grants(input, ask);
        if (undo !== undefined) return { allow: true, guard: { denyBranches: [] }, undo, ...(read === undefined ? {} : { read }), ...decidedOn } satisfies Outcome;
        return { ask } satisfies Outcome;
      }
      // The decision record of a lift (module docs): once per call the agent made, never for a dry run.
      if (outcome.effect === "allow" && outcome.lifted !== undefined && options.lifts !== undefined && !dryRun) {
        const run = runOf(input, candidates);
        // The run's own plugin command lifted: the first other lifted name of the commit, if any.
        const lift = run === undefined || outcome.liftedFor !== run ? outcome : set.decide(candidates.filter((c) => (c.command ?? c.spelling) !== run), session, resolved);
        if (lift.effect === "allow" && lift.lifted !== undefined) yield* options.lifts(input, { command: lift.liftedFor ?? names[0]!, rule: lift.lifted.id, layer: lift.lifted.layer });
      }
      return through;
    });
}

/**
 * The plugin command a commit the plugin host made for a command run is named by (its group's
 * command, as `decide` names it), else undefined: the run was decided on it and recorded already
 * (module docs). A host commit's plugin spellings come first among its candidates
 * (`command-of.ts`), and only from the host's `via`.
 */
function runOf(input: PolicyInput, candidates: readonly CommandCandidate[]): string | undefined {
  const plugin = input.host === undefined ? undefined : candidates[0];
  return plugin !== undefined && plugin.spelling.startsWith("plugin:") ? (plugin.command ?? plugin.spelling) : undefined;
}
