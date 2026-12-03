//! The kernel key table and the alias kinds (first-class spec §4.3, 8I plan Task 1): a closed,
//! sorted table; guarded keys never project-settable; an alias takes the flag of its kind; a
//! closed capability list; `ref` values that are never paths; defaults that type-check.

use std::collections::BTreeSet;

use fin_plugin_api::customise::{
    AliasKind, CAPABILITY_PATTERNS, Capability, KERNEL_KEYS, KEY_NAME_REGEX, KeyDefault, KeyParam,
    KeyValueType, Modality, PrecedenceClass, ValueProblem, alias_kind, check_alias, check_value,
    export, is_key_name, kernel_key,
};
use serde_json::{Value, json};

const NAMES: &str = include_str!("fixtures/customise-names.json");

fn vectors(group: &str, which: &str) -> Vec<String> {
    let doc: Value = serde_json::from_str(NAMES).unwrap();
    doc[group][which]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect()
}

/// A key the table answers for `row`: its name, or for a parameterised row one instance.
fn instance(name: &str, param: Option<KeyParam>) -> String {
    match param {
        None => name.to_string(),
        Some(KeyParam::Capability) => name.replace("<capability>", "transcribe:en"),
    }
}

#[test]
fn key_table_is_closed_and_sorted() {
    let names: Vec<&str> = KERNEL_KEYS.iter().map(|k| k.name).collect();
    assert_eq!(
        names,
        [
            "defaults.agent.role",
            "defaults.captions.style",
            "defaults.export.template",
            "defaults.provider.<capability>",
            "defaults.qa.profile",
            "profiles.active",
            "ui.keymap",
            "ui.layout",
            "ui.theme",
        ]
    );
    let mut sorted = names.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted, names, "sorted by name, each once");
    for k in KERNEL_KEYS {
        match k.param {
            None => assert!(is_key_name(k.name), "{}", k.name),
            Some(KeyParam::Capability) => {
                let prefix = k.name.strip_suffix(".<capability>").expect(k.name);
                assert!(is_key_name(prefix), "{prefix}");
            }
        }
        // Every v1 kernel key is a value (class V); N and A are not keys (§4.3).
        assert_eq!(k.class, PrecedenceClass::V, "{}", k.name);
        assert_eq!(kernel_key(&instance(k.name, k.param)), Some(k));
    }
    // Closed: nothing outside the table, and a parameter only from its closed list.
    for unknown in [
        "defaults.export",
        "defaults.export.templates",
        "defaults.provider",
        "defaults.provider.",
        "defaults.provider.<capability>",
        "defaults.provider.codec:av1",
        "defaults.provider.transcribe:EN",
        "ui.font",
        "plugin.maxClips",
    ] {
        assert_eq!(kernel_key(unknown), None, "{unknown}");
    }
    let row = kernel_key("defaults.provider.generate:image").unwrap();
    assert_eq!(row.name, "defaults.provider.<capability>");
    assert_eq!(kernel_key("defaults.provider.matte"), Some(row));
}

#[test]
fn key_names_follow_the_pattern() {
    for name in vectors("keyNames", "valid") {
        assert!(is_key_name(&name), "{name}");
    }
    for name in vectors("keyNames", "invalid") {
        assert!(!is_key_name(&name), "{name}");
    }
    assert_eq!(
        KEY_NAME_REGEX,
        r"^[a-z][A-Za-z0-9]*(\.[a-z][A-Za-z0-9:-]*)+$"
    );
}

