// The rule types (#230): what a contract feature module (`rpc/<feature>.ts`) declares for each of
// its RPCs, typed over the RPC itself, so a feature module imports no value from `scopes.ts`
// (which spreads the modules' rules at load). `scopes.ts` re-exports them.
import type { Rpc } from "effect/rpc";
import type { RuleWho } from "../principal-is.ts";
import type { Scope } from "../scope-names.ts";

/**
 * What the chain resolves before it authorises (spec §4.4 stage 3):
 * - `project`: the payload's project (`projectId`, `fonts.fetch.pinned`), checked for reach;
 * - `openDir` / `createDir`: `dir` canonicalised (`openDir` by `projectId`: its recorded folder,
 *   none for an unknown id, #318); `openDir` reads the folder's project id and if it is open here;
 * - `probePath` / `importDir`: the path, canonical and absolute (`INVALID_PATH` otherwise);
 * - `outDir`: the payload's `out`, an absolute folder the call writes files into (optional),
 *   canonical; for an agent or MCP principal it must lie inside the call's project folder, for
 *   a device inside the server's allowed roots (5B Decision 32); `outFile`: an export's `out`, a
 *   file absolute or relative to the project's folder, checked as `outDir` and passed as sent;
 * - `libraryRoot` / `registryPaths`: `library.add`'s root, `registry.add`'s folder and root
 *   file: canonical, checked against a device's roots, never rewritten;
 * - `folderRoot`: `media.folder.map`'s root, checked as `libraryRoot` and, when absolute, handed
 *   to the handler as that canonical folder (it writes what was checked);
 * - `branch`: the payload's branch references (a name, an id or `name#id`), as ids through
 *   the store, when a policy reads them (5A: the write targets of `agent`/`mcp` principals
 *   with branch limits; 5E: protected branches);
 * - `projectReach`: the payload's `projectId`, checked for reach as `project` checks it, but it
 *   never reopens (no `reopens`, so no `project.write`): for a read that serves a closed project
 *   from what is indexed without opening it (`customise.get`, `customise.names`; 8I Task 10 review);
 * - `jobProject`: the payload's `project` (a job's, 5C-2), checked for reach; unlike `project` it
 *   opens nothing, so it adds no reopen rule;
 * - `jobKind`: the payload's `kind` as that kind's own scopes (`RuleFacts.kindScopes`) and the
 *   params fields naming its branch (`RuleFacts.kindBranchFields`, #534), for a kind clients may
 *   submit;
 * - `job`: the payload's `job` as whose it is to the caller (`RuleFacts.job`);
 * - `review` (5E): the payload's `itemId` as the item's project (reach), `source` and `target`
 *   branch ids (added to the resolved payload, so `writes: ["target"]` finds them); an unknown
 *   item and one outside the caller's reach are both `REVIEW_NOT_FOUND`. A rule with
 *   `protectedNeeds` also gets `RuleFacts.protectedTarget` from the project's policy;
 * - `pluginCommand`: `plugin.command.run`'s `name` as whether it writes (`RuleFacts.commandWrites`).
 */
export type ResolverName = "project" | "openDir" | "createDir" | "probePath" | "importDir" | "outDir" | "outFile" | "libraryRoot" | "folderRoot" | "registryPaths" | "txPaths" | "branch" | "projectReach" | "jobProject" | "jobKind" | "job" | "review" | "pluginCommand";

/**
 * A payload field naming a branch the call acts on, read for command rules' `where.branch` only
 * (#533, #534): never limited by the policy stage as `writes`/`targets` are. `default`: the
 * branch the handler reads when the field is absent (set exactly on the optional fields).
 */
export interface BranchField {
  readonly field: string;
  readonly default?: "main";
}

