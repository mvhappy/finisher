//! The saved-prompt schema in Rust (8J Task 7; agent spec §6.4): every bundled prompt parses,
//! the refusal corpus is refused with finisherd's field and reason, a template names declared
//! parameters only, and the type exports a JSON Schema.

use crate::definitions_corpus;

use definitions_corpus::{Kind, bundled, cases, with_patch};
use fin_plugin_api::canonical_sha256;
use fin_plugin_api::definitions::{SavedPrompt, parse_saved_prompt};
use serde_json::json;

#[test]
fn every_bundled_prompt_parses_in_rust() {
    let prompts = bundled("prompts");
    assert!(!prompts.is_empty());
    for (file, text) in prompts {
        let parsed = parse_saved_prompt(&text).unwrap_or_else(|p| panic!("{file}: {p:?}"));
        assert_eq!(format!("{}.json", parsed.definition.name), file);
        assert_eq!(parsed.sha256, canonical_sha256(&text).unwrap(), "{file}");
        let reordered = definitions_corpus::reversed_keys(&serde_json::from_str(&text).unwrap());
        assert_eq!(
            parse_saved_prompt(&reordered).unwrap().sha256,
            parsed.sha256,
            "{file}"
        );
    }
}

#[test]
fn prompt_corpus_refused_with_its_reason() {
    let mut n = 0;
    for c in cases(Kind::Prompt) {
        let p = parse_saved_prompt(&c.text).expect_err(&c.label);
        assert_eq!(
            (p.field.as_str(), p.reason.as_str()),
            (c.field.as_str(), c.reason.as_str()),
            "{}: {}",
            c.label,
            p.message
        );
        n += 1;
    }
    assert!(n >= 15);
}

#[test]
fn prompt_template_unknown_slot_refused() {
    let p = parse_saved_prompt(&with_patch(
        Kind::Prompt,
        json!({ "template": "Cut {{count}} clips of {{length}}." }),
    ))
    .unwrap_err();
    assert_eq!(
        (p.field.as_str(), p.reason.as_str()),
        ("template", "unknownSlot")
    );
    assert!(p.message.contains("{{length}}"), "{}", p.message);
    // Text that only looks like braces is refused too: templates have no expressions.
    for t in ["{{count + 1}}", "{{count}", "{{}}", "a {{ b"] {
        let p =
            parse_saved_prompt(&with_patch(Kind::Prompt, json!({ "template": t }))).unwrap_err();
        assert_eq!(p.field, "template", "{t}");
    }
    // A single `{` or `}` is text.
    parse_saved_prompt(&with_patch(
        Kind::Prompt,
        json!({ "template": "{a} {{count}} {{topic}} }" }),
    ))
    .unwrap();
}

#[test]
fn prompt_template_expansion_capped() {
    // A string slot can add its longest value: a template that could expand past the agent's
    // text limit is refused at load, never at a run.
    let slots = "{{topic}}".repeat(101);
    let p = parse_saved_prompt(&with_patch(
        Kind::Prompt,
        json!({ "template": slots, "params": [{ "name": "topic", "type": "string" }] }),
    ))
    .unwrap_err();
    assert_eq!(
        (p.field.as_str(), p.reason.as_str()),
        ("template", "expandsTooLong")
    );
    // The words name the prompt, as the server's refusal did before the move.
    assert!(p.message.contains("prompt make-shorts"), "{}", p.message);
}

#[test]
fn prompt_defaults_coerce_as_a_run_does() {
    // An int may arrive as digits, an enum's or string's default as a number.
    let ok = [
        json!([{ "name": "n", "type": "int", "default": "7" }]),
        json!([{ "name": "n", "type": "enum", "values": ["5"], "default": 5 }]),
        json!([{ "name": "n", "type": "string", "default": 12 }]),
    ];
    for params in ok {
        parse_saved_prompt(&with_patch(
            Kind::Prompt,
            json!({ "template": "{{n}}", "params": params }),
        ))
        .unwrap();
    }
}

#[test]
fn prompt_schema_exports_json_schema() {
    let v = serde_json::to_value(schemars::schema_for!(SavedPrompt)).unwrap();
    assert_eq!(v["additionalProperties"], false);
    for k in [
        "name", "title", "role", "mode", "template", "params", "budget",
    ] {
        assert!(v["properties"].get(k).is_some(), "{k}");
    }
    assert_eq!(v["properties"]["template"]["maxLength"], 20_000);
}
