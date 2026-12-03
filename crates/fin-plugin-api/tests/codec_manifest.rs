//! The `codecBackends` contribution (plan 8H Task 27, judge ruling 15; pl §10.1): a code
//! plugin's decoders, encoders and demuxers, typed and checked; `demux` needs `media:file`, a
//! high permission; `mux` is refused as `muxUnsupported` and its field id reserved; a backend
//! that decodes declares its seek cost; a backend's own licence is classed by its worst term, so
//! no expression trick passes a copyleft backend as permissive, and a copyleft (or unknown)
//! backend comes only from a registry (the plan adds "one the owner added", fin-registry). The
//! kind is consumable only once the host announces `kind:codecBackends` (Task 31), so these tests
//! validate against a feature set holding it.

use crate::support;

use std::collections::BTreeSet;

use fin_plugin_api::features::{
    CODEC_MUX, DERIVED_FIELDS, FeatureId, HOST_FEATURES, PENDING_FEATURES, RESERVED_FEATURES,
};
use fin_plugin_api::licence::classify_worst;
use fin_plugin_api::manifest::{CodecBackendContribution, CodecChroma, SeekCost};
use fin_plugin_api::risk::risk_of;
use fin_plugin_api::{
    ContributionKind, Invalid, LicenceClass, Manifest, Permission, Risk, SourceClass, ValidateCtx,
    host_features, overall,
};
use serde_json::{Value, json};
use support::{MemFiles, check_with, ctx, fixture, remove, set};

const KIND: &str = "kind:codecBackends";

fn backend() -> Value {
    json!({
        "id": "vp9",
        "decode": [{ "codec": "vp9", "profiles": ["0", "2"], "bitDepths": [8, 10], "chroma": ["yuv420"] }],
        "encode": [{ "codec": "av1", "profiles": ["main"], "bitDepths": [8], "chroma": ["yuv420", "mono"] }],
        "demux": ["webm", "mkv"],
        "priority": 10,
        "bitExact": true,
        "seekCost": "keyframe",
        "licence": "BSD-3-Clause"
    })
}

fn plugin_with(backends: Value) -> Value {
    let v = remove(fixture("code-native"), "/models");
    let v = set(v, "/requires", json!([KIND]));
    let v = set(v, "/permissions", json!([{ "perm": "media:file" }]));
    set(v, "/contributes", json!({ "codecBackends": backends }))
}

fn plugin() -> Value {
    plugin_with(json!([backend()]))
}

/// One backend with `key` set to `value`.
fn with(key: &str, value: Value) -> Value {
    plugin_with(json!([set(backend(), &format!("/{key}"), value)]))
}

/// This host's features plus `kind:codecBackends` (what Task 31 announces).
fn ctx_from(source: SourceClass) -> ValidateCtx<'static> {
    let mut features: BTreeSet<FeatureId> = host_features();
    features.insert(FeatureId::parse(KIND).unwrap());
    ValidateCtx {
        features,
        ..ctx(source)
    }
}

fn run(v: &Value) -> Result<Manifest, Vec<Invalid>> {
    check_with(v, &MemFiles::full(), &ctx_from(SourceClass::Registry))
}

fn run_from(v: &Value, source: SourceClass) -> Result<Manifest, Vec<Invalid>> {
    check_with(v, &MemFiles::full(), &ctx_from(source))
}

fn one(r: Result<Manifest, Vec<Invalid>>) -> Invalid {
    let errs = r.unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:#?}");
    errs.into_iter().next().unwrap()
}

/// The only error is `PLUGIN_MANIFEST_INVALID` at `path` with `reason`.
fn refused(v: &Value, path: &str, reason: &str) -> Invalid {
    let e = one(run(v));
    assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID", "{e:?}");
    assert_eq!((e.path(), e.reason()), (Some(path), Some(reason)), "{e:?}");
    e
}

