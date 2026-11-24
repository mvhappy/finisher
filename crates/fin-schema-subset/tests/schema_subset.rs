//! The command argument schema subset (8B plan Decision 13): exactly the listed keywords,
//! `additionalProperties: false` at every object, and a linear-time `pattern`.

use std::time::{Duration, Instant};

use fin_schema_subset::{CompiledArgs, SchemaSubset, validate_args};
use serde_json::{Value, json};

fn schema(v: Value) -> SchemaSubset {
    serde_json::from_value(v).unwrap()
}

/// The top-level object schema with one property `x` of schema `prop`.
fn one(prop: Value) -> SchemaSubset {
    schema(json!({
        "type": "object",
        "properties": { "x": prop },
        "additionalProperties": false
    }))
}

/// The problems' `(path, reason)`, or none.
fn problems(s: &SchemaSubset, args: Value) -> Vec<(String, String)> {
    match validate_args(s, &args) {
        Ok(()) => Vec::new(),
        Err(p) => p.into_iter().map(|p| (p.path, p.reason)).collect(),
    }
}

fn reasons(s: &SchemaSubset, args: Value) -> Vec<String> {
    problems(s, args).into_iter().map(|(_, r)| r).collect()
}

#[test]
fn validate_args_table() {
    let none: &[&str] = &[];
    // (property schema, value of `x`, expected reasons)
    let table: Vec<(Value, Value, &[&str])> = vec![
        (json!({ "type": "string" }), json!("a"), none),
        (json!({ "type": "string" }), json!(1), &["type"]),
        (json!({ "type": "number" }), json!(1.5), none),
        (json!({ "type": "number" }), json!(2), none),
        (json!({ "type": "number" }), json!("1"), &["type"]),
        (json!({ "type": "integer" }), json!(2), none),
        (json!({ "type": "integer" }), json!(2.0), none),
        (json!({ "type": "integer" }), json!(2.5), &["type"]),
        (json!({ "type": "boolean" }), json!(true), none),
        (json!({ "type": "boolean" }), json!(null), &["type"]),
        (
            json!({ "type": "string", "enum": ["a", "b"] }),
            json!("b"),
            none,
        ),
        (
            json!({ "type": "string", "enum": ["a", "b"] }),
            json!("c"),
            &["enum"],
        ),
        (json!({ "type": "integer", "enum": [1, 2] }), json!(2), none),
        (
            json!({ "type": "string", "const": "on" }),
            json!("on"),
            none,
        ),
        (
            json!({ "type": "string", "const": "on" }),
            json!("off"),
            &["const"],
        ),
        (
            json!({ "type": "number", "minimum": 0, "maximum": 1 }),
            json!(0),
            none,
        ),
        (
            json!({ "type": "number", "minimum": 0, "maximum": 1 }),
            json!(1),
            none,
        ),
        (
            json!({ "type": "number", "minimum": 0 }),
            json!(-0.1),
            &["minimum"],
        ),
        (
            json!({ "type": "number", "maximum": 1 }),
            json!(1.1),
            &["maximum"],
        ),
        (
            json!({ "type": "integer", "minimum": -40, "maximum": 0 }),
            json!(-41),
            &["minimum"],
        ),
        (
            json!({ "type": "string", "minLength": 2 }),
            json!("é"),
            &["minLength"],
        ),
        (
            json!({ "type": "string", "minLength": 2 }),
            json!("éé"),
            none,
        ),
        (
            json!({ "type": "string", "maxLength": 2 }),
            json!("abc"),
            &["maxLength"],
        ),
        (
            json!({ "type": "string", "pattern": "^[a-z]+$" }),
            json!("abc"),
            none,
        ),
        (
            json!({ "type": "string", "pattern": "^[a-z]+$" }),
            json!("ab1"),
            &["pattern"],
        ),
        // `pattern` is unanchored, as JSON Schema says.
        (
            json!({ "type": "string", "pattern": "[0-9]" }),
            json!("ab1c"),
            none,
        ),
        (
            json!({ "type": "array", "items": { "type": "string" } }),
            json!(["a", "b"]),
            none,
        ),
        (
            json!({ "type": "array", "items": { "type": "string" } }),
            json!(["a", 1]),
            &["type"],
        ),
        (
            json!({ "type": "array", "items": { "type": "string" }, "minItems": 1 }),
            json!([]),
            &["minItems"],
        ),
        (
            json!({ "type": "array", "items": { "type": "string" }, "maxItems": 1 }),
            json!(["a", "b"]),
            &["maxItems"],
        ),
        (
            json!({ "type": "array", "items": { "type": "string" } }),
            json!("a"),
            &["type"],
        ),
        (
            json!({ "type": "object", "properties": { "y": { "type": "integer" } }, "required": ["y"], "additionalProperties": false }),
            json!({ "y": 1 }),
            none,
        ),
        (
            json!({ "type": "object", "properties": { "y": { "type": "integer" } }, "required": ["y"], "additionalProperties": false }),
            json!({}),
            &["required"],
        ),
        (
            json!({ "type": "object", "properties": { "y": { "type": "integer" } }, "additionalProperties": false }),
            json!({ "z": 1 }),
            &["additionalProperties"],
        ),
        (
            json!({ "type": "string", "description": "arg.x" }),
            json!("a"),
            none,
        ),
    ];
    for (prop, x, want) in table {
        let s = one(prop.clone());
        let got = reasons(&s, json!({ "x": x }));
        assert_eq!(got, want, "{prop} against {x}");
    }
}

