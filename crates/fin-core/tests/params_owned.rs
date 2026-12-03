//! Owned `ParamSpec`s and the spec lookup, built-ins ∪ pinned (plan 8H Task 1, Decisions 1
//! and 2): built-in specs serialise byte for byte as before, an owned spec round-trips, and a
//! pinned pack kind's params are found by its qualified kind only.

/// The serialised built-in table, byte for byte (pl §3.9: "serialisation unchanged"). The
/// golden is reviewed by hand; `FIN_PARAMS_BLESS=1` rewrites it.
#[test]
fn builtin_specs_serialise_unchanged() {
    let pretty = serde_json::to_string_pretty(fin_core::params::specs()).unwrap() + "\n";
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/builtin-specs.json");
    if std::env::var("FIN_PARAMS_BLESS").is_ok_and(|v| v == "1") {
        std::fs::write(path, &pretty).unwrap();
    }
    assert_eq!(pretty, std::fs::read_to_string(path).unwrap());
}

use std::borrow::Cow;

use fin_core::params::lookup::{
    BuiltinSpecs, Lookup, PinnedRole, PinnedSpecs, SpecSource, check_pack_spec, pack_param_type_ok,
};
use fin_core::params::{DefaultValue, ParamSpec, ParamType, Scope, ScopeOf, find, find_in, specs};
use serde_json::json;

const GLOW: &str = "@a/looks:glow";

fn owned(text: &str) -> Cow<'static, str> {
    Cow::Owned(text.to_string())
}

/// A pack param of `kind`, every text member owned (as a pin read back from JSON holds it).
fn pack_spec(kind: &str, param: &str, ty: ParamType, default: DefaultValue) -> ParamSpec {
    ParamSpec {
        path: owned(&format!("{kind}.{param}")),
        scope: Scope::Effect { kind: owned(kind) },
        ty,
        animatable: true,
        default,
        unit: Some(owned("px")),
        fix: owned("use a radius from {min} to {max} {unit}"),
    }
}

fn glow_specs() -> Vec<ParamSpec> {
    vec![
        pack_spec(
            GLOW,
            "radius",
            ParamType::Number {
                min: 0.0,
                max: 64.0,
            },
            DefaultValue::Number(8.0),
        ),
        pack_spec(
            GLOW,
            "mode",
            ParamType::Enum {
                values: Cow::Owned(vec![owned("soft"), owned("hard")]),
            },
            DefaultValue::Text(owned("soft")),
        ),
    ]
}

/// An owned spec serialises as a borrowed one would and reads back equal; so does every
/// built-in, read back from the golden.
#[test]
fn owned_spec_round_trips() {
    for spec in glow_specs() {
        let text = serde_json::to_string(&spec).unwrap();
        let back: ParamSpec = serde_json::from_str(&text).unwrap();
        assert_eq!(back, spec);
        assert!(matches!(back.path, Cow::Owned(_)));
    }
    let golden = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/builtin-specs.json");
    let read: Vec<ParamSpec> =
        serde_json::from_str(&std::fs::read_to_string(golden).unwrap()).unwrap();
    assert_eq!(read, specs());
    // Owned and borrowed text are one value.
    let blur = specs().iter().find(|s| s.path == "blur.radius").unwrap();
    let mut copy = blur.clone();
    copy.path = owned("blur.radius");
    assert_eq!(&copy, blur);
    assert_eq!(
        serde_json::to_value(&copy).unwrap(),
        serde_json::to_value(blur).unwrap()
    );
}

