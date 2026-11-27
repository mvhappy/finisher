//! `fin_core::analysis` (plan 8C Task 2): artifact refs, recipes and their ids (Decision 1), the
//! transcript artifact and its validation (Decision 2), and mark projections (Decision 3).

use fin_core::analysis::{
    ArtifactKind, ArtifactRef, BuiltinArtifactKind, FeedRef, MarkSet, Provider,
    RESERVED_DEVICE_NAMES, Recipe, RecipeInput, RecipeSpec, RuntimeClass, Segment, Span, TWord,
    Transcript, TranscriptModels, WordTiming, decode_pack_kind_dir, encode_pack_kind_dir,
    is_device_name, marks, plugin_id_ok,
};
use fin_core::{CaptionSource, CoreError};
use proptest::prelude::*;
use serde_json::{Value, json};

// ---------------------------------------------------------------------------------------------
// Artifact refs
// ---------------------------------------------------------------------------------------------

#[test]
fn artifact_ref_round_trips() {
    for b in BuiltinArtifactKind::ALL {
        let kind = ArtifactKind::from(b);
        let s = format!("ar:{}:0123456789abcdef", b.as_str());
        let r = ArtifactRef::parse(&s).expect("parses");
        assert_eq!(r.kind, kind);
        assert_eq!(r.kind, b);
        assert_eq!(r.hex16, "0123456789abcdef");
        assert_eq!(r.to_string(), s);
        let json = serde_json::to_string(&r).unwrap();
        assert_eq!(json, format!("\"{s}\""));
        assert_eq!(serde_json::from_str::<ArtifactRef>(&json).unwrap(), r);
        assert_eq!(s.parse::<ArtifactRef>().unwrap(), r);
    }
    // The kinds' wire names (camelCase, Decision 1's closed enum of built-ins).
    let names: Vec<&str> = BuiltinArtifactKind::ALL
        .iter()
        .map(|k| k.as_str())
        .collect();
    assert_eq!(
        names,
        [
            "transcript",
            "scenes",
            "loudness",
            "audioClasses",
            "beats",
            "tracks",
            "cropPath"
        ]
    );
    assert_eq!(
        serde_json::to_string(&ArtifactKind::from(BuiltinArtifactKind::AudioClasses)).unwrap(),
        "\"audioClasses\""
    );
    assert_eq!(
        serde_json::to_string(&BuiltinArtifactKind::AudioClasses).unwrap(),
        "\"audioClasses\""
    );
    // Only `transcript` is produced in 8C; the others are reserved by name.
    assert!(!BuiltinArtifactKind::Transcript.is_reserved());
    assert!(
        BuiltinArtifactKind::ALL[1..]
            .iter()
            .all(|k| k.is_reserved())
    );
}

/// Every built-in ref is byte-identical to the closed enum's (#313 Decision 2): no stored
/// `CaptionSource.artifact`, cache entry or index row moves.
#[test]
fn artifact_ref_builtin_golden_list() {
    let golden = [
        (
            BuiltinArtifactKind::Transcript,
            "ar:transcript:0123456789abcdef",
        ),
        (BuiltinArtifactKind::Scenes, "ar:scenes:0123456789abcdef"),
        (
            BuiltinArtifactKind::Loudness,
            "ar:loudness:0123456789abcdef",
        ),
        (
            BuiltinArtifactKind::AudioClasses,
            "ar:audioClasses:0123456789abcdef",
        ),
        (BuiltinArtifactKind::Beats, "ar:beats:0123456789abcdef"),
        (BuiltinArtifactKind::Tracks, "ar:tracks:0123456789abcdef"),
        (
            BuiltinArtifactKind::CropPath,
            "ar:cropPath:0123456789abcdef",
        ),
    ];
    assert_eq!(golden.len(), BuiltinArtifactKind::ALL.len());
    for (b, s) in golden {
        let r = ArtifactRef::new(b, "0123456789abcdef").unwrap();
        assert_eq!(r.to_string(), s);
        assert_eq!(ArtifactRef::parse(s).unwrap(), r);
        assert_eq!(serde_json::to_value(&r).unwrap(), json!(s));
        // A built-in is one directory, its name.
        assert_eq!(r.kind.dir_segments(), [b.as_str()]);
        assert_eq!(r.kind.builtin(), Some(b));
        assert_eq!(r.kind.pack(), None);
    }
    // The recipe's ref for a built-in kind is unchanged (`recipe_id_golden` pins the hex).
    assert_eq!(
        recipe()
            .artifact_ref(BuiltinArtifactKind::Transcript)
            .to_string(),
        format!("ar:transcript:{}", id(&recipe()))
    );
}

