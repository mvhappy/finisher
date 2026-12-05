//! Closed kernel workflow step allow-list, argument sets and typed-id output table (fc §3.9;
//! plan 8L Task 12, Decision 10).
//!
//! **Invariant:** a kernel step runs in the daemon as exactly one call of the registry row's
//! single server RPC, whose payload is the step's own `args` plus what the run itself supplies
//! ([`RESERVED_STEP_ARGS`]). Nothing the `fin` CLI does client-side can be relied on: no local
//! config (`fin-config.json`), no default it fills in, no call before or after the RPC
//! (`branch.list` resolving a default branch, `tx.get` replaying an idempotency key, polling),
//! no stdin, file or `@file` argument, no client-side verdict on the answer. A step's payload
//! carries only fields its command's CLI can send, in the combinations it sends them; their
//! values are judged by the RPC's own payload schema, and the server names and rules the step
//! from that payload as it does any caller's.
//!
//! **Criterion (explicit allow-list):** a `fin` registry command is a kernel workflow step iff
//! its implementation under `crates/fin/src/commands/` sends exactly that one RPC and judges the
//! answer no further than the RPC does. A command whose client-side default depends on its other
//! arguments, or that turns a success answer into a failure, is not a step.
//!
//! **Arguments (closed per step):** [`KERNEL_STEP_ARGS`] lists, for every step, the payload
//! fields its CLI can send, as the combinations it sends them in ([`StepArgs`]): a field every
//! invocation sends is required, so one the CLI fills in (the branch it defaults from the
//! session, `fin-config.json` or `main`; a wait budget; an operation-selecting constant) is
//! stated; one it sends only with others comes with them. Any other field or combination is
//! refused (`unknownStepArg`, `stepArgCombination`; `reservedStepArg` for what the run
//! supplies). Where several commands share an RPC, a step admits no field that identifies
//! another of them (`branch.rename` cannot archive), and `asset.hash` cannot wait on the
//! server's default budget. The check is of fields, not values: a field's value is the RPC's
//! schema's to judge, not what the CLI's flags can build (a step may state a `timeoutMs` or a
//! range bound no flag produces).
//!
//! **Errors:** `fin` retries an `ENGINE_BUSY` answer with the identical request
//! (`crates/fin/src/busy_retry.rs`), and re-sends a history write whose answer was lost once
//! with the same `txId`; that is transport, not the step's meaning. The workflow runner (plan 8L
//! Task 13) surfaces `ENGINE_BUSY` as the step's error or retries the identical RPC; it never
//! changes the payload.
//!
//! Every entry has been audited against `crates/fin/src/commands/`, and
//! `crates/fin/tests/workflow_step_rpcs.rs` runs each step's CLI, once per argument form and
//! with its optional fields, against a recording fake server answering as the contract does,
//! with a `fin-config.json` default branch present: it must exit 0 and send nothing but the
//! project binding (`project.open`, only where the RPC takes the run's project) and that one
//! RPC, whose payload is exactly the step's arguments plus [`StepArgs::run`]. Every output a kernel step
//! exposes to later steps is a typed id (`branch | item | asset | job`) with the RFC 6901 JSON
//! pointer into that command's server RPC result schema ([`KERNEL_STEP_OUTPUTS`]).
//! `scripts/registries/workflow-steps.mjs` and `tests/workflow_steps.rs` verify that every
//! allow-listed command exists in `packages/contracts/registry.json`, is server-side with a
//! single non-`tx.commit` RPC, has no path arguments and is not a file command, and that every
//! output pointer is required and a string (or nullable string) in every variant of that RPC's
//! result schema; the script also checks every admitted argument against the RPC's payload
//! schema.

#[path = "step_args.rs"]
mod step_args;
#[path = "steps_gen.rs"]
mod steps_gen;

use super::OutputIdKind;