/// A kind the registry has is the registry's, even when a pin (wrongly) names it; any other
/// is the pins'.
#[test]
fn lookup_prefers_builtin_then_pinned() {
    let glow = glow_specs();
    let fake_blur = vec![pack_spec(
        "blur",
        "radius",
        ParamType::Number { min: 0.0, max: 1.0 },
        DefaultValue::Number(0.5),
    )];
    let pins = PinnedSpecs::new([
        ("blur", PinnedRole::Effect, fake_blur.as_slice()),
        (GLOW, PinnedRole::Effect, glow.as_slice()),
    ]);
    let lookup = Lookup::new(pins.clone());
    let radius = find_in(&lookup, &ScopeOf::Effect { kind: "blur" }, "radius").unwrap();
    assert_eq!(
        radius.ty,
        ParamType::Number {
            min: 0.0,
            max: 200.0
        }
    );
    assert_eq!(
        radius,
        find(&ScopeOf::Effect { kind: "blur" }, "radius").unwrap()
    );
    // The pin under a bare name is never served, not even by the pins alone.
    assert!(pins.kind_specs("blur").is_none());
    let names = |src: &dyn SpecSource, kind: &str| -> Option<Vec<String>> {
        src.kind_specs(kind)
            .map(|v| v.iter().map(|s| s.path.to_string()).collect())
    };
    assert_eq!(
        names(&lookup, GLOW).unwrap(),
        ["@a/looks:glow.radius", "@a/looks:glow.mode"]
    );
    assert_eq!(names(&lookup, "blur"), names(&BuiltinSpecs, "blur"));
    assert_eq!(names(&BuiltinSpecs, GLOW), None);
}

/// A pinned pack's param is found by its qualified kind, at `radius` or its full path, with
/// the registry's error and alternatives for one it lacks, and the kind's `enabled` switch.
#[test]
fn pinned_pack_param_found_by_qualified_kind() {
    let glow = glow_specs();
    let lookup = Lookup::new(PinnedSpecs::new([(
        GLOW,
        PinnedRole::Effect,
        glow.as_slice(),
    )]));
    let scope = ScopeOf::Effect { kind: GLOW };
    for path in ["radius", "@a/looks:glow.radius"] {
        let spec = find_in(&lookup, &scope, path).unwrap();
        assert_eq!(spec, &glow[0], "{path}");
    }
    assert_eq!(find_in(&lookup, &scope, "mode").unwrap(), &glow[1]);
    let enabled = find_in(&lookup, &scope, "enabled").unwrap();
    assert_eq!(enabled.ty, ParamType::Bool);
    let e = find_in(&lookup, &scope, "radiuss").unwrap_err();
    assert_eq!(e.code, "PARAM_UNKNOWN");
    assert_eq!(e.details["kind"], json!(GLOW));
    assert_eq!(e.details["alternatives"][0], json!("radius"), "{e:?}");
    assert!(e.details.get("reason").is_none(), "{e:?}");
}

/// A bare name never finds a pinned kind, and another publisher's or pack's kind of the same
/// name is not it: both are unpinned kinds (`notYet`).
#[test]
fn pinned_kind_never_matches_bare() {
    let glow = glow_specs();
    let lookup = Lookup::new(PinnedSpecs::new([(
        GLOW,
        PinnedRole::Effect,
        glow.as_slice(),
    )]));
    for kind in ["glow", "@b/looks:glow", "@a/other:glow", "@a/looks:Glow"] {
        assert!(lookup.kind_specs(kind).is_none(), "{kind}");
        let e = find_in(&lookup, &ScopeOf::Effect { kind }, "radius").unwrap_err();
        assert_eq!(e.code, "PARAM_UNKNOWN", "{kind}");
        assert_eq!(e.details["reason"], json!("notYet"), "{kind}");
    }
}

