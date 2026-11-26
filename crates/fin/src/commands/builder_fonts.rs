//! `Builder`'s font planning and echoes (plan 4C Decision 35): which txs are sent to
//! `fonts.plan`, and where `resolved.fonts` goes in the answer.

use fin_core::{CoreError, ItemBody, Op};
use serde_json::{Value, json};

use super::Builder;

impl Builder<'_> {
    /// The `font.pin` ops the server plans for this tx (Decision 35), and what
    /// `resolved.fonts` says. Nothing for a tx without caption text or styles, or for a
    /// lenient build that already failed locally (a retry: its commit holds its pins);
    /// offline, nothing is planned and `measured` is false. `floor`: the commit's (#720), sent
    /// with the ops so a server behind this build reads them as it will the tx.
    pub(super) fn plan_fonts(
        &self,
        floor: Option<u32>,
    ) -> Result<(Vec<Op>, Option<Value>), CoreError> {
        let failed = self.deferred.is_some() || self.unplanned.is_some();
        if !needs_fonts(&self.ops) || failed || self.replay.is_some() {
            return Ok((Vec::new(), None));
        }
        if self.backend.dry_run_only() {
            return Ok((
                Vec::new(),
                Some(json!({ "planned": [], "measured": false })),
            ));
        }
        let plan = self.backend.fonts_plan(&self.branch, &self.ops, floor)?;
        let planned: Vec<Value> = plan.ops.iter().map(pin_echo).collect();
        Ok((
            plan.ops,
            Some(json!({ "planned": planned, "notes": plan.notes })),
        ))
    }
}

/// Whether `ops` may need font pins (plan 4C Decision 35): caption text or styles. Other ops
/// add no face and no script, so they are not sent to `fonts.plan`.
pub(super) fn needs_fonts(ops: &[Op]) -> bool {
    ops.iter().any(|op| {
        let name = op.name();
        name.starts_with("caption.")
            || name.starts_with("style.")
            || match op {
                Op::ItemInsert(i) => matches!(i.body, ItemBody::Caption { .. }),
                Op::ItemRestore(r) => matches!(r.item.body, ItemBody::Caption { .. }),
                _ => false,
            }
    })
}

/// What `resolved.fonts` says about one planned pin: its op, key and source.
pub(super) fn pin_echo(op: &Op) -> Value {
    let v = serde_json::to_value(op).unwrap_or(Value::Null);
    json!({ "op": op.name(), "key": v.get("key"), "fontSource": v.pointer("/pin/source") })
}

/// `resolved.fonts` on a single command's echo (an object).
pub(super) fn with_fonts(mut resolved: Value, fonts: &Option<Value>) -> Value {
    if let (Some(f), Some(map)) = (fonts, resolved.as_object_mut()) {
        map.insert("fonts".into(), f.clone());
    }
    resolved
}

/// Puts the echo on the document: a single command's part as `resolved`; a batch's list of
/// steps as `steps` (#571: `resolved` is one command's object), its fonts on the document.
pub(super) fn put_echo(doc: &mut Value, resolved: Value, fonts: Option<Value>) {
    if resolved.is_array() {
        doc["steps"] = resolved;
        if let Some(f) = fonts {
            doc["fonts"] = f;
        }
    } else {
        doc["resolved"] = resolved;
    }
}
