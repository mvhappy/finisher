//! A manifest's `hostApi` admits no host older than the features it uses (audit PLUG-4): each
//! contribution kind and field a later minor added is in `FEATURES`, and a range that admits a
//! host below the highest minor used is `PLUGIN_MANIFEST_INVALID {reason: hostApiTooLow}`.

mod support;

use fin_plugin_api::contribution::{FEATURES, Feature, consumable};
use fin_plugin_api::{ContributionKind, SourceClass};
use semver::Version;
use serde_json::{Value, json};
use support::{MemFiles, check, check_with, ctx, fixture, reasons, set};

fn hooks(on_timeout: Option<&str>) -> Value {
    let mut h = json!({ "event": "PreCommand", "handler": "lint" });
    if let Some(t) = on_timeout {
        h["onTimeout"] = json!(t);
    }
    let v = set(
        fixture("code-node"),
        "/contributes",
        json!({ "hooks": [h] }),
    );
    set(
        v,
        "/permissions",
        json!([{ "perm": "hooks:observe", "hooks": ["PreCommand"] }]),
    )
}

const TIDY: &str = r#"{ "name": "tidy", "title": "cmd.tidy", "args": { "type": "object", "additionalProperties": false } }"#;

fn commands() -> Value {
    let tidy: Value = serde_json::from_str(TIDY).unwrap();
    let v = set(
        fixture("code-node"),
        "/contributes",
        json!({ "commands": [tidy] }),
    );
    let v = set(v, "/messages", json!("i18n"));
    set(v, "/locales", json!(["en"]))
}

fn templates() -> Value {
    set(
        fixture("content-pack"),
        "/contributes",
        json!({ "formatTemplates": ["templates/reel.json"] }),
    )
}

fn files() -> MemFiles {
    MemFiles::full()
        .with("templates/reel.json", br#"{"name": "reel"}"#)
        .with("i18n/en.json", br#"{"cmd.tidy": "Tidy"}"#)
}

fn run(v: &Value) -> Vec<String> {
    reasons(check_with(v, &files(), &ctx(SourceClass::Registry)))
}

#[test]
fn a_range_admitting_a_host_below_a_used_feature_is_too_low() {
    for (v, minor, feature) in [
        (commands(), 1, "commands"),
        (hooks(None), 2, "hooks"),
        (hooks(Some("allow")), 3, "hooks[].onTimeout"),
        (templates(), 3, "formatTemplates"),
    ] {
        for low in [
            "^1.0",
            ">=1.0",
            "~1.0",
            "1",
            "*",
            "=1.0.0",
            ">=0.9",
            ">=1.0.5, <1.4",
        ]
        .iter()
        .chain(if minor >= 2 { &["^1.1"][..] } else { &[][..] })
        .chain(if minor >= 3 {
            &["^1.2", "~1.2.4"][..]
        } else {
            &[][..]
        }) {
            let v = set(v.clone(), "/hostApi", json!(low));
            let errs = check_with(&v, &files(), &ctx(SourceClass::Registry)).unwrap_err();
            // A range that also leaves this (1.3) host out is `PLUGIN_HOST_API` besides.
            let errs: Vec<_> = errs
                .iter()
                .filter(|e| e.code != "PLUGIN_HOST_API")
                .collect();
            assert_eq!(errs.len(), 1, "{low} {feature}: {errs:?}");
            let e = errs[0];
            assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID", "{low}");
            assert_eq!(e.reason(), Some("hostApiTooLow"), "{low}");
            assert_eq!(e.path(), Some("/hostApi"));
            assert_eq!(e.details["needs"], json!(format!("1.{minor}.0")), "{low}");
            assert!(
                e.details["features"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(feature)),
                "{low}: {e:?}"
            );
        }
        for ok in [
            format!("^1.{minor}"),
            format!(">=1.{minor}"),
            format!(">=1.{minor}.0, <2"),
        ] {
            let v = set(v.clone(), "/hostApi", json!(ok));
            assert_eq!(run(&v), Vec::<String>::new(), "{ok} {feature}");
        }
    }
    // A 1.0 pack that uses only 1.0 kinds is fine at `^1.0`.
    assert!(check(&fixture("content-pack")).is_ok());
}

#[test]
fn the_highest_minor_used_decides() {
    // Hooks (1.2) with `onTimeout` (1.3) and commands (1.1): 1.3 is needed; at `^1.2` the
    // error names only what 1.2 lacks.
    let mut v = hooks(Some("block"));
    v["contributes"]["commands"] = json!([serde_json::from_str::<Value>(TIDY).unwrap()]);
    v["messages"] = json!("i18n");
    v["locales"] = json!(["en"]);
    let v = set(v, "/hostApi", json!("^1.2"));
    let errs = check_with(&v, &files(), &ctx(SourceClass::Registry)).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].details["needs"], json!("1.3.0"));
    assert_eq!(errs[0].details["features"], json!(["hooks[].onTimeout"]));
    assert_eq!(errs[0].details["admits"], json!("1.2.0"));
}

