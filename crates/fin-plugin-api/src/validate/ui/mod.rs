//! The UI contributions (first-class spec §3.13, §5; plan 8K) and the `preview` key (fc §3.14's
//! stability marks, 8K Decision 2): a manifest lists in `preview` exactly the `preview` kinds it
//! contributes. A consumed preview kind missing from it is `PLUGIN_MANIFEST_INVALID {path:
//! /preview, reason: previewUndeclared, kinds}`; a listed kind it does not contribute, or a
//! stable one, is `previewUnused {kinds}`. A contributed kind this host does not consume is
//! refused as `PLUGIN_CONTRIBUTION_UNSUPPORTED` already (`content`), so it is not asked for
//! here; listing it is not `previewUnused`. Each kind is listed once (`duplicatePreview`). Every
//! `kinds` list is in `ContributionKind::ALL`'s order, as the plan's `previewApi`.
//!
//! The surfaces typed so far (plan 8K Task 2: status items, badges, toasts, panes, inspectors and
//! rail items; Task 3: handles, tools and overlays; Task 6: editors, cards and panels) are checked
//! in `surfaces`, `tree`, `gestures`, `overlays` and `panels`, over `bindings`, wherever listed;
//! their message keys are `messages::keys`, which `validate::messages` checks against the `en`
//! catalogue. `parity` is U7's reach graph (`UI_AGENT_PARITY`) and `labels` the accessibility
//! lint (`UI_LABEL_MISSING`, read before the schema error, and the `overlayUnlabelled` warning).

mod bindings;
pub mod contrast;
mod gestures;
mod keymap_graph;
mod keys;
pub mod labels;
mod layouts;
pub(super) mod messages;
mod overlays;
mod panels;
mod parity;
mod surfaces;
mod themes;
mod tree;

use std::collections::BTreeSet;

use super::{Host, Invalid};
use crate::contribution::{ContributionKind, Stability};
use crate::manifest::{Manifest, ui};

/// Without a host ([`super::check_manifest`]): no font-family, panel-file or source check.
pub(super) fn check(m: &Manifest, host: Option<Host>, out: &mut Vec<Invalid>) {
    surfaces::check(m, out);
    themes::check(m, host, out);
    layouts::check(m, out);
    let mut seen_chords = keys::check(m, host.map(|h| h.ctx.source), out);
    gestures::check(m, &mut seen_chords, out);
    overlays::check(m, out);
    panels::check(m, host.map(|h| h.files), out);
    parity::check(m, out);
    preview(m, host, out);
}

/// The `preview` key against the preview kinds contributed (module docs).
fn preview(m: &Manifest, host: Option<Host>, out: &mut Vec<Invalid>) {
    let eaten = super::eaten(host);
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

/// The pointer of a schema error in `contributes.ui`, read from the manifest's text when the
/// strict parse failed there: an unknown surface key (serde's unknown-field error) or a member
/// set to `null` ([`ui::NULL_MEMBER`]). Any other error there keeps the manifest's pointer.
pub(super) fn schema_path(text: &str, message: &str) -> Option<String> {
    let rest = message.strip_prefix("contributes.ui:")?;
    let find: fn(&serde_json::Value) -> Option<String> =
        if rest.trim_start().starts_with("unknown field") {
            ui::unknown_key
        } else if rest.contains(ui::NULL_MEMBER) {
            ui::null_member
        } else {
            return None;
        };
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    find(v.pointer("/contributes/ui")?)
}