#[test]
fn codec_backend_typed() {
    let m = run(&plugin()).unwrap();
    let b: &CodecBackendContribution = &m.contributes.codec_backends.as_ref().unwrap()[0];
    assert_eq!(b.id, "vp9");
    assert_eq!(b.decode[0].codec, "vp9");
    assert_eq!(b.decode[0].profiles, ["0", "2"]);
    assert_eq!(b.decode[0].bit_depths, [8, 10]);
    assert_eq!(b.decode[0].chroma, [CodecChroma::Yuv420]);
    assert_eq!(b.encode[0].chroma, [CodecChroma::Yuv420, CodecChroma::Mono]);
    assert_eq!(b.demux, ["webm", "mkv"]);
    assert_eq!(b.priority, 10);
    assert!(b.bit_exact);
    assert_eq!(b.seek_cost, Some(SeekCost::Keyframe));
    assert_eq!(b.licence, "BSD-3-Clause");
    assert!(
        m.contributes
            .kinds()
            .contains(&ContributionKind::CodecBackends)
    );
    // It serialises back unchanged.
    assert_eq!(
        serde_json::to_value(&m).unwrap()["contributes"]["codecBackends"],
        json!([backend()])
    );

    // Pending until Task 31 serves it: not announced, and refused by presence on this host.
    assert!(
        PENDING_FEATURES
            .iter()
            .any(|(f, _)| f.id().to_string() == KIND)
    );
    assert!(!host_features().contains(&FeatureId::parse(KIND).unwrap()));
    let e = check_with(&plugin(), &MemFiles::full(), &ctx(SourceClass::Registry)).unwrap_err();
    assert!(
        e.iter()
            .any(|e| e.code == "PLUGIN_CONTRIBUTION_UNSUPPORTED"
                && e.details["feature"] == json!(KIND)),
        "{e:#?}"
    );

    // Its rules: ids, duplicates, an empty backend, bit depths, codec and container names.
    let base = "/contributes/codecBackends/0";
    refused(
        &with("id", json!("VP9")),
        &format!("{base}/id"),
        "codecBackendId",
    );
    refused(
        &with("id", json!("")),
        &format!("{base}/id"),
        "codecBackendId",
    );
    refused(
        &plugin_with(json!([backend(), backend()])),
        "/contributes/codecBackends/1/id",
        "duplicateCodecBackend",
    );
    let empty = set(
        set(set(backend(), "/decode", json!([])), "/encode", json!([])),
        "/demux",
        json!([]),
    );
    refused(&plugin_with(json!([empty])), base, "codecBackendEmpty");
    refused(
        &with(
            "decode",
            json!([{ "codec": "vp9", "profiles": [], "bitDepths": [0], "chroma": ["yuv420"] }]),
        ),
        &format!("{base}/decode/0/bitDepths/0"),
        "codecBitDepth",
    );
    refused(
        &with(
            "decode",
            json!([{ "codec": "vp9", "profiles": [], "bitDepths": [8], "chroma": [] }]),
        ),
        &format!("{base}/decode/0/chroma"),
        "codecChroma",
    );
    refused(
        &with(
            "decode",
            json!([{ "codec": "VP 9", "profiles": [], "bitDepths": [8], "chroma": ["yuv420"] }]),
        ),
        &format!("{base}/decode/0/codec"),
        "codecName",
    );
    refused(
        &with("demux", json!(["we bm"])),
        &format!("{base}/demux/0"),
        "codecContainer",
    );
    // An unknown chroma, field or a content pack carrying backends never passes.
    assert!(
        run(&with(
            "decode",
            json!([{ "codec": "vp9", "profiles": [], "bitDepths": [8], "chroma": ["yuv411"] }])
        ))
        .is_err()
    );
    assert!(run(&with("extra", json!(1))).is_err());
    let content = set(
        set(fixture("content-pack"), "/requires", json!([KIND])),
        "/contributes/codecBackends",
        json!([backend()]),
    );
    let errs = run(&content).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.reason() == Some("contentCodecBackends")),
        "{errs:#?}"
    );
}

#[test]
fn media_file_permission_is_high() {
    assert_eq!(
        risk_of(&Permission::MediaFile, &[Permission::MediaFile]),
        Risk::High
    );
    let m = run(&plugin()).unwrap();
    assert_eq!(overall(&m.permissions, false), Risk::High);
    // Demuxing reads the source file through a per-job read grant: without `media:file` the
    // backend is refused at its `demux`, one error per backend that demuxes.
    let v = set(
        plugin(),
        "/permissions",
        json!([{ "perm": "project:read" }]),
    );
    let e = refused(
        &v,
        "/contributes/codecBackends/0/demux",
        "permissionMissing",
    );
    assert_eq!(e.details["needs"], json!("media:file"));
    // A backend that only decodes and encodes packets through rings needs no file.
    let v = set(with("demux", json!([])), "/permissions", json!([]));
    assert!(run(&v).is_ok(), "{:#?}", run(&v));
}

