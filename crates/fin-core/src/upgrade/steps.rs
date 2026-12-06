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
//! first additive step: a reader at 9 keeps reading. 10 → 11 (`track.closeRange` and its
//! internal inverse `track.openRange`, #724) is breaking by the rule: the op moves, trims and
//! removes items, members a reader at 10 knows, so one that skipped it would show an unrippled
//! track; its record and snapshot steps are the shared identity. 11 → 12 (an item's mask list
//! `masks` and `mask.add|update|move|drop`, which write only the list and the `masks.*` keys;
//! arch D47, #314) is additive: a reader at 11 ignores the unknown key, and skips the ops and a
//! `param.set`/`keyframe.set` on a `masks.*` path, touching nothing it knows. 12 → 13
//! (`caption.merge` drops the source, #728, owner decision 2026-11-27) is breaking by the rule:
//! an existing op changes meaning (D5). Its record step ([`record_v12`]) writes the internal
//! `keepSource: true` on every stored merge, so a merge written at 12 or below keeps its source
//! on replay; its snapshot step is the shared identity (a merged caption's kept source is
//! state). 13 → 14 (`item.relink`, plan 6E Task 28, owner decision OD2d) is breaking by the rule:
//! the op changes the asset of an item, a member a reader at 13 knows, so one that skipped it
//! would show the old asset; its record and snapshot steps are the shared identity. 14 → 15 (the
//! project's `contentLanguage`, `project.setContentLanguage`, which writes only that member, and
//! the entity kind `project`, a new enum member by which a record's diff names the op's change;
//! sub-project 9 O19) is additive: a reader at 14 ignores the unknown key, skips the op and
//! leaves the diff entry of the kind it does not know out, keeping the rest of the diff
//! ([`super::read_diff`]: a diff is derived data, never refused), touching nothing it knows. A
//! writer says the floor in the data (`minSchemaVersion` on a record, `minModelSchemaVersion` on
//! a snapshot), omitted when it equals the version.

use serde_json::Value;

use super::{
    record_v1, record_v2, record_v3, record_v4, record_v5, record_v6, record_v7, record_v8,
    record_v12, snapshot_v1, snapshot_v2, snapshot_v3, snapshot_v4, snapshot_v5, snapshot_v6,
    snapshot_v7, snapshot_v8,
};
use crate::error::CoreError;
#[cfg(any(test, feature = "test-skew-additive", feature = "test-skew-breaking"))]
use crate::model::REAL_SCHEMA_VERSION;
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

/// The synthetic step of the test-only skew builds (#317, arch D49), from the real schema
/// ([`crate::model::REAL_SCHEMA_VERSION`]) to one past it: values at the real schema are values
/// at the synthetic one (`skewProbe` is new and optional), so both classes run the identity;
/// the additive one keeps the floor, the breaking one raises it to the synthetic schema. One
/// row of each table.
#[cfg(feature = "test-skew-additive")]
const SKEW: Step = additive(REAL_SCHEMA_VERSION);
#[cfg(feature = "test-skew-breaking")]
const SKEW: Step = breaking(REAL_SCHEMA_VERSION, identity);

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
    breaking(10, identity),
    additive(11),
    breaking(12, record_v12::run),
    breaking(13, identity),
    additive(14),
    #[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
    SKEW,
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
    breaking(10, identity),
    additive(11),
    breaking(12, identity),
    breaking(13, identity),
    additive(14),
    #[cfg(any(feature = "test-skew-additive", feature = "test-skew-breaking"))]
    SKEW,
];