#[test]
fn guarded_keys_are_never_project_settable() {
    for k in KERNEL_KEYS {
        if k.guarded {
            assert!(!k.project_settable, "{} is guarded", k.name);
        }
    }
    let set = |f: fn(&fin_plugin_api::customise::KernelKey) -> bool| -> BTreeSet<&str> {
        KERNEL_KEYS
            .iter()
            .filter(|k| f(k))
            .map(|k| k.name)
            .collect()
    };
    // §4.3's guarded list, as it applies to kernel keys.
    assert_eq!(
        set(|k| k.guarded),
        BTreeSet::from([
            "defaults.agent.role",
            "defaults.provider.<capability>",
            "defaults.qa.profile",
            "profiles.active",
            "ui.keymap",
        ])
    );
    assert_eq!(
        set(|k| k.project_settable),
        BTreeSet::from([
            "defaults.captions.style",
            "defaults.export.template",
            "ui.layout",
            "ui.theme",
        ])
    );
    assert_eq!(
        set(|k| k.agent_visible),
        BTreeSet::from([
            "defaults.captions.style",
            "defaults.export.template",
            "defaults.provider.<capability>",
            "defaults.qa.profile",
        ])
    );
    // A key that names a definition is project-settable only where an alias of that kind is.
    for k in KERNEL_KEYS {
        if let KeyValueType::Ref { of } | KeyValueType::RefList { of } = k.value_type
            && k.project_settable
        {
            assert!(of.project_settable(), "{} refs {of:?}", k.name);
        }
    }
}

#[test]
fn alias_flag_follows_kind() {
    let names: Vec<&str> = AliasKind::ALL.iter().map(|k| k.name()).collect();
    assert_eq!(
        names,
        [
            "captionStyle",
            "formatTemplate",
            "exportPreset",
            "editPreset",
            "theme",
            "layout",
            "role",
            "prompt",
            "skill",
            "rubric",
            "qaProfile",
            "keymap",
            "provider",
            "profile",
        ]
    );
    let settable: BTreeSet<&str> = AliasKind::ALL
        .iter()
        .filter(|k| k.project_settable())
        .map(|k| k.name())
        .collect();
    assert_eq!(
        settable,
        BTreeSet::from([
            "captionStyle",
            "editPreset",
            "exportPreset",
            "formatTemplate",
            "layout",
            "theme",
        ])
    );
    for k in AliasKind::ALL {
        // Every kind that is not project-settable is guarded (§4.3), and only those.
        assert_eq!(k.guarded(), !k.project_settable(), "{k:?}");
        assert_eq!(alias_kind(k.name()), Some(k));
        assert_eq!(serde_json::to_value(k).unwrap(), json!(k.name()));
    }
    // What an agent may see names of (§4.8's `customise.names`): kinds it uses in a command.
    let agent: BTreeSet<&str> = AliasKind::ALL
        .iter()
        .filter(|k| k.agent_visible())
        .map(|k| k.name())
        .collect();
    assert_eq!(
        agent,
        BTreeSet::from([
            "captionStyle",
            "editPreset",
            "exportPreset",
            "formatTemplate"
        ])
    );
    assert_eq!(alias_kind("roles"), None);
    assert_eq!(alias_kind("workflow"), None);

    // An alias: a short name to a definition of its kind, never a path.
    check_alias(
        AliasKind::CaptionStyle,
        "bold",
        &json!("@acme/captions:bold"),
    )
    .unwrap();
    check_alias(AliasKind::Role, "editor", &json!("@acme/agents:editor")).unwrap();
    assert_eq!(
        check_alias(
            AliasKind::CaptionStyle,
            "Bold",
            &json!("@acme/captions:bold")
        ),
        Err(ValueProblem::ShortName)
    );
    assert_eq!(
        check_alias(AliasKind::FormatTemplate, "x", &json!("./x.json")),
        Err(ValueProblem::Path)
    );
    // An alias names a definition directly (8I plan Decision 4): a qualified id, or for a
    // caption style the kernel's own `preset:<name>`; a bare name would be a second lookup.
    check_alias(AliasKind::CaptionStyle, "big", &json!("preset:bold")).unwrap();
    assert_eq!(
        check_alias(AliasKind::FormatTemplate, "delivery", &json!("av1-web")),
        Err(ValueProblem::NotQualified)
    );
    assert_eq!(
        check_alias(AliasKind::CaptionStyle, "big", &json!("bold")),
        Err(ValueProblem::NotQualified)
    );
    assert_eq!(
        check_alias(AliasKind::ExportPreset, "x", &json!("preset:bold")),
        Err(ValueProblem::NotRef)
    );
}

