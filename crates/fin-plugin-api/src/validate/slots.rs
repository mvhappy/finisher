//! Slots (fc §3.7; plan 8H Task 11): names, uniqueness, byte caps and value schemas.
//!
//! Checked whenever a manifest lists `slots`, consumable or not, so a package is told every
//! problem at once; a host that does not consume the kind still refuses it by presence
//! (`content`). Every problem is `PLUGIN_MANIFEST_INVALID {path, reason, …}`:
//! - `slotName`: not `[a-z][A-Za-z0-9]{0,63}`; `duplicateSlot`: a name listed twice;
//! - `slotMaxBytes {max}`: `maxBytes` outside 1 to [`MAX_SLOT_BYTES`];
//! - `slotSchema {at, problem}`: the schema is outside the argument subset or over its admission
//!   budgets (`SchemaSubset::check`, as a command's arguments).

use std::collections::BTreeSet;

use super::Invalid;
use crate::manifest::ui::context::segment;
use crate::manifest::{MAX_SLOT_BYTES, Manifest};

/// `[a-z][A-Za-z0-9]{0,63}`.
fn name_ok(s: &str) -> bool {
    s.len() <= 64 && segment(s)
}

pub(super) fn check(m: &Manifest, out: &mut Vec<Invalid>) {
    let mut names = BTreeSet::new();
    for (i, s) in m.contributes.slots.iter().flatten().enumerate() {
        let base = format!("/contributes/slots/{i}");
        if !name_ok(&s.name) {
            out.push(Invalid::manifest(
                &format!("{base}/name"),
                "slotName",
                format!("{:?} is not a slot name [a-z][A-Za-z0-9]{{0,63}}", s.name),
            ));
        } else if !names.insert(s.name.as_str()) {
            out.push(Invalid::manifest(
                &format!("{base}/name"),
                "duplicateSlot",
                format!("slot {} is listed twice", s.name),
            ));
        }
        if !(1..=MAX_SLOT_BYTES).contains(&s.max_bytes) {
            out.push(
                Invalid::manifest(
                    &format!("{base}/maxBytes"),
                    "slotMaxBytes",
                    format!(
                        "slot {}: maxBytes is 1 to {MAX_SLOT_BYTES}, not {}",
                        s.name, s.max_bytes
                    ),
                )
                .with("max", MAX_SLOT_BYTES),
            );
        }
        if let Err(e) = s.schema.check() {
            out.push(
                Invalid::manifest(
                    &format!("{base}/schema"),
                    "slotSchema",
                    format!("slot {}: schema at {:?}: {}", s.name, e.at, e.message),
                )
                .with("at", e.at)
                .with("problem", e.problem),
            );
        }
    }
}
