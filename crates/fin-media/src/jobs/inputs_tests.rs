use std::collections::BTreeMap;

use fin_core::{AssetKind, AssetLocation};
use serde_json::{Value, json};

use super::*;
use crate::jobs::{
    FontFileRef, MANIFEST_VERSION, ManifestAsset, ManifestFonts, ManifestPcm, ManifestProxy,
    ProxyCodec, ProxyTier, RenderManifest,
};

#[test]
fn input_name_grammar() {
    for ok in [
        "asset:a1",
        "font:f1",
        "cache:0123abcd",
        "library:01hz",
        "fonts",
        "asset:with:colon",
    ] {
        let n = InputName::parse(ok).unwrap_or_else(|e| panic!("{ok}: {e:?}"));
        assert_eq!(n.as_str(), ok);
    }
    assert_eq!(
        InputName::parse("asset:a1").unwrap().scheme(),
        Scheme::Asset
    );
    assert_eq!(InputName::parse("asset:a1").unwrap().id(), "a1");
    assert_eq!(InputName::fonts().id(), "");
    assert_eq!(InputName::fonts().kind(), InputKind::Dir);
    assert_eq!(InputName::font("f").unwrap().kind(), InputKind::File);
    let long = format!("asset:{}", "x".repeat(INPUT_NAME_MAX));
    for bad in [
        "plugin:x",
        "asset",
        "fonts:x",
        "asset:",
        "",
        "asset:a/b",
        "asset:a\\b",
        "asset:a\0b",
        "asset:a\nb",
        "asset:a\u{7f}b",
        long.as_str(),
    ] {
        let e = InputName::parse(bad).expect_err(bad);
        assert_eq!(e.code, "JOB_INPUT_INVALID", "{bad:?}");
    }
    // Serde reads only names that parse.
    assert!(serde_json::from_value::<InputName>(json!("asset:a/b")).is_err());
    assert_eq!(
        serde_json::from_value::<InputName>(json!("cache:k")).unwrap(),
        InputName::cache("k").unwrap()
    );
}

#[test]
fn binding_round_trips() {
    let mut b = InputBinding::new();
    // `mtimeNs` and `fileId` as `fin_library::Expect` writes them (decimal; standard base64);
    // fin-workers' `bound` tests make this vector from an `Expect`.
    let file: BoundFile = serde_json::from_value(json!({
        "path": "/x/a.mp4", "size": 3, "mtimeNs": "1700000000123456789", "fileId": "AAAAAAAAAAE="
    }))
    .unwrap();
    b.inputs
        .insert(InputName::asset("a").unwrap(), Bound::Present(file));
    b.inputs.insert(
        InputName::cache("k").unwrap(),
        Bound::PresentDir { dir: "/c/k".into() },
    );
    b.inputs.insert(
        InputName::library("l").unwrap(),
        Bound::LibraryFile {
            root: "/lib".into(),
            expect: json!({ "size": 1, "mtimeNs": "2" }),
            hydrate: true,
        },
    );
    b.inputs.insert(
        InputName::asset("b").unwrap(),
        Bound::absent(Some("escapes")),
    );
    b.inputs.insert(InputName::fonts(), Bound::absent(None));
    let v = serde_json::to_value(&b).unwrap();
    assert_eq!(v["inputs"]["asset:a"]["type"], "present");
    assert_eq!(v["inputs"]["asset:a"]["mtimeNs"], "1700000000123456789");
    assert_eq!(v["inputs"]["asset:a"]["fileId"], "AAAAAAAAAAE=");
    assert_eq!(v["inputs"]["cache:k"]["type"], "presentDir");
    assert_eq!(v["inputs"]["library:l"]["type"], "libraryFile");
    assert_eq!(
        v["inputs"]["asset:b"],
        json!({ "type": "absent", "reason": "escapes" })
    );
    assert_eq!(v["inputs"]["fonts"], json!({ "type": "absent" }));
    assert_eq!(serde_json::from_value::<InputBinding>(v).unwrap(), b);
}

fn input(name: &InputName) -> JobInput {
    let source = match name.scheme() {
        Scheme::Asset => InputSource::Asset {
            asset: name.id().into(),
            location: Some(AssetLocation::project("m/a.mp4")),
            legacy: false,
        },
        Scheme::Font => InputSource::Font {
            asset: name.id().into(),
            location: None,
            legacy: true,
            sha256: "s".repeat(64),
        },
        Scheme::Cache => InputSource::Cache {
            key: name.id().into(),
            entry: CacheEntry::Proxy,
        },
        Scheme::Library => InputSource::Library {
            library: name.id().into(),
            rel: json!({ "components": [] }),
        },
        Scheme::Fonts => InputSource::Fonts {},
    };
    JobInput {
        name: name.clone(),
        kind: name.kind(),
        source,
        identity: None,
    }
}

