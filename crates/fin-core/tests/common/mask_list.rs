//! The mask list ops (arch D47, #314), for the tables that list every op: each at a project
//! where it applies, on clip `c2` of `t1` with matte asset `a2`.

use fin_core::rebase::{Footprint, Touch};
use fin_core::{Op, Project};
use serde_json::json;

use super::apply;

fn op(v: serde_json::Value) -> Op {
    serde_json::from_value(v).expect("a mask op decodes")
}

/// `mask.add`, `mask.update`, `mask.move` and `mask.drop` on `c2` (matte `a2` in `p`).
pub fn ops(p: &Project) -> Vec<(Project, Op, Vec<&'static str>)> {
    let matte = json!({ "source": { "kind": "matte", "matte": "a2" } });
    let shape = json!({ "kind": "shape", "shape": "rect", "center": [0.5, 0.5], "size": [1, 1] });
    let add = op(json!({ "op": "mask.add", "item": "c2", "id": "$k", "mask": matte }));
    let one = apply(p, vec![add.clone()]).project;
    let two = apply(
        &one,
        vec![op(json!({ "op": "mask.add", "item": "c2", "id": "$j",
                                           "mask": { "source": shape } }))],
    )
    .project;
    let update = op(json!({ "op": "mask.update", "item": "c2", "mask": "mk1", "source": shape }));
    let moved = op(json!({ "op": "mask.move", "item": "c2", "mask": "mk1", "to": 1 }));
    let drop = op(json!({ "op": "mask.drop", "item": "c2", "mask": "mk1" }));
    let t1 = || vec!["t1"];
    vec![
        (p.clone(), add, t1()),
        (one.clone(), update, t1()),
        (two, moved, t1()),
        (one, drop, t1()),
    ]
}

/// A mask list op's footprint: the entry and the item's mask order, and the source it reads.
pub fn footprint_ok(op: &Op, f: &Footprint) -> bool {
    let (item, mk, uses): (&str, &str, Vec<String>) = match op {
        Op::MaskAdd(a) => (
            &a.item,
            &a.id,
            a.mask.source.id().map(str::to_string).into_iter().collect(),
        ),
        Op::MaskUpdate(u) => (
            &u.item,
            &u.mask,
            u.source.id().map(str::to_string).into_iter().collect(),
        ),
        Op::MaskMove(m) => (&m.item, &m.mask, vec![]),
        Op::MaskDrop(d) => (&d.item, &d.mask, vec![]),
        _ => return false,
    };
    let touches =
        [format!("masks.{mk}"), "masks".to_string()].map(|p| (item.to_string(), Touch::Param(p)));
    f.touches == touches && f.uses == uses
}
