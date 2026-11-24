//! The step tables (arch D39): one row per schema version for records and one for snapshots,
//! each with its class, and the floor a reader needs ([`MIN_READER_SCHEMA`]).
//!
//! **Additive or breaking.** A step `n → n + 1` is [`StepClass::Additive`] only if all of
//! these hold; otherwise it is [`StepClass::Breaking`]:
//!
//! - its record and snapshot steps are the shared [`identity`] and `n` is in
//!   [`CLIENT_TX_IDENTITY_FROM`]: every value valid at `n` is valid at `n + 1` with the same
//!   meaning (tested: `additive_rows_are_identities`);
//! - everything new is a new optional field (absent at its default), a new op, or a new member
//!   of a union or enum;
//! - a new op writes only members that are new in this step or later: an op that changes a
//!   member older readers know (as `asset.update` did at 8) makes the step breaking, since a
//!   reader that skips it would show wrong state;
//! - nothing existing changes meaning (D5).
//!
//! The last three are a review checklist: no test can see intent. A record kind is structure
//! of the log, so a step that adds one is breaking.
//!
//! The steps 1 → 2 through 7 → 8 are recorded breaking, as they shipped (each locked older
//! binaries out); 8 → 9 (an asset's `location` in place of its `path`, arch D40) is breaking
//! by the rule. 9 → 10 (a caption style's copied `safeArea` and `origin`, the same pair on
//! `style.add`, and `style.setSafeArea`, which writes only the area; arch D48, #316) is the
//! first additive step: a reader at 9 keeps reading. A writer says the floor in the data (`minSchemaVersion` on a record,
//! `minModelSchemaVersion` on a snapshot), omitted when it equals the version.

use serde_json::Value;

use super::{
    record_v1, record_v2, record_v3, record_v4, record_v5, record_v6, record_v7, record_v8,
    snapshot_v1, snapshot_v2, snapshot_v3, snapshot_v4, snapshot_v5, snapshot_v6, snapshot_v7,
    snapshot_v8,
};
use crate::error::CoreError;
#[cfg(test)]
use crate::model::SCHEMA_VERSION;

/// Whether a reader of version `n` can keep reading values written at `n + 1` (arch D39).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepClass {
    /// An older reader reads the newer values, skipping what it does not know.
    Additive,
    /// An older reader refuses the newer values (`NEWER_FORMAT`).
    Breaking,
}

/// Converts a value at schema version `from` to `from + 1`. The runner stamps the new version.
pub(crate) struct Step {
    pub(crate) from: u32,
    pub(crate) class: StepClass,
    pub(crate) run: fn(Value) -> Result<Value, CoreError>,
}

/// The class of the model step `from → from + 1`; `None` outside the tables.
pub fn step_class(from: u32) -> Option<StepClass> {
    RECORD_STEPS
        .iter()
        .find(|s| s.from == from)
        .map(|s| s.class)
}

/// The step of an additive version (module docs): the value as it is.
pub(crate) fn identity(v: Value) -> Result<Value, CoreError> {
    Ok(v)
}

const fn additive(from: u32) -> Step {
    Step {
        from,
        class: StepClass::Additive,
        run: identity,
    }
}

const fn breaking(from: u32, run: fn(Value) -> Result<Value, CoreError>) -> Step {
    Step {
        from,
        class: StepClass::Breaking,
        run,
    }
}

pub(crate) const RECORD_STEPS: &[Step] = &[
    breaking(1, record_v1::run),
    breaking(2, record_v2::run),
    breaking(3, record_v3::run),
    breaking(4, record_v4::run),
    breaking(5, record_v5::run),
    breaking(6, record_v6::run),
    breaking(7, record_v7::run),
    breaking(8, record_v8::run),
    additive(9),
];

pub(crate) const SNAPSHOT_STEPS: &[Step] = &[
    breaking(1, snapshot_v1::run),
    breaking(2, snapshot_v2::run),
    breaking(3, snapshot_v3::run),
    breaking(4, snapshot_v4::run),
    breaking(5, snapshot_v5::run),
    breaking(6, snapshot_v6::run),
    breaking(7, snapshot_v7::run),
    breaking(8, snapshot_v8::run),
    additive(9),
];