#[test]
fn problems_carry_paths_and_every_problem_is_reported() {
    let s = schema(json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "minLength": 1 },
            "tags": { "type": "array", "items": { "type": "string", "maxLength": 3 } },
            "opts": {
                "type": "object",
                "properties": { "fast": { "type": "boolean" } },
                "required": ["fast"],
                "additionalProperties": false
            }
        },
        "required": ["name"],
        "additionalProperties": false
    }));
    assert_eq!(problems(&s, json!({ "name": "a" })), []);
    let got = problems(
        &s,
        json!({ "tags": ["ok", "toolong"], "opts": { "slow": 1 }, "extra/key~": 0 }),
    );
    let want: Vec<(String, String)> = [
        ("", "required"),
        ("/extra~1key~0", "additionalProperties"),
        ("/opts", "required"),
        ("/opts/slow", "additionalProperties"),
        ("/tags/1", "maxLength"),
    ]
    .iter()
    .map(|(p, r)| (p.to_string(), r.to_string()))
    .collect();
    assert_eq!(got, want);
    // Arguments that are not an object.
    assert_eq!(reasons(&s, json!([1])), ["type"]);
    let p = validate_args(&s, &json!({})).unwrap_err();
    assert!(p[0].message.contains("name"), "{}", p[0].message);
}

/// The schema check's `(at, problem)`, or `None` when the schema is in the subset.
fn refusal(v: Value) -> Option<(String, String)> {
    schema(v).check().err().map(|e| (e.at, e.problem))
}

