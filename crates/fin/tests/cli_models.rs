//! `fin models` and the model choice (plan 8C Task 29): `fin models ls` shows each model's
//! languages, size, licence and whether a person chose it; choosing is a person's
//! (`models.choose`, human-only), so `fin`, which runs as `local` or an agent, has no command for
//! it (owner, 2026-11-28): the console (`finisherd models choose`) and the client's picker do.

mod support;

use serde_json::json;
use support::scripted::{Reply, Scripted, basics};
use support::{assert_error, ok};

#[test]
fn fin_models_ls_shows_languages_size_licence_and_chosen() {
    let rows = json!([
        {
            "id": "parakeet-tdt-0.6b-v2", "sha256": "b".repeat(64), "bytes": 2_513_082_883_u64,
            "licence": "CC-BY-4.0", "attribution": "Parakeet by NVIDIA, CC BY 4.0",
            "plugins": ["@finisher/speech"], "languages": ["en"], "chosen": true,
            "state": "ready", "received": 2_513_082_883_u64,
        },
        {
            "id": "whisper-large-v3-turbo", "sha256": "c".repeat(64), "bytes": 3_503_275_970_u64,
            "licence": "MIT", "plugins": ["@finisher/speech"],
            "languages": ["uk", "de", "es", "fr", "pt"], "chosen": false, "received": 0,
        },
    ]);
    let answer = rows.clone();
    let fake = Scripted::start(move |tag, _| match tag {
        "models.list" => Reply::Ok(json!({ "models": answer.clone() })),
        t => basics(t).unwrap_or_else(|| Reply::fail("INTERNAL", json!({}))),
    });
    let doc = ok(fake.run(&["models", "ls"]));
    assert_eq!(doc["models"], rows, "{doc}");
    // Every field the picker shows passes through: languages, size, licence, chosen.
    assert_eq!(doc["models"][0]["languages"], json!(["en"]));
    assert_eq!(doc["models"][1]["chosen"], json!(false));
}

#[test]
fn fin_has_no_models_choose() {
    // A person's choice: `fin` would only ever be refused `HUMAN_ONLY`, so it is not a command.
    let fake = Scripted::start(|t, _| basics(t).unwrap_or_else(|| Reply::fail("INTERNAL", json!({}))));
    let r = fake.run(&["models", "choose", "parakeet-tdt-0.6b-v2"]);
    assert_error(&r, 2, "USAGE");
    assert!(
        !fake
            .requests()
            .iter()
            .any(|q| q["tag"] == "models.choose"),
        "nothing is sent"
    );
}
