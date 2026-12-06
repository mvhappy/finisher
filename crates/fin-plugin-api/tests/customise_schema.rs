//! The customisation schemas (8I plan Task 2; first-class spec §3.5, §3.12, §4.6, §4.7):
//! `settings`, `profiles` and `suggestions` contributions, the layer document and the project
//! file, and the checks validation runs on them once a host consumes the kinds.

use crate::support;

use fin_plugin_api::customise::{CustomiseDoc, ProjectCustomise};
use fin_plugin_api::features::Feature;
use fin_plugin_api::{
    ContributionKind, Invalid, MAX_SETTINGS, MAX_SETTINGS_BYTES, Manifest, SettingContribution,
    SettingScope, SourceClass, ValidateCtx, behaviour_changing_key, settings_worst_case,
};
use serde_json::{Value, json};
use support::{MemFiles, check_with, ctx, fixture, reasons, set};

/// A registry context whose host consumes the three kinds (no host does yet: Tasks 12–14 add
/// their `HOST_FEATURES` rows).
fn consuming() -> ValidateCtx<'static> {
    let mut c = ctx(SourceClass::Registry);
    for k in [
        ContributionKind::Settings,
        ContributionKind::Profiles,
        ContributionKind::Suggestions,
    ] {
        c.features.insert(Feature::Kind(k).id());
    }
    c
}

/// Every fixture file, with an `en` catalogue holding the keys these tests use.
fn files() -> MemFiles {
    let en = json!({
        "style.boldPop": "Bold pop",
        "model.tiny": "Finds things",
        "set.title": "A setting",
        "set.desc": "What it does",
        "prof.title": "Client X",
    });
    MemFiles::full().with("i18n/en.json", en.to_string().as_bytes())
}

/// The content pack fixture with `contributes.<key>` set to `list`.
fn pack(key: &str, list: Value) -> Value {
    set(
        fixture("content-pack"),
        &format!("/contributes/{key}"),
        list,
    )
}

/// `v` validated requiring every kind it contributes (the host consumes kinds added after 1.6,
/// so a manifest using them lists them).
fn check(v: &Value) -> Result<Manifest, Vec<Invalid>> {
    let mut v = v.clone();
    let kinds: Vec<String> = v["contributes"]
        .as_object()
        .unwrap()
        .keys()
        .map(|k| format!("kind:{k}"))
        .collect();
    v["requires"] = json!(kinds);
    check_with(&v, &files(), &consuming())
}

fn errors(v: &Value) -> Vec<Invalid> {
    check(v).err().unwrap_or_default()
}

/// One setting entry of `type` with `extra` fields.
fn setting(key: &str, ty: &str, default: Value, extra: Value) -> Value {
    let mut s = json!({
        "key": key, "type": ty, "default": default,
        "title": "set.title", "description": "set.desc", "scope": ["user"],
    });
    for (k, v) in extra.as_object().unwrap() {
        s[k] = v.clone();
    }
    s
}

fn settings(list: Vec<Value>) -> Value {
    pack("settings", Value::Array(list))
}

