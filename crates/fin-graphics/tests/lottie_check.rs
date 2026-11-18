//! The slot values `media.templateCheck` sets (6D Decision 17): every slot at a value other
//! than its default, of its own kind; text slots get a picture of their own; only the slots a
//! property or asset of the template binds are set (`Prepared::bound`, `bound_values`), and
//! thorvg's refusal of one of those is the template's.
#![cfg(feature = "lottie")]

use std::collections::BTreeMap;
use std::time::Instant;

use fin_graphics::lottie::{
    SlotValue, Template, bound_values, check_picture, check_texts, check_values, png_data_url,
    prepare, slots_json,
};
use serde_json::{Value, json};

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

/// A 100 × 100 shape layer whose fill colour is slot `fill`.
fn fill_layer() -> Value {
    json!({
        "ty": 4, "ip": 0, "op": 30, "st": 0, "sr": 1,
        "ks": { "o": { "a": 0, "k": 100 }, "r": { "a": 0, "k": 0 }, "p": { "a": 0, "k": [50, 50, 0] },
                "a": { "a": 0, "k": [0, 0, 0] }, "s": { "a": 0, "k": [100, 100, 100] } },
        "shapes": [{ "ty": "gr", "it": [
            { "ty": "rc", "d": 1, "p": { "a": 0, "k": [0, 0] }, "s": { "a": 0, "k": [40, 40] }, "r": { "a": 0, "k": 0 } },
            { "ty": "fl", "c": { "a": 0, "k": [1, 0, 0, 1], "sid": "fill" }, "o": { "a": 0, "k": 100 }, "r": 1 },
            { "ty": "tr", "p": { "a": 0, "k": [0, 0] }, "a": { "a": 0, "k": [0, 0] }, "s": { "a": 0, "k": [100, 100] },
              "r": { "a": 0, "k": 0 }, "o": { "a": 0, "k": 100 } }] }],
    })
}

/// An embedded image asset whose picture is slot `sid`.
fn image_asset(sid: &str) -> Value {
    let p = png_data_url(&check_picture()).unwrap();
    json!({ "id": "img", "w": 4, "h": 4, "u": "", "p": p, "e": 1, "sid": sid })
}