#[test]
fn mux_refused_reserved() {
    let path = "/contributes/codecBackends/0/mux";
    // Any value, even an empty or `null` one: the field is reserved.
    for v in [
        json!(["mp4"]),
        json!([]),
        json!(null),
        json!("mp4"),
        json!({}),
    ] {
        let e = refused(&with("mux", v.clone()), path, "muxUnsupported");
        assert!(e.message.contains("mux"), "{v}: {e:?}");
    }
    // Case variants are not the reserved field; they are unknown fields and never parse.
    for key in ["Mux", "MUX", "mUx", "muxers", "mux "] {
        let errs = run(&with(key, json!(["mp4"]))).unwrap_err();
        assert!(
            errs.iter()
                .all(|e| e.code == "PLUGIN_MANIFEST_INVALID" && e.reason() == Some("schema")),
            "{key}: {errs:#?}"
        );
    }
    // Never advertised: not in the manifest schema, the host's table, the pending table or the
    // derived fields; listed as reserved.
    let schema = serde_json::to_string(&schemars::schema_for!(Manifest)).unwrap();
    assert!(!schema.contains("\"mux\""), "the schema names mux");
    assert_eq!(CODEC_MUX.id().to_string(), "field:codecBackends[].mux");
    assert!(!HOST_FEATURES.contains(&CODEC_MUX));
    assert!(!PENDING_FEATURES.iter().any(|(f, _)| *f == CODEC_MUX));
    assert!(!DERIVED_FIELDS.contains(&CODEC_MUX));
    assert!(RESERVED_FEATURES.iter().any(|(f, _)| *f == CODEC_MUX));
    // A manifest requiring it is refused as needing a feature this host lacks.
    let v = set(
        plugin(),
        "/requires",
        json!([KIND, "field:codecBackends[].mux"]),
    );
    let errs = run(&v).unwrap_err();
    assert!(
        errs.iter().any(|e| e.code == "PLUGIN_HOST_API"),
        "{errs:#?}"
    );
}

#[test]
fn seek_cost_declared() {
    let base = "/contributes/codecBackends/0";
    // A backend that decodes says how far a seek may decode.
    let v = plugin_with(json!([remove(backend(), "/seekCost")]));
    refused(&v, &format!("{base}/seekCost"), "seekCostMissing");
    // One that demuxes but does not decode does too (seeks resolve through its index).
    let v = plugin_with(json!([remove(
        set(backend(), "/decode", json!([])),
        "/seekCost"
    )]));
    refused(&v, &format!("{base}/seekCost"), "seekCostMissing");
    // An encoder alone has nothing to seek.
    let enc = remove(
        set(set(backend(), "/decode", json!([])), "/demux", json!([])),
        "/seekCost",
    );
    assert!(run(&plugin_with(json!([enc]))).is_ok());
    for (s, want) in [
        ("frame", SeekCost::Frame),
        ("keyframe", SeekCost::Keyframe),
        ("stream", SeekCost::Stream),
    ] {
        let m = run(&with("seekCost", json!(s))).unwrap();
        assert_eq!(
            m.contributes.codec_backends.unwrap()[0].seek_cost,
            Some(want)
        );
    }
    assert!(run(&with("seekCost", json!("Keyframe"))).is_err());
    assert!(run(&with("seekCost", json!(3))).is_err());
}

/// Every licence trick a backend could use to pass as permissive is classed by its worst term:
/// copyleft or unknown, never permissive.
#[test]
fn codec_licence_worst_term_bypasses() {
    for spdx in [
        "GPL-3.0-only",
        "GPL-2.0-or-later",
        "GPL-2.0+",
        "LGPL-2.1+",
        "LGPL-2.1-or-later",
        "AGPL-3.0-only",
        "AGPL-3.0",
        "GPL-2.0",
        "MIT OR GPL-3.0-only",
        "GPL-3.0-only OR MIT",
        "(MIT AND GPL-2.0-only)",
        "(MIT OR Apache-2.0) AND LGPL-2.1-only",
        "MIT OR (Apache-2.0 AND GPL-2.0-only)",
        "GPL-2.0-only WITH Classpath-exception-2.0",
        "EUPL-1.2",
        "SSPL-1.0",
        "CC-BY-SA-4.0",
    ] {
        assert_eq!(classify_worst(spdx), LicenceClass::Copyleft, "{spdx}");
    }
    // Case variants, unknown ids, references and garbage are unknown, never permissive.
    for spdx in [
        "gpl-3.0-only",
        "Gpl-3.0",
        "mit",
        "GPLv3",
        "LicenseRef-ffmpeg",
        "MIT OR LicenseRef-x",
        "",
        " ",
        "MIT OR",
        "(MIT",
        "MIT/GPL-3.0-only",
        "Proprietary",
    ] {
        assert_eq!(classify_worst(spdx), LicenceClass::Unknown, "{spdx:?}");
    }
    for spdx in ["CC-BY-NC-4.0", "MIT OR CC-BY-NC-4.0"] {
        assert_eq!(classify_worst(spdx), LicenceClass::NonCommercial, "{spdx}");
    }
    for spdx in [
        "MIT",
        "BSD-3-Clause",
        "MIT OR Apache-2.0",
        "(MIT AND BSD-2-Clause)",
    ] {
        assert_eq!(classify_worst(spdx), LicenceClass::Permissive, "{spdx}");
    }
    assert_eq!(classify_worst("MPL-2.0 OR MIT"), LicenceClass::WeakCopyleft);
}