/// Decision 2: a pack param is a number, bool, enum, colour, vec2 or asset reference, scoped
/// to its kind at `<kind>.<param>`.
#[test]
fn pack_spec_subset_enforced() {
    let none = DefaultValue::None;
    let ok = [
        ParamType::Number { min: 0.0, max: 1.0 },
        ParamType::Bool,
        ParamType::Enum {
            values: Cow::Owned(vec![owned("a")]),
        },
        ParamType::Color,
        ParamType::Vec2 {
            min: [0.0, 0.0],
            max: [1.0, 1.0],
        },
        ParamType::AssetRef {
            kinds: Cow::Owned(vec![owned("image")]),
        },
    ];
    for ty in ok {
        assert!(pack_param_type_ok(&ty), "{ty:?}");
        check_pack_spec(
            GLOW,
            PinnedRole::Effect,
            &pack_spec(GLOW, "p", ty, none.clone()),
        )
        .unwrap();
    }
    let refused = [
        ParamType::Time { min: None },
        ParamType::Rational {
            min: owned("0"),
            max: owned("1"),
        },
        ParamType::Size { min: 1, max: 2 },
        ParamType::Text { max_len: 8 },
    ];
    for ty in refused {
        assert!(!pack_param_type_ok(&ty), "{ty:?}");
        let e = check_pack_spec(
            GLOW,
            PinnedRole::Effect,
            &pack_spec(GLOW, "p", ty, none.clone()),
        )
        .unwrap_err();
        assert_eq!(e.code, "INVALID_OP");
        assert_eq!(e.details["reason"], json!("paramType"), "{e:?}");
        assert_eq!(e.details["path"], json!("@a/looks:glow.p"));
    }
    let number = || ParamType::Number { min: 0.0, max: 1.0 };
    let mut other_kind = pack_spec("@a/looks:halo", "p", number(), none.clone());
    let mut misplaced = pack_spec(GLOW, "p", number(), none.clone());
    misplaced.path = owned("@a/looks:halo.p");
    let mut dotted = pack_spec(GLOW, "p", number(), none.clone());
    dotted.path = owned("@a/looks:glow.p.q");
    let mut item = pack_spec(GLOW, "p", number(), none.clone());
    item.scope = Scope::Track;
    for spec in [&other_kind, &misplaced, &dotted, &item] {
        let e = check_pack_spec(GLOW, PinnedRole::Effect, spec).unwrap_err();
        assert_eq!(e.details["reason"], json!("paramScope"), "{spec:?}");
    }
    other_kind.path = owned("@a/looks:glow.p");
    assert!(check_pack_spec(GLOW, PinnedRole::Effect, &other_kind).is_err());
}

/// An unpinned pack kind keeps its answer: `PARAM_UNKNOWN {reason: notYet}`, from the
/// built-ins and from a lookup whose pins are of other kinds, with its `enabled` switch.
#[test]
fn unpinned_pack_kind_still_not_yet() {
    let glow = glow_specs();
    let lookup = Lookup::new(PinnedSpecs::new([(
        GLOW,
        PinnedRole::Effect,
        glow.as_slice(),
    )]));
    let scope = ScopeOf::Effect {
        kind: "@acme/fx:glow",
    };
    for e in [
        find(&scope, "radius").unwrap_err(),
        find_in(&lookup, &scope, "radius").unwrap_err(),
    ] {
        assert_eq!(e.code, "PARAM_UNKNOWN");
        assert_eq!(e.details["reason"], json!("notYet"), "{e:?}");
        assert_eq!(e.details["kind"], json!("@acme/fx:glow"));
    }
    assert_eq!(find(&scope, "enabled").unwrap().ty, ParamType::Bool);
    assert_eq!(
        find_in(&lookup, &scope, "enabled").unwrap().ty,
        ParamType::Bool
    );
}

/// `enabled` is every effect's own switch, the kernel's bool: a pack may not declare it.
#[test]
fn pack_spec_cannot_declare_enabled() {
    let spec = pack_spec(
        GLOW,
        "enabled",
        ParamType::Number { min: 0.0, max: 1.0 },
        DefaultValue::Number(1.0),
    );
    let e = check_pack_spec(GLOW, PinnedRole::Effect, &spec).unwrap_err();
    assert_eq!(e.code, "INVALID_OP");
    assert_eq!(e.details["reason"], json!("paramReserved"), "{e:?}");
    assert_eq!(e.details["path"], json!("@a/looks:glow.enabled"));
}

