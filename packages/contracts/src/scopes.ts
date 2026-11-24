// The closed scope vocabulary (spec §4.5, plan 5A Decision 18), every RPC's rule (`RPC_SCOPES`:
// its scopes, all required; its resolvers; its escalations; the payload fields naming the
// branch it writes) and the human-only scopes (spec §4.6). Defaults per principal kind are
// `defaultScopes` in `auth.ts` (Decision 20); what a call needs, read from the rules, is
// `scope-checks.ts`.
import type { Rpc, RpcGroup } from "effect/rpc";
import type { RuleWho } from "./principal-is.ts";
import type { BranchField, ResolverName, RuleFacts, RuleFor } from "./rpc/rule.ts";
import type { Scope } from "./scope-names.ts";
import type { FinRpcs } from "./rpc.ts";
import { AGENT_RPC_SCOPES } from "./scopes-agent.ts";
import { FEATURE_RULES } from "./generated/rpc-index.ts";
import { isDryRunCommit } from "./tx-commit.ts";

export { HUMAN_ONLY, SCOPES, ScopeSchema } from "./scope-names.ts";
export type { Scope } from "./scope-names.ts";
export type { BranchField, ResolverName, RuleFacts, RuleFor, RulesFor } from "./rpc/rule.ts";

/** The `library.set` fields only a person changes (`library.admin`; the only ones audited). */
export const LIBRARY_ADMIN_FIELDS = ["hydrate", "bandwidthMiBs", "acceptVolume", "acceptUnmounted", "acceptEmptyRoot", "aliases"] as const;

export type FinRpcTag = RpcGroup.Rpcs<typeof FinRpcs>["_tag"];

/** Acting on one job: one's own (or one the caller cannot see) takes `jobs.submit`, another's `jobs.control`. */
const jobControl = (facts: RuleFacts): ReadonlyArray<Scope> => (facts.job === "other" ? ["jobs.control"] : ["jobs.submit"]);

/** The rule of RPC `T` (`RuleFor` over the contract's RPC of that tag). */
export type RuleOf<T extends FinRpcTag> = RuleFor<Rpc.ExtractTag<RpcGroup.Rpcs<typeof FinRpcs>, T>>;

/** The decoded payload of RPC `T`. */
export type PayloadOf<T extends FinRpcTag> = Rpc.Payload<Rpc.ExtractTag<RpcGroup.Rpcs<typeof FinRpcs>, T>>;

/** A rule with its RPC's types erased, as the chain reads it. */
export interface RpcRule {
  readonly scopes: ReadonlyArray<Scope>;
  readonly resolve?: ReadonlyArray<ResolverName>;
  readonly escalate?: (payload: never, facts: RuleFacts) => ReadonlyArray<Scope>;
  readonly writes?: ReadonlyArray<string>;
  readonly targets?: ReadonlyArray<string>;
  readonly branchDefault?: "main";
  readonly branchFields?: ReadonlyArray<BranchField>;
  readonly protectedNeeds?: Scope;
  readonly author?: string;
  readonly unconfirmed?: "readOnly" | "service";
  readonly unconfirmedIf?: (payload: never) => "readOnly" | "service" | undefined;
  readonly only?: RuleWho;
  readonly deviceOnly?: (payload: never) => boolean;
  readonly allProjects?: (payload: never) => boolean;
}

const PROJECT: ReadonlyArray<ResolverName> = ["project"];
const BRANCH: ReadonlyArray<ResolverName> = ["project", "branch"];
const REVIEW: ReadonlyArray<ResolverName> = ["review"];

/**
 * Every RPC's rule (spec §4.5 and §4.8); the mapped type makes a missing RPC a type error and
 * types each escalation by its RPC's payload; `scopes.test.ts` compares the keys with `FinRpcs`
 * and the writers with `WRITE_RPCS`.
 */