/// The slots some property (`"sid"`) or asset of the template names are bound, read as a
/// stream; a declared slot nothing names is not, nor a `sid` inside `slots` itself; an escaped
/// key is the key it spells (as thorvg's parser reads it); a precomp's layers bind too.
#[test]
fn only_slots_a_property_or_asset_names_are_bound() {
    let slots = json!({
        "fill": { "p": { "a": 0, "k": [1, 0, 0] } },
        "unused": { "p": { "a": 0, "k": 40, "sid": "inner" } },
        "inner": { "p": { "a": 0, "k": 10 } },
        "esc": { "p": { "a": 0, "k": 2 } },
        "deep": { "p": { "a": 0, "k": [0, 1, 0] } },
    });
    let mut layer = fill_layer();
    layer["ks"]["r"]["sid"] = json!("esc");
    let mut inner = fill_layer();
    inner["shapes"][0]["it"][1]["c"]["sid"] = json!("deep");
    let precomp = json!({ "id": "comp", "layers": [inner] });
    let with = json!({ "v": "5.7.0", "fr": 30, "ip": 0, "op": 30, "w": 100, "h": 100,
        "assets": [image_asset("pic"), precomp], "layers": [layer], "slots": slots });
    let text = with
        .to_string()
        .replace(r#""sid":"esc""#, r#""s\u0069d":"esc""#);
    assert!(text.contains(r#""s\u0069d":"esc""#));
    let without = json!({ "v": "5.7.0", "fr": 30, "ip": 0, "op": 30, "w": 100, "h": 100, "layers": [], "slots": slots });
    for (bytes, want) in [
        (text.into_bytes(), vec!["deep", "esc", "fill", "pic"]),
        (without.to_string().into_bytes(), vec![]),
    ] {
        let p = prepare(&bytes).unwrap();
        assert_eq!(p.bound.iter().map(String::as_str).collect::<Vec<_>>(), want);
        // Every bound slot takes its check value in one document.
        let values = bound_values(check_values(&bytes, &p), &p.bound);
        assert_eq!(
            values.keys().collect::<Vec<_>>(),
            p.bound.iter().collect::<Vec<_>>()
        );
        let mut template = Template::load(&bytes).unwrap();
        if let Some(doc) = slots_json(&values, &p.slots).unwrap() {
            template.set_slots(&doc).unwrap();
        }
    }
}

/// A `sid` binds only where thorvg 1.1.3's parser registers a slot: on an animatable property
/// (an object with `k`) and on an image asset. One on a layer, a shape item, a precomp or an
/// audio asset registers nothing, so it is not bound, and a document of it alone is refused.
#[test]
fn a_sid_binds_only_on_a_property_or_an_image_asset() {
    let slots = json!({
        "fill": { "p": { "a": 0, "k": [1, 0, 0] } },
        "onLayer": { "p": { "a": 0, "k": 1 } },
        "onShape": { "p": { "a": 0, "k": 1 } },
        "onComp": { "p": { "a": 0, "k": 1 } },
        "onAudio": { "p": { "a": 0, "k": 1 } },
    });
    let mut layer = fill_layer();
    layer["sid"] = json!("onLayer");
    layer["shapes"][0]["it"][1]["sid"] = json!("onShape");
    let precomp = json!({ "id": "comp", "layers": [], "sid": "onComp" });
    let audio = json!({ "id": "snd", "u": "", "p": "a.mp3", "e": 0, "sid": "onAudio" });
    let t = json!({ "v": "5.7.0", "fr": 30, "ip": 0, "op": 30, "w": 100, "h": 100,
        "assets": [image_asset("pic"), precomp, audio], "layers": [layer], "slots": slots });
    let bytes = t.to_string().into_bytes();
    let p = prepare(&bytes).unwrap();
    assert_eq!(
        p.bound.iter().map(String::as_str).collect::<Vec<_>>(),
        ["fill", "pic"]
    );
    let mut template = Template::load(&bytes).unwrap();
    for id in ["onLayer", "onShape", "onComp", "onAudio"] {
        let one = BTreeMap::from([(id.to_string(), SlotValue::Number(2.0))]);
        let doc = slots_json(&one, &p.slots).unwrap().unwrap();
        let e = template.set_slots(&doc).unwrap_err();
        assert_eq!(e.details["reason"], "slots", "{id}");
    }
    let fill = BTreeMap::from([("fill".to_string(), SlotValue::Colour([0.0, 1.0, 0.0, 1.0]))]);
    template
        .set_slots(&slots_json(&fill, &p.slots).unwrap().unwrap())
        .unwrap();
}

/// An override of a bound slot that thorvg refuses (here an image slot given a number: no asset
/// parses from it) is the template's refusal, `TEMPLATE_INVALID {reason: slots}`: `bound_values`
/// keeps it, and nothing tries it alone first.
#[test]
fn a_used_slot_thorvg_refuses_is_template_invalid() {
    let t = json!({ "v": "5.7.0", "fr": 30, "ip": 0, "op": 30, "w": 100, "h": 100,
        "assets": [image_asset("pic")], "layers": [fill_layer()],
        "slots": { "fill": { "p": { "a": 0, "k": [1, 0, 0] } } } });
    let bytes = t.to_string().into_bytes();
    let p = prepare(&bytes).unwrap();
    assert!(p.bound.contains("pic"), "{:?}", p.bound);
    let values = bound_values(
        BTreeMap::from([("pic".to_string(), SlotValue::Number(40.0))]),
        &p.bound,
    );
    let doc = slots_json(&values, &p.slots).unwrap().unwrap();
    let mut template = Template::load(&bytes).unwrap();
    let e = template.set_slots(&doc).unwrap_err();
    assert_eq!(e.code, "TEMPLATE_INVALID");
    assert_eq!(e.details["reason"], "slots");
}

/// Thousands of declared slots nothing binds: one pass over the template, no slot document each.
#[test]
fn many_unused_slots_are_one_pass() {
    let mut slots = serde_json::Map::new();
    slots.insert("fill".into(), json!({ "p": { "a": 0, "k": [1, 0, 0] } }));
    for i in 0..20_000 {
        slots.insert(format!("s{i}"), json!({ "p": { "a": 0, "k": 40 } }));
    }
    let t = json!({ "v": "5.7.0", "fr": 30, "ip": 0, "op": 30, "w": 100, "h": 100, "layers": [fill_layer()], "slots": slots });
    let bytes = t.to_string().into_bytes();
    let started = Instant::now();
    let p = prepare(&bytes).unwrap();
    assert_eq!(p.slots.len(), 20_001);
    assert_eq!(
        p.bound.iter().map(String::as_str).collect::<Vec<_>>(),
        ["fill"]
    );
    assert_eq!(bound_values(check_values(&bytes, &p), &p.bound).len(), 1);
    assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
}