pub use step_args::KERNEL_STEP_ARGS;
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
/// (fc §3.9, plan 8L Decision 10). Sorted for binary search; each entry names its
/// `crates/fin/src/commands/` implementation and its single RPC (its arguments:
/// [`KERNEL_STEP_ARGS`]).
pub const KERNEL_STEPS: &[&str] = &[
    // `commands/agent.rs`: `agent.session.interrupt`.
    "agent.interrupt",
    // `commands/agent.rs`: `agent.session.list`.
    "agent.ls",
    // `commands/agent.rs`: `agent.session.resume`.
    "agent.resume",
    // `commands/agent.rs`: `agent.session.rollback`.
    "agent.rollback",
    // `commands/agent.rs`: `agent.session.steer`.
    "agent.send",
    // `commands/agent.rs`: `agent.session.end`.
    "agent.stop",
    // `commands/agent.rs`: `agent.session.wait`.
    "agent.wait",
    // `commands/analysis.rs`: `analysis.marks`.
    "analysis.marks",
    // `commands/approval.rs`: `agent.approval.list`.
    "approval.ls",
    // `commands/approval.rs`: `agent.approval.wait`.
    "approval.wait",
    // `commands/asset.rs`: `asset.hash`.
    "asset.hash",
    // `commands/asset.rs`: `asset.relink`.
    "asset.relink",
    // `commands/branch.rs`: `branch.set`.
    "branch.archive",
    // `commands/branch.rs`: `branch.list`.
    "branch.ls",
    // `commands/branch.rs`: `branch.create`.
    "branch.new",
    // `commands/branch.rs`: `branch.set`.
    "branch.rename",
    // `commands/cache.rs`: `media.cache.gc`.
    "cache.gc",
    // `commands/cache.rs`: `media.cache.status`.
    "cache.status",
    // `commands/history.rs`: `history.checkpoint`.
    "checkpoint",
    // `commands/history.rs`: `history.cherryPick`.
    "cherry-pick",
    // `commands/diagnostics.rs`: `diagnostics.consent`.
    "diagnostics.consent",
    // `commands/diagnostics.rs`: `diagnostics.project`.
    "diagnostics.project",
    // `commands/diagnostics.rs`: `diagnostics.purge`.
    "diagnostics.purge",
    // `commands/drop.rs`: `history.drop`.
    "drop",
    // `commands/fonts.rs`: `fonts.status`.
    "fonts.status",
    // `commands/guide.rs`: `agent.guide`.
    "guide",
    // `commands/job.rs`: `jobs.cancel`.
    "job.cancel",
    // `commands/job.rs`: `jobs.list`.
    "job.ls",
    // `commands/job.rs`: `jobs.pause`.
    "job.pause",
    // `commands/job.rs`: `jobs.resume`.
    "job.resume",
    // `commands/job.rs`: `jobs.get`.
    "job.show",
    // `commands/library.rs`: `library.list`.
    "library.ls",
    // `commands/search.rs`: `library.search`.
    "library.search",
    // `commands/library.rs`: `library.status`.
    "library.status",
    // `commands/media_caps.rs`: `media.capabilities`.
    "media.caps",
    // `commands/media_probe.rs`: `media.probeDeep`.
    "media.probe",
    // `commands/media_proxy.rs`: `media.proxy.status`.
    "media.status",
    // `commands/history.rs`: `history.merge`.
    "merge",
    // `commands/models.rs`: `models.fetch`.
    "models.fetch",
    // `commands/models.rs`: `models.list`.
    "models.ls",
    // `commands/plugin.rs`: `plugin.agents.set`.
    "plugin.agents",
    // `commands/plugin.rs`: `plugin.disable`.
    "plugin.disable",
    // `commands/plugin.rs`: `plugin.enable`.
    "plugin.enable",
    // `commands/plugin.rs`: `plugin.info`.
    "plugin.info",
    // `commands/plugin.rs`: `plugin.list`.
    "plugin.ls",
    // `commands/plugin.rs`: `plugin.remove`.
    "plugin.rm",
    // `commands/plugin.rs`: `plugin.search`.
    "plugin.search",
    // `commands/plugin.rs`: `plugin.suggest`.
    "plugin.suggest",
    // `commands/project.rs`: `project.compact`.
    "project.compact",
    // `commands/project.rs`: `project.list`.
    "project.list",
    // `commands/project.rs`: `project.status`.
    "project.status",
    // `commands/history.rs`: `history.redo`.
    "redo",
    // `commands/plugin.rs`: `registry.forget`.
    "registry.forget",
    // `commands/plugin.rs`: `registry.list`.
    "registry.ls",
    // `commands/plugin.rs`: `registry.refresh`.
    "registry.refresh",
    // `commands/plugin.rs`: `registry.remove`.
    "registry.rm",
    // `commands/plugin.rs`: `registry.status`.
    "registry.status",
    // `commands/history.rs`: `history.revert`.
    "revert",
    // `commands/review.rs`: `review.close`.
    "review.close",
    // `commands/review.rs`: `review.comment`.
    "review.comment",
    // `commands/review.rs`: `review.list`.
    "review.ls",
    // `commands/review.rs`: `review.refresh`.
    "review.refresh",
    // `commands/review.rs`: `review.request`.
    "review.request",
    // `commands/review.rs`: `review.get`.
    "review.show",
    // `commands/search.rs`: `library.search`.
    "search",
    // `commands/history.rs`: `history.undo`.
    "undo",
    // `commands/workspace.rs`: `workspace.list`.
    "workspace.ls",
];