/** Resolved facts an escalation (and the policy stage) may read. */
export interface RuleFacts {
  /** `project.open`: the folder's project is already open on this server (attaching). */
  readonly attached?: boolean;
  /**
   * A project the call names by id is not open here, so serving it reopens it from disk
   * (taking its lease): that needs `project.write` whatever the RPC's own scopes (Decision 15).
   */
  readonly reopens?: boolean;
  /**
   * `projectReach`: a project the call names is not open here, so it is served from its indexed
   * folder without a reopen. Adds no scope; the authoriser checks that folder against a device's
   * allowed roots as it checks a reopened one's (8I Task 10 re-review).
   */
  readonly indexedDir?: boolean;
  /**
   * `projectReach`: the folder of each project the call names, captured at resolution as its
   * canonical path (the open project's, else its indexed one, which the authoriser checks against
   * a device's roots exactly as captured). The
   * handler reads and writes that folder and never looks the project up again (the index may
   * change while the call waits); a project with none captured is read as having no folder.
   */
  readonly projectDirs?: Readonly<Record<string, string>>;
  /** `jobs.submit`: the scopes of the kind named, a kind clients may submit (5C-2 Decision 5). */
  readonly kindScopes?: ReadonlyArray<Scope>;
  /**
   * The job a call names, as the caller sees it (5C-2 Decision 4): `own`, `other` (another
   * owner's, visible through `jobs.control`) or `none` (unknown, or not visible to the caller).
   */
  readonly job?: "own" | "other" | "none";
  /**
   * The branch a call with `protectedNeeds` writes into (`into`, or a review item's target) is
   * protected by the project's policy (5E Decision 17); absent when it could not be resolved.
   */
  readonly protectedTarget?: boolean;
  /**
   * `plugin.command.run`: the named command of an enabled plugin returns a transaction (its
   * manifest's `writes`), so running it needs `project.write` (8B Task 9). Absent for a name
   * that resolves to no command (the handler answers `PLUGIN_NOT_FOUND`).
   */
  readonly commandWrites?: boolean;
  /**
   * `jobs.submit`: the submitted kind's `KindSpec.branchFields` (fields of `params`), for a kind
   * clients may submit (#534); command rules read them for `where.branch`.
   */
  readonly kindBranchFields?: ReadonlyArray<BranchField>;
}