#[test]
fn settings_default_must_match_type() {
    let ok = settings(vec![
        setting("loud", "bool", json!(true), json!({})),
        setting("count", "int", json!(3), json!({ "min": 0, "max": 5 })),
        setting(
            "gain",
            "number",
            json!(0.5),
            json!({ "min": -1.5, "max": 1.5 }),
        ),
        setting("label", "string", json!("hi"), json!({ "maxLength": 8 })),
        setting("mode", "enum", json!("b"), json!({ "values": ["a", "b"] })),
    ]);
    let m = check(&ok).unwrap();
    assert_eq!(m.contributes.settings.as_ref().unwrap().len(), 5);
    for (bad, why) in [
        (setting("loud", "bool", json!(1), json!({})), "bool"),
        (setting("count", "int", json!(1.5), json!({})), "int"),
        // Exact past f64's integers: 2^53 + 1 is not rounded down to a bound of 2^53.
        (
            setting("count", "int", json!(9_007_199_254_740_993_u64), json!({})),
            "2^53",
        ),
        (
            setting("count", "int", json!(9), json!({ "max": 5 })),
            "above max",
        ),
        (setting("gain", "number", json!("x"), json!({})), "number"),
        (
            setting("gain", "number", json!(-2), json!({ "min": -1 })),
            "below min",
        ),
        (
            setting("label", "string", json!(1), json!({ "maxLength": 8 })),
            "string",
        ),
        (
            setting(
                "label",
                "string",
                json!("123456789"),
                json!({ "maxLength": 8 }),
            ),
            "long",
        ),
        (
            setting("mode", "enum", json!("c"), json!({ "values": ["a", "b"] })),
            "enum",
        ),
    ] {
        assert_eq!(
            reasons(check(&settings(vec![bad]))),
            ["settingDefault"],
            "{why}"
        );
    }
    // The bounds themselves: in order, on the types they belong to, and each type's own.
    for (bad, why) in [
        (
            setting("count", "int", json!(1), json!({ "min": 5, "max": 1 })),
            "min > max",
        ),
        (
            setting(
                "count",
                "int",
                json!(1),
                json!({ "max": 9_007_199_254_740_992_u64 }),
            ),
            "int bound past 2^53 - 1",
        ),
        (
            setting("loud", "bool", json!(true), json!({ "min": 0 })),
            "min on bool",
        ),
        (
            setting(
                "mode",
                "enum",
                json!("a"),
                json!({ "values": ["a"], "maxLength": 3 }),
            ),
            "maxLength on enum",
        ),
        (
            setting("label", "string", json!(""), json!({})),
            "string without maxLength",
        ),
        (
            setting("label", "string", json!(""), json!({ "maxLength": 1025 })),
            "maxLength over 1024",
        ),
        (
            setting("mode", "enum", json!("a"), json!({})),
            "enum without values",
        ),
        (
            setting("mode", "enum", json!("a"), json!({ "values": ["a", "a"] })),
            "enum value twice",
        ),
        (
            setting("count", "int", json!(1), json!({ "values": ["a"] })),
            "values on int",
        ),
    ] {
        assert_eq!(
            reasons(check(&settings(vec![bad]))),
            ["settingBounds"],
            "{why}"
        );
    }
    // Keys are unique, in the grammar, and title and description are message keys.
    let twice = settings(vec![
        setting("loud", "bool", json!(true), json!({})),
        setting("loud", "bool", json!(false), json!({})),
    ]);
    assert_eq!(reasons(check(&twice)), ["duplicateSetting"]);
    let bad_key = settings(vec![setting("Loud-1", "bool", json!(true), json!({}))]);
    assert_eq!(reasons(check(&bad_key)), ["settingKey"]);
    let no_scope = settings(vec![setting(
        "loud",
        "bool",
        json!(true),
        json!({ "scope": [] }),
    )]);
    assert_eq!(reasons(check(&no_scope)), ["settingScope"]);
    let scope_twice = settings(vec![setting(
        "loud",
        "bool",
        json!(true),
        json!({ "scope": ["user", "user"] }),
    )]);
    assert_eq!(reasons(check(&scope_twice)), ["settingScope"]);
    let untitled = settings(vec![setting(
        "loud",
        "bool",
        json!(true),
        json!({ "title": "set.missing" }),
    )]);
    assert_eq!(reasons(check(&untitled)), ["messageKeyMissing"]);
}

#[test]
fn secret_ref_never_project_scoped() {
    let v = settings(vec![setting(
        "account",
        "secretRef",
        json!("main"),
        json!({ "scope": ["user", "project"] }),
    )]);
    let r = reasons(check(&v));
    assert!(r.contains(&"secretRefProjectScope".to_string()), "{r:?}");
    let errs = errors(&v);
    let e = errs
        .iter()
        .find(|e| e.reason() == Some("secretRefProjectScope"))
        .unwrap();
    assert_eq!(e.path(), Some("/contributes/settings/0/scope"));
    // Any other type may be project-scoped.
    let v = settings(vec![setting(
        "loud",
        "bool",
        json!(true),
        json!({ "scope": ["server", "user", "project"] }),
    )]);
    assert!(check(&v).is_ok());
}

#[test]
fn secret_ref_refused_until_secrets() {
    let v = settings(vec![setting(
        "account",
        "secretRef",
        json!("main"),
        json!({}),
    )]);
    let errs = errors(&v);
    assert_eq!(reasons(check(&v)), ["secretsUnavailable"]);
    assert_eq!(errs[0].path(), Some("/contributes/settings/0/type"));
}

/// `n` string settings of `maxLength` 1024, keys `k0`…
fn strings(n: usize) -> Vec<Value> {
    (0..n)
        .map(|i| {
            setting(
                &format!("k{i}"),
                "string",
                json!(""),
                json!({ "maxLength": 1024 }),
            )
        })
        .collect()
}