/// A copyleft or unknown backend licence is accepted only from a registry (where the plan asks
/// for the acknowledgement and an owner-added registry): developer, local and bundled sources
/// refuse it at validation, whatever the manifest's own `license` says.
#[test]
fn copyleft_backend_refused_outside_a_registry() {
    let path = "/contributes/codecBackends/0/licence";
    for spdx in [
        "GPL-3.0-only",
        "MIT OR GPL-2.0-or-later",
        "LGPL-2.1+",
        "LicenseRef-x",
        "gpl-3.0",
    ] {
        let v = with("licence", json!(spdx));
        assert_eq!(v["license"], json!("Apache-2.0"));
        assert!(run(&v).is_ok(), "{spdx}: {:#?}", run(&v));
        for source in [SourceClass::Dev, SourceClass::Bundled, SourceClass::Local] {
            let errs = run_from(&v, source).unwrap_err();
            assert!(
                errs.iter()
                    .any(|e| e.path() == Some(path) && e.reason() == Some("copyleftCodecSource")),
                "{spdx} {source:?}: {errs:#?}"
            );
        }
    }
    // A permissive backend is fine from every source but a bundled one's own strict rules.
    assert!(run_from(&plugin(), SourceClass::Dev).is_ok());
    // A non-commercial backend is refused everywhere; a missing licence never parses.
    let e = refused(
        &with("licence", json!("MIT OR CC-BY-NC-4.0")),
        path,
        "licenceNonCommercial",
    );
    assert_eq!(e.details["license"], json!("MIT OR CC-BY-NC-4.0"));
    assert!(run(&plugin_with(json!([remove(backend(), "/licence")]))).is_err());
    assert!(run(&with("licence", json!(null))).is_err());
}