#[test]
fn artifact_kind_grammar() {
    // A pack's kind: `@<publisher>/<name>:<kind>`, the kind `[a-z][A-Za-z0-9]{0,63}`.
    let long = format!("a{}", "B".repeat(63));
    let long_id = format!("@{}/{}", "p".repeat(39), "n".repeat(64));
    for (s, plugin, name) in [
        ("@acme/vision:faces", "@acme/vision", "faces"),
        ("@acme/vision:faceBoxes2", "@acme/vision", "faceBoxes2"),
        ("@a1/b-c:x", "@a1/b-c", "x"),
        // A pack may name a kind as a built-in is named: it is qualified, so no collision.
        ("@acme/vision:transcript", "@acme/vision", "transcript"),
        (
            &format!("@acme/vision:{long}"),
            "@acme/vision",
            long.as_str(),
        ),
        (
            &format!("{long_id}:{long}"),
            long_id.as_str(),
            long.as_str(),
        ),
    ] {
        let k = ArtifactKind::parse(s).unwrap_or_else(|e| panic!("{s}: {e}"));
        assert_eq!(k.pack(), Some((plugin, name)), "{s}");
        assert_eq!(k.builtin(), None);
        assert_eq!(k.as_str(), s);
        assert_eq!(k.to_string(), s);
        assert_eq!(serde_json::to_value(&k).unwrap(), json!(s));
        assert_eq!(serde_json::from_value::<ArtifactKind>(json!(s)).unwrap(), k);
        assert_eq!(
            k,
            ArtifactKind::Pack {
                plugin: plugin.into(),
                name: name.into()
            }
        );
        let (publisher, pname) = plugin[1..].split_once('/').unwrap();
        assert_eq!(
            k.dir_segments(),
            [
                &format!("@{publisher}")[..],
                pname,
                kind_dir_of(name).as_str()
            ]
        );
    }
    for b in BuiltinArtifactKind::ALL {
        assert_eq!(ArtifactKind::parse(b.as_str()).unwrap(), b);
    }
    for bad in [
        "",
        "speech",              // a bare name that is not a built-in
        "Transcript",          // built-ins are exact
        "@acme/vision",        // no kind
        "@acme/vision:",       // empty kind
        "@acme/vision:Faces",  // upper-case first
        "@acme/vision:1faces", // digit first
        "@acme/vision:fa-ces", // `-` in the kind
        "@acme/vision:fa_ces",
        "@acme/vision:faces:more", // `:` in the kind
        "@acme/vision:fa.ces",
        "@acme/vision:fa/ces",
        "@acme/vision:façes",
        "acme/vision:faces",  // no `@`
        "@acme:faces",        // no name
        "@Acme/vision:faces", // the id's grammar
        "@acme/vision-:faces",
        "@acme/vi--sion:faces",
        "@a/vision:faces", // a publisher of one character
        "@acme/con:faces", // a device name
        "@COM1/vision:faces",
        "@acme/vision/x:faces",
        " @acme/vision:faces",
        &format!("@acme/vision:a{}", "b".repeat(64)), // 65 characters
        &format!("@{}/vision:faces", "p".repeat(40)),
        &format!("@acme/{}:faces", "n".repeat(65)),
    ] {
        assert!(ArtifactKind::parse(bad).is_err(), "{bad:?}");
        assert!(
            serde_json::from_value::<ArtifactKind>(json!(bad)).is_err(),
            "{bad:?}"
        );
    }
}

/// The directory name of a pack kind's `<kind>`, spelled out independently of fin-core: each
/// ASCII uppercase `X` becomes `_x` (#460).
fn kind_dir_of(name: &str) -> String {
    name.chars()
        .flat_map(|c| {
            if c.is_ascii_uppercase() {
                vec!['_', c.to_ascii_lowercase()]
            } else {
                vec![c]
            }
        })
        .collect()
}

#[test]
fn two_spellings_of_a_pack_kind_are_two_directories_on_every_os() {
    // #460: `<kind>` carries case; its directory name does not (each uppercase `X` is `_x`).
    let segs = |s: &str| -> Vec<String> {
        let k = ArtifactKind::parse(s).unwrap();
        k.dir_segments()
            .into_iter()
            .map(|c| c.into_owned())
            .collect()
    };
    assert_eq!(segs("@acme/vision:faces"), ["@acme", "vision", "faces"]);
    assert_eq!(segs("@acme/vision:fAces"), ["@acme", "vision", "f_aces"]);
    assert_eq!(
        segs("@acme/vision:faceBoxes2"),
        ["@acme", "vision", "face_boxes2"]
    );
    // The longest: 64 characters, 63 of them uppercase, is a 127-byte name, and decodes back.
    let long = format!("a{}", "B".repeat(63));
    let long_dir = format!("a{}", "_b".repeat(63));
    assert_eq!(long_dir.len(), 127);
    for (kind, dir) in [
        ("faces", "faces"),
        ("fAces", "f_aces"),
        ("faceBoxes2", "face_boxes2"),
        ("x", "x"),
        ("aB1C", "a_b1_c"),
        (long.as_str(), long_dir.as_str()),
    ] {
        assert_eq!(encode_pack_kind_dir(kind), dir, "{kind}");
        assert_eq!(decode_pack_kind_dir(dir).as_deref(), Some(kind), "{dir}");
    }
    assert!(!encode_pack_kind_dir("faces").eq_ignore_ascii_case(&encode_pack_kind_dir("fAces")));
    // Only canonical names decode: no uppercase, every `_` before a lowercase letter, and the
    // decoded name a pack kind.
    for bad in [
        "",
        "fAces", // an un-encoded mixed-case name (an interim build's)
        "Faces",
        "f_",
        "f__a",
        "_a",
        "f_1",
        "f_A",
        "fa-ces",
        "fa.ces",
        "1faces",
        "façes",
        &format!("a{}", "_b".repeat(64)), // decodes to 65 characters
        &format!("a{}", "b".repeat(64)),
    ] {
        assert_eq!(decode_pack_kind_dir(bad), None, "{bad:?}");
    }
}

proptest! {
    #[test]
    fn the_kind_directory_encoding_round_trips(kind in "[a-z][A-Za-z0-9]{0,63}") {
        let dir = encode_pack_kind_dir(&kind);
        prop_assert!(!dir.bytes().any(|b| b.is_ascii_uppercase()));
        prop_assert!(dir.len() <= 127);
        prop_assert_eq!(dir.as_ref(), kind_dir_of(&kind));
        prop_assert_eq!(decode_pack_kind_dir(&dir), Some(kind.clone()));
        // An encoded name is a device name only when the kind already is (`artifactKindReserved`).
        prop_assert!(!is_device_name(&dir) || is_device_name(&kind));
    }

    #[test]
    fn only_canonical_kind_directories_decode(dir in "[a-zA-Z0-9_]{0,12}") {
        if let Some(kind) = decode_pack_kind_dir(&dir) {
            let again = encode_pack_kind_dir(&kind).into_owned();
            prop_assert_eq!(again, dir);
            prop_assert!(fin_core::analysis::pack_kind_name_ok(&kind));
        }
    }
}

