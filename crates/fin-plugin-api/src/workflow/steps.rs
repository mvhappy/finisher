//! Closed kernel workflow step allow-list and typed-id output table (fc §3.9; plan 8L Task 12,
//! Decision 10).
//!
//! **Invariant:** a kernel step runs in the daemon as exactly one call of the registry row's
//! single server RPC, whose arguments are the step's own `args` (the RPC's payload fields) plus
//! what the run itself supplies ([`RESERVED_STEP_ARGS`]). Nothing the `fin` CLI does client-side
//! can be relied on: no local config (`fin-config.json`), no default it fills in, no call before
//! or after the RPC (`branch.list` resolving a default branch, `tx.get` replaying an idempotency
//! key, polling), no stdin, file or `@file` argument, no client-side verdict on the answer.
//!
//! **Criterion (explicit allow-list):** a `fin` registry command is a kernel workflow step iff
//! its implementation under `crates/fin/src/commands/` sends exactly that one RPC, with every
//! argument either the user's own or, where the CLI fills one in (the branch it defaults from
//! `--branch`, the session, `fin-config.json` or `main`; an operation-selecting constant), listed
//! in [`KERNEL_STEP_REQUIRED_ARGS`] so the workflow must state it; and it judges the answer no
//! further than the RPC does. A command whose client-side default depends on its other
//! arguments, or that turns a success answer into a failure, is not a step.
//!
//! Every entry in [`KERNEL_STEPS`] has been audited against `crates/fin/src/commands/`, and
//! `crates/fin/tests/workflow_step_rpcs.rs` runs each one's CLI, with its required arguments
//! stated and a `fin-config.json` default branch present, against a recording fake server: it
//! must send nothing but the project binding (`project.open`, the run's) and that one RPC. Every
//! output a kernel step exposes to later steps is a typed id (`branch | item | asset | job`) with
//! the RFC 6901 JSON pointer into that command's server RPC result schema
//! ([`KERNEL_STEP_OUTPUTS`]). Both `scripts/registries/workflow-steps.mjs` and
//! `tests/workflow_steps.rs` verify that every allow-listed command exists in
//! `packages/contracts/registry.json`, is server-side with a single non-`tx.commit` RPC, has no
//! path arguments, is not a file command, and that every output pointer is required and a string
//! (or nullable string) in every variant of that RPC's result schema.

#[path = "steps_gen.rs"]
mod steps_gen;

use super::OutputIdKind;

pub use steps_gen::KERNEL_STEP_RPCS;

/// One declared typed-id output of a kernel workflow step (fc §3.9, plan 8L Decision 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KernelStepOutput {
    /// Output name referenced as `steps.<i>.<name>`.
    pub name: &'static str,
    /// Typed id kind (`branch | item | asset | job`).
    pub kind: OutputIdKind,
    /// RFC 6901 JSON pointer into the step's server RPC result object, verified against
    /// `@finisher/contracts`' RPC result schemas.
    pub pointer: &'static str,
}

