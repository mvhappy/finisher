//! `Builder`'s font echoes (plan 4C Decision 35): which txs are sent to `fonts.plan`, and
//! where `resolved.fonts` goes in the answer.

use fin_core::{ItemBody, Op};
use serde_json::{Value, json};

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
    json!({ "op": op.name(), "key": v.get("key"), "source": v.pointer("/pin/source") })
}

/// `resolved.fonts` on a single command's echo (an object).
pub(super) fn with_fonts(mut resolved: Value, fonts: &Option<Value>) -> Value {
    if let (Some(f), Some(map)) = (fonts, resolved.as_object_mut()) {
        map.insert("fonts".into(), f.clone());
    }
    resolved
}

/// A batch's echo is a list of steps: its fonts go on the document.
pub(super) fn batch_fonts(doc: &mut Value, fonts: Option<Value>) {
    if let Some(f) = fonts
        && doc["resolved"].is_array()
    {
        doc["fonts"] = f;
    }
}
