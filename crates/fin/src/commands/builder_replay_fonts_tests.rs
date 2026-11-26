//! A keyed retry answered from the log echoes `resolved.fonts` as its first answer did (#682).

use super::*;

/// A keyed retry answered from the log echoes `resolved.fonts` as the first answer did: the
/// pins the commit holds before the command's own ops, and the notes (#682).
#[test]
fn keyed_retry_echoes_the_commits_font_pins() {
    let pin: Op = serde_json::from_value(json!({
        "op": "font.pin", "key": "Inter|400|normal",
        "pin": { "family": "Inter", "weight": 400, "italic": false, "face": 0,
                 "sha256": "0".repeat(64), "size": 1, "format": "ttf", "scripts": ["Latn"],
                 "source": { "type": "catalog", "entry": "inter", "style": "regular",
                             "catalog": "1" } },
    }))
    .unwrap();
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