#[test]
fn settings_worst_case_fits_64k() {
    // Decision 6: 2 + Σ (escaped key + 3 + worst value) + (n − 1), the 3 being the key's quotes
    // and colon. Ten strings of 1024 are 10 × (2 + 3 + 6 × 1024 + 2) + 2 + 9 = 61 521 bytes; an
    // enum `e` (1 + 3) whose longest value escapes to 4 010 bytes, after one more comma, makes
    // exactly 65 536.
    assert_eq!(MAX_SETTINGS_BYTES, 64 * 1024);
    let at_bound = |value: String| {
        let mut list = strings(10);
        list.push(setting(
            "e",
            "enum",
            json!("a"),
            json!({ "values": ["a", value] }),
        ));
        settings(list)
    };
    let v = at_bound("x".repeat(4008));
    let m = check(&v).unwrap();
    assert_eq!(
        settings_worst_case(m.contributes.settings.as_deref().unwrap()),
        MAX_SETTINGS_BYTES
    );
    // One escaped byte over: a newline escapes to two bytes.
    let v = at_bound(format!("{}\n", "x".repeat(4007)));
    let errs = errors(&v);
    assert_eq!(reasons(check(&v)), ["settingsTooLarge"]);
    assert_eq!(errs[0].path(), Some("/contributes/settings"));
    assert_eq!(errs[0].details["worstCase"], json!(MAX_SETTINGS_BYTES + 1));
    assert_eq!(errs[0].details["max"], json!(MAX_SETTINGS_BYTES));
    // A per-value cap alone does not hold: 64 strings of `maxLength` 1024, each of which could
    // hold 1024 control characters (six bytes escaped), are over however short their defaults.
    assert_eq!(
        reasons(check(&settings(strings(MAX_SETTINGS)))),
        ["settingsTooLarge"]
    );
    // The formula is the serialised length of the worst values: control characters to every
    // `maxLength`, each enum's longest value, the widest numbers and `false`.
    let mut list = strings(3);
    list.push(setting(
        "e",
        "enum",
        json!("a"),
        json!({ "values": ["a", "b\n\"c"] }),
    ));
    list.push(setting("n", "number", json!(0), json!({})));
    list.push(setting("b", "bool", json!(true), json!({})));
    let parsed = check(&settings(list)).unwrap();
    let worst = json!({
        "k0": "\u{1}".repeat(1024),
        "k1": "\u{1}".repeat(1024),
        "k2": "\u{1}".repeat(1024),
        "e": "b\n\"c",
        "n": -1.2345678901234567e-308,
        "b": false,
    });
    assert_eq!(
        settings_worst_case(parsed.contributes.settings.as_deref().unwrap()),
        serde_json::to_string(&worst).unwrap().len()
    );
    for n in [
        json!(-1.2345678901234567e-308),
        json!(-0.000012345678901234567),
        json!(-1.2345678901234567e-6),
        json!(i64::MIN),
        json!(u64::MAX),
        json!(-1.7976931348623157e308),
    ] {
        assert!(serde_json::to_string(&n).unwrap().len() <= 24, "{n}");
    }
    // At most 64 entries, whatever their size.
    let many: Vec<Value> = (0..=MAX_SETTINGS)
        .map(|i| setting(&format!("b{i}"), "bool", json!(true), json!({})))
        .collect();
    assert_eq!(reasons(check(&settings(many))), ["settingsTooMany"]);
    // The other types' worst values: int and number 24 bytes, bool 5.
    let parse = |list: Vec<Value>| -> Vec<SettingContribution> {
        serde_json::from_value(Value::Array(list)).unwrap()
    };
    let one = parse(vec![setting("b", "bool", json!(true), json!({}))]);
    assert_eq!(settings_worst_case(&one), 2 + 3 + 1 + 5);
    let two = parse(vec![
        setting("i", "int", json!(1), json!({})),
        setting("n", "number", json!(1), json!({})),
    ]);
    assert_eq!(settings_worst_case(&two), 2 + 2 * (3 + 1 + 24) + 1);
    assert_eq!(settings_worst_case(&[]), 2);
}

#[test]
fn workspace_scope_reads_as_server() {
    let s: SettingContribution = serde_json::from_value(setting(
        "loud",
        "bool",
        json!(true),
        json!({ "scope": ["workspace", "user"] }),
    ))
    .unwrap();
    assert_eq!(s.scope, [SettingScope::Server, SettingScope::User]);
    assert_eq!(
        serde_json::to_value(&s).unwrap()["scope"],
        json!(["server", "user"])
    );
    assert!(!s.agent_visible);
}

