//! `skew.probe` (test-only, #317, arch D49, D39): the op of the synthetic model step from
//! `REAL_SCHEMA_VERSION` to one past it (10 → 11 today) that the features `test-skew-additive` and `test-skew-breaking` add, so a skew run has a
//! server one step newer than its client. Compiled only under either feature; never in a
//! shipped build (`scripts/check-skew-features.mjs`), and absent from the generated schema and
//! TS types, which are generated without them.
//!
//! It sets the project's `skewProbe` (a member new in the synthetic step, absent at its
//! default) to `value` and writes nothing else, so the additive class holds (a new op writes
//! only a member new in its step). `other` is a value nobody writes by default. Only an inverse
//! may leave `value` out, clearing the member (`INVALID_OP {field: "value", reason: "missing"}`
//! from a client). A project-level member has no entity kind, so the diff records nothing; the
//! inverse is one `skew.probe` carrying the previous value (absent included).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::CoreError;
use crate::ids::IdAlloc;
use crate::model::{Project, SkewProbe};
use crate::ops::util::{OpDiff, wrong_op};
use crate::ops::{Bindings, Op};
use crate::rebase::{Footprint, Touch};
use crate::time::Rational;
use crate::tx::Diff;

/// The member the op sets, as a footprint parameter of the project.
const MEMBER: &str = "skewProbe";

/// `skew.probe`: the project's `skewProbe` is `value`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkewProbeOp {
    /// Absent only in an inverse (the project had none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<SkewProbe>,
}

impl From<SkewProbeOp> for Op {
    fn from(op: SkewProbeOp) -> Op {
        Op::SkewProbe(op)
    }
}

fn payload(op: &Op) -> Result<&SkewProbeOp, CoreError> {
    match op {
        Op::SkewProbe(p) => Ok(p),
        _ => Err(wrong_op(op)),
    }
}

pub(crate) fn apply(
    project: &mut Project,
    op: &Op,
    bindings: &mut Bindings,
    _ids: &mut dyn IdAlloc,
    _diff: &mut OpDiff<'_>,
) -> Result<Vec<Op>, CoreError> {
    let p = payload(op)?;
    if p.value.is_none() && !bindings.internal() {
        return Err(CoreError::new("INVALID_OP", "skew.probe carries no value")
            .with_details(json!({ "op": NAME, "field": "value", "reason": "missing" }))
            .with_fix("send `value`: `seen` or `other`"));
    }
    let before = std::mem::replace(&mut project.skew_probe, p.value);
    Ok(vec![SkewProbeOp { value: before }.into()])
}

/// Sets the project's `skewProbe`.
pub(crate) fn footprint(_op: &Op, op_diff: &Diff) -> Footprint {
    let mut f = Footprint::on(None, op_diff);
    f.touches.push((MEMBER.into(), Touch::Param(MEMBER.into())));
    f
}

/// No timeline positions.
pub(crate) fn positions_mut(_op: &mut Op) -> Vec<(String, &mut Rational)> {
    Vec::new()
}

/// No item-relative values.
pub(crate) fn offsets_mut(_op: &mut Op) -> Vec<(String, &mut Rational)> {
    Vec::new()
}

/// The inverse is one `skew.probe`.
pub(crate) fn inverse_len(_op: &Op, _own: &Diff) -> usize {
    1
}

/// The wire name.
pub(crate) const NAME: &str = "skew.probe";
/// Whether the op is produced only as an inverse and never accepted from clients.
pub(crate) const INTERNAL: bool = false;

/// No id references.
pub(crate) fn refs_mut(_op: &mut Op) -> Vec<&mut String> {
    Vec::new()
}

/// No ids.
pub(crate) fn ids(_op: &Op) -> Vec<&str> {
    Vec::new()
}

/// Allocates nothing.
pub(crate) fn allocates(_: &Op) -> Option<&str> {
    None
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::ids::MemIds;
    use crate::model::{SCHEMA_VERSION, SkewProbe, new_project};
    use crate::time::Rational;
    use crate::tx::Tx;

    fn tx(ops: serde_json::Value) -> Tx {
        serde_json::from_value(json!({
            "txId": "t", "author": "a", "branch": "main", "baseRev": 0,
            "schemaVersion": SCHEMA_VERSION, "ops": ops,
        }))
        .unwrap()
    }

    /// A probe sets the member; its inverse clears it; the committed tx replays to the same
    /// state; a client probe without `value` is refused.
    #[test]
    fn applies_and_replays() {
        let p = new_project("p".into(), "P".into(), Rational::from_int(30)).unwrap();
        for (value, want) in [("seen", SkewProbe::Seen), ("other", SkewProbe::Other)] {
            let t = tx(json!([{ "op": "skew.probe", "value": value }]));
            let applied = crate::apply_tx(&p, &t, &mut MemIds::after(&p)).unwrap();
            assert_eq!(applied.project.skew_probe, Some(want));
            assert!(applied.diff.changes.is_empty() && applied.diff.shifts.is_empty());
            assert_eq!(
                serde_json::to_value(&applied.inverse).unwrap(),
                json!([{ "op": "skew.probe" }])
            );
            let mut inverse = t.clone();
            inverse.ops = applied.inverse.clone();
            let undone =
                crate::apply_internal(&applied.project, &inverse, &mut MemIds::after(&p)).unwrap();
            assert_eq!(undone.project, p);
            let replayed = crate::apply_committed(&p, &t, &applied.bindings).unwrap();
            assert_eq!(replayed.project, applied.project);
        }
        let e = crate::apply_tx(
            &p,
            &tx(json!([{ "op": "skew.probe" }])),
            &mut MemIds::after(&p),
        )
        .unwrap_err();
        assert_eq!(
            (e.code.as_str(), &e.details["field"], &e.details["reason"]),
            ("INVALID_OP", &json!("value"), &json!("missing"))
        );
    }
}