#[test]
fn artifact_ref_parses_qualified_ids_from_both_ends() {
    let s = "ar:@acme/vision:faces:0123456789abcdef";
    let r = ArtifactRef::parse(s).unwrap();
    assert_eq!(r.kind, ArtifactKind::parse("@acme/vision:faces").unwrap());
    assert_eq!(r.hex16, "0123456789abcdef");
    assert_eq!(r.to_string(), s);
    assert_eq!(serde_json::from_value::<ArtifactRef>(json!(s)).unwrap(), r);
    assert_eq!(serde_json::to_value(&r).unwrap(), json!(s));
    assert_eq!(
        ArtifactRef::new(r.kind.clone(), "0123456789abcdef").unwrap(),
        r
    );
    // The longest ref: a 39-character publisher, a 64-character name and a 64-character kind.
    let longest = format!(
        "ar:@{}/{}:a{}:0123456789abcdef",
        "p".repeat(39),
        "n".repeat(64),
        "b".repeat(63)
    );
    assert_eq!(longest.len(), 190);
    assert_eq!(ArtifactRef::parse(&longest).unwrap().to_string(), longest);
    // A recipe's ref with a pack kind: the kind is not hashed, so the hex is a built-in's.
    let pack = recipe().artifact_ref(ArtifactKind::parse("@acme/vision:faces").unwrap());
    assert_eq!(pack.hex16, id(&recipe()));
    assert_eq!(
        pack.to_string(),
        format!("ar:@acme/vision:faces:{}", id(&recipe()))
    );
    for (bad, reason) in [
        ("ar:@acme/vision:0123456789abcdef", "kind"), // no kind
        ("ar:@acme/vision:faces:0123456789abcdeF", "grammar"),
        ("ar:@acme/vision:faces:", "grammar"),
        ("ar:@acme/vision:faces:x:0123456789abcdef", "kind"),
        ("ar:@acme/vision:Faces:0123456789abcdef", "kind"),
        ("ar:@acme/con:faces:0123456789abcdef", "kind"),
        ("ar:acme/vision:faces:0123456789abcdef", "kind"),
        ("ar:@acme/vision:faces0123456789abcdef", "grammar"),
    ] {
        let e = ArtifactRef::parse(bad).expect_err(bad);
        assert_eq!(e.code, "INVALID_REQUEST", "{bad}");
        assert_eq!(e.details["artifact"], bad);
        assert_eq!(e.details["reason"], reason, "{bad}");
    }
}

#[test]
fn artifact_ref_refuses_bad_grammar() {
    for bad in [
        "ar:transcript:0123456789ABCDEF", // upper-case hex
        "ar:transcript:0123456789abcdE0",
        "ar:transcript:0123456789abcde",   // 15 digits
        "ar:transcript:0123456789abcdef0", // 17 digits
        "ar:speech:0123456789abcdef",      // unknown kind
        "ar:Transcript:0123456789abcdef",
        "ar:transcript:0123456789abcdef:", // extra `:`
        "ar:transcript::0123456789abcdef",
        "ar::transcript:0123456789abcdef",
        "ar:transcript:01234567:89abcdef",
        "AR:transcript:0123456789abcdef",
        "tr:transcript:0123456789abcdef",
        "transcript:0123456789abcdef",
        " ar:transcript:0123456789abcdef",
        "ar:transcript:0123456789abcdeg",
        "ar:0123456789abcdef",
        "",
    ] {
        let e = ArtifactRef::parse(bad).expect_err(bad);
        assert_eq!(e.code, "INVALID_REQUEST", "{bad}");
        assert_eq!(e.details["artifact"], bad);
        assert!(
            serde_json::from_value::<ArtifactRef>(json!(bad)).is_err(),
            "{bad}"
        );
    }
    assert_eq!(
        ArtifactRef::parse("ar:speech:0123456789abcdef")
            .unwrap_err()
            .details["reason"],
        "kind"
    );
    assert_eq!(
        ArtifactRef::parse("ar:transcript:0123")
            .unwrap_err()
            .details["reason"],
        "grammar"
    );
    assert!(ArtifactRef::new(BuiltinArtifactKind::Beats, "0123456789abcdef").is_ok());
    assert!(ArtifactRef::new(BuiltinArtifactKind::Beats, "0123456789abcdeF").is_err());
}

/// The plugin-id grammar fin-core holds (`fin-plugin-api`'s `PluginId::parse` is held equal to
/// it by a test there).
#[test]
fn plugin_id_grammar() {
    for ok in ["@acme/vision", "@a1/b2", "@finisher/speech", "@dev/x-y"] {
        assert!(plugin_id_ok(ok), "{ok}");
    }
    for bad in [
        "",
        "@",
        "@/",
        "@acme",
        "@acme/",
        "@/vision",
        "acme/vision",
        "@a/vision",
        "@acme/v",
        "@-acme/vision",
        "@acme-/vision",
        "@ac--me/vision",
        "@acme/Vision",
        "@acme/vision/x",
        "@nul/vision",
        "@acme/LPT9",
        "@acme/com1",
    ] {
        assert!(!plugin_id_ok(bad), "{bad}");
    }
    assert!(RESERVED_DEVICE_NAMES.contains(&"aux"));
}

// ---------------------------------------------------------------------------------------------
// Recipes
// ---------------------------------------------------------------------------------------------

const SHA_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const SHA_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn recipe() -> Recipe {
    Recipe {
        spec: RecipeSpec {
            analyzer: "@finisher/speech/transcribe".into(),
            analyzer_version: "1.0.0+s1".into(),
            models: vec![SHA_A.into(), SHA_B.into()],
            params: json!({"language": "en", "vad": {"minSpeechMs": 250, "thresholdPermille": 500}}),
        },
        input: RecipeInput {
            fingerprint: "fp:0123456789abcdef".into(),
            stream: 1,
            language: None,
            feed: FeedRef {
                recipe: "pcm16m".into(),
                recipe_version: 1,
                render_version: 3,
                audio_version: 2,
                decoder_class: "ffmpeg-7".into(),
            },
        },
        runtime: RuntimeClass {
            ort: "1.22.0".into(),
            provider: Provider::Cpu,
        },
    }
}