fn full_manifest() -> RenderManifest {
    let key = "k".repeat(64);
    let pcm = "p".repeat(64);
    RenderManifest {
        version: MANIFEST_VERSION,
        assets: vec![ManifestAsset {
            asset: "a1".into(),
            kind: AssetKind::Media,
            fingerprint: "fp".into(),
            input: InputName::asset("a1").unwrap(),
            proxies: vec![ManifestProxy {
                tier: ProxyTier::Preview,
                key: key.clone(),
                input: InputName::cache(&key).unwrap(),
                codec: ProxyCodec::Av1,
            }],
        }],
        fonts: ManifestFonts {
            cache_input: Some(InputName::fonts()),
            files: vec![FontFileRef {
                sha256: "s".repeat(64),
                input: InputName::font("f1").unwrap(),
            }],
        },
        pcm: BTreeMap::from([(
            "a1".to_string(),
            ManifestPcm {
                key: pcm.clone(),
                input: InputName::cache(&pcm).unwrap(),
            },
        )]),
    }
}

#[test]
fn every_named_input_is_listed() {
    let m = full_manifest();
    let names: Vec<InputName> = m.names().into_iter().cloned().collect();
    assert_eq!(names.len(), 5);
    let all = JobInputs::new(names.iter().map(input).collect());
    all.check().unwrap();
    m.check(&all).unwrap();
    // Each kind of reference, left out of the list, is refused.
    for missing in &names {
        let less = JobInputs::new(names.iter().filter(|n| *n != missing).map(input).collect());
        let e = m.check(&less).expect_err(missing.as_str());
        assert_eq!(e.details["input"], missing.as_str());
    }
    // A version-1 manifest is never read.
    let mut old = m.clone();
    old.version = 1;
    assert_eq!(old.check(&all).unwrap_err().code, "JOB_INPUT_INVALID");
    // A listed input of the wrong kind, or listed twice.
    let mut wrong = all.clone();
    wrong.inputs[0].kind = InputKind::File;
    wrong.inputs[0].name = InputName::fonts();
    assert!(wrong.check().is_err());
    let mut twice = all.clone();
    twice.inputs.push(twice.inputs[0].clone());
    assert!(twice.check().is_err());
}

/// Every JSON string in `v` (keys and values).
fn strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(xs) => xs.iter().for_each(|x| strings(x, out)),
        Value::Object(m) => m.iter().for_each(|(k, x)| {
            out.push(k.clone());
            strings(x, out);
        }),
        _ => {}
    }
}

#[test]
fn the_manifest_and_input_list_hold_no_absolute_path() {
    let m = full_manifest();
    let list = JobInputs::new(m.names().into_iter().map(input).collect());
    let mut all = Vec::new();
    strings(&serde_json::to_value(&m).unwrap(), &mut all);
    strings(&serde_json::to_value(&list).unwrap(), &mut all);
    for s in all {
        assert!(
            !s.starts_with('/') && !s.starts_with('\\') && s.get(1..3) != Some(":\\"),
            "{s}"
        );
    }
}

#[test]
fn a_legacy_location_is_named_not_carried() {
    let (loc, legacy) = portable_location(&AssetLocation::legacy("/Users/x/a.mp4"));
    assert_eq!((loc, legacy), (None, true));
    let p = AssetLocation::project("a.mp4");
    assert_eq!(portable_location(&p), (Some(p.clone()), false));
}

#[test]
fn the_worker_snapshot_blanks_every_legacy_path() {
    use crate::jobs::JobSnapshot;
    let asset = |id: &str, loc: AssetLocation| json!({ "id": id, "kind": "media", "location": loc, "fingerprint": "fp1:x" });
    let project: fin_core::Project = serde_json::from_value(json!({
        "id": "p", "name": "p", "schemaVersion": fin_core::SCHEMA_VERSION,
        "rate": "30", "timelines": [],
        "assets": {
            "a": asset("a", AssetLocation::legacy("/Users/x/a.mp4")),
            "b": asset("b", AssetLocation::legacy("rel/b.mp4")),
            "c": asset("c", AssetLocation::project("m/c.mp4")),
        },
    }))
    .unwrap();
    let s = JobSnapshot::for_worker("main".into(), 3, project);
    assert_eq!(s.project.assets["a"].location.path, "");
    assert_eq!(s.project.assets["b"].location.path, "");
    assert_eq!(s.project.assets["c"].location.path, "m/c.mp4");
}
