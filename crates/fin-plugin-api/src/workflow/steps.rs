//! Closed kernel workflow step allow-list and typed-id output table (fc §3.9; plan 8L Task 12,
//! Decision 10).
//!
//! **Criterion (explicit allow-list):** a `fin` registry command is a kernel workflow step iff
//! its implementation under `crates/fin/src/commands/` is exactly one call of the registry row's
//! single server RPC with its arguments passed through — no follow-up RPC, no client-side
//! pagination/streaming/polling, no client file read or write, no `@file` or path argument, and
//! no local config (`fin-config.json`).
//!
//! Every entry in [`KERNEL_STEPS`] has been audited against `crates/fin/src/commands/`. Every
//! output a kernel step exposes to later steps is a typed id (`branch | item | asset | job`) with
//! the RFC 6901 JSON pointer into that command's server RPC result schema
//! ([`KERNEL_STEP_OUTPUTS`]). Both `scripts/registries/workflow-steps.mjs` and
//! `tests/workflow_steps.rs` verify that every allow-listed command exists in
//! `packages/contracts/registry.json`, is server-side with a single non-`tx.commit` RPC, has no
//! path arguments, is not a file command, and that every output pointer resolves to a string (or
//! nullable string) in every variant of that RPC's result schema.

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
    // `commands/agent.rs`: single `agent.session.wait` RPC with `ids`, `timeoutMs`, and `any`.
    "agent.wait",
    // `commands/analysis.rs`: single `analysis.get` RPC returning one artifact page.
    "analysis.get",
    // `commands/analysis.rs`: single `analysis.marks` RPC for marks in a time window.
    "analysis.marks",
    // `commands/analysis.rs`: single `analysis.status` RPC for branch or cache totals.
    "analysis.status",
    // `commands/approval.rs`: single `agent.approval.list` RPC with status/session filters.
    "approval.ls",
    // `commands/approval.rs`: single `agent.approval.wait` RPC with `id` and `timeoutMs`.
    "approval.wait",
    // `commands/asset.rs`: single `asset.hash` RPC (both default and `--wait` send one call).
    "asset.hash",
    // `commands/asset.rs`: single `asset.relink` RPC with `branch` and `asset`.
    "asset.relink",
    // `commands/branch.rs`: single `branch.set` RPC archiving or restoring a branch.
    "branch.archive",
    // `commands/branch.rs`: single `branch.list` RPC listing project branches.
    "branch.ls",
    // `commands/branch.rs`: single `branch.create` RPC creating a branch from a source point.
    "branch.new",
    // `commands/branch.rs`: single `branch.set` RPC renaming a branch.
    "branch.rename",
    // `commands/context.rs`: single `agent.context` RPC (`{only: "budget"}`), no local config.
    "budget",
    // `commands/cache.rs`: single `media.cache.gc` RPC with optional `toGiB`.
    "cache.gc",
    // `commands/cache.rs`: single `media.cache.status` RPC returning cache totals.
    "cache.status",
    // `commands/history.rs`: single `history.checkpoint` RPC naming the current head.
    "checkpoint",
    // `commands/history.rs`: single `history.cherryPick` RPC copying one origin record.
    "cherry-pick",
    // `commands/diagnostics.rs`: single `diagnostics.consent` RPC updating consent switch.
    "diagnostics.consent",
    // `commands/diagnostics.rs`: single `diagnostics.project` RPC setting project collection.
    "diagnostics.project",
    // `commands/diagnostics.rs`: single `diagnostics.purge` RPC deleting matching entries.
    "diagnostics.purge",
    // `commands/diagnostics.rs`: single `diagnostics.status` RPC reporting journal status.
    "diagnostics.show",
    // `commands/drop.rs`: single `history.drop` RPC marking dropped or undropped origin txIds.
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
    // `commands/media_probe.rs`: single `media.probeDeep` RPC decoding an asset's first frame.
    "media.probe",
    // `commands/media_proxy.rs`: single `media.proxy.status` RPC returning proxy tier states.
    "media.status",
    // `commands/history.rs`: single `history.merge` RPC merging records between branches.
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
    // `commands/project.rs`: single `project.verify` RPC verifying project storage integrity.
    "project.verify",
    // `commands/history.rs`: single `history.redo` RPC redoing the author's last undo.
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
    // `commands/history.rs`: single `history.revert` RPC reverting a merge by `mergeId`.
    "revert",
    // `commands/review.rs`: single `review.close` RPC closing a review item.
    "review.close",
    // `commands/review.rs`: single `review.comment` RPC posting a review comment.
    "review.comment",
    // `commands/review.rs`: single `review.list` RPC listing project review items.
    "review.ls",
    // `commands/review.rs`: single `review.refresh` RPC refreshing a review item's snapshot.
    "review.refresh",
    // `commands/review.rs`: single `review.request` RPC opening a review for a branch.
    "review.request",
    // `commands/review.rs`: single `review.get` RPC returning one review item.
    "review.show",
    // `commands/search.rs`: single `library.search` RPC returning one ranked search page.
    "search",
    // `commands/history.rs`: single `history.undo` RPC undoing the author's edits.
    "undo",
    // `commands/job.rs`: single `jobs.wait` RPC waiting on job ids up to `timeoutMs`.
    "wait",
    // `commands/workspace.rs`: single `workspace.list` RPC listing workspace files.
    "workspace.ls",
];

/// Closed table of allow-listed kernel steps that expose typed-id outputs to later workflow
/// steps. Every command MUST be in [`KERNEL_STEPS`] and every `pointer` MUST resolve to a string
/// (or nullable string) in every variant of that command's single RPC result schema
/// (`scripts/registries/workflow-steps.mjs` and `tests/workflow_steps.rs` enforce both).
pub const KERNEL_STEP_OUTPUTS: &[(&str, &[KernelStepOutput])] = &[
    (
        "agent.interrupt",
        &[KernelStepOutput {
            name: "branch",
            kind: OutputIdKind::Branch,
            pointer: "/sessionInfo/rootBranch",
        }],
    ),
    (
        "agent.resume",
        &[KernelStepOutput {
            name: "branch",
            kind: OutputIdKind::Branch,
            pointer: "/sessionInfo/rootBranch",
        }],
    ),
    (
        "agent.rollback",
        &[KernelStepOutput {
            name: "branch",
            kind: OutputIdKind::Branch,
            pointer: "/sessionInfo/rootBranch",
        }],
    ),
    (
        "agent.stop",
        &[KernelStepOutput {
            name: "branch",
            kind: OutputIdKind::Branch,
            pointer: "/sessionInfo/rootBranch",
        }],
    ),
    (
        "asset.hash",
        &[
            KernelStepOutput {
                name: "asset",
                kind: OutputIdKind::Asset,
                pointer: "/asset",
            },
            KernelStepOutput {
                name: "job",
                kind: OutputIdKind::Job,
                pointer: "/job",
            },
        ],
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