#[test]
fn capability_pattern_refuses_unknown() {
    for c in vectors("capabilities", "valid") {
        let parsed = Capability::parse(&c).unwrap_or_else(|| panic!("{c}"));
        assert_eq!(parsed.to_string(), c);
    }
    for c in vectors("capabilities", "invalid") {
        assert_eq!(Capability::parse(&c), None, "{c}");
    }
    assert_eq!(
        Capability::parse("generate:sfx"),
        Some(Capability::Generate(Modality::Sfx))
    );
    // The exported patterns name every modality, in order.
    let generate = CAPABILITY_PATTERNS
        .iter()
        .find(|p| p.pattern == "generate:<modality>")
        .unwrap();
    let names: Vec<&str> = Modality::ALL.iter().map(|m| m.name()).collect();
    assert_eq!(generate.regex, format!("^generate:({})$", names.join("|")));
    assert_eq!(
        CAPABILITY_PATTERNS
            .iter()
            .map(|p| p.pattern)
            .collect::<Vec<_>>(),
        ["transcribe:<bcp47 primary>", "matte", "generate:<modality>"]
    );
}

#[test]
fn ref_value_refuses_paths() {
    let ok =
        |key: &str, v: Value| check_value(key, &v).unwrap_or_else(|e| panic!("{key} {v}: {e:?}"));
    let err = |key: &str, v: Value| check_value(key, &v).unwrap_err();

    ok(
        "defaults.export.template",
        json!("@acme/brand:client-x-9x16"),
    );
    ok("defaults.export.template", json!("av1-web"));
    ok("defaults.captions.style", json!("preset:bold"));
    ok("ui.theme", json!("@acme/brand:dark"));
    for path in [
        "/tmp/template.json",
        "./template.json",
        "../template.json",
        "templates/a.json",
        "~/a.json",
        "C:\\a.json",
        "C:a.json",
        "file:///a.json",
        ".hidden",
        "\\\\server\\share",
    ] {
        assert_eq!(
            err("defaults.export.template", json!(path)),
            ValueProblem::Path,
            "{path}"
        );
    }
    for not_ref in [
        "",
        "Bold",
        "a b",
        "@acme/brand",
        "@acme/brand:",
        "preset:",
        "ab:cd",
    ] {
        assert_eq!(
            err("defaults.export.template", json!(not_ref)),
            ValueProblem::NotRef,
            "{not_ref}"
        );
    }
    // `preset:<name>` is the kernel's caption style spelling only.
    assert_eq!(err("ui.theme", json!("preset:bold")), ValueProblem::NotRef);
    assert_eq!(err("ui.theme", json!(3)), ValueProblem::NotString);
    assert_eq!(err("ui.font", json!("x")), ValueProblem::KeyUnknown);

    // A list of refs: each a ref, each once.
    ok("profiles.active", json!([]));
    ok(
        "profiles.active",
        json!(["@acme/brand:client-x", "@local/user:minimal"]),
    );
    assert_eq!(
        err("profiles.active", json!("@acme/brand:x")),
        ValueProblem::NotList
    );
    assert_eq!(
        err("profiles.active", json!(["/p.json"])),
        ValueProblem::Path
    );
    assert_eq!(
        err("profiles.active", json!(["@acme/pack:c", "@acme/pack:c"])),
        ValueProblem::Duplicate
    );

    // A provider: its qualified contribution id, never a bare name, and for generation a
    // `{provider, model}` pair whose provider is one too.
    ok(
        "defaults.provider.transcribe:en",
        json!("@finisher/whisper:whisper"),
    );
    ok(
        "defaults.provider.matte",
        json!("@finisher/matte:matte-basic"),
    );
    assert_eq!(
        err("defaults.provider.matte", json!("matte-basic")),
        ValueProblem::NotQualified
    );
    assert_eq!(
        err(
            "defaults.provider.generate:image",
            json!({"provider": "openrouter", "model": "openai/gpt-image-1"})
        ),
        ValueProblem::NotQualified
    );
    ok(
        "defaults.provider.generate:image",
        json!({"provider": "@finisher/openrouter:openrouter", "model": "openai/gpt-image-1"}),
    );
    assert_eq!(
        err(
            "defaults.provider.generate:image",
            json!("@finisher/openrouter:x")
        ),
        ValueProblem::NotObject
    );
    assert_eq!(
        err(
            "defaults.provider.transcribe:en",
            json!({"provider": "@acme/pack:c", "model": "m"})
        ),
        ValueProblem::NotString
    );
    assert_eq!(
        err(
            "defaults.provider.generate:image",
            json!({"provider": "@acme/pack:c"})
        ),
        ValueProblem::Field
    );
    assert_eq!(
        err(
            "defaults.provider.generate:image",
            json!({"provider": "@acme/pack:c", "model": "m", "extra": 1})
        ),
        ValueProblem::Field
    );
    assert_eq!(
        err(
            "defaults.provider.generate:image",
            json!({"provider": "/p", "model": "m"})
        ),
        ValueProblem::Path
    );
    assert_eq!(
        err(
            "defaults.provider.generate:image",
            json!({"provider": "@acme/pack:c", "model": ""})
        ),
        ValueProblem::Model
    );
    // The provider's catalogue owns its model ids (plugins spec §9.1): any non-empty string.
    let long = "m".repeat(300);
    for model in ["openai/gpt-image-1", "a b", long.as_str()] {
        assert_eq!(
            check_value(
                "defaults.provider.generate:image",
                &json!({"provider": "@acme/pack:c", "model": model})
            ),
            Ok(()),
            "{model}"
        );
    }
}