/// The schema versions `n` whose step to `n + 1` is an identity for a *client* transaction:
/// every client tx valid at `n` is valid, with the same meaning, at `n + 1` (CORE-3). 1 → 2 is
/// not (`ops::normalize` upgrades it); 2 → 3 is, for clients (a client's keyframe ops keep
/// their time form, spec §5.12), though the stored record step is not; 3 → 4 through 7 → 8 are
/// identities for records and snapshots too (the module docs of [`super`]). 8 → 9 is not: a
/// schema-8 `asset.add` no longer decodes, and the client-op step from 8
/// ([`super::client_ops`]) refuses it. 9 → 10 is one (an additive step), and 10 → 11 is one
/// too: that step is breaking for readers (`track.closeRange` moves items they know), but a
/// client tx at 10 means the same at 11. 11 → 12 is one (an additive step). 12 → 13 is not:
/// a client's `caption.merge` at 12 kept a source, and the client-op step from 12
/// ([`super::client_ops`]) refuses it (#728). 13 → 14 is not either: no client at 13 wrote an
/// `item.relink` (new in 14), and the client-op step from 13 ([`super::client_ops`]) refuses one
/// rather than read it as a 14 op. 14 → 15 is one (an additive step). A bump adds its `from`
/// here, or leaves it out
/// when the step changes what a client tx means (then such a tx is `SCHEMA_VERSION` unless a client-op
/// step reads it, as is any version above the current one). The test-only additive skew step
/// from [`crate::model::REAL_SCHEMA_VERSION`] (#317) is one; the breaking one has a client-op
/// step instead.
pub(crate) const CLIENT_TX_IDENTITY_FROM: &[u32] = &[
    2,
    3,
    4,
    5,
    6,
    7,
    9,
    10,
    11,
    14,
    #[cfg(feature = "test-skew-additive")]
    REAL_SCHEMA_VERSION,
];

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

    /// 1 → 2 through 7 → 8 shipped breaking, and 8 → 9 is breaking too; 9 → 10 is additive;
    /// 10 → 11 (`track.closeRange`, #724) is breaking; 11 → 12 (the mask list, #314) is
    /// additive; 12 → 13 (`caption.merge` drops the source, #728) is breaking, so a reader
    /// needs schema 13; 13 → 14 (`item.relink`, 6E Task 28) is breaking, so a reader needs 14;
    /// 14 → 15 (the content language, sub-project 9 O19) is additive, so it still does. (The
    /// test-only skew row, past the real ones, is decided by its own tests below.)
    #[test]
    fn min_reader_schema_is_one_above_the_last_breaking_step() {
        assert!(
            RECORD_STEPS
                .iter()
                .filter(|s| s.from < REAL_SCHEMA_VERSION)
                .all(|s| (s.class == StepClass::Breaking) == !matches!(s.from, 9 | 11 | 14))
        );
        #[cfg(not(feature = "test-skew-breaking"))]
        assert_eq!(MIN_READER_SCHEMA, 14);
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

    /// `test-skew-additive` (#317, arch D49): the build is one synthetic step newer, from the
    /// real schema (15 → 16 today), additive in both tables and for client txs, so the floor
    /// stays what the real steps make it (14).
    #[cfg(feature = "test-skew-additive")]
    #[test]
    fn skew_row_is_additive_and_floor_stays() {
        let real = REAL_SCHEMA_VERSION;
        assert_eq!(SCHEMA_VERSION, real + 1);
        for steps in [RECORD_STEPS, SNAPSHOT_STEPS] {
            let (last, real_rows) = steps.split_last().expect("a row");
            assert_eq!((last.from, last.class), (real, StepClass::Additive));
            assert!(std::ptr::fn_addr_eq(last.run, identity as fn(Value) -> _));
            assert_eq!(MIN_READER_SCHEMA, min_reader(real_rows));
        }
        assert_eq!(step_class(real), Some(StepClass::Additive));
        assert!(CLIENT_TX_IDENTITY_FROM.contains(&real));
        assert_eq!(MIN_READER_SCHEMA, 14);
    }

    /// The synthetic op writes the new optional member and nothing else: a project without it
    /// serializes as before (no `skewProbe` key), and after a `skew.probe` the JSON differs by
    /// that key alone.
    #[cfg(feature = "test-skew-additive")]
    #[test]
    fn skew_probe_writes_only_its_member() {
        use serde_json::json;

        use crate::ids::MemIds;
        use crate::model::{SkewProbe, new_project};
        use crate::time::Rational;

        let p = new_project("p".into(), "P".into(), Rational::from_int(30)).unwrap();
        let before = serde_json::to_value(&p).unwrap();
        assert!(before.get("skewProbe").is_none(), "absent at its default");
        let tx: crate::tx::Tx = serde_json::from_value(json!({
            "txId": "t", "author": "a", "branch": "main", "baseRev": 0,
            "schemaVersion": SCHEMA_VERSION, "ops": [{ "op": "skew.probe", "value": "seen" }],
        }))
        .unwrap();
        let applied = crate::apply_tx(&p, &tx, &mut MemIds::after(&p)).unwrap();
        assert_eq!(applied.project.skew_probe, Some(SkewProbe::Seen));
        let mut after = serde_json::to_value(&applied.project).unwrap();
        assert_eq!(after["skewProbe"], json!("seen"));
        after.as_object_mut().unwrap().remove("skewProbe");
        assert_eq!(after, before);
    }

    /// `test-skew-breaking`: the same synthetic step from the real schema, breaking, so the
    /// floor is the synthetic schema and a client tx at the real one is no identity (the
    /// client-op step refuses it).
    #[cfg(feature = "test-skew-breaking")]
    #[test]
    fn skew_row_raises_floor() {
        let real = REAL_SCHEMA_VERSION;
        assert_eq!(SCHEMA_VERSION, real + 1);
        for steps in [RECORD_STEPS, SNAPSHOT_STEPS] {
            let last = steps.last().expect("a row");
            assert_eq!((last.from, last.class), (real, StepClass::Breaking));
        }
        assert_eq!(step_class(real), Some(StepClass::Breaking));
        assert!(!CLIENT_TX_IDENTITY_FROM.contains(&real));
        assert_eq!(MIN_READER_SCHEMA, SCHEMA_VERSION);
    }
}