/// The recipe above in canonical form, written out by hand: keys sorted by code point at every
/// level, no whitespace, integers only, models sorted.
const CANONICAL: &str = concat!(
    r#"{"input":{"feed":{"audioVersion":2,"decoderClass":"ffmpeg-7","recipe":"pcm16m","recipeVersion":1,"renderVersion":3},"#,
    r#""fingerprint":"fp:0123456789abcdef","stream":1},"#,
    r#""runtime":{"ort":"1.22.0","provider":"cpu"},"#,
    r#""spec":{"analyzer":"@finisher/speech/transcribe","analyzerVersion":"1.0.0+s1","#,
    r#""models":["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","#,
    r#""bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"],"#,
    r#""params":{"language":"en","vad":{"minSpeechMs":250,"thresholdPermille":500}}}}"#,
);

#[test]
fn recipe_canonical_json_is_order_free() {
    let r = recipe();
    assert_eq!(r.canonical_json(), CANONICAL);
    // The same recipe written with every map's keys in another order, and the models reversed.
    let shuffled = r#"{
        "spec": {"params": {"vad": {"thresholdPermille": 500, "minSpeechMs": 250}, "language": "en"},
                 "models": ["bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"],
                 "analyzerVersion": "1.0.0+s1", "analyzer": "@finisher/speech/transcribe"},
        "runtime": {"provider": "cpu", "ort": "1.22.0"},
        "input": {"stream": 1, "feed": {"renderVersion": 3, "decoderClass": "ffmpeg-7",
                  "recipeVersion": 1, "audioVersion": 2, "recipe": "pcm16m"},
                  "fingerprint": "fp:0123456789abcdef"}
    }"#;
    let s: Recipe = serde_json::from_str(shuffled).unwrap();
    assert_eq!(s.canonical_json(), CANONICAL);
    assert_eq!(
        s.artifact_ref(BuiltinArtifactKind::Transcript),
        r.artifact_ref(BuiltinArtifactKind::Transcript)
    );
    // The generic canonical writer sorts keys by code point, not by insertion.
    let v: Value = serde_json::from_str(r#"{"b":1,"a":{"é":1,"z":2,"A":3},"":[3,1]}"#).unwrap();
    assert_eq!(
        fin_core::analysis::canonical_json(&v).unwrap(),
        r#"{"":[3,1],"a":{"A":3,"z":2,"é":1},"b":1}"#
    );
}

#[test]
fn recipe_id_golden() {
    let r = recipe();
    r.check().expect("a valid recipe");
    let expected = &blake3::hash(CANONICAL.as_bytes()).to_hex()[..16];
    let id = r.artifact_ref(BuiltinArtifactKind::Transcript);
    assert_eq!(id.hex16, expected);
    assert_eq!(id.to_string(), "ar:transcript:13b6fac7c01d1065");
    // The kind is in the ref, not in the hash.
    assert_eq!(r.artifact_ref(BuiltinArtifactKind::Beats).hex16, id.hex16);
}

/// Arch D40 (#302): an artifact id names the source by the asset record's `fingerprint` (its
/// content identity), never by where the file is or when it was touched: a recipe's input holds
/// nothing else, and refuses a member that would.
#[test]
fn recipe_input_names_content_identity_only() {
    let v = serde_json::to_value(recipe()).unwrap();
    let mut keys: Vec<&str> = v["input"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["feed", "fingerprint", "stream"]);
    for extra in ["path", "location", "root", "mtimeNs"] {
        let mut w = v.clone();
        w["input"][extra] = json!("x");
        assert!(serde_json::from_value::<Recipe>(w).is_err(), "{extra}");
    }
}

#[test]
fn recipe_refuses_floats_and_bad_models() {
    let mut r = recipe();
    r.spec.params = json!({"vad": {"threshold": 0.5}});
    let e = r.check().unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST");
    assert_eq!(e.details["reason"], "float");
    assert_eq!(e.details["path"], "/vad/threshold");
    assert!(fin_core::analysis::canonical_json(&json!([1.0])).is_err());
    // Integer-valued floats are floats too; integers beyond i64/u64 parse as floats and fail.
    assert!(fin_core::analysis::canonical_json(&json!({"a": 2.0})).is_err());
    let huge: Value = serde_json::from_str("[100000000000000000000]").unwrap();
    assert!(fin_core::analysis::canonical_json(&huge).is_err());
    // A recipe read from JSON refuses floats in params at parse time.
    let mut v = serde_json::to_value(recipe()).unwrap();
    v["spec"]["params"] = json!({"x": 1.5});
    assert!(serde_json::from_value::<Recipe>(v).is_err());

    let mut r = recipe();
    r.spec.params = json!([1, 2]);
    assert_eq!(r.check().unwrap_err().details["reason"], "paramsNotObject");
    for models in [
        vec![SHA_A.to_uppercase()],
        vec!["abc".to_string()],
        vec![SHA_A.to_string(), SHA_A.to_string()],
    ] {
        let mut r = recipe();
        r.spec.models = models;
        let e = r.check().unwrap_err();
        assert_eq!(e.details["field"], "models", "{e:?}");
    }
    let mut r = recipe();
    r.spec.analyzer = String::new();
    assert_eq!(r.check().unwrap_err().details["field"], "analyzer");
}

#[test]
fn recipe_spec_is_portable() {
    let spec = serde_json::to_value(recipe().spec).unwrap();
    let keys: Vec<&String> = spec.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["analyzer", "analyzerVersion", "models", "params"]);
    let text = recipe().spec.canonical_json();
    for machine in [
        "fingerprint",
        "stream",
        "feed",
        "runtime",
        "ort",
        "provider",
    ] {
        assert!(!text.contains(machine), "{machine} in {text}");
    }
    assert!(CANONICAL.contains(&text[1..text.len() - 1]));
    // Unknown fields are refused everywhere in a recipe.
    let mut v = serde_json::to_value(recipe()).unwrap();
    v["spec"]["fingerprint"] = json!("fp");
    assert!(serde_json::from_value::<Recipe>(v).is_err());
    let mut v = serde_json::to_value(recipe()).unwrap();
    v["runtime"]["threads"] = json!(4);
    assert!(serde_json::from_value::<Recipe>(v).is_err());
}