export const RPC_SCOPES: { readonly [T in FinRpcTag]: RuleOf<T> } = {
  // A new branch is the writer's own; its parent is only read.
  "branch.create": { scopes: ["project.write"], resolve: BRANCH, writes: [], author: "author" },
  "branch.list": { scopes: ["project.read"], resolve: PROJECT },
  "branch.set": { scopes: ["project.write"], resolve: BRANCH, writes: ["branch"] },
  "history.undo": { scopes: ["project.write"], resolve: BRANCH, writes: ["branch"] },
  "history.redo": { scopes: ["project.write"], resolve: BRANCH, writes: ["branch"] },
  "history.checkpoint": { scopes: ["project.write"], resolve: BRANCH, writes: ["branch"] },
  "history.merge": { scopes: ["project.write"], resolve: BRANCH, writes: ["into"] },
  "history.cherryPick": { scopes: ["project.write"], resolve: BRANCH, writes: ["into"] },
  "history.revert": { scopes: ["project.write"], resolve: BRANCH, writes: ["branch"] },
  "history.log": { scopes: ["project.read"], resolve: BRANCH },
  "branch.seen": { scopes: ["project.read"], resolve: BRANCH }, "branch.seen.ack": { scopes: ["project.read"], resolve: BRANCH }, // arch D41 (#303)
  // The job engine (5C-2, spec §6.7). None writes through the store's guard (no `writes`); none of
  // the job scopes is human-only, but a kind's own scopes join `jobs.submit` and may be (then the
  // confirmation applies by default). Ownership and reach are the handler's (`jobs/access.ts`).
  "jobs.submit": { scopes: ["jobs.submit"], resolve: ["jobProject", "jobKind"], escalate: (_, facts) => facts.kindScopes ?? [] },
  "jobs.get": { scopes: ["jobs.read"], resolve: ["job"] },
  "jobs.list": { scopes: ["jobs.read"], resolve: ["jobProject"] },
  "jobs.wait": { scopes: ["jobs.read"] },
  "jobs.watch": { scopes: ["jobs.read"] },
  "jobs.cancel": { scopes: ["jobs.read"], resolve: ["job"], escalate: (_, facts) => jobControl(facts) },
  // `{all}` and `jobs.workers` act on every project's jobs and processes: `jobs.control` and a
  // principal that reaches every project (review M2).
  "jobs.pause": {
    scopes: ["jobs.read"],
    resolve: ["job"],
    escalate: (p, facts) => (p.all === true ? ["jobs.control"] : jobControl(facts)),
    allProjects: (p) => p.all === true,
  },
  "jobs.resume": {
    scopes: ["jobs.read"],
    resolve: ["job"],
    escalate: (p, facts) => (p.all === true ? ["jobs.control"] : jobControl(facts)),
    allProjects: (p) => p.all === true,
  },
  "jobs.workers": { scopes: ["jobs.control"], allProjects: () => true },
  // Plugins and registries (sub-project 8A Decision 29). Reads and refreshes are open to any
  // principal with `plugin.read` (a refresh by a non-human installs nothing); the registries
  // themselves are the owner's (`plugin.admin` is human-only).
  "registry.list": { scopes: ["plugin.read"] },
  "registry.status": { scopes: ["plugin.read"] },
  "registry.add": { scopes: ["plugin.admin"], resolve: ["registryPaths"] },
  "registry.remove": { scopes: ["plugin.admin"] },
  "registry.forget": { scopes: ["plugin.admin"] },
  "registry.refresh": { scopes: ["plugin.read"] },
  "plugin.list": { scopes: ["plugin.read"] },
  "plugin.search": { scopes: ["plugin.read"] },
  "plugin.info": { scopes: ["plugin.read"] },
  "plugin.content.get": { scopes: ["plugin.read"] },
  // The lifecycle (9b): anyone with `plugin.read` may plan (nothing runs, and only a person's
  // plan installs); a downgrade is a person's choice. Installing, updating and removing are the
  // owner's (`plugin.install`), enabling and disabling too (`plugin.admin`). A suggestion is
  // about a project the caller reads.
  "plugin.plan": { scopes: ["plugin.read"], escalate: (p) => (p.allowDowngrade === true ? ["plugin.install"] : []) },
  // Giving up a plan is its maker's (the handler checks who made it); nothing else changes.
  "plugin.discard": { scopes: ["plugin.read"] },
  "plugin.install": { scopes: ["plugin.install"] },
  "plugin.remove": { scopes: ["plugin.install"] },
  "plugin.enable": { scopes: ["plugin.admin"] },
  "plugin.disable": { scopes: ["plugin.admin"] },
  "plugin.suggest": { scopes: ["plugin.suggest", "project.read"], resolve: PROJECT },
  // Plugin commands (8B Task 9): a run reads the project, and a command that writes needs
  // `project.write` too. Its commit goes through `tx.commit`'s own rule as the live invoker
  // (branch limits, author, guard), so the run itself names no `writes`. Listing is what the
  // caller can run, filtered to it, so it needs what a run needs, `project.read` (Task 10:
  // agent sessions hold no `plugin.read`, and `fin @<id> <command>` maps its line by the list).
  "plugin.commands": { scopes: ["project.read"] },
  "plugin.command.run": { branchDefault: "main", scopes: ["project.read"], resolve: ["project", "branch", "pluginCommand"], escalate: (_, facts) => (facts.commandWrites === true ? ["project.write"] : []) },
  // Libraries (5D Decision 47). Adding and removing are the owner's, with a challenge code in the
  // console; `library.set` needs `library.scan` for the ordinary fields and `library.admin`
  // (human-only) for the ones only a person decides. Everything that reads needs `library.read`
  // and reaches the libraries the caller reads (`libraryReach`); a scan also needs `jobs.submit`,
  // and so does hashing candidates, which submits jobs.
  "library.add": { scopes: ["library.admin"], resolve: ["libraryRoot"] },
  "library.remove": { scopes: ["library.admin"] },
  "library.set": {
    scopes: ["library.scan"],
    escalate: (p) => (LIBRARY_ADMIN_FIELDS.some((f) => p[f] !== undefined) ? ["library.admin"] : []),
  },
  "library.list": { scopes: ["library.read"] },
  "library.status": { scopes: ["library.read"] },
  "library.files": { scopes: ["library.read"] },
  "library.file": { scopes: ["library.read"] },
  "library.search": { scopes: ["library.read"] },
  "library.lookup": { scopes: ["library.read"], escalate: (p) => (p.hashCandidates === true ? ["library.scan", "jobs.submit"] : []) },
  "library.scan": { scopes: ["library.scan", "jobs.submit"] },
  "library.watch": { scopes: ["library.read"] },
  ...AGENT_RPC_SCOPES,
  "training.closedTargets.get": { scopes: ["server.read"] },
  "training.closedTargets.set": { scopes: ["settings.admin"] },
  // The contract's feature modules' rules (`rpc/<feature>.ts`, #230).
  ...FEATURE_RULES,
};
