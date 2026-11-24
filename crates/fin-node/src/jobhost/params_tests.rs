//! `params.rs`: the params table's checks serde cannot make.

use serde_json::json;

use super::*;

/// `media.templateSizeCheck` v1 (#238) takes each size class and refuses any other side.
#[test]
fn template_size_check_takes_only_a_class() {
    let params = |side: u32| json!({ "fingerprint": "fp", "blake3": "b3", "side": side });
    let ok = |side: u32| {
        let p = params(side);
        validate("media.templateSizeCheck", 1, &p, p.to_string().len())["ok"] == true
    };
    for side in fin_media::jobs::TEMPLATE_SIZE_CLASSES {
        assert!(ok(side), "{side}");
    }
    for side in [0, 256, 512, 1000, 3000, 16384] {
        assert!(!ok(side), "{side}");
    }
    let p = params(3000);
    let v = validate("media.templateSizeCheck", 1, &p, p.to_string().len());
    assert!(
        v["errors"][0].as_str().unwrap().contains("params.side"),
        "{v}"
    );
    // The base check's params are unchanged: a side is no field of it.
    let p = json!({ "fingerprint": "fp", "blake3": "b3", "side": 1024 });
    assert_eq!(
        validate("media.templateCheck", 2, &p, p.to_string().len())["ok"],
        false
    );
}