#[test]
fn the_feature_table_matches_consumable() {
    // Every kind `consumable` adds after 1.0 is in the table at the minor that adds it, and
    // every kind in the table is consumed from that minor and not before.
    let latest = consumable(&fin_plugin_api::host_api());
    for kind in ContributionKind::ALL {
        let first = (0..=fin_plugin_api::HOST_API.1)
            .find(|m| consumable(&Version::new(1, *m, 0)).contains(&kind));
        let listed = FEATURES.iter().find_map(|(m, f)| match f {
            Feature::Kind(k) if *k == kind => Some(*m),
            _ => None,
        });
        match first {
            Some(0) | None => assert_eq!(listed, None, "{kind:?}"),
            Some(m) => assert_eq!(listed, Some(m), "{kind:?}"),
        }
        assert_eq!(latest.contains(&kind), first.is_some());
    }
    // No feature is newer than this host.
    assert!(
        FEATURES
            .iter()
            .all(|(m, _)| *m <= fin_plugin_api::HOST_API.1)
    );
}

#[test]
fn every_built_in_effect_kind_is_reserved() {
    // Audit PLUG-7: each of `fin-core`'s built-in kinds has a row at a minor this host serves, so
    // a new built-in cannot land without one; the row's minor is the one that adds it, never
    // backdated (an older pack is not bound by it: `a_later_reservation_does_not_bind_an_older_range`).
    use fin_plugin_api::effect_kinds::{RESERVED_EFFECT_KINDS, reserved_by};
    let host: semver::VersionReq = format!("^1.{}", fin_plugin_api::HOST_API.1)
        .parse()
        .unwrap();
    for kind in fin_core::params::effect_kinds() {
        let row = RESERVED_EFFECT_KINDS.iter().find(|(_, k)| k == kind);
        assert!(
            row.is_some_and(|(m, _)| *m <= fin_plugin_api::HOST_API.1),
            "built-in effect kind {kind} has no RESERVED_EFFECT_KINDS row at or below this host's minor"
        );
        assert!(reserved_by(&host, kind), "{kind}");
    }
    assert_eq!(
        RESERVED_EFFECT_KINDS.len(),
        fin_core::params::effect_kinds().len()
    );
    assert!(!reserved_by(&host, "glow"));
}

#[test]
fn a_later_reservation_does_not_bind_an_older_range() {
    // Each row binds the ranges whose lowest host has its minor, and none below it.
    use fin_plugin_api::effect_kinds::{RESERVED_EFFECT_KINDS, reserved_by};
    for (minor, kind) in RESERVED_EFFECT_KINDS {
        let at: semver::VersionReq = format!("^1.{minor}").parse().unwrap();
        assert!(reserved_by(&at, kind), "{kind} at ^1.{minor}");
        for older in 0..*minor {
            let below: semver::VersionReq = format!(">=1.{older}.0, <1.{minor}.0").parse().unwrap();
            assert!(!reserved_by(&below, kind), "{kind} bound {below}");
        }
    }
}

