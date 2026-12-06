//! The closed argument set of every kernel workflow step (fc §3.9; plan 8L Task 12, Decision
//! 10): the RPC payload fields its `fin` command can send, audited against
//! `crates/fin/src/commands/` and proven per form by `crates/fin/tests/workflow_step_rpcs.rs`
//! (see `super`). Notes on choices the table makes:
//! - `branch.archive` takes `archived` (the CLI always sends it: true, or false with
//!   `--restore`); `--restore --as <name>` also renames, which is `branch.rename`'s field, so a
//!   step restores without renaming. `branch.rename` takes `branch` and `name` only.
//! - `asset.hash` waits only with a stated `timeoutMs` (`--wait` sends fin's own budget).
//! - `branch.new`'s `at` is what `--from <branch>@<seq|checkpoint>` splits off.
//! - `plugin.enable` is server-wide: `--project` scopes it by naming a project, which a run
//!   never does for another project than its own.
//! - `review.comment`'s `txId` names the transaction commented on (`--tx`), not the run's.

use super::StepArgs;

const NONE: &[&str] = &[];
/// The run's project binding.
const PROJECT: &[&str] = &["projectId"];
/// A history write's own record: the run's project, tx id, author and argument hash, and
/// `dryRun` in a dry run.
const HISTORY: &[&str] = &["argsHash", "author", "dryRun", "projectId", "txId"];