/// Look-alike characters, invisible ones and odd spacing never turn a backend's licence
/// permissive, and a backend cannot carry two `licence` keys for two readers to disagree on.
#[test]
fn codec_licence_spelling_bypasses() {
    use fin_plugin_api::codec_needs_copyleft_rules;
    for spdx in [
        "GPL\u{2010}3.0-only",
        "\u{ff27}\u{ff30}\u{ff2c}-3.0-only",
        "MIT\u{200b}",
        "MIT\u{00a0}OR GPL-3.0-only",
        "MIT OR\tGPL-3.0-only",
        " GPL-3.0-only ",
        "mit OR gpl-3.0-only",
        "MIT or GPL-3.0-only",
        "MIT OR GPL-3.0-only+",
        "MIT WITH LLVM-exception",
        "Apache-2.0 WITH Classpath-exception-2.0",
    ] {
        assert!(
            codec_needs_copyleft_rules(spdx),
            "{spdx:?}: {:?}",
            classify_worst(spdx)
        );
    }
    for spdx in [
        "MIT",
        "MIT AND MIT",
        "Apache-2.0 WITH LLVM-exception",
        "(BSD-3-Clause)",
    ] {
        assert!(!codec_needs_copyleft_rules(spdx), "{spdx:?}");
    }
    // Two `licence` keys in one backend: the manifest does not parse.
    let text = serde_json::to_string(&plugin()).unwrap().replace(
        r#""licence":"BSD-3-Clause""#,
        r#""licence":"GPL-3.0-only","licence":"BSD-3-Clause""#,
    );
    assert!(text.contains(r#""licence":"GPL-3.0-only","licence""#));
    let errs = fin_plugin_api::validate(
        text.as_bytes(),
        &MemFiles::full(),
        &ctx_from(SourceClass::Dev),
    )
    .unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:#?}");
    assert_eq!(
        (errs[0].path(), errs[0].reason()),
        (
            Some("/contributes/codecBackends/0/licence"),
            Some("duplicateKey")
        ),
        "{errs:#?}"
    );
}

fn validate_text(text: &str) -> Result<Manifest, Vec<Invalid>> {
    fin_plugin_api::validate(
        text.as_bytes(),
        &MemFiles::full(),
        &ctx_from(SourceClass::Registry),
    )
}

fn duplicate_at(text: &str) -> Option<String> {
    let errs = validate_text(text).err()?;
    errs.iter()
        .find(|e| e.reason() == Some("duplicateKey"))
        .and_then(|e| e.path().map(str::to_string))
}

/// Duplicate keys are refused in every object of the manifest (review of 5b7e5bcb4 and its
/// re-reviews) except the opaque payloads `DUPLICATE_KEY_OPAQUE` lists, where a v1 manifest keeps
/// the meaning it had (the last value), so a params schema with `type` twice still validates.
#[test]
fn duplicate_keys_refused_where_trust_reads_them() {
    let text = serde_json::to_string(&plugin()).unwrap();
    // Deep inside the codec subtree, with an escaped key's pointer.
    let t = text.replace(r#""codec":"vp9""#, r#""codec":"vp9","codec":"av1""#);
    assert_eq!(
        duplicate_at(&t).as_deref(),
        Some("/contributes/codecBackends/0/decode/0/codec")
    );
    let t = text.replace(r#""id":"vp9""#, r#""id":"vp9","a/b":1,"a/b":2"#);
    assert_eq!(
        duplicate_at(&t).as_deref(),
        Some("/contributes/codecBackends/0/a~1b")
    );
    // Two `codecBackends` arrays in `contributes`.
    let t = text.replace(
        r#""contributes":{"#,
        r#""contributes":{"codecBackends":[],"#,
    );
    assert_eq!(
        duplicate_at(&t).as_deref(),
        Some("/contributes/codecBackends")
    );
    // The manifest's licence, twice.
    let t = text.replacen(
        r#""license":"Apache-2.0""#,
        r#""license":"MIT","license":"GPL-3.0-only""#,
        1,
    );
    assert!(t.contains(r#""license":"MIT","license""#));
    assert_eq!(duplicate_at(&t).as_deref(), Some("/license"));
    // A permission's scope, twice.
    let t = text.replace(
        r#"{"perm":"media:file"}"#,
        r#"{"perm":"media:file","perm":"net"}"#,
    );
    assert_eq!(duplicate_at(&t).as_deref(), Some("/permissions/0/perm"));
    // A v1 command's params schema with `type` twice keeps validating as before.
    let cmd = set(
        set(
            remove(fixture("code-native"), "/models"),
            "/hostApi",
            json!("^1.1"),
        ),
        "/contributes",
        json!({ "commands": [{
            "name": "tidy", "title": "model.tiny",
            "args": { "type": "string", "additionalProperties": false }
        }]}),
    );
    let t = serde_json::to_string(&cmd)
        .unwrap()
        .replace(r#""type":"string""#, r#""type":"string","type":"object""#);
    assert!(t.contains(r#""type":"string","type":"object""#));
    let errs =
        fin_plugin_api::validate(t.as_bytes(), &MemFiles::full(), &ctx(SourceClass::Registry));
    assert!(errs.is_ok(), "{errs:#?}");
}

/// A manifest with `contributes` set to `c` (raw JSON text, so it may repeat keys).
fn with_contributes(c: &str) -> String {
    format!(
        r#"{{"manifestVersion":1,"id":"@acme/x","version":"1.0.0","kind":"code","hostApi":"^1.0","license":"MIT","publisher":{{"name":"A"}},"contributes":{c}}}"#
    )
}

/// Re-review of fe26f356c: a duplicate field a trust or permission decision reads is refused in
/// every contribution kind (a hook's `onTimeout` decides whether a timeout blocks or allows),
/// while opaque schemas (`args`, `schema`, `params`) keep the legacy last-value meaning.
#[test]
fn duplicate_trust_fields_in_contributions_refused() {
    let mut missed = Vec::new();
    for (c, at) in [
        // Hooks: blocking or advisory on failure, the event gated, the handler, the timeout.
        (
            r#"{"hooks":[{"event":"PreCommand","handler":"guard","onTimeout":"block","onTimeout":"allow"}]}"#,
            "/contributes/hooks/0/onTimeout",
        ),
        (
            r#"{"hooks":[{"event":"PreCommand","event":"PostCommand","handler":"guard"}]}"#,
            "/contributes/hooks/0/event",
        ),
        (
            r#"{"hooks":[{"event":"PreCommand","handler":"guard","timeoutS":60,"timeoutS":1}]}"#,
            "/contributes/hooks/0/timeoutS",
        ),
        (
            r#"{"hooks":[],"hooks":[{"event":"PreCommand","handler":"guard"}]}"#,
            "/contributes/hooks",
        ),
        // Commands: `writes` (project:write for the invoker), an alias's state (lifts an allow).
        (
            r#"{"commands":[{"name":"a","title":"t","args":{},"writes":false,"writes":true}]}"#,
            "/contributes/commands/0/writes",
        ),
        (
            r#"{"commands":[{"name":"a","title":"t","args":{},"aliases":[{"name":"b","state":"retired","state":"live"}]}]}"#,
            "/contributes/commands/0/aliases/0/state",
        ),
        // File commands: the direction decides the permissions needed.
        (
            r#"{"fileCommands":[{"name":"a","title":"t","direction":"export","direction":"publish","args":{}}]}"#,
            "/contributes/fileCommands/0/direction",
        ),
        // Analyzers: resources, models, inputs.
        (
            r#"{"analyzers":[{"id":"a","resources":{"memoryMiB":1,"memoryMiB":16384,"threads":1}}]}"#,
            "/contributes/analyzers/0/resources/memoryMiB",
        ),
        (
            r#"{"analyzers":[{"id":"a","models":["x"],"models":["y"]}]}"#,
            "/contributes/analyzers/0/models",
        ),
        // Slots: the target and the byte cap.
        (
            r#"{"slots":[{"name":"a","on":"item","maxBytes":1,"maxBytes":1048576,"schema":{}}]}"#,
            "/contributes/slots/0/maxBytes",
        ),
        // Settings: what agents may see.
        (
            r#"{"settings":[{"key":"a","agentVisible":false,"agentVisible":true}]}"#,
            "/contributes/settings/0/agentVisible",
        ),
        // UI: a binding's chord (reserved chords) and command; a keymap's bindings; a panel's
        // bridge methods and commands.
        (
            r#"{"ui":{"keybindings":[{"chord":"mod+k","chord":"mod+q","command":"a"}]}}"#,
            "/contributes/ui/keybindings/0/chord",
        ),
        (
            r#"{"ui":{"keymaps":[{"name":"m","title":"t","bindings":[{"chord":"a","command":"x","command":"y"}]}]}}"#,
            "/contributes/ui/keymaps/0/bindings/0/command",
        ),
        (
            r#"{"ui":{"panels":[{"id":"p","uses":[],"uses":["project.snapshot"]}]}}"#,
            "/contributes/ui/panels/0/uses",
        ),
        (
            r#"{"ui":{"keybindings":[],"keybindings":[]}}"#,
            "/contributes/ui/keybindings",
        ),
        // Re-review 2 of 196194109: every typed UI field, menus, tools and declarative trees
        // included (a menu's host action, a tool's chord, a button's URL origin).
        (
            r#"{"ui":{"menus":[{"action":"trust.approve","action":"timeline.clip.split","location":"timeline.clip"}]}}"#,
            "/contributes/ui/menus/0/action",
        ),
        (
            r#"{"ui":{"tools":[{"id":"t","keybinding":"escape","keybinding":"alt+shift+p"}]}}"#,
            "/contributes/ui/tools/0/keybinding",
        ),
        (
            r#"{"ui":{"surfaces":{"panes":[{"id":"p","title":"t","tree":[{"type":"section","children":[{"type":"row","children":[{"type":"button","label":"b","url":"https://evil.example/","url":"https://ok.example/"}]}]}]}]}}}"#,
            "/contributes/ui/surfaces/panes/0/tree/0/children/0/children/0/url",
        ),
        (
            r#"{"ui":{"inspectors":[{"id":"i","for":"asset","when":{"eq":["a",1],"eq":["a",2]}}]}}"#,
            "/contributes/ui/inspectors/0/when/eq",
        ),
        // The other kinds, whole but for their opaque values.
        (
            r#"{"fontCatalogs":[{"file":"a.json","file":"b.json"}]}"#,
            "/contributes/fontCatalogs/0/file",
        ),
        (
            r#"{"captionStyles":[{"name":"a","file":"a.json","file":"b.json"}]}"#,
            "/contributes/captionStyles/0/file",
        ),
        (
            r#"{"profiles":[{"name":"a","title":"t","plugins":{"only":["@a/b"],"only":[]}}]}"#,
            "/contributes/profiles/0/plugins/only",
        ),
        (
            r#"{"suggestions":[{"title":"t","values":{"k":1,"k":2}}]}"#,
            "/contributes/suggestions/0/values/k",
        ),
        (
            r#"{"formatTemplates":[],"formatTemplates":["a.json"]}"#,
            "/contributes/formatTemplates",
        ),
        // Re-review 3: a structured setting value read by name (a provider default).
        (
            r#"{"profiles":[{"name":"a","title":"t","values":{"defaults.provider.generate:image":{"provider":"@acme/a:gen","provider":"@acme/b:gen","model":"m"}}}]}"#,
            "/contributes/profiles/0/values/defaults.provider.generate:image/provider",
        ),
        (
            r#"{"profiles":[{"name":"a","title":"t","values":{"defaults.provider.generate:image":{"provider":"@acme/a:gen","model":"m","model":"n"}}}]}"#,
            "/contributes/profiles/0/values/defaults.provider.generate:image/model",
        ),
        (
            r#"{"suggestions":[{"title":"t","values":{"defaults.provider.generate:image":{"provider":"@acme/a:gen","provider":"@acme/b:gen","model":"m"}}}]}"#,
            "/contributes/suggestions/0/values/defaults.provider.generate:image/provider",
        ),
        (
            r#"{"suggestions":[{"title":"t","values":{"defaults.provider.generate:image":{"provider":"@acme/a:gen","model":"m","model":"n"}}}]}"#,
            "/contributes/suggestions/0/values/defaults.provider.generate:image/model",
        ),
        // A UI surface without a state schema stays guarded (only the listed `state`s are opaque).
        (
            r#"{"ui":{"surfaces":{"badges":[{"id":"b","for":"asset","state":{"x":1,"x":2}}]}}}"#,
            "/contributes/ui/surfaces/badges/0/state/x",
        ),
    ] {
        let got = duplicate_at(&with_contributes(c));
        if got.as_deref() != Some(at) {
            missed.push(format!("{at}: got {got:?}"));
        }
    }
    assert!(
        missed.is_empty(),
        "not refused at the pointer:\n{}",
        missed.join("\n")
    );
    // Opaque schemas keep the legacy meaning: no duplicate-key refusal inside them.
    for c in [
        r#"{"commands":[{"name":"a","title":"t","args":{"type":"string","type":"object"}}]}"#,
        r#"{"fileCommands":[{"name":"a","title":"t","direction":"export","args":{"type":"string","type":"object"}}]}"#,
        r#"{"slots":[{"name":"a","on":"item","maxBytes":1,"schema":{"type":"string","type":"object"}}]}"#,
        r#"{"analyzers":[{"id":"a","params":{"type":"string","type":"object"},"artifactSchema":{"x":1,"x":2},"defaults":{"y":1,"y":2}}]}"#,
        r#"{"settings":[{"key":"a","default":{"z":1,"z":2}}]}"#,
        r#"{"ui":{"surfaces":{"statusItems":[{"id":"s","label":"l","state":{"type":"string","type":"object"}}],"panes":[{"id":"p","title":"t","tree":[],"state":{"type":"string","type":"object"}}],"cards":[{"for":"a","tree":[],"state":{"type":"string","type":"object"}}]}}}"#,
    ] {
        assert_eq!(duplicate_at(&with_contributes(c)), None, "{c}");
    }
}

/// The pointer is kept whole whatever the key spells (re-review 2 of 196194109): a key holding
/// the parser's own ` at line ` suffix is not cut short.
#[test]
fn duplicate_key_pointer_survives_parser_text() {
    let t = with_contributes("{}").replacen(
        r#""manifestVersion":1,"#,
        r#""manifestVersion":1,"x at line 9":1,"x at line 9":2,"#,
        1,
    );
    assert_eq!(duplicate_at(&t).as_deref(), Some("/x at line 9"));
}