/** The rule of RPC `R`: its escalation reads `R`'s own payload type. */
export interface RuleFor<R extends Rpc.Any> {
  /** Required, all of them (Decision 18). */
  readonly scopes: ReadonlyArray<Scope>;
  readonly resolve?: ReadonlyArray<ResolverName>;
  /** More scopes this call needs, from its payload and the resolved facts (Decision 21). */
  readonly escalate?: (payload: Rpc.Payload<R>, facts: RuleFacts) => ReadonlyArray<Scope>;
  /**
   * Set exactly on the RPCs that write (every call whose handler passes a write guard to the
   * store; `WRITE_RPCS`): the payload fields (dotted paths) naming a branch the call writes to,
   * for the policy stage. `[]`: it writes, but names no existing branch (a new branch, a
   * recovery): the guard still limits what it may change.
   */
  readonly writes?: ReadonlyArray<string>;
  /**
   * Branches the call changes state on without writing a record through the store's guard
   * (`project.acknowledgeRewind`): the payload fields naming them, checked by the policy stage
   * like `writes` (agent branch limits; review of Task 6, finding 7).
   */
  readonly targets?: ReadonlyArray<string>;
  /**
   * The call's `targets` are for agent branch limits only: it acts on its branch without
   * writing records into it (`project.takeover`: a lease is not authority, spec 4 §4.9.4), so
   * protected branches (5E Decision 16, which guard records) and the policy gate (Decision 18,
   * which keeps a policy change out of a write) do not apply to it.
   */
  readonly limitsOnly?: true;
  /**
   * The branch the handler reads when the call omits its optional `branch` (#501): command
   * rules resolve `where.branch` with it when the payload names a `projectId` and no `branch`.
   * Set exactly on the RPCs whose payload has an optional `branch` (`scopes.test.ts`).
   */
  readonly branchDefault?: "main";
  /**
   * Payload fields naming a branch the call acts on without writing it (#533: `review.request`'s
   * `source` and `into`), read for command rules' `where.branch` only: the policy stage's branch
   * limits never see them (unlike `writes`/`targets`). A field's `default` is the handler's when
   * it is absent, set exactly on the optional fields (`scopes.test.ts`).
   */
  readonly branchFields?: ReadonlyArray<BranchField>;
  /**
   * The scope that takes the place of `branch.protected` for a write into a protected branch
   * (5E Decision 16): `review.decide` for `history.drop` and the calls that decide a review.
   */
  readonly protectedNeeds?: Scope;
  /**
   * The payload field holding the author a new branch records (`createdBy`): for a principal
   * with branch limits the server sets it to the principal's own author, so `"own"` cannot be
   * claimed by naming someone else (review of Task 5, M4).
   */
  readonly author?: string;
  /**
   * Whenever a call needs a human-only scope, a `console` principal must send the challenge code
   * of a fresh `console.challenge` of the same connection (`challenge`; Decision 30), or it is
   * `CONFIRMATION_REQUIRED`: on by default (owner decision, review of Task 7, L2). A rule opts
   * out only as `readOnly` (it changes nothing: reading content, asking for a code, listing the
   * audit) or `service` (`server.stop`, which service managers call without a terminal, spec
   * §4.7). A `device` (5B) confirms exactly the `service` rules: the opt-out is the console's,
   * and stopping the server from the app takes the person's code (`needsConfirmation`).
   */
  readonly unconfirmed?: "readOnly" | "service";
  /**
   * A payload-dependent opt-out, read like `unconfirmed` when it answers (5B Decision 21: a
   * console's `self` pairing offer, which the desktop shell's main process makes without a
   * terminal). `undefined`: the rule's own `unconfirmed` stands.
   */
  readonly unconfirmedIf?: (payload: Rpc.Payload<R>) => "readOnly" | "service" | undefined;
  /**
   * Who may call it, whatever scopes they hold (arch D53: a named rule predicate, `RULE_WHO`);
   * any other principal is `SCOPE_DENIED` (reason `principalKind`, the predicate's kinds in
   * `allowed`), before the human-only check. `agent.self` is the calling session's own, so only
   * an `agent` credential has one; in 7A the session-driving calls are a person's, so an
   * `agent` credential cannot hold them (7B opens them to a parent for its own children).
   */
  readonly only?: RuleWho;
  /**
   * True for a payload a person's own device may send without the rule's own `scopes`
   * (sub-project 9 plan decision P6: a personal customise key at the `user` layer). The chain
   * waives those scopes, and only those, for a principal its `personsOwnDevice` admits
   * (`apps/finisherd/src/principal.ts`); every other caller is checked as if this were unset.
   * Reach, escalations and every later stage still apply.
   */
  readonly personal?: (payload: Rpc.Payload<R>) => boolean;
  /**
   * True for a payload only a `device` may send (the app's onboarding question: training on).
   * Every other principal is `CONSENT_UI_ONLY`, before the human-only check (Decision 21).
   */
  readonly deviceOnly?: (payload: Rpc.Payload<R>) => boolean;
  /**
   * True for a payload that acts beyond any one project (`jobs.pause|resume {all}`,
   * `jobs.workers`): only a principal whose `projects` is `"*"` may send it; any other is
   * `SCOPE_DENIED {reason: reach}`, after its scopes are checked (5C-2 review M2).
   */
  readonly allProjects?: (payload: Rpc.Payload<R>) => boolean;
}

/** The rules of a feature's RPCs `L`, one per tag (a missing one is a type error in the module). */
export type RulesFor<L extends ReadonlyArray<Rpc.Any>> = { readonly [R in L[number] as R["_tag"]]: RuleFor<R> };