/// The content pack fixture with one profile.
fn profile(extra: Value) -> Value {
    let mut p = json!({ "name": "client-x", "title": "prof.title" });
    for (k, v) in extra.as_object().unwrap() {
        p[k] = v.clone();
    }
    pack("profiles", json!([p]))
}

fn suggestion(extra: Value) -> Value {
    let mut p = json!({ "title": "prof.title" });
    for (k, v) in extra.as_object().unwrap() {
        p[k] = v.clone();
    }
    pack("suggestions", json!([p]))
}

#[test]
fn profile_values_kernel_class_v_only() {
    let ok = profile(json!({
        "values": {
            "defaults.export.template": "@acme/brand:client-x-9x16",
            "ui.theme": "@acme/brand:dark",
            "defaults.provider.transcribe:en": "@acme/asr:fast",
        },
        "names": { "captionStyle": { "default": "@acme/brand:lower-third" } },
        "plugins": { "only": ["@finisher/*", "@acme/*"] },
    }));
    check(&ok).unwrap();
    // The same rules hold for profiles and suggestions.
    for make in [profile as fn(Value) -> Value, suggestion] {
        let r = |extra: Value| reasons(check(&make(extra)));
        assert_eq!(
            r(json!({ "values": { "no.such": "x" } })),
            ["customiseValueKey"]
        );
        assert_eq!(
            r(json!({ "values": { "defaults.provider.fly": "@a/b:c" } })),
            ["customiseValueKey"]
        );
        assert_eq!(
            r(json!({ "values": { "defaults.export.template": "./reel.json" } })),
            ["customiseValue"]
        );
        assert_eq!(
            r(json!({ "names": { "brush": { "x": "@a/b:c" } } })),
            ["customiseNameKind"]
        );
        assert_eq!(
            r(json!({ "names": { "captionStyle": { "x": "bold" } } })),
            ["customiseName"]
        );
        // A pack's own settings are defaults, not profile values: by qualified key (below); its
        // bare key is read as a kernel key, here none.
        let own = set(
            make(json!({ "values": { "loud": false } })),
            "/contributes/settings",
            json!([setting("loud", "bool", json!(true), json!({}))]),
        );
        assert_eq!(reasons(check(&own)), ["customiseValueKey"]);
        // A bare key is a kernel key, not the pack's setting of that name.
        let kernel = set(
            make(json!({ "values": { "ui.theme": "@acme/brand:dark" } })),
            "/contributes/settings",
            json!([setting("ui.theme", "bool", json!(true), json!({}))]),
        );
        assert!(reasons(check(&kernel)).is_empty());
        let qualified = set(
            make(json!({ "values": { "@acme/caption-pack:loud": false } })),
            "/contributes/settings",
            json!([setting("loud", "bool", json!(true), json!({}))]),
        );
        assert_eq!(reasons(check(&qualified)), ["ownSettingKey"]);
    }
    let errs = errors(&profile(
        json!({ "values": { "defaults.export.template": "./a.json" } }),
    ));
    assert_eq!(
        errs[0].path(),
        Some("/contributes/profiles/0/values/defaults.export.template")
    );
    assert_eq!(errs[0].details["problem"], json!("path"));
    // Profiles are named once in a pack, by a content name.
    let twice = pack(
        "profiles",
        json!([
            { "name": "a", "title": "prof.title" },
            { "name": "a", "title": "prof.title" },
        ]),
    );
    assert_eq!(reasons(check(&twice)), ["duplicateProfile"]);
    assert_eq!(
        reasons(check(&profile(json!({ "name": "Client X" })))),
        ["profileName"]
    );
    assert_eq!(
        reasons(check(&profile(json!({ "title": "prof.missing" })))),
        ["messageKeyMissing"]
    );
}

#[test]
fn profile_cannot_set_profiles_active() {
    for make in [profile as fn(Value) -> Value, suggestion] {
        let v = make(json!({ "values": { "profiles.active": ["@acme/brand:client-x"] } }));
        assert_eq!(reasons(check(&v)), ["profilesActive"]);
    }
}

