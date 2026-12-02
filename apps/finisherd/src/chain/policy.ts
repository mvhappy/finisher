// Stage 5 of the chain (spec §4.4, plan 5A Decision 16): rules that see the resolved request and
// answer `allow | deny | ask`. 5A ships agent branch limits; 5E adds protected branches
// (`protected.ts`, filling the guard's `denyBranches`); sub-project 7 command rules and hooks. The outcome's
// guard goes with every write into `fin-node`, which checks it again inside the store's write
// transaction (Decision 17).
import { type FinError, type FinRpcTag, isCredential, type Principal, type RpcRule, type RuleFacts, type RuleLayer } from "@finisher/contracts";
import type { WriteGuard } from "@finisher/core-types";
import { Effect } from "effect";
import type { PluginAuthorization, RunAuthorization } from "../agent/egress-authorization.ts";
import type { EgressBinding } from "../agent/rules.ts";
import type { AgentOrigin } from "../connections.ts";
import { branchNotAllowed } from "./fixes.ts";
import { protectedBranches } from "./protected.ts";
import { type ChainProjects, type ChainReviews, resolveWrites } from "./resolve.ts";

/**
 * An `ask`: why, and for a command rule (sub-project 7B) the command it decided on and the rule
 * and layer that asked, which an agent session's durable card shows (`ChainDeps.agentAsk`).
 */
export interface Ask {
  readonly reason: string;
  readonly command?: string;
  readonly rule?: string;
  readonly layer?: RuleLayer;
  /** The plugin the call runs, as decided (8J Task 4 review): its card's hash is bound to it, so a grant never runs another. */
  readonly authorization?: PluginAuthorization;
  /** Every rule id the call asked under (the card's `rule` and `default.plugin-egress` beside it, 8J Task 4 review). */
  readonly rules?: readonly string[];
  /** The plugin's egress the card asked for (only when `default.plugin-egress` asked), which a remembered allow of it is bound to (`rules.ts` `EgressBinding`). */
  readonly egress?: EgressBinding;
  /** The decided plugin's tick epoch (`PluginRecord.tick`): the card's hash is bound to it. */
  readonly tick?: string;
}

/**
 * `undo`: what an `allow` took that must be given back when the call goes no further (a
 * one-time grant consumed for it, sub-project 7B Decision 10): run when a later rule denies
 * or asks, and by the chain when the handler fails with a typed error that committed nothing.
 */
export type Outcome = { readonly allow: true; readonly guard: WriteGuard; readonly undo?: Effect.Effect<void>; readonly read?: HeadRead; readonly authorization?: PluginAuthorization } | { readonly deny: FinError } | { readonly ask: Ask };

/**
 * A branch head a rule read to decide (#20): the handler acts on this read, never on the head
 * read again, so what the rule measured is what the call does (`media.render`'s minutes,
 * `agent/render-minutes.ts`). The chain hands it to the handler (`ChainOptions.read`).
 */
export interface HeadRead {
  readonly projectId: string;
  /** The branch reference as the call sent it (its default when it sent none): a handler pins the read only for the same one. */
  readonly ref: string;
  /** The branch id read. */
  readonly branch: string;
  readonly snapshot: { readonly rev: number; readonly project: unknown };
}

export interface PolicyInput {
  readonly tag: FinRpcTag;
  readonly rule: RpcRule;
  readonly principal: Principal;
  readonly payload: unknown;
  readonly projects: ChainProjects;
  /** Every project the call names, as stage 3 resolved them (`Resolved.projects`). */
  readonly projectIds?: ReadonlyArray<string>;
  /** What stage 3 resolved (`Resolved.facts`): command rules read `kindBranchFields` (#534). */
  readonly facts?: RuleFacts;
  /** The call's headers (`fin-actor-call`: the `FIN_CALL` a grant is consumed for). */
  readonly headers?: unknown;
  /** The reviews store's reads (5E): a project's protected branch ids; none, the default policy's. */
  readonly reviews?: ChainReviews | undefined;
  /**
   * What only the host knows of a `tx.commit` the plugin host makes for a command run (sp8b
   * Task 9's channel, never a payload's): the plugin and command, and whether it is a dry run.
   */
  readonly host?: { readonly via: { readonly plugin: string; readonly command: string }; readonly dryRun: boolean; readonly authorized?: RunAuthorization };
  /** Where the connection's peer process comes from (`personPresent`): a person's principal from an agent's process is no person present (AM-Q6; the stage gate, #877). */
  readonly origin?: () => AgentOrigin | undefined;
}