#[test]
fn schema_outside_subset_refused() {
    let obj = |props: Value| json!({ "type": "object", "properties": props, "additionalProperties": false });
    assert_eq!(refusal(obj(json!({}))), None);
    assert_eq!(
        refusal(json!({ "type": "object", "additionalProperties": false })),
        None
    );
    let cases: Vec<(Value, &str, &str)> = vec![
        (
            obj(json!({ "x": { "$ref": "#/defs/x" } })),
            "/properties/x/$ref",
            "keyword",
        ),
        (
            obj(json!({ "x": { "type": "string", "format": "email" } })),
            "/properties/x/format",
            "keyword",
        ),
        (
            json!({ "type": "object", "oneOf": [], "properties": {}, "additionalProperties": false }),
            "/oneOf",
            "keyword",
        ),
        (
            obj(json!({ "x": { "anyOf": [] } })),
            "/properties/x/anyOf",
            "keyword",
        ),
        (
            obj(json!({ "x": { "type": "string", "default": "a" } })),
            "/properties/x/default",
            "keyword",
        ),
        (
            json!({ "type": "object", "properties": {} }),
            "",
            "additionalProperties",
        ),
        (
            json!({ "type": "object", "properties": {}, "additionalProperties": true }),
            "/additionalProperties",
            "additionalProperties",
        ),
        (
            obj(json!({ "x": { "type": "object", "properties": {} } })),
            "/properties/x",
            "additionalProperties",
        ),
        (json!({ "type": "string" }), "/type", "topType"),
        (
            json!({ "properties": {}, "additionalProperties": false }),
            "",
            "type",
        ),
        (
            obj(json!({ "x": { "type": "null" } })),
            "/properties/x/type",
            "type",
        ),
        (
            obj(json!({ "x": { "type": ["string", "null"] } })),
            "/properties/x/type",
            "type",
        ),
        (
            obj(json!({ "x": { "type": "number", "pattern": "a" } })),
            "/properties/x/pattern",
            "keyword",
        ),
        (
            obj(json!({ "x": { "type": "string", "minimum": 1 } })),
            "/properties/x/minimum",
            "keyword",
        ),
        (
            obj(json!({ "x": { "type": "string", "pattern": "(" } })),
            "/properties/x/pattern",
            "pattern",
        ),
        (
            obj(json!({ "x": { "type": "string", "pattern": "(?=a)" } })),
            "/properties/x/pattern",
            "pattern",
        ),
        (
            obj(json!({ "x": { "type": "string", "pattern": "(a)\\1" } })),
            "/properties/x/pattern",
            "pattern",
        ),
        (
            obj(json!({ "x": { "type": "string", "minLength": -1 } })),
            "/properties/x/minLength",
            "bound",
        ),
        (
            obj(json!({ "x": { "type": "string", "minLength": 3, "maxLength": 2 } })),
            "/properties/x",
            "bound",
        ),
        (
            obj(json!({ "x": { "type": "number", "minimum": 3, "maximum": 2 } })),
            "/properties/x",
            "bound",
        ),
        (
            obj(json!({ "x": { "type": "number", "minimum": "1" } })),
            "/properties/x/minimum",
            "bound",
        ),
        (
            obj(json!({ "x": { "type": "array" } })),
            "/properties/x",
            "items",
        ),
        (
            obj(json!({ "x": { "type": "string", "enum": [] } })),
            "/properties/x/enum",
            "enum",
        ),
        (
            obj(json!({ "x": { "type": "string", "enum": [1] } })),
            "/properties/x/enum/0",
            "enum",
        ),
        (
            obj(json!({ "x": { "type": "string", "const": 1 } })),
            "/properties/x/const",
            "const",
        ),
        (
            obj(json!({ "x": { "type": "string", "description": 1 } })),
            "/properties/x/description",
            "description",
        ),
        (
            obj(json!({ "x": { "type": "string", "description": "Not a key" } })),
            "/properties/x/description",
            "description",
        ),
        (
            json!({ "type": "object", "properties": {}, "required": ["y"], "additionalProperties": false }),
            "/required/0",
            "required",
        ),
        (
            json!({ "type": "object", "properties": { "y": { "type": "string" } }, "required": ["y", "y"], "additionalProperties": false }),
            "/required/1",
            "required",
        ),
        (json!("object"), "", "type"),
    ];
    for (v, at, problem) in cases {
        assert_eq!(
            refusal(v.clone()),
            Some((at.to_string(), problem.to_string())),
            "{v}"
        );
    }
    // A schema outside the subset never validates arguments.
    let s = schema(json!({ "type": "object", "properties": {} }));
    assert_eq!(reasons(&s, json!({})), ["schema"]);
}

#[test]
fn nesting_is_bounded() {
    let mut v = json!({ "type": "string" });
    for _ in 0..40 {
        v = json!({ "type": "array", "items": v });
    }
    let v = json!({ "type": "object", "properties": { "x": v }, "additionalProperties": false });
    let (_, problem) = refusal(v).unwrap();
    assert_eq!(problem, "depth");
}

#[test]
fn catastrophic_regex_is_still_linear() {
    let s = one(json!({ "type": "string", "pattern": "(a+)+$" }));
    let input = format!("{}!", "a".repeat(100_000));
    let t = Instant::now();
    assert_eq!(reasons(&s, json!({ "x": input })), ["pattern"]);
    let nested = one(json!({ "type": "string", "pattern": "^(a|a?)+$" }));
    assert_eq!(
        reasons(&nested, json!({ "x": format!("{}b", "a".repeat(100_000)) })),
        ["pattern"]
    );
    assert!(
        t.elapsed() < Duration::from_secs(2),
        "took {:?}",
        t.elapsed()
    );
}

