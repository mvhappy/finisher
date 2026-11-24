//! A generator layer (schema 9, arch D47) has no picture until 8H draws its pack: the
//! compositor reports it `LAYER_UNAVAILABLE {reason: notYet}`, asks no provider for it and
//! leaves the frame as it would be without it.

use fin_compositor::{LayerIssue, Picture, PictureProvider, reference};
use fin_core::eval::{ItemKind, Layer, eval_frame};
use fin_core::{MemIds, Op, Rational, SCHEMA_VERSION, Tx, apply_internal, new_project};
use fin_media::Size;
use serde_json::json;

const OUT: Size = Size {
    width: 64,
    height: 36,
};

/// Counts the pictures it is asked for; has none.
struct Counted(u32);

impl PictureProvider for Counted {
    fn picture(&mut self, _: &Layer) -> Result<Picture<'_>, LayerIssue> {
        self.0 += 1;
        Err(LayerIssue {
            code: "ORIGINALS_MISSING".into(),
            details: json!({}),
        })
    }
}

#[test]
fn a_generator_layer_is_not_yet_drawn() {
    let mut p = new_project("p1".into(), "Generator".into(), Rational::from_int(30)).unwrap();
    p.timelines[0].resolution = fin_core::Resolution {
        width: OUT.width,
        height: OUT.height,
    };
    let insert: Op = serde_json::from_value(json!({
        "op": "item.insert", "id": "$g", "track": "t1", "at": "0", "duration": "2",
        "mode": "ripple", "kind": "generator", "generator": "@acme/fx:noise",
        "params": { "scale": 2 }, "seed": 7
    }))
    .unwrap();
    let tx = Tx {
        tx_id: "tx-gen".into(),
        author: "test".into(),
        branch: "main".into(),
        base_rev: 0,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops: vec![insert],
    };
    // A client may not insert one until 8H: an internal apply places it.
    let p = apply_internal(&p, &tx, &mut MemIds::after(&p))
        .unwrap()
        .project;
    let plan = eval_frame(&p, "tl1", Rational::new(1, 2).unwrap(), None).unwrap();
    assert_eq!(plan.layers.len(), 1);
    assert_eq!(plan.layers[0].kind, ItemKind::Generator);
    let mut src = Counted(0);
    let out = reference::render(&plan, &mut src, OUT);
    assert_eq!(src.0, 0, "no picture is asked for");
    let got: Vec<_> = out
        .skipped
        .iter()
        .map(|s| (s.code.as_str(), &s.details))
        .collect();
    assert_eq!(got, [("LAYER_UNAVAILABLE", &json!({ "reason": "notYet" }))]);
    let mut empty = plan.clone();
    empty.layers.clear();
    let bare = reference::render(&empty, &mut Counted(0), OUT);
    assert_eq!(out.rgba8, bare.rgba8, "nothing drawn");
}
