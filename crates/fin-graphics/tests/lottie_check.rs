//! The slot values `media.templateCheck` sets (6D Decision 17): every slot at a value other
//! than its default, of its own kind; text slots get a picture of their own; only the slots a
//! property of the template uses are kept (`bound_values`).
#![cfg(feature = "lottie")]

use std::collections::BTreeMap;

use fin_graphics::lottie::{SlotValue, Template, bound_values, check_texts, check_values, prepare};
use serde_json::json;

#[test]
fn every_slot_gets_a_value_other_than_its_default() {
    let t = json!({
        "v": "5.7.0", "fr": 30, "ip": 0, "op": 30, "w": 300, "h": 100, "layers": [],
        "slots": {
            "fill": { "p": { "a": 0, "k": [1, 0.25, 0] } },
            "fade": { "p": { "a": 0, "k": 100 } },
            "zero": { "p": { "a": 0, "k": 0 } },
            "at": { "p": { "a": 0, "k": [10, 20] } },
            "moving": { "p": { "a": 1, "k": [{ "t": 0, "s": [5, 5] }, { "t": 10, "s": [9, 9] }] } },
            "logo": { "p": { "w": 8, "h": 8, "u": "/i/", "p": "logo.png", "e": 0 } },
            "title": { "p": { "k": [{ "s": { "t": "Hello", "f": "Inter-Regular", "s": 48 }, "t": 0 }] } },
            "odd": { "p": { "a": 0, "k": "text" } },
        },
    });
    let bytes = t.to_string().into_bytes();
    let p = prepare(&bytes).unwrap();
    let v = check_values(&bytes, &p);
    assert_eq!(v["fill"], SlotValue::Colour([0.0, 0.75, 1.0, 1.0]));
    assert_eq!(v["fade"], SlotValue::Number(50.0));
    assert_eq!(v["zero"], SlotValue::Number(50.0));
    assert_eq!(v["at"], SlotValue::Vec2([20.0, 30.0]));
    assert_eq!(v["moving"], SlotValue::Vec2([15.0, 15.0]));
    assert!(matches!(&v["logo"], SlotValue::Image(i) if i.size.width == 4 && i.rgba8.len() == 64));
    // Text slots are written into the template, not set; what no slot takes stays as it is.
    assert!(!v.contains_key("title") && !v.contains_key("odd"));
    let texts = check_texts(&p);
    assert_eq!(texts.len(), 1);
    assert_eq!(texts[0].0, "title");
}

/// A slot the template declares but no layer uses takes no value in thorvg: `bound_values`
/// leaves it out and keeps the one a layer's fill uses.
#[test]
fn only_slots_a_layer_uses_are_bound() {
    let layer = json!({
        "ty": 4, "ip": 0, "op": 30, "st": 0, "sr": 1,
        "ks": { "o": { "a": 0, "k": 100 }, "r": { "a": 0, "k": 0 }, "p": { "a": 0, "k": [50, 50, 0] },
                "a": { "a": 0, "k": [0, 0, 0] }, "s": { "a": 0, "k": [100, 100, 100] } },
        "shapes": [{ "ty": "gr", "it": [
            { "ty": "rc", "d": 1, "p": { "a": 0, "k": [0, 0] }, "s": { "a": 0, "k": [40, 40] }, "r": { "a": 0, "k": 0 } },
            { "ty": "fl", "c": { "a": 0, "k": [1, 0, 0, 1], "sid": "fill" }, "o": { "a": 0, "k": 100 }, "r": 1 },
            { "ty": "tr", "p": { "a": 0, "k": [0, 0] }, "a": { "a": 0, "k": [0, 0] }, "s": { "a": 0, "k": [100, 100] },
              "r": { "a": 0, "k": 0 }, "o": { "a": 0, "k": 100 } }] }],
    });
    let slots = json!({ "fill": { "p": { "a": 0, "k": [1, 0, 0] } }, "unused": { "p": { "a": 0, "k": 40 } } });
    let with = json!({ "v": "5.7.0", "fr": 30, "ip": 0, "op": 30, "w": 100, "h": 100, "layers": [layer], "slots": slots });
    let without = json!({ "v": "5.7.0", "fr": 30, "ip": 0, "op": 30, "w": 100, "h": 100, "layers": [], "slots": slots });
    for (t, want) in [(with, vec!["fill"]), (without, vec![])] {
        let bytes = t.to_string().into_bytes();
        let p = prepare(&bytes).unwrap();
        let values = check_values(&bytes, &p);
        assert_eq!(values.len(), 2);
        let mut template = Template::load(&bytes).unwrap();
        let bound: BTreeMap<_, _> = bound_values(&mut template, values, &p.slots).unwrap();
        assert_eq!(bound.keys().map(String::as_str).collect::<Vec<_>>(), want);
    }
}