/// A pinned kind's `enabled` is the kernel's switch even when its pin (wrongly) declares one,
/// and it is never listed among the kind's specs.
#[test]
fn pinned_kind_enabled_is_kernel_switch() {
    let mut glow = glow_specs();
    glow.push(pack_spec(
        GLOW,
        "enabled",
        ParamType::Number { min: 0.0, max: 1.0 },
        DefaultValue::Number(1.0),
    ));
    let lookup = Lookup::new(PinnedSpecs::new([(
        GLOW,
        PinnedRole::Effect,
        glow.as_slice(),
    )]));
    let scope = ScopeOf::Effect { kind: GLOW };
    for path in ["enabled", "@a/looks:glow.enabled"] {
        let spec = find_in(&lookup, &scope, path).unwrap();
        assert_eq!(spec.ty, ParamType::Bool, "{path}");
        assert_eq!(spec.default, DefaultValue::Bool(true), "{path}");
    }
    assert!(lookup.find_spec(GLOW, "enabled").is_none());
    let listed = lookup.kind_specs(GLOW).unwrap();
    assert!(
        listed.iter().all(|s| !s.path.ends_with(".enabled")),
        "{listed:?}"
    );
    // A built-in kind's switch is the registry's own spec.
    let blur = find_in(&lookup, &ScopeOf::Effect { kind: "blur" }, "enabled").unwrap();
    assert_eq!(blur.path, "blur.enabled");
}

/// A pack param's name follows the kind-param rule (`ops::util::kind_params`): 1 to 64 bytes,
/// no `.`, `#` or control character.
#[test]
fn pack_param_name_follows_kind_param_rule() {
    let number = || ParamType::Number { min: 0.0, max: 1.0 };
    let long = "x".repeat(65);
    for name in ["a#b", "a\u{7}b", "", long.as_str(), "a.b"] {
        let mut spec = pack_spec(GLOW, "p", number(), DefaultValue::None);
        spec.path = owned(&format!("{GLOW}.{name}"));
        let e = check_pack_spec(GLOW, PinnedRole::Effect, &spec).unwrap_err();
        assert_eq!(e.code, "INVALID_OP", "{name:?}");
        assert_eq!(e.details["reason"], json!("paramScope"), "{name:?}");
    }
    let ok = "x".repeat(64);
    let mut spec = pack_spec(GLOW, "p", number(), DefaultValue::None);
    spec.path = owned(&format!("{GLOW}.{ok}"));
    check_pack_spec(GLOW, PinnedRole::Effect, &spec).unwrap();
}

/// One spec is found without listing the kind's: built-in and pinned answer alike.
#[test]
fn find_spec_answers_one_param() {
    let glow = glow_specs();
    let lookup = Lookup::new(PinnedSpecs::new([(
        GLOW,
        PinnedRole::Effect,
        glow.as_slice(),
    )]));
    assert_eq!(
        BuiltinSpecs
            .find_spec("blur", "radius")
            .map(|s| s.path.as_ref()),
        Some("blur.radius")
    );
    assert_eq!(lookup.find_spec(GLOW, "mode"), Some(&glow[1]));
    assert_eq!(lookup.find_spec(GLOW, "nope"), None);
    assert_eq!(lookup.find_spec("glow", "mode"), None);
    assert!(lookup.has_kind(GLOW) && lookup.has_kind("blur") && !lookup.has_kind("glow"));
}

const WIPE: &str = "@a/looks:wipe";
const BARS: &str = "@a/looks:bars";

/// A boolean `enabled` param of a pack kind of `role` (its own, not the effect switch).
fn own_enabled(kind: &str) -> ParamSpec {
    pack_spec(kind, "enabled", ParamType::Bool, DefaultValue::Bool(false))
}

/// Only an effect has the kernel's switch: a transition may declare its own `enabled`, which
/// the lookup serves and lists as declared.
#[test]
fn pinned_transition_may_declare_enabled() {
    declares_enabled(WIPE, PinnedRole::Transition);
}

/// As [`pinned_transition_may_declare_enabled`], for a generator.
#[test]
fn pinned_generator_may_declare_enabled() {
    declares_enabled(BARS, PinnedRole::Generator);
}

fn declares_enabled(kind: &str, role: PinnedRole) {
    let specs = vec![own_enabled(kind)];
    check_pack_spec(kind, role, &specs[0]).unwrap();
    let lookup = Lookup::new(PinnedSpecs::new([(kind, role, specs.as_slice())]));
    assert_eq!(lookup.find_spec(kind, "enabled"), Some(&specs[0]));
    assert_eq!(lookup.kind_specs(kind).unwrap(), [&specs[0]]);
    let found = find_in(&lookup, &ScopeOf::Effect { kind }, "enabled").unwrap();
    assert_eq!(
        found.default,
        DefaultValue::Bool(false),
        "the pack's own spec"
    );
}
