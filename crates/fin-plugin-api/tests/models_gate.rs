//! Models: one file or a file set (plan 8C Decision 10) and the model licence gate
//! (Decision 9; pl §18.2).

use crate::support;

use fin_plugin_api::manifest::ModelFile;
use fin_plugin_api::validate::models::{MODEL_LICENCES, licence_ok, licence_warnings, set_digest};
use fin_plugin_api::{Invalid, Manifest, SourceClass};
use serde_json::{Value, json};
use support::{MemFiles, check, check_with, ctx, fixture, reasons, remove, set};

fn speech() -> Value {
    fixture("speech")
}

fn as_source(v: &Value, source: SourceClass) -> Result<Manifest, Vec<Invalid>> {
    check_with(v, &MemFiles::speech(), &ctx(source))
}

/// The speech fixture's problems other than the 1.2 host's refusal of `analyzers`.
fn model_reasons(v: &Value) -> Vec<String> {
    let mut r = reasons(as_source(v, SourceClass::Bundled));
    r.retain(|c| c != "PLUGIN_CONTRIBUTION_UNSUPPORTED");
    r
}

/// Parakeet: a file set.
const SET: &str = "/models/1";

#[test]
fn model_ref_file_set_digest_checked() {
    let m: Manifest = serde_json::from_value(speech()).unwrap();
    let set_ref = &m.models[1];
    let files = set_ref.files.as_deref().unwrap();
    assert_eq!(
        set_digest(files),
        (set_ref.sha256.clone(), set_ref.bytes),
        "the fixture's digest is the canonical one"
    );
    // The digest is over the files sorted by name, so their order in the manifest is free.
    let mut shuffled = files.to_vec();
    shuffled.reverse();
    assert_eq!(set_digest(&shuffled), set_digest(files));
    // The vector `scripts/check-model-pins.mjs` (Task 1, `setDigest`) computes for the same
    // files: the lock and the manifest agree on every model's digest.
    assert_eq!(
        set_digest(files).0,
        "96a3496ffa86dde3a2aaeeb2b637e535348620ed2ea0a827edde5baa7d7aaaa7"
    );
    // Its canonical JSON is `[{bytes, name, sha256}]` with sorted keys and no whitespace.
    let file = |name: &str, sha: &str, bytes: u64| ModelFile {
        name: name.into(),
        url: format!("https://models.example.org/{name}"),
        sha256: sha.into(),
        bytes,
    };
    let two = [
        file("b.bin", &"1".repeat(64), 5),
        file("a.onnx", &"0".repeat(64), 7),
    ];
    let canonical = format!(
        r#"[{{"bytes":7,"name":"a.onnx","sha256":"{}"}},{{"bytes":5,"name":"b.bin","sha256":"{}"}}]"#,
        "0".repeat(64),
        "1".repeat(64)
    );
    assert_eq!(set_digest(&two), (sha256_hex(canonical.as_bytes()), 12));
    // A set of one file is still the digest of its canonical list, never the file's own hash
    // (a single-file model uses the `url` form for that), so renaming the file changes it.
    let one = [file("a.onnx", &"0".repeat(64), 7)];
    let canonical_one = format!(
        r#"[{{"bytes":7,"name":"a.onnx","sha256":"{}"}}]"#,
        "0".repeat(64)
    );
    assert_eq!(set_digest(&one), (sha256_hex(canonical_one.as_bytes()), 7));
    assert_ne!(set_digest(&one).0, "0".repeat(64));
    let renamed = [file("b.onnx", &"0".repeat(64), 7)];
    assert_ne!(set_digest(&renamed).0, set_digest(&one).0);
    // The same vector `scripts/check-model-pins.mjs`'s `setDigest` gives for that one file.
    assert_eq!(
        set_digest(&one).0,
        "67c923c658292d1cf4d7a1a03fdd896873addfd59260537877cb844630f45c12"
    );
    // A one-file set in a manifest is checked against that digest, not the file's hash.
    let one_set = set(
        speech(),
        "/models/0",
        json!({
            "id": "silero-vad", "purpose": "speech.model.vad", "license": "MIT",
            "files": [{ "name": "a.onnx", "url": "https://models.example.org/a.onnx",
                        "sha256": "0".repeat(64), "bytes": 7 }],
            "sha256": "0".repeat(64), "bytes": 7
        }),
    );
    assert_eq!(model_reasons(&one_set), ["modelSetDigest"]);
    assert_eq!(model_reasons(&speech()), Vec::<String>::new());
    // A set whose digest or total disagrees with its files is refused.
    let v = set(speech(), &format!("{SET}/sha256"), json!("f".repeat(64)));
    assert_eq!(model_reasons(&v), ["modelSetDigest"]);
    let v = set(speech(), &format!("{SET}/bytes"), json!(2_572_009_001_u64));
    assert_eq!(model_reasons(&v), ["modelSetDigest"]);
    // So is a set whose file moved under a fixed digest.
    let v = set(speech(), &format!("{SET}/files/3/bytes"), json!(9001));
    assert_eq!(model_reasons(&v), ["modelSetDigest"]);
    let v = set(
        speech(),
        &format!("{SET}/files/0/sha256"),
        json!("0".repeat(64)),
    );
    assert_eq!(model_reasons(&v), ["modelSetDigest"]);
    // Each file is checked as a single model is.
    let v = set(
        speech(),
        &format!("{SET}/files/0/url"),
        json!("http://x.org/a"),
    );
    assert!(model_reasons(&v).contains(&"model".to_string()));
    let v = set(speech(), &format!("{SET}/files/0/sha256"), json!("ABC"));
    assert!(model_reasons(&v).contains(&"model".to_string()));
    let v = set(speech(), &format!("{SET}/files"), json!([]));
    assert_eq!(model_reasons(&v), ["modelFiles"]);
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn model_ref_url_xor_files() {
    // Neither.
    let v = remove(speech(), "/models/0/url");
    assert_eq!(model_reasons(&v), ["modelSource"]);
    // Both.
    let files = speech().pointer(&format!("{SET}/files")).unwrap().clone();
    let v = set(speech(), "/models/0/files", files);
    assert_eq!(model_reasons(&v), ["modelSource"]);
    // A single file parses with `url` and no `files` (8B's shape is unchanged).
    let m: Manifest = serde_json::from_value(fixture("code-native")).unwrap();
    assert!(m.models[0].url.is_some() && m.models[0].files.is_none());
    assert_eq!(
        serde_json::to_value(&m).unwrap()["models"],
        fixture("code-native")["models"]
    );
    assert!(check(&fixture("code-native")).is_ok());
    // A file entry refuses unknown fields.
    let v = set(speech(), &format!("{SET}/files/0/extra"), json!(1));
    assert_eq!(reasons(as_source(&v, SourceClass::Bundled)), ["schema"]);
}

#[test]
fn model_file_names_plain_and_unique() {
    for bad in [
        "",
        ".hidden",
        "-x",
        "a/b.onnx",
        "a\\b",
        "..",
        "a b",
        "é.onnx",
        "CON",
        "nul.txt",
        "trailing.",
        &"a".repeat(129),
    ] {
        let v = set(speech(), &format!("{SET}/files/3/name"), json!(bad));
        assert!(
            model_reasons(&v).contains(&"modelFileName".to_string()),
            "{bad:?}: {:?}",
            model_reasons(&v)
        );
    }
    for good in ["Vocab_2.txt", "x", "model.onnx.data", &"a".repeat(128)] {
        let v = set(speech(), &format!("{SET}/files/3/name"), json!(good));
        assert!(
            !model_reasons(&v).contains(&"modelFileName".to_string()),
            "{good:?}"
        );
    }
    let v = set(
        speech(),
        &format!("{SET}/files/3/name"),
        json!("encoder.onnx"),
    );
    assert!(model_reasons(&v).contains(&"duplicateModelFile".to_string()));
}

#[test]
fn model_gate_list_exact() {
    assert_eq!(
        MODEL_LICENCES,
        [
            "MIT",
            "Apache-2.0",
            "BSD-2-Clause",
            "BSD-3-Clause",
            "CC0-1.0",
            "CC-BY-4.0"
        ]
    );
    for ok in MODEL_LICENCES {
        assert!(licence_ok(ok), "{ok}");
    }
    for refused in [
        "CC-BY-NC-4.0",
        "CC-BY-SA-4.0",
        "OpenRAIL-M",
        "LLAMA-3",
        "unknown",
        "",
        "mit",
        "MIT OR GPL-3.0-only",
        "Apache-2.0 AND CC-BY-NC-4.0",
        "CC-BY-3.0",
        "ISC",
    ] {
        assert!(!licence_ok(refused), "{refused}");
    }
}

#[test]
fn model_gate_refuses_in_bundled_warns_elsewhere() {
    let v = set(speech(), "/models/2/license", json!("OpenRAIL-M"));
    // Bundled: refused at validation (the build fails), naming the model and its licence.
    let errs = as_source(&v, SourceClass::Bundled).unwrap_err();
    let e = errs
        .iter()
        .find(|e| e.code == "MODEL_LICENCE_REFUSED")
        .expect("refused");
    assert_eq!(e.details["model"], "whisper-large-v3-turbo");
    assert_eq!(e.details["license"], "OpenRAIL-M");
    assert_eq!(e.details["path"], "/models/2/license");
    // Registry and dev: valid, and the plan shows a `modelLicence` warning.
    let pack = set(
        fixture("code-native"),
        "/models/0/license",
        json!("OpenRAIL-M"),
    );
    let dev = set(pack.clone(), "/id", json!("@dev/tools"));
    for (v, source) in [(&pack, SourceClass::Registry), (&dev, SourceClass::Dev)] {
        let m = check_with(v, &MemFiles::full(), &ctx(source)).unwrap();
        let w = licence_warnings(&m);
        assert_eq!(w.len(), 1, "{source:?}");
        assert_eq!(w[0].code, "modelLicence");
        assert_eq!(
            w[0].details,
            json!({ "model": "tiny-model", "license": "OpenRAIL-M" })
        );
    }
    // A listed licence warns nowhere and is refused nowhere.
    let m = check(&fixture("code-native")).unwrap();
    assert!(licence_warnings(&m).is_empty());
    // Non-commercial weights stay refused from every source.
    let nc = set(
        fixture("code-native"),
        "/models/0/license",
        json!("CC-BY-NC-4.0"),
    );
    assert_eq!(reasons(check(&nc)), ["licenceNonCommercial"]);
    let nc_bundled = set(speech(), "/models/2/license", json!("CC-BY-NC-4.0"));
    let mut r = reasons(as_source(&nc_bundled, SourceClass::Bundled));
    r.retain(|c| c != "PLUGIN_CONTRIBUTION_UNSUPPORTED");
    assert_eq!(r, ["MODEL_LICENCE_REFUSED"]);
}

/// PLUG-3 (audit, 2026-11-17; amended Decision 9): non-commercial weights are refused from every
/// source, never only a plan warning; no-derivatives and share-alike are off the list like any
/// other licence: refused bundled, a `modelLicence` warning from registry and dev.
#[test]
fn model_gate_nc_refused_for_registry_and_dev() {
    let pack = |license: &str| set(fixture("code-native"), "/models/0/license", json!(license));
    let dev = |v: Value| set(v, "/id", json!("@dev/tools"));
    for source in [SourceClass::Registry, SourceClass::Dev] {
        let v = pack("CC-BY-NC-4.0");
        let v = if source == SourceClass::Dev {
            dev(v)
        } else {
            v
        };
        let errs = check_with(&v, &MemFiles::full(), &ctx(source)).unwrap_err();
        assert_eq!(
            reasons(Err(errs.clone())),
            ["licenceNonCommercial"],
            "{source:?}"
        );
        assert_eq!(errs[0].details["path"], "/models/0/license", "{source:?}");
        for off_list in ["CC-BY-ND-4.0", "CC-BY-SA-4.0"] {
            let v = pack(off_list);
            let v = if source == SourceClass::Dev {
                dev(v)
            } else {
                v
            };
            let m = check_with(&v, &MemFiles::full(), &ctx(source))
                .unwrap_or_else(|e| panic!("{source:?} {off_list}: {e:?}"));
            let w = licence_warnings(&m);
            assert_eq!(w.len(), 1, "{source:?} {off_list}");
            assert_eq!(w[0].code, "modelLicence");
            assert_eq!(
                w[0].details,
                json!({ "model": "tiny-model", "license": off_list })
            );
        }
    }
    for off_list in ["CC-BY-ND-4.0", "CC-BY-SA-4.0"] {
        let v = set(speech(), "/models/2/license", json!(off_list));
        assert_eq!(model_reasons(&v), ["MODEL_LICENCE_REFUSED"], "{off_list}");
    }
}
