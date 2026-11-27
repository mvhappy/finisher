//! The walk's skips (spec §2.7): a layer's own, a drawn layer's parts, and how a layer's
//! skips settle once its draw outcome is known.

use fin_core::eval::Layer;
use serde_json::{Value, json};

use super::State;
use crate::output::Skipped;
use crate::placement::never_placed;
use crate::stages::{ChainIssue, Part};

pub(super) fn skipped(l: &Layer, code: &str, details: Value) -> Skipped {
    Skipped {
        item: l.item.clone(),
        kind: l.kind,
        code: code.to_string(),
        details,
        drawn: false,
    }
}

/// The skip of a part of a drawn layer its chain left out, `drawn: true` (the layer is in the
/// frame, without the part): `notYet` as 6A reported it (`{reason: notYet}` and the effect's
/// id and kind, or the mask's matte), any other issue with its own details and the part named.
pub(super) fn part_skipped(l: &Layer, c: ChainIssue) -> Skipped {
    // A mask list entry's issue keeps its details (a track matte's names its source).
    let not_yet = c.issue.code == "LAYER_UNAVAILABLE"
        && c.issue.details["reason"] == "notYet"
        && !matches!(c.part, Part::MaskEntry { .. });
    let mut details = if not_yet {
        json!({ "reason": "notYet" })
    } else {
        c.issue.details
    };
    if !details.is_object() {
        details = json!({ "value": details });
    }
    match c.part {
        Part::Effect { id, kind } => {
            details["effect"] = json!(id);
            details["effectKind"] = json!(kind);
        }
        Part::Mask { matte } => details["mask"] = json!(matte),
        Part::MaskEntry { id, kind } => {
            details["mask"] = json!(id);
            if let Some(k) = kind {
                details["maskKind"] = json!(k);
            }
        }
        Part::MaskList => {}
    }
    Skipped {
        drawn: true,
        ..skipped(l, &c.issue.code, details)
    }
}

/// Settles layer `l`'s skips (those from index `before` on; a group's children's are left as
/// they are) once its draw outcome is known: `shown` when its step draws it. A layer not
/// drawn for its own reason keeps exactly one skip, that reason (the first; its parts are
/// dropped). A side of a transition of a kind this build does not draw (arch D47, #314: a
/// pack's, until 8H) gets `LAYER_UNAVAILABLE {reason: notYet, transition, transitionKind}`,
/// `drawn` when the side shows (the cut at the midpoint, [`crate::transition`]); a side that
/// does not show reports no part of itself. A layer that lands nowhere has no skip.
pub(super) fn settle(l: &Layer, (shown, before): (bool, usize), st: &mut State<'_>) {
    let tail: Vec<Skipped> = st.skips.drain(before..).collect();
    let failed = tail.iter().any(|s| s.item == l.item && !s.drawn);
    let pack = l
        .transition
        .as_ref()
        .filter(|t| t.kind.builtin().is_none() && !never_placed(l));
    let parts = !failed && (shown || pack.is_none());
    let mut whole = false;
    for s in tail {
        let keep = s.item != l.item || if s.drawn { parts } else { !whole };
        whole |= s.item == l.item && !s.drawn;
        if keep {
            st.skips.push(s);
        }
    }
    let Some(t) = pack.filter(|_| !failed) else {
        return;
    };
    let details = json!({ "reason": "notYet", "transition": t.id, "transitionKind": t.kind });
    st.skips.push(Skipped {
        drawn: shown,
        ..skipped(l, "LAYER_UNAVAILABLE", details)
    });
}