/// Every kernel step's [`StepArgs`], one per [`super::KERNEL_STEPS`] entry in its order.
#[rustfmt::skip]
pub const KERNEL_STEP_ARGS: &[(&str, StepArgs)] = &[
    ("agent.interrupt", StepArgs { forms: &[&["sessionId"]], optional: NONE, run: NONE }),
    ("agent.ls", StepArgs { forms: &[&[]], optional: NONE, run: PROJECT }),
    ("agent.resume", StepArgs { forms: &[&["sessionId"], &["prompt", "sessionId"], &["resendReturned", "sessionId"]], optional: NONE, run: NONE }),
    ("agent.rollback", StepArgs { forms: &[&["sessionId", "toRun"]], optional: NONE, run: NONE }),
    ("agent.send", StepArgs { forms: &[&["sessionId", "text"]], optional: NONE, run: NONE }),
    ("agent.stop", StepArgs { forms: &[&["sessionId"]], optional: NONE, run: NONE }),
    ("agent.wait", StepArgs { forms: &[&["ids", "timeoutMs"]], optional: &["any"], run: NONE }),
    ("analysis.marks", StepArgs { forms: &[&["fromMs", "maxMarks", "ref", "set", "toMs"]], optional: NONE, run: PROJECT }),
    ("approval.ls", StepArgs { forms: &[&[]], optional: &["sessionId", "status"], run: NONE }),
    ("approval.wait", StepArgs { forms: &[&["id", "timeoutMs"]], optional: NONE, run: NONE }),
    ("asset.hash", StepArgs { forms: &[&["asset", "branch"], &["asset", "branch", "timeoutMs", "wait"]], optional: NONE, run: PROJECT }),
    ("asset.relink", StepArgs { forms: &[&["asset", "branch"]], optional: NONE, run: PROJECT }),
    ("branch.archive", StepArgs { forms: &[&["archived", "branch"]], optional: NONE, run: HISTORY }),
    ("branch.ls", StepArgs { forms: &[&["all"]], optional: NONE, run: PROJECT }),
    ("branch.new", StepArgs { forms: &[&["from", "name"]], optional: &["at"], run: HISTORY }),
    ("branch.rename", StepArgs { forms: &[&["branch", "name"]], optional: NONE, run: HISTORY }),
    ("cache.gc", StepArgs { forms: &[&[]], optional: &["toGiB"], run: NONE }),
    ("cache.status", StepArgs { forms: &[&[]], optional: NONE, run: NONE }),
    ("checkpoint", StepArgs { forms: &[&["branch", "name"]], optional: NONE, run: HISTORY }),
    ("cherry-pick", StepArgs { forms: &[&["into", "origin"]], optional: NONE, run: HISTORY }),
    ("diagnostics.consent", StepArgs { forms: &[&["purpose", "value"]], optional: NONE, run: NONE }),
    ("diagnostics.project", StepArgs { forms: &[&["collect"]], optional: NONE, run: PROJECT }),
    ("diagnostics.purge", StepArgs { forms: &[&["selector"]], optional: NONE, run: NONE }),
    ("drop", StepArgs { forms: &[&["drops", "from", "into"], &["from", "into", "undrops"]], optional: NONE, run: HISTORY }),
    ("fonts.status", StepArgs { forms: &[&[]], optional: NONE, run: NONE }),
    ("guide", StepArgs { forms: &[&[]], optional: &["topic"], run: PROJECT }),
    ("job.cancel", StepArgs { forms: &[&["job"]], optional: NONE, run: NONE }),
    ("job.ls", StepArgs { forms: &[&[]], optional: &["cursor", "kind", "limit", "mine", "state"], run: NONE }),
    ("job.pause", StepArgs { forms: &[&["job"], &["all"]], optional: NONE, run: NONE }),
    ("job.resume", StepArgs { forms: &[&["job"], &["all"]], optional: NONE, run: NONE }),
    ("job.show", StepArgs { forms: &[&["job"]], optional: NONE, run: NONE }),
    ("library.ls", StepArgs { forms: &[&[]], optional: NONE, run: NONE }),
    ("library.search", StepArgs { forms: &[&[]], optional: &["cursor", "duration", "height", "kind", "libraries", "limit", "query", "since", "state", "width"], run: NONE }),
    ("library.status", StepArgs { forms: &[&["id"]], optional: NONE, run: NONE }),
    ("media.caps", StepArgs { forms: &[&[]], optional: &["requalify"], run: NONE }),
    ("media.probe", StepArgs { forms: &[&["asset", "branch"]], optional: NONE, run: PROJECT }),
    ("media.status", StepArgs { forms: &[&["asset", "branch"]], optional: NONE, run: PROJECT }),
    ("merge", StepArgs { forms: &[&["from", "into"]], optional: &["include", "skipConflicting", "sourceUpTo"], run: HISTORY }),
    ("models.fetch", StepArgs { forms: &[&["models"]], optional: NONE, run: NONE }),
    ("models.ls", StepArgs { forms: &[&[]], optional: NONE, run: NONE }),
    ("plugin.agents", StepArgs { forms: &[&["id", "unasked"]], optional: NONE, run: NONE }),
    ("plugin.disable", StepArgs { forms: &[&["id"]], optional: NONE, run: NONE }),
    ("plugin.enable", StepArgs { forms: &[&["id"]], optional: NONE, run: NONE }),
    ("plugin.info", StepArgs { forms: &[&["id"]], optional: NONE, run: NONE }),
    ("plugin.ls", StepArgs { forms: &[&[]], optional: NONE, run: NONE }),
    ("plugin.rm", StepArgs { forms: &[&["id"]], optional: &["purgeData"], run: NONE }),
    ("plugin.search", StepArgs { forms: &[&[]], optional: &["kind", "registry", "text"], run: NONE }),
    ("plugin.suggest", StepArgs { forms: &[&["id", "reason"]], optional: NONE, run: PROJECT }),
    ("project.compact", StepArgs { forms: &[&[]], optional: NONE, run: PROJECT }),
    ("project.list", StepArgs { forms: &[&[]], optional: NONE, run: NONE }),
    ("project.status", StepArgs { forms: &[&[]], optional: NONE, run: PROJECT }),
    ("redo", StepArgs { forms: &[&["branch"]], optional: NONE, run: HISTORY }),
    ("registry.forget", StepArgs { forms: &[&["rootSha256"]], optional: NONE, run: NONE }),
    ("registry.ls", StepArgs { forms: &[&[]], optional: NONE, run: NONE }),
    ("registry.refresh", StepArgs { forms: &[&[]], optional: &["id"], run: NONE }),
    ("registry.rm", StepArgs { forms: &[&["id"]], optional: NONE, run: NONE }),
    ("registry.status", StepArgs { forms: &[&["id"]], optional: NONE, run: NONE }),
    ("revert", StepArgs { forms: &[&["branch", "mergeId"]], optional: NONE, run: HISTORY }),
    ("review.close", StepArgs { forms: &[&["itemId", "state"]], optional: NONE, run: NONE }),
    ("review.comment", StepArgs { forms: &[&["body", "itemId"]], optional: &["at", "txId"], run: NONE }),
    ("review.ls", StepArgs { forms: &[&[]], optional: &["kind", "state"], run: PROJECT }),
    ("review.refresh", StepArgs { forms: &[&["itemId"]], optional: NONE, run: NONE }),
    ("review.request", StepArgs { forms: &[&["source", "title"]], optional: &["into", "summary"], run: PROJECT }),
    ("review.show", StepArgs { forms: &[&["itemId"]], optional: NONE, run: NONE }),
    ("search", StepArgs { forms: &[&[]], optional: &["cursor", "duration", "height", "kind", "libraries", "limit", "query", "since", "state", "width"], run: NONE }),
    ("undo", StepArgs { forms: &[&["branch"]], optional: &["to"], run: HISTORY }),
    ("workspace.ls", StepArgs { forms: &[&[], &["session"], &["all"]], optional: &["registered"], run: PROJECT }),
];