#[test]
fn schema_round_trips_unchanged() {
    let v = json!({
        "type": "object",
        "properties": { "x": { "type": "string", "pattern": "^a", "description": "arg.x" } },
        "required": ["x"],
        "additionalProperties": false
    });
    let s = schema(v.clone());
    assert_eq!(serde_json::to_value(&s).unwrap(), v);
    assert_eq!(s.check(), Ok(()));
}

/// An object schema with `n` string properties of pattern `p`.
fn many_patterns(n: usize, p: &str) -> SchemaSubset {
    let props: serde_json::Map<String, Value> = (0..n)
        .map(|i| (format!("p{i}"), json!({ "type": "string", "pattern": p })))
        .collect();
    schema(json!({ "type": "object", "properties": props, "additionalProperties": false }))
}

#[test]
fn pattern_budget_is_bounded() {
    // 64 small patterns are fine; the 65th is refused.
    assert_eq!(many_patterns(64, "^[a-z]{1,8}$").check(), Ok(()));
    let t = Instant::now();
    let e = many_patterns(65, "^[a-z]{1,8}$").check().unwrap_err();
    assert_eq!(e.problem, "budget", "{e:?}");
    // The reviewer's probe: 2,000 × `.{1000}` is refused quickly.
    let e = many_patterns(2000, ".{1000}").check().unwrap_err();
    assert!(e.problem == "budget" || e.problem == "pattern", "{e:?}");
    let e = many_patterns(2000, "[a-z]{200}").check().unwrap_err();
    assert!(e.problem == "budget" || e.problem == "pattern", "{e:?}");
    assert!(
        t.elapsed() < Duration::from_secs(2),
        "took {:?}",
        t.elapsed()
    );
    // One large pattern is refused by the per-pattern limit.
    let e = many_patterns(1, ".{1000}").check().unwrap_err();
    assert_eq!(e.problem, "pattern", "{e:?}");
    // Patterns each under the per-pattern limit but too large together hit the total cap.
    assert_eq!(many_patterns(1, "a{2000}").check(), Ok(()));
    let e = many_patterns(64, "a{2000}").check().unwrap_err();
    assert_eq!(e.problem, "budget", "{e:?}");
}

#[test]
fn compiled_args_are_reusable() {
    let s = one(json!({ "type": "string", "pattern": "^[a-z]+$" }));
    let c = CompiledArgs::new(&s).unwrap();
    for _ in 0..3 {
        assert!(c.validate(&json!({ "x": "abc" })).is_ok());
        assert_eq!(
            c.validate(&json!({ "x": "ab1" })).unwrap_err()[0].reason,
            "pattern"
        );
    }
    assert!(CompiledArgs::new(&schema(json!({ "type": "string" }))).is_err());
}

#[test]
fn unicode_shorthand_classes_refused() {
    for p in [
        "^\\d+$",
        "\\D",
        "^\\w{1,40}$",
        "\\W",
        "\\s",
        "\\S",
        "\\bx\\b",
        "\\B",
        "[\\d]",
        "\\pL",
        "\\p{Greek}",
    ] {
        let (at, problem) = refusal(json!({
            "type": "object",
            "properties": { "x": { "type": "string", "pattern": p } },
            "additionalProperties": false
        }))
        .unwrap_or_else(|| panic!("{p} accepted"));
        assert_eq!(
            (at.as_str(), problem.as_str()),
            ("/properties/x/pattern", "pattern"),
            "{p}"
        );
        let e = one(json!({ "type": "string", "pattern": p }))
            .check()
            .unwrap_err();
        assert!(e.message.contains("[0-9]"), "{}", e.message);
    }
    // An escaped backslash before a letter is a literal, not a class.
    let s = one(json!({ "type": "string", "pattern": "^a\\\\d$" }));
    assert_eq!(s.check(), Ok(()));
    assert_eq!(reasons(&s, json!({ "x": "a\\d" })), Vec::<String>::new());
    // Explicit ASCII classes do not match other scripts' digits.
    let s = one(json!({ "type": "string", "pattern": "^[0-9]+$" }));
    assert_eq!(reasons(&s, json!({ "x": "٣" })), ["pattern"]);
}

