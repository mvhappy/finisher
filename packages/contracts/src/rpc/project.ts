// The project feature (#230): `project.*`, the snapshot, transactions and the ops and patch
// streams (plans 4A and 4C, arch D50), their rules and their streams. Payloads are in
// `project.schemas.ts`, `project-rpcs.ts` and `history.ts`; the store's reports are the generated
// schemas.
import { Schema } from "effect";
import { Rpc } from "effect/rpc";
import { FinError } from "../errors.ts";
import { CommittedTxSchema, CompactReportSchema, PatchRecordSchema, RebuildReportSchema, VerifyReportSchema } from "../generated/schemas.ts";
import { ProjectRecoverPayload, RecoverReportSuccess } from "../history.ts";
import { ProjectListPayload, ProjectListSuccess } from "../project-rpcs.ts";
import { isDryRunCommit } from "../tx-commit.ts";
import { AcknowledgeSuccess, OpsSubscribePayload, ProjectAcknowledgeRewindPayload, ProjectAcknowledgeSalvagePayload, ProjectCreatePayload, ProjectEventSchema, ProjectIdPayload, ProjectOpenPayload, ProjectRefSuccess, ProjectStatusSchema, ProjectTakeoverPayload, SnapshotGetPayload, SnapshotGetSuccess, TxCommitPayload, TxCommitSuccess, TxGetPayload, TxGetSuccess } from "./project.schemas.ts";
import type { ResolverName, RulesFor } from "./rule.ts";

export const RPCS = [
  Rpc.make("project.create", { payload: ProjectCreatePayload, success: ProjectRefSuccess, error: FinError }),
  Rpc.make("project.open", { payload: ProjectOpenPayload, success: ProjectRefSuccess, error: FinError }),
  Rpc.make("project.list", { payload: ProjectListPayload, success: ProjectListSuccess, error: FinError }),
  /** Review #11: closes the engine now (flushed, lease released); `false` when it was not open. The next call reopens it. */
  Rpc.make("project.close", { payload: ProjectIdPayload, success: Schema.Struct({ closed: Schema.Boolean }), error: FinError }),
  /**
   * 6D Decision 27: an `asset.add` of kind `lottieTemplate` commits only with a passing
   * `media.templateCheck` verdict of the staged bytes' BLAKE3 (6D Decision 29: the gate probes the
   * op's file; kept from `asset.probe`, else checked now in a throwaway worker while the call
   * waits, every template of the commit within one `serverWaitMs.svgCheck`, which `fin` holds such
   * a commit for, plus its slack): a failed check is `TEMPLATE_INVALID {asset,
   * fingerprint, reason: crashed|hung|memory|loadFailed|slots|renderFailed}` (exit 3), one that
   * cannot run `TEMPLATE_UNCHECKED {asset, fingerprint, reason}` (exit 5, retryable), a file that is
   * not the template the op names `ASSET_CHANGED`; nothing commits. Records arriving by sync or
   * import are not gated. `dryRun: true` (spec 4 §4.9.7 question 10; `server.hello` announces
   * `tx.commit.dryRun`): the `CommittedTx` the commit would make (its minted bindings under the
   * project's tag), nothing kept, claimed or published, the write guard still checked, the
   * template gate not run; it needs only `project.read`. Errors are the commit's. A plan of a txId
   * already committed answers that commit with `deduped: true` (`tx.commit.dryRun.deduped`, #617).
   * A committed tx with `seenRev` answers `seenThrough` too (#634; none for a plan or a retry).
   */
  Rpc.make("tx.commit", {
    payload: TxCommitPayload,
    success: TxCommitSuccess,
    error: FinError,
  }),
  Rpc.make("snapshot.get", {
    payload: SnapshotGetPayload,
    success: SnapshotGetSuccess,
    error: FinError,
  }),
  Rpc.make("ops.subscribe", {
    payload: OpsSubscribePayload,
    success: CommittedTxSchema,
    error: FinError,
    stream: true,
  }),
  /** Arch D50 (#320): `ops.subscribe`'s stream as entity-level patches (changed values), for a client that does not replay ops. */
  Rpc.make("patches.subscribe", { payload: OpsSubscribePayload, success: PatchRecordSchema, error: FinError, stream: true }),
  Rpc.make("project.status", { payload: ProjectIdPayload, success: ProjectStatusSchema, error: FinError }),
  Rpc.make("project.takeover", { payload: ProjectTakeoverPayload, success: ProjectStatusSchema, error: FinError }),
  /** fin-store's `VerifyReport`: `{ ok, checks: [{ name, ok, details }] }`. */
  Rpc.make("project.verify", { payload: ProjectIdPayload, success: VerifyReportSchema, error: FinError }),
  Rpc.make("project.rebuild", { payload: ProjectIdPayload, success: RebuildReportSchema, error: FinError }),
  /** fin-store's `CompactReport` (a forced run). */
  Rpc.make("project.compact", { payload: ProjectIdPayload, success: CompactReportSchema, error: FinError }),
  /** fin-store's `RecoverReport`: the groups found, the branches made, every record written. A long call. */
  Rpc.make("project.recover", { payload: ProjectRecoverPayload, success: RecoverReportSuccess, error: FinError }),
  Rpc.make("project.acknowledgeRewind", {
    payload: ProjectAcknowledgeRewindPayload,
    success: AcknowledgeSuccess,
    error: FinError,
  }),
  Rpc.make("project.acknowledgeSalvage", {
    payload: ProjectAcknowledgeSalvagePayload,
    success: AcknowledgeSuccess,
    error: FinError,
  }),
  /** Plan 4A Decision 4: status and history events on their own stream, not `ops.subscribe`. */
  Rpc.make("project.events", { payload: ProjectIdPayload, success: ProjectEventSchema, error: FinError, stream: true }),
  Rpc.make("tx.get", { payload: TxGetPayload, success: TxGetSuccess, error: FinError }),
] as const;

