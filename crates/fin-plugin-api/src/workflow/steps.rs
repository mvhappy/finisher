//! Closed kernel workflow step table and typed-id output table (fc §3.9; plan 8L Task 12,
//! Decision 10).
//!
//! **Criterion (server-only kernel steps):** a row of `packages/contracts/registry.json` is
//! eligible as a kernel workflow step iff its work happens entirely on the server via an RPC
//! with no client-local effect:
//! - not a dynamic pattern (`dynamic: true`),
//! - has at least one server RPC (`rpcs` non-empty),
//! - takes no client-side path argument (`argKinds` contains no `"path"`),
//! - is not a file command (`plugin.file.*`),
//! - is not a client-side transaction builder (`composable: true` or solely `tx.commit`, such
//!   as `clip.insert`, `item.split`, `batch`),
//! - has no client-local config, composite view, interactive prompt, or multi-RPC orchestration
//!   ([`CLIENT_LOCAL_COMMANDS`]).
//!
//! Every output a kernel step exposes to later steps is a typed id (`branch | item | asset |
//! job`) with the RFC 6901 JSON pointer into that command's server RPC result schema
//! ([`KERNEL_STEP_OUTPUTS`]); both `scripts/registries/workflow-steps.mjs` and
//! `tests/workflow_steps.rs` enforce both criteria (server-only work, and every output pointer
//! resolves to a string/nullable-string field in the RPC's actual result schema).

#[path = "steps_gen.rs"]
mod steps_gen;

use super::OutputIdKind;

pub use steps_gen::SERVER_REGISTRY_COMMANDS;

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

/// Registry commands that carry server RPCs in `packages/contracts/registry.json` yet perform
/// client-local work in `fin` and are therefore excluded from kernel workflow steps:
/// - `asset.refresh`: two-phase interactive terminal confirmation (`commands/asset_refresh.rs`)
/// - `context`: merges client-local `fin-config.json` tries and default branch (`commands/context.rs`)
/// - `plugin.install`: client-orchestrated multi-RPC `plugin.plan` + `plugin.install` (`commands/plugin.rs`)
/// - `status`: client-local composite view over `fin-config.json`, snapshot, and multiple RPCs (`commands/view.rs`; server RPC row is `project.status`)
/// - `try`, `try.drop`, `try.keep`: read/write client-local branch config in `fin-config.json` (`commands/try_cmd.rs`)
pub const CLIENT_LOCAL_COMMANDS: &[&str] = &[
    "asset.refresh",
    "context",
    "plugin.install",
    "status",
    "try",
    "try.drop",
    "try.keep",
];

/// Closed table of server-side kernel commands that expose typed-id outputs to later workflow
/// steps. Every command MUST be in [`SERVER_REGISTRY_COMMANDS`] and every `pointer` MUST resolve
/// to a string/nullable-string field in every server RPC result schema of that command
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
        "agent.spawn",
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
        "analysis.run",
        &[KernelStepOutput {
            name: "job",
            kind: OutputIdKind::Job,
            pointer: "/job",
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
        "asset.reprobe",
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
        "library.scan",
        &[KernelStepOutput {
            name: "job",
            kind: OutputIdKind::Job,
            pointer: "/job",
        }],
    ),
    (
        "listen",
        &[KernelStepOutput {
            name: "job",
            kind: OutputIdKind::Job,
            pointer: "/job",
        }],
    ),
    (
        "media.pcm",
        &[
            KernelStepOutput {
                name: "job",
                kind: OutputIdKind::Job,
                pointer: "/job",
            },
            KernelStepOutput {
                name: "asset",
                kind: OutputIdKind::Asset,
                pointer: "/asset",
            },
        ],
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
        "media.proxy",
        &[
            KernelStepOutput {
                name: "job",
                kind: OutputIdKind::Job,
                pointer: "/job",
            },
            KernelStepOutput {
                name: "asset",
                kind: OutputIdKind::Asset,
                pointer: "/asset",
            },
        ],
    ),
    (
        "media.status",
        &[KernelStepOutput {
            name: "asset",
            kind: OutputIdKind::Asset,
            pointer: "/asset",
        }],
    ),
    (
        "media.thumbs",
        &[
            KernelStepOutput {
                name: "job",
                kind: OutputIdKind::Job,
                pointer: "/job",
            },
            KernelStepOutput {
                name: "asset",
                kind: OutputIdKind::Asset,
                pointer: "/asset",
            },
        ],
    ),
    (
        "media.wave",
        &[
            KernelStepOutput {
                name: "job",
                kind: OutputIdKind::Job,
                pointer: "/job",
            },
            KernelStepOutput {
                name: "asset",
                kind: OutputIdKind::Asset,
                pointer: "/asset",
            },
        ],
    ),
];

/// Whether `name` is a server-side kernel command allowed as a workflow step.
pub fn is_kernel_step(name: &str) -> bool {
    SERVER_REGISTRY_COMMANDS.binary_search(&name).is_ok()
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