/// Explicit, audited allow-list of `fin` registry commands permitted as kernel workflow steps
/// (fc §3.9, plan 8L Decision 10). Sorted for binary search; each entry documents its single RPC
/// and `crates/fin/src/commands/` implementation.
pub const KERNEL_STEPS: &[&str] = &[
    // `commands/agent.rs`: single `agent.session.interrupt` RPC with `sessionId`.
    "agent.interrupt",
    // `commands/agent.rs`: single `agent.session.list` RPC for the project.
    "agent.ls",
    // `commands/agent.rs`: single `agent.session.resume` RPC with `sessionId` and prompt/flag.
    "agent.resume",
    // `commands/agent.rs`: single `agent.session.rollback` RPC with `sessionId` and `toRun`.
    "agent.rollback",
    // `commands/agent.rs`: single `agent.session.steer` RPC with `sessionId` and `text`.
    "agent.send",
    // `commands/agent.rs`: single `agent.session.end` RPC with `sessionId`.
    "agent.stop",
    // `commands/agent.rs`: one `agent.session.wait` RPC with `ids` and `any`; `timeoutMs` required
    // (the CLI fills fin's wait).
    "agent.wait",
    // `commands/analysis.rs`: one `analysis.marks` RPC for a time window; `maxMarks` required
    // (the CLI defaults it to 200).
    "analysis.marks",
    // `commands/approval.rs`: single `agent.approval.list` RPC with status/session filters.
    "approval.ls",
    // `commands/approval.rs`: one `agent.approval.wait` RPC with `id`; `timeoutMs` required.
    "approval.wait",
    // `commands/asset.rs`: one `asset.hash` RPC; `branch` required (the CLI defaults it). `wait`
    // and `timeoutMs` are the RPC's own (absent `timeoutMs`: the server's wait, not fin's).
    "asset.hash",
    // `commands/asset.rs`: one `asset.relink` RPC with `asset`; `branch` required.
    "asset.relink",
    // `commands/branch.rs`: one `branch.set` RPC; `archived` required (the CLI sets it from
    // `--restore`).
    "branch.archive",
    // `commands/branch.rs`: single `branch.list` RPC listing project branches.
    "branch.ls",
    // `commands/branch.rs`: one `branch.create` RPC; `from` required (the CLI defaults it, and
    // splits `b@seq` into `from` and `at` client-side). No `idemKey` (reserved): no `tx.get` replay.
    "branch.new",
    // `commands/branch.rs`: single `branch.set` RPC renaming a branch.
    "branch.rename",
    // `commands/cache.rs`: single `media.cache.gc` RPC with optional `toGiB`.
    "cache.gc",
    // `commands/cache.rs`: single `media.cache.status` RPC returning cache totals.
    "cache.status",
    // `commands/history.rs`: one `history.checkpoint` RPC with `name`; `branch` required.
    "checkpoint",
    // `commands/history.rs`: one `history.cherryPick` RPC with `origin`; `into` required.
    "cherry-pick",
    // `commands/diagnostics.rs`: single `diagnostics.consent` RPC updating consent switch.
    "diagnostics.consent",
    // `commands/diagnostics.rs`: single `diagnostics.project` RPC setting project collection.
    "diagnostics.project",
    // `commands/diagnostics.rs`: one `diagnostics.purge` RPC; `selector` required (the CLI
    // defaults it to the nearest project).
    "diagnostics.purge",
    // `commands/drop.rs`: one `history.drop` RPC with `from` and `drops`/`undrops`; `into` required.
    "drop",
    // `commands/fonts.rs`: single `fonts.status` RPC returning font cache state.
    "fonts.status",
    // `commands/guide.rs`: single `agent.guide` RPC returning topic list or topic text.
    "guide",
    // `commands/job.rs`: single `jobs.cancel` RPC cancelling a job by id.
    "job.cancel",
    // `commands/job.rs`: single `jobs.list` RPC listing one page of jobs.
    "job.ls",
    // `commands/job.rs`: single `jobs.pause` RPC pausing one job or all jobs.
    "job.pause",
    // `commands/job.rs`: single `jobs.resume` RPC resuming one job or all jobs.
    "job.resume",
    // `commands/job.rs`: single `jobs.get` RPC returning one job's view.
    "job.show",
    // `commands/library.rs`: single `library.list` RPC listing indexed libraries.
    "library.ls",
    // `commands/search.rs`: single `library.search` RPC returning one ranked search page.
    "library.search",
    // `commands/library.rs`: single `library.status` RPC returning one library's status.
    "library.status",
    // `commands/media_caps.rs`: single `media.capabilities` RPC reporting worker capabilities.
    "media.caps",
    // `commands/media_probe.rs`: one `media.probeDeep` RPC with `asset`; `branch` required.
    "media.probe",
    // `commands/media_proxy.rs`: one `media.proxy.status` RPC with `asset`; `branch` required.
    "media.status",
    // `commands/history.rs`: one `history.merge` RPC with `from`; `into` required.
    "merge",
    // `commands/models.rs`: single `models.fetch` RPC requesting chosen model downloads.
    "models.fetch",
    // `commands/models.rs`: single `models.list` RPC listing models named by enabled plugins.
    "models.ls",
    // `commands/plugin.rs`: single `plugin.agents.set` RPC setting unasked agent access.
    "plugin.agents",
    // `commands/plugin.rs`: single `plugin.disable` RPC disabling a plugin by id.
    "plugin.disable",
    // `commands/plugin.rs`: single `plugin.enable` RPC enabling a plugin by id.
    "plugin.enable",
    // `commands/plugin.rs`: single `plugin.info` RPC returning plugin info by id.
    "plugin.info",
    // `commands/plugin.rs`: single `plugin.list` RPC listing installed plugins.
    "plugin.ls",
    // `commands/plugin.rs`: single `plugin.remove` RPC removing a plugin by id.
    "plugin.rm",
    // `commands/plugin.rs`: single `plugin.search` RPC searching configured registries.
    "plugin.search",
    // `commands/plugin.rs`: single `plugin.suggest` RPC recording a plugin suggestion.
    "plugin.suggest",
    // `commands/project.rs`: single `project.compact` RPC compacting project storage.
    "project.compact",
    // `commands/project.rs`: single `project.list` RPC listing known projects.
    "project.list",
    // `commands/project.rs`: single `project.status` RPC returning project storage status.
    "project.status",
    // `commands/history.rs`: one `history.redo` RPC; `branch` required.
    "redo",
    // `commands/plugin.rs`: single `registry.forget` RPC forgetting a trusted root SHA-256.
    "registry.forget",
    // `commands/plugin.rs`: single `registry.list` RPC listing configured registries.
    "registry.ls",
    // `commands/plugin.rs`: single `registry.refresh` RPC refreshing one or all registries.
    "registry.refresh",
    // `commands/plugin.rs`: single `registry.remove` RPC removing a registry by id.
    "registry.rm",
    // `commands/plugin.rs`: single `registry.status` RPC returning one registry's status.
    "registry.status",
    // `commands/history.rs`: one `history.revert` RPC with `mergeId`; `branch` required.
    "revert",
    // `commands/review.rs`: single `review.close` RPC closing a review item.
    "review.close",
    // `commands/review.rs`: single `review.comment` RPC posting a review comment.
    "review.comment",
    // `commands/review.rs`: single `review.list` RPC listing project review items.
    "review.ls",
    // `commands/review.rs`: single `review.refresh` RPC refreshing a review item's snapshot.
    "review.refresh",
    // `commands/review.rs`: one `review.request` RPC with `title`; `source` required (the CLI
    // defaults it to the current branch).
    "review.request",
    // `commands/review.rs`: single `review.get` RPC returning one review item.
    "review.show",
    // `commands/search.rs`: single `library.search` RPC returning one ranked search page.
    "search",
    // `commands/history.rs`: one `history.undo` RPC; `branch` required.
    "undo",
    // `commands/workspace.rs`: single `workspace.list` RPC listing workspace files.
    "workspace.ls",
];