#[test]
fn default_values_type_check() {
    for k in KERNEL_KEYS {
        let v = k.default.to_json();
        match k.default {
            KeyDefault::Unset => assert_eq!(v, Value::Null),
            _ => check_value(&instance(k.name, k.param), &v)
                .unwrap_or_else(|e| panic!("{}'s default {v}: {e:?}", k.name)),
        }
    }
    assert_eq!(
        kernel_key("profiles.active").unwrap().default,
        KeyDefault::List(&[])
    );
}

#[test]
fn the_export_carries_the_table() {
    let doc = serde_json::to_value(export()).unwrap();
    assert_eq!(doc["version"], 1);
    assert_eq!(doc["keyNamePattern"], KEY_NAME_REGEX);
    let keys = doc["keys"].as_array().unwrap();
    assert_eq!(keys.len(), KERNEL_KEYS.len());
    assert_eq!(
        keys[3],
        json!({
            "name": "defaults.provider.<capability>",
            "param": "capability",
            "type": {"shape": "provider"},
            "class": "V",
            "projectSettable": false,
            "agentVisible": true,
            "guarded": true,
            "default": null,
            "consumer": kernel_key("defaults.provider.matte").unwrap().consumer,
        })
    );
    assert_eq!(
        keys[5]["type"],
        json!({"shape": "refList", "of": "profile"})
    );
    assert_eq!(keys[5]["default"], json!([]));
    assert_eq!(
        keys[2]["type"],
        json!({"shape": "ref", "of": "formatTemplate"})
    );
    assert!(keys[2].get("param").is_none());
    let kinds = doc["aliasKinds"].as_array().unwrap();
    assert_eq!(kinds.len(), AliasKind::ALL.len());
    assert_eq!(
        kinds[0],
        json!({"kind": "captionStyle", "projectSettable": true, "agentVisible": true, "guarded": false})
    );
    assert_eq!(
        doc["modalities"],
        json!(["image", "video", "voice", "music", "sfx", "dubbing"])
    );
    assert_eq!(
        doc["capabilities"][1],
        json!({"pattern": "matte", "regex": "^matte$"})
    );
}