/// The schema versions `n` whose step to `n + 1` is an identity for a *client* transaction:
/// every client tx valid at `n` is valid, with the same meaning, at `n + 1` (CORE-3). 1 → 2 is
/// not (`ops::normalize` upgrades it); 2 → 3 is, for clients (a client's keyframe ops keep
/// their time form, spec §5.12), though the stored record step is not; 3 → 4 through 7 → 8 are
/// identities for records and snapshots too (the module docs of [`super`]). 8 → 9 is not: a
/// schema-8 `asset.add` no longer decodes, and the client-op step from 8
/// ([`super::client_ops`]) refuses it. 9 → 10 is (additive). A bump adds its `from` here, or leaves it out when the
/// step changes what a client tx means (then such a tx is `SCHEMA_VERSION` unless a client-op
/// step reads it, as is any version above the current one).
pub(crate) const CLIENT_TX_IDENTITY_FROM: &[u32] = &[2, 3, 4, 5, 6, 7, 9];

/// The oldest model schema that reads every value this code writes: one above the last
/// breaking step (1 when there is none). A writer stamps it as the floor beside the version.
pub const MIN_READER_SCHEMA: u32 = min_reader(RECORD_STEPS);

const fn min_reader(steps: &[Step]) -> u32 {
    let mut floor = 1;
    let mut i = 0;
    while i < steps.len() {
        if matches!(steps[i].class, StepClass::Breaking) && steps[i].from + 1 > floor {
            floor = steps[i].from + 1;
        }
        i += 1;
    }
    floor
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both tables hold one row per version from 1 up to `SCHEMA_VERSION - 1`, with no gap.
    #[test]
    fn tables_cover_every_version() {
        for steps in [RECORD_STEPS, SNAPSHOT_STEPS] {
            let froms: Vec<u32> = steps.iter().map(|s| s.from).collect();
            assert_eq!(froms, (1..SCHEMA_VERSION).collect::<Vec<_>>());
        }
    }

    /// The record and snapshot rows of one version are one step: they carry the same class.
    #[test]
    fn record_and_snapshot_rows_agree_on_class() {
        for (r, s) in RECORD_STEPS.iter().zip(SNAPSHOT_STEPS) {
            assert_eq!((r.from, r.class), (s.from, s.class), "step from {}", r.from);
        }
    }

    /// An additive step is an identity for records, snapshots and client txs (module docs,
    /// the first bullet of the rule).
    #[test]
    fn additive_rows_are_identities() {
        for s in RECORD_STEPS.iter().chain(SNAPSHOT_STEPS) {
            if s.class == StepClass::Additive {
                assert!(
                    std::ptr::fn_addr_eq(s.run, identity as fn(Value) -> _),
                    "additive step from {} runs the shared identity",
                    s.from
                );
                assert!(
                    CLIENT_TX_IDENTITY_FROM.contains(&s.from),
                    "additive step from {} is a client-tx identity",
                    s.from
                );
            }
        }
    }

    /// 1 → 2 through 7 → 8 shipped breaking, and 8 → 9 is breaking too, so a reader needs
    /// schema 9; 9 → 10 is additive and keeps that floor.
    #[test]
    fn min_reader_schema_is_one_above_the_last_breaking_step() {
        assert!(
            RECORD_STEPS
                .iter()
                .all(|s| (s.class == StepClass::Breaking) == (s.from < 9))
        );
        assert_eq!(MIN_READER_SCHEMA, 9);
        assert_eq!(min_reader(&[]), 1);
        let synthetic = [
            Step {
                from: 1,
                class: StepClass::Breaking,
                run: identity,
            },
            Step {
                from: 2,
                class: StepClass::Additive,
                run: identity,
            },
        ];
        assert_eq!(min_reader(&synthetic), 2);
    }
}