#[test]
fn integer_bounds_are_exact() {
    let s = one(json!({ "type": "integer", "maximum": 9007199254740992u64 }));
    assert_eq!(
        reasons(&s, json!({ "x": 9007199254740993u64 })),
        ["maximum"]
    );
    assert_eq!(
        reasons(&s, json!({ "x": 9007199254740992u64 })),
        Vec::<String>::new()
    );
    let s = one(json!({ "type": "integer", "minimum": -9007199254740992i64 }));
    assert_eq!(
        reasons(&s, json!({ "x": -9007199254740993i64 })),
        ["minimum"]
    );
    let s = one(json!({ "type": "integer", "maximum": u64::MAX }));
    assert_eq!(reasons(&s, json!({ "x": u64::MAX })), Vec::<String>::new());
    assert_eq!(reasons(&s, json!({ "x": -1 })), Vec::<String>::new());
    // Non-integers still compare as numbers.
    let s = one(json!({ "type": "number", "minimum": 0.5, "maximum": 2 }));
    assert_eq!(reasons(&s, json!({ "x": 0.4 })), ["minimum"]);
    assert_eq!(reasons(&s, json!({ "x": 2.5 })), ["maximum"]);
    assert_eq!(reasons(&s, json!({ "x": 1 })), Vec::<String>::new());
    // Exact for enum and const too.
    let s = one(json!({ "type": "integer", "enum": [9007199254740992u64] }));
    assert_eq!(reasons(&s, json!({ "x": 9007199254740993u64 })), ["enum"]);
    // Schema bounds compare exactly.
    let (_, problem) = refusal(json!({
        "type": "object",
        "properties": { "x": { "type": "integer", "minimum": 9007199254740993u64, "maximum": 9007199254740992u64 } },
        "additionalProperties": false
    }))
    .unwrap();
    assert_eq!(problem, "bound");
}

#[test]
fn const_outside_enum_refused() {
    let (at, problem) = refusal(json!({
        "type": "object",
        "properties": { "x": { "type": "string", "enum": ["a", "b"], "const": "c" } },
        "additionalProperties": false
    }))
    .unwrap();
    assert_eq!(
        (at.as_str(), problem.as_str()),
        ("/properties/x/const", "const")
    );
    assert_eq!(
        one(json!({ "type": "string", "enum": ["a", "b"], "const": "a" })).check(),
        Ok(())
    );
}

#[test]
fn a_pinned_schema_replays_without_the_compile_budget() {
    // Audit PLUG-8: budgets are checked once, when a schema is pinned (`plugin.pin`, install);
    // replay compiles a pinned schema with none, so whether a project replays never depends on
    // the automaton sizes of the regex engine it was built with.
    let cases = [
        (
            many_patterns(65, "^[a-z]{1,8}$"),
            "budget",
            "ABC",
            "abc".to_string(),
        ),
        (
            many_patterns(1, ".{1000}"),
            "pattern",
            "short",
            "x".repeat(1000),
        ),
        (
            many_patterns(64, "a{2000}"),
            "budget",
            "b",
            "a".repeat(2000),
        ),
    ];
    for (s, problem, bad, good) in cases {
        assert_eq!(s.check().unwrap_err().problem, problem);
        assert!(CompiledArgs::new(&s).is_err());
        assert_eq!(s.check_pinned(), Ok(()));
        let c = CompiledArgs::pinned(&s).unwrap();
        assert_eq!(c.validate(&json!({ "p0": good })), Ok(()));
        let e = c.validate(&json!({ "p0": bad })).unwrap_err();
        assert_eq!(
            (e[0].path.as_str(), e[0].reason.as_str()),
            ("/p0", "pattern")
        );
    }
    // Everything else is checked as at pin: the subset, and the syntax of a pattern.
    for s in [
        one(json!({ "type": "string", "format": "email" })),
        one(json!({ "type": "string", "pattern": "\\d+" })),
        one(json!({ "type": "string", "pattern": "(" })),
        one(json!({ "type": "string", "pattern": "a".repeat(1025) })),
    ] {
        assert_eq!(s.check_pinned(), s.check(), "{:?}", s.as_value());
        assert!(CompiledArgs::pinned(&s).is_err());
    }
}

