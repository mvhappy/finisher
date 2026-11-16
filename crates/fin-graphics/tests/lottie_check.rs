//! The slot values `media.templateCheck` sets (6D Decision 17): every slot at a value other
//! than its default, of its own kind; text slots get a picture of their own.
#![cfg(feature = "lottie")]

use fin_graphics::lottie::{SlotValue, check_texts, check_values, prepare};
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
