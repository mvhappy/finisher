//! Closed kernel workflow step table and typed-id output table (fc §3.9; plan 8L Task 12,
//! Decision 10).
//!
//! Only server-side rows of `packages/contracts/registry.json` (mirrored into [`steps_gen`] by
//! `scripts/registries/workflow-steps.mjs`) may be invoked as kernel workflow steps: client-side
//! `fin` commands with path arguments, client-only commands with no server RPC, dynamic rows,
//! and file commands (`plugin.file`, `plugin.files`) are excluded.
//!
//! Every output a kernel step exposes to later steps is a typed id (`branch | item | asset |
//! job`) from [`KERNEL_STEP_OUTPUTS`]; `scripts/registries/workflow-steps.mjs` and
//! `tests/workflow_steps.rs` verify that every entry here is a server-side registry row.

#[path = "steps_gen.rs"]
mod steps_gen;

use super::OutputIdKind;

pub use steps_gen::SERVER_REGISTRY_COMMANDS;

/// Closed table of kernel commands that expose typed-id outputs to later workflow steps.
/// Every command name here MUST be a server-side row in `packages/contracts/registry.json`
/// (`scripts/registries/workflow-steps.mjs` checks this in `pnpm regen` and `pnpm gates`).
pub const KERNEL_STEP_OUTPUTS: &[(&str, &[(&str, OutputIdKind)])] = &[
    ("branch.new", &[("branch", OutputIdKind::Branch)]),
    ("try", &[("branch", OutputIdKind::Branch)]),
    ("status", &[("branch", OutputIdKind::Branch)]),
    ("agent.spawn", &[("branch", OutputIdKind::Branch)]),
    ("clip.insert", &[("item", OutputIdKind::Item)]),
    ("image.insert", &[("item", OutputIdKind::Item)]),
    ("graphic.insert", &[("item", OutputIdKind::Item)]),
    ("item.insert", &[("item", OutputIdKind::Item)]),
    ("item.split", &[("item", OutputIdKind::Item)]),
    ("caption.split", &[("item", OutputIdKind::Item)]),
    ("caption.merge", &[("item", OutputIdKind::Item)]),
    (
        "asset.hash",
        &[("asset", OutputIdKind::Asset), ("job", OutputIdKind::Job)],
    ),
    ("asset.relink", &[("asset", OutputIdKind::Asset)]),
    ("media.probe", &[("asset", OutputIdKind::Asset)]),
    ("media.status", &[("asset", OutputIdKind::Asset)]),
    (
        "analysis.run",
        &[("job", OutputIdKind::Job), ("asset", OutputIdKind::Asset)],
    ),
    (
        "media.proxy",
        &[("job", OutputIdKind::Job), ("asset", OutputIdKind::Asset)],
    ),
    (
        "media.thumbs",
        &[("job", OutputIdKind::Job), ("asset", OutputIdKind::Asset)],
    ),
    (
        "media.pcm",
        &[("job", OutputIdKind::Job), ("asset", OutputIdKind::Asset)],
    ),
    (
        "media.wave",
        &[("job", OutputIdKind::Job), ("asset", OutputIdKind::Asset)],
    ),
    ("library.scan", &[("job", OutputIdKind::Job)]),
    ("job.show", &[("job", OutputIdKind::Job)]),
    ("job.cancel", &[("job", OutputIdKind::Job)]),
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
pub fn kernel_step_outputs(name: &str) -> &'static [(&'static str, OutputIdKind)] {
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

/// Whether `p` is a non-empty RFC 6901 JSON pointer pointing to a field in `data` (starts with
/// `/`, every `~` followed by `0` or `1`).
pub fn is_json_pointer(p: &str) -> bool {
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