#[test]
fn a_pattern_has_a_size_limit_of_its_own() {
    // Review of PLUG-8: replay compiles a pinned schema with no budget, so nested repetitions
    // such as this one built a 270 MB automaton. The limit that remains is read from the
    // pattern's syntax alone (repetitions multiplied out), so it does not depend on the regex
    // engine's version, and it applies at pin and replay alike.
    let t = Instant::now();
    for p in [
        "(?:(?:a{1000}){1000}){4}",
        "(?:[a-z]{500}){500}",
        ".{100000}",
    ] {
        let s = one(json!({ "type": "string", "pattern": p }));
        let e = s.check_pinned().unwrap_err();
        assert_eq!(e.problem, "pattern", "{p}: {e:?}");
        assert!(e.message.contains("expands"), "{p}: {e:?}");
        assert_eq!(s.check().unwrap_err().problem, "pattern", "{p}");
        assert!(CompiledArgs::pinned(&s).is_err());
    }
    assert!(
        t.elapsed() < Duration::from_secs(2),
        "took {:?}",
        t.elapsed()
    );
    // Patterns a pin may admit stay well inside it.
    for p in ["a{4000}", ".{1000}", "^[a-z]{1,8}$", "(?:ab|cd){1,100}"] {
        let s = one(json!({ "type": "string", "pattern": p }));
        assert_eq!(s.check_pinned(), Ok(()), "{p}");
    }
}

/// An object schema whose `items` are records `{n: integer}`, for many problems at once.
fn records() -> CompiledArgs {
    CompiledArgs::new(&schema(json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "items": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": { "n": { "type": "integer", "enum": [1, 2] } }
                }
            }
        }
    })))
    .unwrap()
}

#[test]
fn validate_capped_stops_at_the_cap() {
    let c = records();
    // Under the cap: the same problems as `validate`, not truncated.
    let v = json!({ "items": [{ "n": "a" }, { "n": 3 }, { "m": 1 }] });
    let (found, truncated) = c.validate_capped(&v, 16);
    assert!(!truncated);
    assert_eq!(found, c.validate(&v).unwrap_err());
    assert_eq!(
        c.validate_capped(&json!({ "items": [] }), 16),
        (Vec::new(), false)
    );
    // Exactly at the cap: nothing more was found.
    let three = json!({ "items": [{ "n": 3 }, { "n": 3 }, { "n": 3 }] });
    let (found, truncated) = c.validate_capped(&three, 3);
    assert_eq!((found.len(), truncated), (3, false));
    // Over it: `max` problems, sorted by path, and `truncated`.
    let many = json!({ "items": vec![json!({ "n": "x" }); 1000] });
    let (found, truncated) = c.validate_capped(&many, 16);
    assert!(truncated);
    assert_eq!(found.len(), 16);
    assert!(
        found.windows(2).all(|w| w[0].path <= w[1].path),
        "{found:?}"
    );
    assert!(found.iter().all(|p| p.reason == "type"));
    // `validate` still reports every one.
    assert_eq!(c.validate(&many).unwrap_err().len(), 1000);
}

#[test]
fn validate_capped_keeps_messages_short() {
    let c = records();
    let huge = "q".repeat(1 << 20);
    let s = one(json!({ "type": "string", "enum": ["a"] }));
    let c2 = CompiledArgs::new(&s).unwrap();
    let (found, _) = c2.validate_capped(&json!({ "x": huge }), 16);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].reason, "enum");
    assert!(found[0].message.len() < 512, "{}", found[0].message.len());
    // `validate` is unchanged: its message names the value.
    assert!(
        c2.validate(&json!({ "x": huge })).unwrap_err()[0]
            .message
            .contains(&huge)
    );
    // An enum over records: the offending value is cut too.
    let (found, _) = c.validate_capped(&json!({ "items": [{ "n": 3 }] }), 16);
    assert_eq!(found[0].reason, "enum");
}