#[test]
fn the_model_vocabulary_is_part_of_the_host_api() {
    // Owner decision D5 (audit PLUG-1): a row of MODEL_SCHEMAS is the minor where a model schema
    // began. A later minor without a schema bump serves the schema of the row before it, so the
    // newest row is at or below this host's minor and names this fin-core's schema.
    use fin_plugin_api::contribution::{MODEL_SCHEMAS, model_schema};
    let last = MODEL_SCHEMAS.last().unwrap();
    assert!(last.0 <= fin_plugin_api::HOST_API.1, "{last:?}");
    assert_eq!(
        last.1,
        fin_core::model::SCHEMA_VERSION,
        "a model schema bump takes the next host-API minor and a row in MODEL_SCHEMAS"
    );
    assert!(
        MODEL_SCHEMAS
            .windows(2)
            .all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1)
    );
    assert_eq!(
        model_schema(MODEL_SCHEMAS, fin_plugin_api::HOST_API.1),
        Some(fin_core::model::SCHEMA_VERSION)
    );
    // A later minor with no schema bump (1.5 adds a kind only) still serves 7; a bump at 1.6
    // serves 8 from there; below the first row the table says nothing.
    assert_eq!(model_schema(&[(4, 7)], 5), Some(7));
    assert_eq!(model_schema(&[(4, 7), (6, 8)], 5), Some(7));
    assert_eq!(model_schema(&[(4, 7), (6, 8)], 6), Some(8));
    assert_eq!(model_schema(&[(4, 7), (6, 8)], 9), Some(8));
    assert_eq!(model_schema(&[(4, 7)], 3), None);
}

#[test]
fn pack_template_with_encoder_needs_the_new_host_api() {
    // 6E Task 32: a template's `video.encoder` (`auto` or `software`) is a field host 1.6 added;
    // an older host refuses it as an unknown field, so a pack that sets it in any of its
    // templates declares ^1.6. Leaving it out keeps 1.3 enough.
    let files = |encoder: Option<&str>| {
        let mut t = json!({ "name": "reel", "video": { "codec": "h264" } });
        if let Some(e) = encoder {
            t["video"]["encoder"] = json!(e);
        }
        MemFiles::full()
            .with("templates/plain.json", br#"{"name": "plain"}"#)
            .with("templates/reel.json", t.to_string().as_bytes())
    };
    let pack = |host: &str| {
        let v = set(
            fixture("content-pack"),
            "/contributes",
            json!({ "formatTemplates": ["templates/plain.json", "templates/reel.json"] }),
        );
        set(v, "/hostApi", json!(host))
    };
    let errs = |host: &str, encoder: Option<&str>| {
        check_with(&pack(host), &files(encoder), &ctx(SourceClass::Registry))
            .err()
            .unwrap_or_default()
            .into_iter()
            .filter(|e| e.code != "PLUGIN_HOST_API")
            .collect::<Vec<_>>()
    };
    for encoder in ["software", "auto"] {
        for low in ["^1.3", "^1.4", "^1.5", ">=1.3, <2"] {
            let errs = errs(low, Some(encoder));
            assert_eq!(errs.len(), 1, "{low} {encoder}: {errs:?}");
            assert_eq!(errs[0].reason(), Some("hostApiTooLow"), "{low}");
            assert_eq!(errs[0].details["needs"], json!("1.6.0"), "{low}");
            assert_eq!(
                errs[0].details["features"],
                json!(["formatTemplates[].video.encoder"]),
                "{low}"
            );
        }
        let ok = errs("^1.6", Some(encoder));
        assert!(ok.is_empty(), "{encoder}: {ok:?}");
    }
    let ok = errs("^1.3", None);
    assert!(ok.is_empty(), "{ok:?}");
    assert!(
        FEATURES.contains(&(6, Feature::Field("formatTemplates[].video.encoder"))),
        "{FEATURES:?}"
    );
}