/// Arguments the run supplies to every kernel step's RPC and a workflow never states
/// (`PLUGIN_MANIFEST_INVALID {reason: reservedStepArg, command, arg}`): the run's project, its
/// record ids and author, its argument hash and its dry run. In particular there is no
/// `idemKey`, so no step replays a key with a `tx.get` before its RPC as `fin --idem-key` does.
pub const RESERVED_STEP_ARGS: &[&str] = &[
    "argsHash",
    "author",
    "dryRun",
    "idemKey",
    "projectId",
    "txId",
];

/// Kernel steps whose `fin` command fills an RPC argument client-side when none is given, so a
/// workflow must state it (`PLUGIN_MANIFEST_INVALID {reason: missingStepArg, command, arg}`).
/// The branch a command acts on defaults to the session's, `fin-config.json`'s (checked with a
/// `branch.list`) or `main`: in a workflow it is always explicit. So is a value the RPC requires
/// and the CLI fills from its own budget or default (`timeoutMs`, `maxMarks`). Sorted for binary search;
/// names are the RPC's payload fields.
pub const KERNEL_STEP_REQUIRED_ARGS: &[(&str, &[&str])] = &[
    ("agent.wait", &["timeoutMs"]),
    ("analysis.marks", &["maxMarks"]),
    ("approval.wait", &["timeoutMs"]),
    ("asset.hash", &["branch"]),
    ("asset.relink", &["branch"]),
    ("branch.archive", &["archived"]),
    ("branch.new", &["from"]),
    ("checkpoint", &["branch"]),
    ("cherry-pick", &["into"]),
    ("diagnostics.purge", &["selector"]),
    ("drop", &["into"]),
    ("media.probe", &["branch"]),
    ("media.status", &["branch"]),
    ("merge", &["into"]),
    ("redo", &["branch"]),
    ("revert", &["branch"]),
    ("review.request", &["source"]),
    ("undo", &["branch"]),
];

