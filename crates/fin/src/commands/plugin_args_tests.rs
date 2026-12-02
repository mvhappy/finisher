use serde_json::{Value, json};

use super::{kebab, map_args, usage_args};

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "op": { "type": "string", "enum": ["a", "b"] },
            "sleepMs": { "type": "integer" },
            "gain": { "type": "number" },
            "loud": { "type": "boolean" },
            "tags": { "type": "array", "items": { "type": "string" } },
            "frames": { "type": "array", "items": { "type": "integer" } },
            "box": { "type": "object", "properties": {}, "additionalProperties": false },
            "branch": { "type": "string" },
            "dry_run": { "type": "boolean" },
            "a_b": { "type": "string" },
            "aB": { "type": "integer" },
        },
        "required": ["op"],
        "additionalProperties": false,
    })
}

fn map(tokens: &[&str]) -> Result<Value, String> {
    let t: Vec<String> = tokens.iter().map(|s| (*s).to_string()).collect();
    map_args("plugin:@a/b/c", &schema(), &t).map_err(|e| {
        assert_eq!(e.code, "USAGE", "{e:?}");
        e.message
    })
}

#[test]
fn kebab_spells_camel_case() {
    assert_eq!(kebab("sleepMs"), "sleep-ms");
    assert_eq!(kebab("op"), "op");
    assert_eq!(kebab("a_b"), "a-b");
}

#[test]
fn flags_map_by_type() {
    let ok = |t: &[&str], v: Value| assert_eq!(map(t).unwrap(), v, "{t:?}");
    ok(&[], json!({}));
    ok(&["--op", "a"], json!({ "op": "a" }));
    ok(&["--op=b"], json!({ "op": "b" }));
    ok(&["--sleep-ms", "5"], json!({ "sleepMs": 5 }));
    ok(&["--sleepMs", "-5"], json!({ "sleepMs": -5 }));
    ok(&["--gain", "1.5"], json!({ "gain": 1.5 }));
    ok(&["--loud"], json!({ "loud": true }));
    ok(&["--loud=false"], json!({ "loud": false }));
    ok(
        &["--tags", "x", "--tags", "y"],
        json!({ "tags": ["x", "y"] }),
    );
    ok(
        &["--frames", "1", "--frames", "2"],
        json!({ "frames": [1, 2] }),
    );
    ok(
        &["--args-json", r#"{"box":{}}"#, "--op", "a"],
        json!({ "box": {}, "op": "a" }),
    );
    // Two properties with one kebab flag: the first in key order has it (`aB` before `a_b`).
    ok(&["--a-b", "2"], json!({ "aB": 2 }));
    ok(
        &["--args-json", r#"{"branch":"b","a_b":"y"}"#],
        json!({ "branch": "b", "a_b": "y" }),
    );
    // The schema decides nothing else here: an enum miss is the server's to refuse.
    ok(&["--op", "zzz"], json!({ "op": "zzz" }));
}

#[test]
fn bad_command_lines_are_usage() {
    for t in [
        vec!["pos"],
        vec!["--nope", "1"],
        vec!["--op"],
        vec!["--op", "--loud"],
        vec!["--op", "a", "--op", "b"],
        vec!["--sleep-ms", "x"],
        vec!["--sleep-ms", "1.5"],
        vec!["--gain", "x"],
        vec!["--loud=maybe"],
        vec!["--frames", "q"],
        vec!["--box", "{}"],
        vec!["--args-json", "[1]"],
        vec!["--args-json", "{}", "--args-json", "{}"],
        vec!["--op", "a", "--args-json", r#"{"op":"b"}"#],
        vec!["--"],
        // fin's own flag names are never a property's: `branch` goes in --args-json.
        vec!["--branch", "x"],
        vec!["--dry-run"],
        // The second property of one kebab flag has none of its own.
        vec!["--a_b", "x"],
    ] {
        assert!(map(&t).is_err(), "{t:?} was accepted");
    }
}

#[test]
fn usage_line_from_schema() {
    assert_eq!(
        usage_args(&schema()),
        "--op <a|b> [--a-b <integer>] [--frames <integer>…] [--gain <number>] [--loud] \
         [--sleep-ms <integer>] [--tags <string>…] \
         [--args-json '{\"a_b\": …, \"box\": …, \"branch\": …, \"dry_run\": …}']"
    );
}

/// What `fin help @<id>` prints names only properties that are tokens (`[A-Za-z][A-Za-z0-9_]{0,63}`,
/// 8J Task 13): a manifest an older host accepted (or a cached list) may hold a name with a
/// terminal sequence in it, and that name reaches no line of the help.
#[test]
fn fin_help_prints_token_names_only() {
    let hostile = json!({
        "type": "object",
        "properties": {
            "ok": { "type": "string" },
            "\u{1b}[31mred": { "type": "string" },
            "two words": { "type": "boolean" },
            "dir\u{202e}": { "type": "object", "properties": {}, "additionalProperties": false },
            "bell\u{7}": { "type": "array", "items": { "type": "object" } },
            "box": { "type": "object", "properties": {}, "additionalProperties": false },
        },
        "required": ["ok"],
        "additionalProperties": false,
    });
    let usage = usage_args(&hostile);
    assert_eq!(usage, "--ok <string> [--args-json '{\"box\": …}']");
    assert!(
        !usage.chars().any(char::is_control) && !usage.contains('\u{202e}'),
        "{usage:?}"
    );
    // Nor can it be given on the line: the flag is unknown, and the answer names only tokens.
    let tokens = vec!["--two-words".to_string()];
    let err = map_args("plugin:@a/b/c", &hostile, &tokens).unwrap_err();
    assert_eq!(err.code, "USAGE", "{err:?}");
    assert!(!err.message.chars().any(char::is_control), "{err:?}");
}

/// An enum value is shown as the manifest wrote it unless it holds a control, format or
/// separator character: that is written out (`\u{1b}`), never sent to the terminal.
#[test]
fn fin_help_escapes_enum_values_with_unseen_characters() {
    let schema = json!({
        "type": "object",
        "properties": {
            "mode": { "type": "string", "enum": ["a\u{1b}[2J", "b\u{202e}c", "z\u{200b}", "ok", "\u{200d}x"] },
            "odd": { "type": "string", "enum": [{ "k": "v\u{7}" }] },
        },
        "additionalProperties": false,
    });
    let usage = usage_args(&schema);
    assert!(
        !usage.chars().any(fin_plugin_api::forbidden_char),
        "{usage:?}"
    );
    assert!(
        usage.contains("a\\u{1b}[2J|b\\u{202e}c|z\\u{200b}|ok|\u{200d}x"),
        "{usage:?}"
    );
}