/** A rule's answer; `undefined`: no opinion. A `deny` or `ask` ends the stage. */
export type PolicyRule = (input: PolicyInput) => Effect.Effect<Outcome | undefined, FinError>;

/** The author a principal's own branches carry (`"own"` in a credential's `branches`). */
export function authorOf(p: Principal): string {
  return `${p.kind}:${p.id}`;
}

/**
 * Whether the author of `p`'s new branches is always `authorOf(p)`, whatever the payload says
 * (review of Tasks 8–9, M1): every credential principal (`isCredential`: one that writes for a
 * credential, not a person's `fin` or the console), branch-limited or not, so none can
 * plant a branch another agent's `own` would then reach.
 */
export function stampsAuthor(p: Principal): boolean {
  return isCredential(p);
}

/**
 * The author the server stamps on `p`'s records, `undefined` when it keeps the one sent (a
 * person's `fin`, the console): the one rule of the chain's stamp, `auth.whoami`'s `author` and a
 * plugin command's tx (D3, #339). `authorOf` is the runtime's own (an agent session's
 * `agent:<role>:<session>`), else [`authorOf`].
 */
export function stampedAuthor(p: Principal, hooks?: { readonly authorOf?: ((p: Principal) => string | undefined) | undefined }): string | undefined {
  return stampsAuthor(p) ? (hooks?.authorOf?.(p) ?? authorOf(p)) : undefined;
}

/** `auth.whoami`'s `author` field: present only for a principal whose author is stamped. */
export function whoamiAuthor(p: Principal, hooks?: Parameters<typeof stampedAuthor>[1]): { readonly author?: string } {
  const author = stampedAuthor(p, hooks);
  return author === undefined ? {} : { author };
}

const projectOf = (payload: unknown): string | undefined => {
  const v = (payload as { projectId?: unknown } | null)?.projectId;
  return typeof v === "string" ? v : undefined;
};

/** Whether `p` may write only to some branches (`branches` is not `"*"`). */
export function branchLimited(p: Principal): boolean {
  return p.branches !== "*";
}

/**
 * Agent branch limits: a principal whose `branches` is not `"*"` writes only to those branches
 * (ids or names, resolved through the store; `"own"` = every branch whose author is
 * `authorOf(principal)`). A write elsewhere is `BRANCH_NOT_ALLOWED`. **Every** write of such a
 * principal (every rule with `writes`, an empty list included) carries the allowed ids as the
 * guard's `allowBranches`, so what the payload does not name (a recovery re-applying a
 * `branchSet`) is still limited inside the store (review of Task 5, H1). A new branch
 * (`branch.create`, recovery's) is in no list and not a target: it becomes the writer's own.
 * A rule's `targets` (a branch acted on without a record, `project.acknowledgeRewind`) are
 * checked the same way.
 */
export const agentBranchLimits: PolicyRule = (input) => agentBranchLimitsExcept(() => false)(input);

/**
 * `agentBranchLimits` for every principal but those `skip` names: an agent session's
 * credential reaches its root branch's whole subtree, which `agent/reach.ts` checks instead
 * (sub-project 7A Decision 16).
 */
