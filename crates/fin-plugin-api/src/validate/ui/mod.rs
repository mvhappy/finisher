//! The UI contributions (first-class spec §3.13, §5; plan 8K) and the `preview` key (fc §3.14's
//! stability marks, 8K Decision 2): a manifest lists in `preview` exactly the `preview` kinds it
//! contributes. A consumed preview kind missing from it is `PLUGIN_MANIFEST_INVALID {path:
//! /preview, reason: previewUndeclared, kinds}`; a listed kind it does not contribute, or a
//! stable one, is `previewUnused {kinds}`. A contributed kind this host does not consume is
//! refused as `PLUGIN_CONTRIBUTION_UNSUPPORTED` already (`content`), so it is not asked for
//! here; listing it is not `previewUnused`. Each kind is listed once (`duplicatePreview`).

use std::collections::BTreeSet;

use super::{Invalid, ValidateCtx};
use crate::contribution::{ContributionKind, Stability, consumable};
use crate::manifest::Manifest;

pub(super) fn check(m: &Manifest, ctx: &ValidateCtx, out: &mut Vec<Invalid>) {
    let eaten = consumable(&ctx.features);
    let contributed: BTreeSet<ContributionKind> = m
        .contributes
        .kinds()
        .into_iter()
        .filter(|k| k.stability() == Stability::Preview)
        .collect();
    let listed = m.preview.as_deref().unwrap_or_default();
    let mut seen = BTreeSet::new();
    for (i, k) in listed.iter().enumerate() {
        if !seen.insert(*k) {
            out.push(
                Invalid::manifest(
                    &format!("/preview/{i}"),
                    "duplicatePreview",
                    format!("{} is listed twice in preview", k.key()),
                )
                .with("kinds", vec![k.key()]),
            );
        }
    }
    let undeclared: Vec<&str> = contributed
        .iter()
        .filter(|k| eaten.contains(k) && !seen.contains(*k))
        .map(|k| k.key())
        .collect();
    if !undeclared.is_empty() {
        out.push(
            Invalid::manifest(
                "/preview",
                "previewUndeclared",
                format!(
                    "the manifest contributes the preview kinds {}, which the host may change \
                     in a minor; list them in preview",
                    undeclared.join(", ")
                ),
            )
            .with("kinds", undeclared),
        );
    }
    let unused: Vec<&str> = seen
        .iter()
        .filter(|k| !contributed.contains(*k))
        .map(|k| k.key())
        .collect();
    if !unused.is_empty() {
        out.push(
            Invalid::manifest(
                "/preview",
                "previewUnused",
                format!(
                    "preview lists {}, which the manifest does not contribute as a preview kind",
                    unused.join(", ")
                ),
            )
            .with("kinds", unused),
        );
    }
}

/// The pointer of a schema error in `contributes.ui` (an unknown surface key), read from the
/// manifest's text when the strict parse failed there (its `message` names `contributes.ui`).
pub(super) fn schema_path(text: &str, message: &str) -> Option<String> {
    if !message.starts_with("contributes.ui:") {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    crate::manifest::ui::unknown_key(v.pointer("/contributes/ui")?)
}