/// Payload fields the run supplies and a workflow never states: the run's project, its own
/// record ids and author, its argument hash and its dry run (each step's [`StepArgs::run`] says
/// which of them its RPC takes). No step admits one but `review.comment`'s `txId`, which names
/// an existing transaction to comment on, not the run's own; a stated one is `reservedStepArg`. In particular there is no
/// `idemKey`, so no step replays a key with a `tx.get` before its RPC as `fin --idem-key` does.
pub const RESERVED_STEP_ARGS: &[&str] = &[
    "argsHash",
    "author",
    "dryRun",
    "idemKey",
    "projectId",
    "txId",
];

/// The closed argument set of one kernel step ([`KERNEL_STEP_ARGS`]): the payload fields its
/// `fin` command can send, as the combinations it sends them in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepArgs {
    /// The field sets some invocation sends (each sorted), `optional` aside: the stated fields
    /// less `optional` must equal one of them. A field in every form is required; a field in
    /// some forms comes only with the rest of one (`asset.hash`'s `wait` with `timeoutMs`), and
    /// two forms can exclude each other (`job.pause`'s `job` or `all`).
    pub forms: &'static [&'static [&'static str]],
    /// Fields any invocation may add, alone or together.
    pub optional: &'static [&'static str],
    /// Fields the run supplies to this RPC and a workflow never states: `projectId` from the
    /// run's project binding; for a history write also its own `txId`, `author`, `argsHash`
    /// and, in a dry run only, `dryRun`.
    pub run: &'static [&'static str],
}

/// What is wrong with the fields a workflow states for a kernel step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepArgProblem {
    /// A field the run supplies (`reservedStepArg`).
    Reserved(String),
    /// A field the step's `fin` command never sends (`unknownStepArg`).
    Unknown(String),
    /// A field the stated ones need, from the smallest form that holds them (`missingStepArg`).
    Missing(&'static str),
    /// Fields no invocation sends together (`stepArgCombination`).
    Combination,
}

/// The problems with stating `stated` for kernel step `name` (none for a step that is not one).
pub fn kernel_step_arg_problems<'a>(
    name: &str,
    stated: impl IntoIterator<Item = &'a str>,
) -> Vec<StepArgProblem> {
    let Some(set) = KERNEL_STEP_ARGS
        .binary_search_by_key(&name, |(cmd, _)| *cmd)
        .ok()
        .map(|i| KERNEL_STEP_ARGS[i].1)
    else {
        return Vec::new();
    };
    let in_forms = |f: &str| set.forms.iter().any(|form| form.contains(&f));
    let mut out = Vec::new();
    let mut core: Vec<&str> = Vec::new();
    for f in stated {
        if in_forms(f) {
            core.push(f);
        } else if !set.optional.contains(&f) {
            out.push(if is_reserved_step_arg(f) {
                StepArgProblem::Reserved(f.to_string())
            } else {
                StepArgProblem::Unknown(f.to_string())
            });
        }
    }
    let holds = |form: &[&str]| core.iter().all(|f| form.contains(f));
    if set
        .forms
        .iter()
        .any(|form| form.len() == core.len() && holds(form))
    {
        return out;
    }
    match set
        .forms
        .iter()
        .filter(|form| holds(form))
        .min_by_key(|form| form.len())
    {
        Some(form) => out.extend(
            form.iter()
                .copied()
                .filter(|f| !core.contains(f))
                .map(StepArgProblem::Missing),
        ),
        None => out.push(StepArgProblem::Combination),
    }
    out
}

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

/// The closed argument set of kernel step `name`, if it is one.
pub fn kernel_step_args(name: &str) -> Option<&'static StepArgs> {
    KERNEL_STEP_ARGS
        .binary_search_by_key(&name, |(cmd, _)| *cmd)
        .ok()
        .map(|i| &KERNEL_STEP_ARGS[i].1)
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