const PROJECT: ReadonlyArray<ResolverName> = ["project"];
const BRANCH: ReadonlyArray<ResolverName> = ["project", "branch"];

export const RULES: RulesFor<typeof RPCS> = {
  "project.create": { scopes: ["project.create"], resolve: ["createDir"], allProjects: (p) => p.dir === undefined }, // #318: no folder named, so any project's
  "project.list": { scopes: ["project.read"] }, // arch D50 (#318): the handler filters by reach
  // Attaching to a project already open here only reads it; loading one may take its lease.
  "project.open": {
    scopes: ["project.read"],
    resolve: ["openDir"],
    escalate: (p, facts) => [...(facts.attached === true ? [] : (["project.write"] as const)), ...(p.relocate === true ? (["project.confirm"] as const) : [])],
  },
  // txPaths: its `PATH_OPS` files reached as a probe's path (audit CTRL-9, 6E Task 24). A dry run
  // (spec 4 §4.9.7 question 10) reads only, but stays a write for the policy stage and the guard.
  "tx.commit": { scopes: ["project.read"], resolve: [...BRANCH, "txPaths"], writes: ["tx.branch"], escalate: (p) => (isDryRunCommit(p) ? [] : ["project.write"]) },
  "snapshot.get": { scopes: ["project.read"], resolve: BRANCH },
  "ops.subscribe": { scopes: ["project.read"], resolve: BRANCH }, "patches.subscribe": { scopes: ["project.read"], resolve: BRANCH }, // #320: the same reads as patches
  "project.status": { scopes: ["project.read"], resolve: PROJECT },
  // Ends every client's streams of the project (they reconnect, which reopens it).
  "project.close": { scopes: ["project.admin"], resolve: PROJECT },
  // U2 stage 3 Task 12: the lease of `branch` (default `main`); the scopes are unchanged. Branch
  // limits apply; protection and the policy gate do not (`limitsOnly`: a lease writes no records).
  "project.takeover": { branchDefault: "main", scopes: ["project.admin"], resolve: BRANCH, targets: ["branch"], limitsOnly: true, escalate: (p) => (p.confirm ? ["project.confirm"] : []) },
  "project.verify": { scopes: ["project.read"], resolve: PROJECT },
  "project.rebuild": { scopes: ["project.admin"], resolve: PROJECT },
  "project.compact": { scopes: ["project.admin"], resolve: PROJECT },
  // Recovery makes new branches and may re-apply a `branchSet` to a live one: the guard limits it.
  "project.recover": { scopes: ["project.admin"], resolve: ["project", "importDir"], writes: [], author: "author" },
  // Clears a branch's rewind warning: a branch-limited principal only on its own branches.
  "project.acknowledgeRewind": { scopes: ["project.write"], resolve: BRANCH, targets: ["branch"] },
  "project.acknowledgeSalvage": { scopes: ["project.write"], resolve: PROJECT },
  "project.events": { scopes: ["project.read"], resolve: PROJECT },
  "tx.get": { scopes: ["project.read"], resolve: PROJECT },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = ["ops.subscribe", "patches.subscribe", "project.events"];