fn id(r: &Recipe) -> String {
    r.artifact_ref(BuiltinArtifactKind::Transcript).hex16
}

macro_rules! moves {
    ($name:ident, $strategy:expr, |$r:ident, $v:ident| $set:expr) => {
        proptest! {
            #![proptest_config(ProptestConfig::with_cases(64))]
            #[test]
            fn $name($v in $strategy) {
                let base = recipe();
                let mut $r = recipe();
                $set;
                prop_assume!($r != base);
                prop_assert_ne!(id(&$r), id(&base));
            }
        }
    };
}

mod recipe_id_moves_with_each_field {
    use super::*;

    moves!(analyzer, "[a-z@/]{1,24}", |r, v| r.spec.analyzer = v);
    moves!(analyzer_version, "[0-9.+s]{1,12}", |r, v| r
        .spec
        .analyzer_version =
        v);
    moves!(models, "[0-9a-f]{64}", |r, v| r.spec.models[0] = v);
    moves!(models_added, "[0-9a-f]{64}", |r, v| r.spec.models.push(v));
    moves!(
        params,
        any::<i64>(),
        |r, v| r.spec.params["vad"]["minSpeechMs"] = json!(v)
    );
    moves!(
        params_default_added,
        any::<u32>(),
        |r, v| r.spec.params["beam"] = json!(v)
    );
    moves!(fingerprint, "[a-z0-9:]{1,24}", |r, v| r.input.fingerprint =
        v);
    moves!(stream, any::<u32>(), |r, v| r.input.stream = v);
    moves!(feed_recipe, "[a-z0-9]{1,12}", |r, v| r.input.feed.recipe =
        v);
    moves!(feed_recipe_version, any::<u32>(), |r, v| r
        .input
        .feed
        .recipe_version =
        v);
    moves!(feed_render_version, any::<u32>(), |r, v| r
        .input
        .feed
        .render_version =
        v);
    moves!(feed_audio_version, any::<u32>(), |r, v| r
        .input
        .feed
        .audio_version =
        v);
    moves!(feed_decoder_class, "[a-z0-9-]{1,12}", |r, v| r
        .input
        .feed
        .decoder_class =
        v);
    moves!(runtime_ort, "[0-9.]{1,10}", |r, v| r.runtime.ort = v);
    moves!(runtime_provider, Just(Provider::Gpu), |r, v| r
        .runtime
        .provider =
        v);
}

// ---------------------------------------------------------------------------------------------
// The transcript
// ---------------------------------------------------------------------------------------------

fn word(text: &str, start: u64, end: u64) -> TWord {
    TWord {
        text: text.into(),
        spoken: None,
        start_ms: start,
        end_ms: end,
        conf: 0.9,
        timing: WordTiming::Aligned,
        speaker: None,
        filler: false,
    }
}

/// Five words in two segments, one silence between them: "So um we start. Right now."
fn transcript() -> Transcript {
    let mut um = word("um", 300, 500);
    um.filler = true;
    let mut now = word("now.", 2600, 2900);
    now.timing = WordTiming::Interpolated;
    Transcript {
        language: "en".into(),
        models: TranscriptModels {
            asr: "parakeet-tdt-0.6b-v2".into(),
            aligner: "wav2vec2-base-960h".into(),
            corrector: "starts-gbt-1".into(),
        },
        words: vec![
            word("So", 100, 250),
            um,
            word("we", 600, 700),
            word("start.", 700, 1100),
            word("Right", 2000, 2400),
            now,
        ],
        segments: vec![
            Segment {
                start_ms: 100,
                end_ms: 1100,
                words: [0, 4],
            },
            Segment {
                start_ms: 2000,
                end_ms: 2900,
                words: [4, 6],
            },
        ],
        silences: vec![Span {
            start_ms: 1100,
            end_ms: 2000,
        }],
    }
}

const DURATION: u64 = 3000;

fn rule(t: &Transcript) -> String {
    let e: CoreError = t.validate(DURATION).expect_err("invalid");
    assert_eq!(e.code, "PLUGIN_OUTPUT_INVALID");
    assert_eq!(e.details["reason"], "schema");
    e.details["rule"].as_str().unwrap().to_string()
}