/// Closed table of allow-listed kernel steps that expose typed-id outputs to later workflow
/// steps. Every command MUST be in [`KERNEL_STEPS`] and every `pointer` MUST resolve to a string
/// (or nullable string) in every variant of that command's single RPC result schema
/// (`scripts/registries/workflow-steps.mjs` and `tests/workflow_steps.rs` enforce both).
pub const KERNEL_STEP_OUTPUTS: &[(&str, &[KernelStepOutput])] = &[
    (
        "asset.hash",
        &[KernelStepOutput {
            name: "asset",
            kind: OutputIdKind::Asset,
            pointer: "/asset",
        }],
    ),
    (
        "asset.relink",
        &[KernelStepOutput {
            name: "asset",
            kind: OutputIdKind::Asset,
            pointer: "/asset",
        }],
    ),
    (
        "branch.new",
        &[KernelStepOutput {
            name: "branch",
            kind: OutputIdKind::Branch,
            pointer: "/branchInfo/id",
        }],
    ),
    (
        "job.cancel",
        &[KernelStepOutput {
            name: "job",
            kind: OutputIdKind::Job,
            pointer: "/id",
        }],
    ),
    (
        "job.show",
        &[KernelStepOutput {
            name: "job",
            kind: OutputIdKind::Job,
            pointer: "/id",
        }],
    ),
    (
        "media.probe",
        &[KernelStepOutput {
            name: "asset",
            kind: OutputIdKind::Asset,
            pointer: "/asset",
        }],
    ),
    (
        "media.status",
        &[KernelStepOutput {
            name: "asset",
            kind: OutputIdKind::Asset,
            pointer: "/asset",
        }],
    ),
];

/// Whether `name` is an allow-listed single-RPC server-side kernel workflow step.
pub fn is_kernel_step(name: &str) -> bool {
    KERNEL_STEPS.binary_search(&name).is_ok()
}

/// The single server RPC method mapped to allow-listed kernel step `name`, if any.
pub fn kernel_step_rpc(name: &str) -> Option<&'static str> {
    KERNEL_STEP_RPCS
        .binary_search_by_key(&name, |(cmd, _)| *cmd)
        .ok()
        .map(|i| KERNEL_STEP_RPCS[i].1)
}

/// The RPC arguments a workflow must state for kernel step `name` (empty when none).
pub fn kernel_step_required_args(name: &str) -> &'static [&'static str] {
    KERNEL_STEP_REQUIRED_ARGS
        .binary_search_by_key(&name, |(cmd, _)| *cmd)
        .map_or(&[], |i| KERNEL_STEP_REQUIRED_ARGS[i].1)
}

/// Whether `arg` is one the run supplies to every kernel step ([`RESERVED_STEP_ARGS`]).
pub fn is_reserved_step_arg(arg: &str) -> bool {
    RESERVED_STEP_ARGS.contains(&arg)
}

/// Whether `name` is a kernel file-command entry point (excluded from workflow steps).
pub fn is_kernel_file_command(name: &str) -> bool {
    matches!(name, "plugin.file" | "plugin.files")
}

/// Declared typed-id outputs of kernel step `name` (empty when the step exposes no ids).
pub fn kernel_step_outputs(name: &str) -> &'static [KernelStepOutput] {
    KERNEL_STEP_OUTPUTS
        .iter()
        .find(|(cmd, _)| *cmd == name)
        .map_or(&[], |(_, outs)| *outs)
}

/// Whether `s` is a valid command/workflow output name: `[a-z][a-zA-Z0-9_-]{0,63}`.
pub fn is_output_name(s: &str) -> bool {
    let b = s.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|&c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

/// Whether `p` is a valid RFC 6901 JSON pointer into `data`: `""` (the root document, e.g. a
/// command whose `data` is a bare id) or starting with `/` with every `~` followed by `0` or `1`.
pub fn is_json_pointer(p: &str) -> bool {
    if p.is_empty() {
        return true;
    }
    let Some(rest) = p.strip_prefix('/') else {
        return false;
    };
    let mut bytes = rest.bytes();
    while let Some(b) = bytes.next() {
        if b == b'~' && !matches!(bytes.next(), Some(b'0' | b'1')) {
            return false;
        }
    }
    true
}
