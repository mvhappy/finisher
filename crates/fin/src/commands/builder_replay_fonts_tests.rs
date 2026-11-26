//! A keyed retry answered from the log echoes `resolved.fonts` as its first answer did (#682).

use super::*;

/// A `font.pin` of `family`'s regular face from the catalog.
fn font_pin(family: &str) -> Op {
    serde_json::from_value(json!({
        "op": "font.pin", "key": format!("{family}|400|normal"),
        "pin": { "family": family, "weight": 400, "italic": false, "face": 0,
                 "sha256": "0".repeat(64), "size": 1, "format": "ttf", "scripts": ["Latn"],
                 "source": { "type": "catalog", "entry": family.to_lowercase(),
                             "style": "regular", "catalog": "1" } },
    }))
    .unwrap()
}

/// A keyed retry answered from the log echoes `resolved.fonts` as the first answer did: the
/// pins the commit holds before the command's own ops, and the notes (#682).
#[test]
fn keyed_retry_echoes_the_commits_font_pins() {
    let pin = font_pin("Inter");
    let globals = Globals {
        idem_key: Some("k-fonts".into()),
        ..Globals::default()
    };
    let first = planning(false, vec![pin]);
    let answered = write_caption_on(&first, &globals).unwrap();
    let tx = first.sent.borrow()[0].clone();
    assert!(matches!(tx.ops[0], Op::FontPin(_)), "{:?}", tx.ops);
    let committed: CommittedTx = serde_json::from_value(json!({
        "rev": 2, "tx": tx, "bindings": { "$cap": "cap1" },
        "diff": { "changes": [], "shifts": [] },
    }))
    .unwrap();
    let again = write_caption_on(&Imported { committed }, &globals).unwrap();
    let fonts = &answered["resolved"]["fonts"];
    assert_eq!(fonts["planned"][0]["key"], "Inter|400|normal", "{answered}");
    assert_eq!(
        fonts["notes"][0]["code"], "FONT_NOT_IN_CATALOG",
        "{answered}"
    );
    assert_eq!(again["resolved"]["fonts"], *fonts, "{again}");
}

/// A batch whose first line is `fonts pin`, retried under its key: that line's own pin is not
/// echoed as one fin planned, even when the line fails to plan on the retry and pushes no op
/// (review of #682: counted from the inputs, not the ops).
#[test]
fn a_retrys_own_pin_line_is_not_echoed_as_planned_when_it_fails_to_plan() {
    let pin_line = json!({ "cmd": "fonts.pin", "args": { "family": "Mine" } });
    let caption_line = json!({ "cmd": "caption.add", "args": { "text": "Hi" } });
    let hash = args_hash(&[pin_line.clone(), caption_line.clone()]);
    let committed: CommittedTx = serde_json::from_value(json!({
        "rev": 2,
        "tx": { "txId": "k-pin", "author": author(), "branch": "main", "baseRev": 1,
                "schemaVersion": fin_core::SCHEMA_VERSION, "argsHash": hash,
                "ops": [font_pin("Inter"), font_pin("Mine"), caption()] },
        "bindings": { "$cap": "cap1" },
        "diff": { "changes": [], "shifts": [] },
    }))
    .unwrap();
    let backend = Imported { committed };
    let globals = Globals {
        idem_key: Some("k-pin".into()),
        ..Globals::default()
    };
    let mut b = Builder::new(&backend, &globals).unwrap();
    b.inputs.push(pin_line);
    b.inputs.push(caption_line);
    b.look_up(&globals, &b.inputs.clone()).unwrap();
    // The pin line fails to plan on this attempt (its catalog unreachable, say): no op.
    b.defer_step(CoreError::new("SERVER_UNAVAILABLE", "no catalog"))
        .unwrap();
    b.push(caption()).unwrap();
    let lines = json!([
        { "line": 1, "cmd": "fonts.pin", "resolved": {} },
        { "line": 2, "cmd": "caption.add", "resolved": { "item": "$cap" } },
    ]);
    let doc = b.finish(&globals, lines).unwrap();
    let planned = doc["fonts"]["planned"].as_array().unwrap();
    assert_eq!(planned.len(), 1, "{doc}");
    assert_eq!(planned[0]["key"], "Inter|400|normal", "{doc}");
}