#[test]
fn plugins_only_and_except_exclusive() {
    let r = |plugins: Value| reasons(check(&profile(json!({ "plugins": plugins }))));
    assert!(r(json!({ "only": ["@acme/*", "@acme/looks"] })).is_empty());
    assert!(r(json!({ "except": ["@other/tools"] })).is_empty());
    assert_eq!(
        r(json!({ "only": ["@acme/*"], "except": ["@other/*"] })),
        ["pluginFilter"]
    );
    assert_eq!(r(json!({})), ["pluginFilter"]);
    for bad in ["*", "acme/*", "@acme/*/x", "@acme/lo*", "@Acme/*"] {
        assert_eq!(r(json!({ "only": [bad] })), ["pluginGlob"], "{bad}");
    }
    // An explicit null is not an absent list.
    assert_eq!(
        r(json!({ "only": null, "except": ["@acme/*"] })),
        ["schema"]
    );
    assert_eq!(
        r(json!({ "except": null, "only": ["@acme/*"] })),
        ["schema"]
    );
}

#[test]
fn project_file_round_trips() {
    let file = json!({
        "plugins": { "recommend": ["@acme/looks"], "disable": ["@other/tools"] },
        "profile": "@acme/brand:client-x",
        "values": { "defaults.captions.style": "@acme/brand:lower-third" },
        "names": { "formatTemplate": { "delivery": "@acme/brand:client-x-9x16" } },
    });
    let p: ProjectCustomise = serde_json::from_value(file.clone()).unwrap();
    assert_eq!(p.profile.as_deref(), Some("@acme/brand:client-x"));
    assert_eq!(serde_json::to_value(&p).unwrap(), file);
    // Every field is optional; an empty file is an empty object.
    let empty: ProjectCustomise = serde_json::from_value(json!({})).unwrap();
    assert_eq!(serde_json::to_value(&empty).unwrap(), json!({}));
    // A layer document has the same `values` and `names`, and `profiles.active`.
    let doc = json!({
        "values": { "ui.theme": "@acme/brand:dark" },
        "names": { "captionStyle": { "default": "@acme/brand:lower-third" } },
        "profiles": { "active": ["@acme/brand:client-x", "@local/user:minimal"] },
    });
    let d: CustomiseDoc = serde_json::from_value(doc.clone()).unwrap();
    assert_eq!(serde_json::to_value(&d).unwrap(), doc);
    let empty: CustomiseDoc = serde_json::from_value(json!({})).unwrap();
    assert_eq!(serde_json::to_value(&empty).unwrap(), json!({}));
    // A key or kind a newer server wrote parses (it is listed `ignored` on read).
    let newer = json!({ "values": { "defaults.later.thing": 1 }, "names": { "brush": {} } });
    assert!(serde_json::from_value::<CustomiseDoc>(newer.clone()).is_ok());
    assert!(serde_json::from_value::<ProjectCustomise>(newer).is_ok());
}

#[test]
fn behaviour_changing_kinds() {
    let kinds: Vec<ContributionKind> = ContributionKind::ALL
        .into_iter()
        .filter(|k| k.behaviour_changing())
        .collect();
    assert_eq!(
        kinds,
        [
            ContributionKind::QaProfiles,
            ContributionKind::UiKeymaps,
            ContributionKind::Profiles,
            ContributionKind::Suggestions,
        ]
    );
    // Agent-facing and behaviour-changing are separate sets.
    assert!(kinds.iter().all(|k| !k.agent_facing()));
    // `workflows` by name until 8L types it.
    assert!(behaviour_changing_key("workflows"));
    for key in ["profiles", "suggestions", "ui.keymaps", "qaProfiles"] {
        assert!(behaviour_changing_key(key), "{key}");
    }
    for key in ["settings", "skills", "ui.themes", "nope"] {
        assert!(!behaviour_changing_key(key), "{key}");
    }
    assert_eq!(ContributionKind::ALL.len(), 45);
    for (k, key) in [
        (ContributionKind::Settings, "settings"),
        (ContributionKind::Profiles, "profiles"),
        (ContributionKind::Suggestions, "suggestions"),
    ] {
        assert_eq!(k.key(), key);
        assert_eq!(ContributionKind::from_key(key), Some(k));
    }
}

/// A personal key (sub-project 9 Task 46, P6) is a person's own: no pack's profile or suggestion
/// carries one, whatever its value.
#[test]
fn a_profile_or_suggestion_never_sets_a_personal_key() {
    for make in [profile as fn(Value) -> Value, suggestion] {
        for values in [
            json!({ "ui.locale": "de" }),
            json!({ "ui.arrangements": { "Edit": {} } }),
        ] {
            let v = make(json!({ "values": values }));
            assert_eq!(reasons(check(&v)), ["personalKey"], "{values}");
        }
    }
}