#[test]
fn validate_capped_is_bounded_on_large_valid_input() {
    // A valid array of a million items under a 128 KiB property name: no path is built for an
    // item that passes (before: the full parent path per item, ~122 GiB of copying).
    let name = "n".repeat(128 * 1024);
    let s = schema(json!({
        "type": "object",
        "additionalProperties": false,
        "properties": { name.clone(): { "type": "array", "items": { "type": "integer" } } }
    }));
    let c = CompiledArgs::new(&s).unwrap();
    let mut v = json!({});
    v[name.as_str()] = json!(vec![1; 1_000_000]);
    let t = Instant::now();
    assert_eq!(c.validate_capped(&v, 16), (Vec::new(), false));
    assert!(
        t.elapsed() < Duration::from_secs(5),
        "took {:?}",
        t.elapsed()
    );
}

#[test]
fn validate_capped_stops_early_in_a_wide_object() {
    let c = CompiledArgs::new(&one(json!({ "type": "integer" }))).unwrap();
    let wide: serde_json::Map<String, Value> =
        (0..500_000).map(|i| (format!("k{i}"), json!(i))).collect();
    let v = Value::Object(wide);
    let t = Instant::now();
    let (found, truncated) = c.validate_capped(&v, 16);
    assert!(
        t.elapsed() < Duration::from_secs(5),
        "took {:?}",
        t.elapsed()
    );
    assert!(truncated);
    assert_eq!(found.len(), 16);
    assert!(found.iter().all(|p| p.reason == "additionalProperties"));
    assert!(
        found.windows(2).all(|w| w[0].path <= w[1].path),
        "{found:?}"
    );
}

#[test]
fn validate_capped_paths_and_messages_are_bounded() {
    use fin_schema_subset::CAPPED_PATH_BYTES;
    let c = CompiledArgs::new(&one(json!({ "type": "integer" }))).unwrap();
    // A long rejected key: its path is cut to the cap, its message to a short quote.
    let key = "k/~".repeat(400_000);
    let mut v = json!({});
    v[key.as_str()] = json!(1);
    let (found, _) = c.validate_capped(&v, 16);
    assert_eq!(found.len(), 1);
    assert!(
        found[0].path.len() <= CAPPED_PATH_BYTES,
        "{}",
        found[0].path.len()
    );
    assert!(
        found[0].path.starts_with("/k~1~0k~1~0"),
        "{}",
        &found[0].path[..20]
    );
    assert!(found[0].message.len() < 256, "{}", found[0].message.len());
    // The cut never splits a character: `/` then 2-byte `é`s put byte 256 inside one.
    let key = "é".repeat(1000);
    let mut v = json!({});
    v[key.as_str()] = json!(1);
    let (found, _) = c.validate_capped(&v, 16);
    assert_eq!(found[0].path.len(), CAPPED_PATH_BYTES - 1);
    // `validate` keeps the whole path.
    assert_eq!(c.validate(&v).unwrap_err()[0].path, format!("/{key}"));
    // `const` and `required` messages render schema values briefly too.
    let long = "c".repeat(100_000);
    let c2 = CompiledArgs::new(&one(json!({ "type": "string", "const": long }))).unwrap();
    let (found, _) = c2.validate_capped(&json!({ "x": "y" }), 16);
    assert_eq!(found[0].reason, "const");
    assert!(found[0].message.len() < 256, "{}", found[0].message.len());
    assert!(
        c2.validate(&json!({ "x": "y" })).unwrap_err()[0]
            .message
            .contains(&long)
    );
    let name = "r".repeat(100_000);
    let c3 = CompiledArgs::new(&schema(json!({
        "type": "object",
        "additionalProperties": false,
        "required": [name.clone()],
        "properties": { name.clone(): { "type": "integer" } }
    })))
    .unwrap();
    let (found, _) = c3.validate_capped(&json!({}), 16);
    assert_eq!(found[0].reason, "required");
    assert!(found[0].message.len() < 256, "{}", found[0].message.len());
    assert!(
        c3.validate(&json!({})).unwrap_err()[0]
            .message
            .contains(&name)
    );
}