export const agentBranchLimitsExcept = (skip: (p: Principal) => boolean): PolicyRule => ({ tag, rule, principal, payload, projects }) =>
  Effect.gen(function* () {
    if (!branchLimited(principal) || skip(principal) || (rule.writes === undefined && rule.targets === undefined)) return undefined;
    const projectId = projectOf(payload);
    // Every writing RPC names its project; one that does not is refused, never left open.
    if (projectId === undefined) return { deny: branchNotAllowed(tag, "") };
    const allowed = new Set<string>();
    for (const entry of principal.branches === "*" ? [] : principal.branches) {
      if (entry === "own") {
        for (const b of yield* projects.branches(projectId)) if (b.author === authorOf(principal)) allowed.add(b.id);
      } else {
        // An entry that names no branch (yet) allows nothing.
        const id = yield* Effect.orElseSucceed(projects.resolveBranch(projectId, entry), () => undefined);
        if (id !== undefined) allowed.add(id);
      }
    }
    const targets = yield* resolveWrites(rule, payload, projects);
    const outside = targets.find((t) => !allowed.has(t));
    if (outside !== undefined) return { deny: branchNotAllowed(tag, outside) };
    return { allow: true, guard: { denyBranches: [], allowBranches: [...allowed] } } satisfies Outcome;
  });

/** Agent branch limits, then protected branches (5E Decision 16). */
export const DEFAULT_POLICIES: ReadonlyArray<PolicyRule> = [agentBranchLimits, protectedBranches];

/** Whether two head reads name the same read (the same project, reference, branch and rev). */
const sameRead = (a: HeadRead, b: HeadRead): boolean => a.projectId === b.projectId && a.ref === b.ref && a.branch === b.branch && a.snapshot.rev === b.snapshot.rev;

/**
 * Runs `rules` in order: the first `deny` or `ask` wins (giving back what earlier allows took,
 * their `undo`s, and carrying no read); the allows' guards are combined, and so are their
 * `undo`s. The allows' head `read`s are the call's when they agree; two that do not (#20: only
 * the command rules read one today) leave the call none, logged: its handler reads the head itself,
 * as before there was a read, never one rule's read over another's.
 */
export function runPolicies(rules: ReadonlyArray<PolicyRule>, input: PolicyInput): Effect.Effect<Outcome, FinError> {
  const undos: Effect.Effect<void>[] = [];
  const undoAll = Effect.suspend(() => Effect.forEach(undos.splice(0), (u) => u, { discard: true }));
  const run = Effect.gen(function* () {
    const deny = new Set<string>();
    let allow: Set<string> | undefined;
    let read: HeadRead | undefined;
    let readsDisagree = false;
    // The plugin the call was decided on (only the command rules decide one: `egress-authorization.ts`).
    let authorization: PluginAuthorization | undefined;
    for (const r of rules) {
      const o = yield* r(input);
      if (o === undefined) continue;
      if (!("allow" in o)) {
        yield* undoAll;
        return o;
      }
      if (o.undo !== undefined) undos.push(o.undo);
      authorization ??= o.authorization;
      if (o.read !== undefined && !readsDisagree) {
        if (read === undefined) read = o.read;
        else if (!sameRead(read, o.read)) {
          readsDisagree = true;
          read = undefined;
          yield* Effect.logWarning(`finisherd: ${input.tag}: the policies read different branch heads; the handler reads the head itself`);
        }
      }
      for (const b of o.guard.denyBranches ?? []) deny.add(b);
      const only = o.guard.allowBranches;
      if (only !== undefined) allow = allow === undefined ? new Set(only) : new Set([...allow].filter((b) => only.includes(b)));
    }
    const guard: WriteGuard = { denyBranches: [...deny], ...(allow === undefined ? {} : { allowBranches: [...allow] }) };
    const given = undos.splice(0);
    const undo = given.length === 0 ? {} : { undo: Effect.forEach(given, (u) => u, { discard: true }) };
    return { allow: true, guard, ...undo, ...(read === undefined ? {} : { read }), ...(authorization === undefined ? {} : { authorization }) } satisfies Outcome;
  });
  // A rule that fails gives back what the rules before it took.
  return Effect.tapError(run, () => undoAll);
}