#[test]
fn transcript_validate_rules() {
    let t = transcript();
    t.validate(DURATION).expect("the fixture is valid");
    // JSON round trip, camelCase, `spoken` and `speaker` omitted when absent.
    let json = serde_json::to_string(&t).unwrap();
    assert!(json.contains(r#"{"text":"So","startMs":100,"endMs":250,"conf":0.9,"timing":"aligned","filler":false}"#), "{json}");
    assert_eq!(Transcript::from_json(json.as_bytes(), DURATION).unwrap(), t);
    assert_eq!(fin_core::analysis::TRANSCRIPT_KV, 1);

    let case = |f: &dyn Fn(&mut Transcript), want: &str| {
        let mut t = transcript();
        f(&mut t);
        if want == "valid" {
            t.validate(DURATION).expect("valid");
        } else {
            assert_eq!(rule(&t), want);
        }
    };
    // startMs ≤ endMs, for words, segments and silences.
    case(&|t| t.words[0].end_ms = 50, "spanOrder");
    case(&|t| t.segments[0].end_ms = 50, "spanOrder");
    case(&|t| t.silences[0].end_ms = 1000, "spanOrder");
    // Words non-overlapping and in order.
    case(&|t| t.words[2].start_ms = 450, "wordOrder");
    case(&|t| t.words.swap(0, 2), "wordOrder");
    // Every time within the input's duration.
    case(&|t| t.words[5].end_ms = 3001, "duration");
    case(&|t| t.segments[1].end_ms = 3001, "duration");
    case(
        &|t| {
            t.silences[0] = Span {
                start_ms: 2950,
                end_ms: 3001,
            }
        },
        "duration",
    );
    // Segments cover word ranges in order.
    case(&|t| t.segments[1].words = [4, 7], "segmentRange");
    case(&|t| t.segments[1].words = [4, 4], "segmentRange");
    case(&|t| t.segments[1].words = [3, 6], "segmentOrder");
    case(&|t| t.segments[1].start_ms = 1000, "segmentOrder");
    // Swapped, the first segment no longer starts at word 0.
    case(&|t| t.segments.swap(0, 1), "segmentGap");
    case(&|t| t.segments[0].start_ms = 150, "segmentCover");
    case(&|t| t.segments[1].end_ms = 2800, "segmentCover");
    // Segments are contiguous and together cover every word, [0, n): no gap, no uncovered
    // head or tail, and words need at least one segment.
    case(&|t| t.segments[0].words = [1, 4], "segmentGap");
    case(&|t| t.segments[1].words = [5, 6], "segmentGap");
    case(&|t| t.segments[1].words = [4, 5], "segmentGap");
    case(&|t| t.segments.clear(), "segmentGap");
    case(
        &|t| {
            t.words.clear();
            t.segments.clear();
        },
        "valid",
    );
    // Silences ordered, and disjoint from aligned words (an interpolated word may sit in one).
    case(&|t| t.silences[0].start_ms = 1000, "silenceOverlapsWord");
    case(
        &|t| {
            t.silences.push(Span {
                start_ms: 2900,
                end_ms: 3000,
            })
        },
        "valid",
    );
    case(
        &|t| {
            t.silences.push(Span {
                start_ms: 1500,
                end_ms: 1600,
            })
        },
        "silenceOrder",
    );
    case(
        &|t| {
            t.silences.push(Span {
                start_ms: 2700,
                end_ms: 2800,
            })
        },
        "valid",
    );
    case(&|t| t.words[2].start_ms = 650, "valid");
    // conf in [0, 1].
    case(&|t| t.words[1].conf = 1.01, "conf");
    case(&|t| t.words[1].conf = -0.0001, "conf");
    case(&|t| t.words[1].conf = f64::NAN, "conf");
    // 256 bytes of UTF-8 per word's text and spoken; empty text is refused.
    case(&|t| t.words[0].text = "ж".repeat(129), "wordBytes");
    case(&|t| t.words[0].spoken = Some("a".repeat(257)), "wordBytes");
    case(&|t| t.words[0].text = String::new(), "wordEmpty");
    case(&|t| t.words[0].spoken = Some(String::new()), "wordEmpty");
    // Whitespace alone is empty too.
    for blank in [" ", "\u{3000}", "\u{a0} "] {
        case(&|t| t.words[0].text = blank.into(), "wordEmpty");
        case(&|t| t.words[0].spoken = Some(blank.into()), "wordEmpty");
    }
    // No control or bidi characters.
    for bad in [
        "a\nb",
        "a\u{7}",
        "\u{202e}abc",
        "a\u{2066}",
        "a\u{200f}",
        "a\u{2028}",
        "a\u{85}",
    ] {
        let bad = bad.to_string();
        case(&|t| t.words[3].text = bad.clone(), "wordCharacter");
        case(&|t| t.words[3].spoken = Some(bad.clone()), "wordCharacter");
    }
    // The language is a BCP 47 shape.
    case(&|t| t.language = "english!".into(), "language");
    case(&|t| t.language = String::new(), "language");

    // At most 2²⁰ words (checked before anything per word).
    let mut big = transcript();
    big.words = (0..(1u64 << 20) + 1).map(|i| word("a", i, i)).collect();
    big.segments = vec![Segment {
        start_ms: 0,
        end_ms: 1 << 20,
        words: [0, (1 << 20) + 1],
    }];
    big.silences.clear();
    assert_eq!(
        big.validate(u64::MAX).unwrap_err().details["rule"],
        "wordCount"
    );
    drop(big);
    // (Exactly 2²⁰ words always pass 64 MiB of JSON, so the boundary is tested in the crate's
    // unit tests on reduced limits.)

    // At most 64 MiB of JSON: of the file read, and of the transcript itself (`validate`
    // measures its serialised length), whatever its word count.
    let e = Transcript::from_json(&vec![b' '; (64 << 20) + 1], DURATION).unwrap_err();
    assert_eq!(e.details["rule"], "jsonSize");
    let mut fat = transcript();
    let n = 220_000u64;
    fat.words = (0..n)
        .map(|i| word(&"x".repeat(255), i * 10, i * 10 + 5))
        .collect();
    fat.segments = vec![Segment {
        start_ms: 0,
        end_ms: n * 10,
        words: [0, n as u32],
    }];
    fat.silences.clear();
    assert!(serde_json::to_vec(&fat).unwrap().len() > 64 << 20);
    assert_eq!(
        fat.validate(u64::MAX).unwrap_err().details["rule"],
        "jsonSize"
    );
    fat.words.truncate(150_000);
    fat.segments[0] = Segment {
        start_ms: 0,
        end_ms: 1_500_000,
        words: [0, 150_000],
    };
    assert!(serde_json::to_vec(&fat).unwrap().len() < 64 << 20);
    fat.validate(u64::MAX).expect("under 64 MiB");
    drop(fat);
    // The error names where the rule broke.
    let mut t = transcript();
    t.words[4].conf = 2.0;
    assert_eq!(t.validate(DURATION).unwrap_err().details["at"], "/words/4");
}

#[test]
fn transcript_refuses_speaker_in_v1() {
    let mut t = transcript();
    t.words[2].speaker = Some("s1".into());
    assert_eq!(rule(&t), "speaker");
    let json = serde_json::to_string(&t).unwrap();
    assert!(json.contains(r#""speaker":"s1""#));
    assert_eq!(
        Transcript::from_json(json.as_bytes(), DURATION)
            .unwrap_err()
            .details["rule"],
        "speaker"
    );
    // A present key is refused whatever it holds, `null` included: a stored kv 1 artifact
    // never carries `speaker`.
    let mut v = serde_json::to_value(transcript()).unwrap();
    for held in [json!(null), json!(1), json!({}), json!("")] {
        v["words"][2]["speaker"] = held.clone();
        let e = Transcript::from_json(&serde_json::to_vec(&v).unwrap(), DURATION).unwrap_err();
        assert_eq!(e.code, "PLUGIN_OUTPUT_INVALID");
        assert_eq!(e.details["rule"], "speaker", "{held}");
    }
}

#[test]
fn transcript_refuses_unknown_field() {
    let base = serde_json::to_value(transcript()).unwrap();
    let edits: [fn(&mut Value); 5] = [
        |v| v["kv"] = json!(1),
        |v| v["models"]["vad"] = json!("silero"),
        |v| v["words"][0]["start"] = json!(1),
        |v| v["segments"][0]["text"] = json!("x"),
        |v| v["silences"][0]["kind"] = json!("pause"),
    ];
    for edit in edits {
        let mut v = base.clone();
        edit(&mut v);
        let bytes = serde_json::to_vec(&v).unwrap();
        let e = Transcript::from_json(&bytes, DURATION).unwrap_err();
        assert_eq!(e.code, "PLUGIN_OUTPUT_INVALID");
        assert_eq!(e.details["rule"], "json", "{v}");
    }
    // A missing required field is refused too (`filler` is not optional).
    let mut v = base.clone();
    v["words"][0].as_object_mut().unwrap().remove("filler");
    assert!(Transcript::from_json(&serde_json::to_vec(&v).unwrap(), DURATION).is_err());
}

// ---------------------------------------------------------------------------------------------
// Marks
// ---------------------------------------------------------------------------------------------

fn indices(m: &fin_core::analysis::Marks) -> Vec<u32> {
    m.marks.iter().map(|m| m.index).collect()
}

#[test]
fn marks_window_and_decimation() {
    let t = transcript();
    let all = marks(&t, MarkSet::Words, 0, DURATION, 100);
    assert_eq!(indices(&all), [0, 1, 2, 3, 4, 5]);
    assert_eq!((all.total, all.step), (6, 1));
    assert_eq!(all.marks[1].text.as_deref(), Some("um"));
    assert_eq!((all.marks[1].start_ms, all.marks[1].end_ms), (300, 500));

    // The window is half-open: a word ending at `from` or starting at `to` is outside.
    let w = marks(&t, MarkSet::Words, 250, 700, 100);
    assert_eq!(indices(&w), [1, 2]);
    assert_eq!(w.total, 2);
    // A word straddling either edge is inside.
    assert_eq!(
        indices(&marks(&t, MarkSet::Words, 650, 2100, 100)),
        [2, 3, 4]
    );

    // Empty windows: from == to, from > to, a window between words, max 0.
    for (from, to, max) in [
        (700, 700, 10),
        (900, 100, 10),
        (1200, 1900, 10),
        (0, 3000, 0),
    ] {
        let m = marks(&t, MarkSet::Words, from, to, max);
        assert!(m.marks.is_empty(), "{from}..{to} max {max}");
    }
    assert_eq!(marks(&t, MarkSet::Words, 1200, 1900, 10).total, 0);

    // Segments, silences, fillers.
    assert_eq!(
        indices(&marks(&t, MarkSet::Segments, 0, DURATION, 10)),
        [0, 1]
    );
    assert_eq!(
        indices(&marks(&t, MarkSet::Segments, 1500, 1600, 10)),
        Vec::<u32>::new()
    );
    let s = marks(&t, MarkSet::Silences, 0, DURATION, 10);
    assert_eq!((s.marks[0].start_ms, s.marks[0].end_ms), (1100, 2000));
    assert!(s.marks[0].text.is_none());
    let f = marks(&t, MarkSet::Fillers, 0, DURATION, 10);
    assert_eq!(indices(&f), [1]);
    assert_eq!(f.marks[0].text.as_deref(), Some("um"));

    // Decimation: k = ⌈n / max⌉, every k-th mark, first and last kept, never more than max.
    let mut long = transcript();
    long.words = (0..10u64).map(|i| word("w", i * 10, i * 10 + 5)).collect();
    long.segments = vec![Segment {
        start_ms: 0,
        end_ms: 95,
        words: [0, 10],
    }];
    long.silences.clear();
    long.validate(DURATION).unwrap();
    let d = |max| marks(&long, MarkSet::Words, 0, DURATION, max);
    assert_eq!(indices(&d(5)), [0, 2, 4, 6, 9]);
    assert_eq!(d(5).step, 2);
    assert_eq!(indices(&d(4)), [0, 3, 6, 9]);
    assert_eq!(indices(&d(3)), [0, 4, 9]);
    assert_eq!(indices(&d(6)), [0, 2, 4, 6, 8, 9]);
    assert_eq!(indices(&d(2)), [0, 9]);
    assert_eq!(indices(&d(1)), [0]);
    assert_eq!(indices(&d(10)), (0..10).collect::<Vec<_>>());
    for max in 1..=12 {
        let m = d(max);
        assert!(m.marks.len() <= max as usize);
        assert_eq!(m.total, 10);
        assert_eq!(m.marks[0].index, 0);
        if max >= 2 {
            assert_eq!(m.marks.last().unwrap().index, 9);
        }
    }
    // Decimation applies to the window, not the whole list.
    assert_eq!(indices(&marks(&long, MarkSet::Words, 30, 75, 2)), [3, 7]);
    // Deterministic: the same call gives the same marks.
    assert_eq!(d(3), d(3));
}

#[test]
fn marks_reserved_sets_refused() {
    for name in ["words", "segments", "silences", "fillers"] {
        let set = MarkSet::parse(name).expect(name);
        assert_eq!(set.as_str(), name);
        assert_eq!(serde_json::to_value(set).unwrap(), json!(name));
    }
    for name in ["cuts", "beats", "downbeats", "loudness", "classes"] {
        let e = MarkSet::parse(name).unwrap_err();
        assert_eq!(e.code, "INVALID_REQUEST");
        assert_eq!(e.details["reason"], "reserved", "{name}");
        assert!(serde_json::from_value::<MarkSet>(json!(name)).is_err());
    }
    let e = MarkSet::parse("sentences").unwrap_err();
    assert_eq!(e.details["reason"], "unknown");
    assert_eq!(
        fin_core::analysis::RESERVED_MARK_SETS,
        ["cuts", "beats", "downbeats", "loudness", "classes"]
    );
}

// ---------------------------------------------------------------------------------------------
// The model and the build
// ---------------------------------------------------------------------------------------------

#[test]
fn artifact_ref_schema_names_every_kind() {
    let schema = fin_core::json_schema_with(fin_core::analysis::register_schemas);
    let all: Vec<&str> = BuiltinArtifactKind::ALL
        .iter()
        .map(|k| k.as_str())
        .collect();
    let builtins = format!("({})", all.join("|"));
    let pack = "@[a-z0-9][a-z0-9-]{1,38}/[a-z0-9][a-z0-9-]{1,63}:[a-z][A-Za-z0-9]{0,63}";
    // `ar:<built-in | @<plugin id>:<kind>>:<hex16>` (#313 Decision 2).
    let pattern = schema["$defs"]["ArtifactRef"]["pattern"].as_str().unwrap();
    assert_eq!(pattern, format!("^ar:({builtins}|{pack}):[0-9a-f]{{16}}$"));
    // The kind's own schema: the same alternatives, a string.
    let kind = &schema["$defs"]["ArtifactKind"];
    assert_eq!(kind["type"], "string");
    assert_eq!(kind["pattern"], format!("^({builtins}|{pack})$"));
    // And the built-ins' enum lists the same names.
    let names: Vec<&str> = schema["$defs"]["BuiltinArtifactKind"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(names, all);
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "check() first")]
fn recipe_id_of_an_unchecked_recipe_is_a_debug_assertion() {
    let mut r = recipe();
    r.spec.params = json!({"threshold": 0.5});
    let _ = r.artifact_ref(BuiltinArtifactKind::Transcript);
}

#[test]
fn caption_source_serialisation_unchanged() {
    // 4C's bytes: `artifact` is a plain string, whatever it holds (no parse on read).
    let legacy = r#"{"artifact":"art2","wordRange":[0,1]}"#;
    let s: CaptionSource = serde_json::from_str(legacy).unwrap();
    assert_eq!(serde_json::to_string(&s).unwrap(), legacy);
    let new = CaptionSource {
        artifact: ArtifactRef::parse("ar:transcript:0123456789abcdef")
            .unwrap()
            .to_string(),
        word_range: [3, 9],
    };
    assert_eq!(
        serde_json::to_string(&new).unwrap(),
        r#"{"artifact":"ar:transcript:0123456789abcdef","wordRange":[3,9]}"#
    );
    // Any text round-trips unchanged, a pack kind's ref included (#313 Decision 5: no parse
    // on read, no model schema step).
    for text in [
        r#"{"artifact":"ar:transcript:0123456789abcdef","wordRange":[3,9]}"#,
        r#"{"artifact":"ar:@acme/vision:faces:0123456789abcdef","wordRange":[0,2]}"#,
    ] {
        let s: CaptionSource = serde_json::from_str(text).unwrap();
        assert_eq!(serde_json::to_string(&s).unwrap(), text);
    }
    // The schema keeps `artifact: string` with no pattern.
    let schema = fin_core::json_schema();
    let cs = &schema["$defs"]["CaptionSource"];
    assert_eq!(cs["properties"]["artifact"]["type"], "string");
    assert!(cs["properties"]["artifact"].get("pattern").is_none());
    assert_eq!(cs["required"], json!(["artifact", "wordRange"]), "{cs}");
}

#[test]
fn analysis_is_wasm_clean() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    // fin-core is one of the crates the wasm32 gate builds.
    let gate = std::fs::read_to_string(format!("{root}/scripts/check-wasm-deps.mjs")).unwrap();
    let crates = gate
        .lines()
        .find(|l| l.starts_with("export const CRATES"))
        .unwrap();
    assert!(crates.contains("\"fin-core\""), "{crates}");
    // The analysis module reaches no OS facility and no float transcendental.
    let dir = format!("{}/src/analysis", env!("CARGO_MANIFEST_DIR"));
    let mut seen = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        for banned in [
            "std::fs",
            "std::env",
            "std::time",
            "std::thread",
            "std::process",
            "std::net",
            "Instant",
            "SystemTime",
            "rand",
            "HashMap",
            "HashSet",
            ".sqrt(",
            ".ln(",
            ".exp(",
            ".powf(",
            ".sin(",
            ".cos(",
        ] {
            assert!(!text.contains(banned), "{} uses {banned}", path.display());
        }
        seen += 1;
    }
    assert!(seen >= 5, "mod, artifact, recipe, transcript, marks");
    // fin-core's normal dependencies are the pure ones it had plus blake3 (portable on wasm32).
    let manifest =
        std::fs::read_to_string(format!("{}/Cargo.toml", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let deps = manifest
        .split("[dependencies]")
        .nth(1)
        .unwrap()
        .split("\n[")
        .next()
        .unwrap();
    let names: Vec<&str> = deps
        .lines()
        .filter(|l| !l.trim_start().starts_with('#') && l.contains('='))
        .map(|l| l.split('=').next().unwrap().trim())
        .collect();
    assert_eq!(
        names,
        [
            "blake3",
            "libm",
            "schemars",
            "serde",
            "serde_json",
            "thiserror",
            "unicode-script"
        ]
    );
}
