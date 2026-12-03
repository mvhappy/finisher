//! 8L Task 8 (Decision 8): `plugin.file` v1 diagnostics event payload, keyed through
//! `fin-node`'s `recordPlugin` (`plugin_payloads`), with no file names, no paths, no receipt
//! text, bundled-only plugin naming, and sizes as log₂ buckets.

use fin_core::events::names::BUNDLED_PLUGINS;
use fin_core::events::payloads::*;
use fin_core::events::*;
use serde_json::{Value, json};

fn key(data: &[u8]) -> [u8; 16] {
    let full = blake3::keyed_hash(&[9; 32], data);
    full.as_bytes()[..16].try_into().unwrap()
}

fn hash(s: &str) -> Option<Hashed> {
    Some(Hashed::from_bytes(&key(s.as_bytes())))
}

fn id_ref(s: &str) -> Option<IdRef> {
    Some(IdRef::classify(s).unwrap_or_else(|_| IdRef::from_hashed(hash(s).unwrap())))
}

const ON: PluginKeys = PluginKeys {
    hash: &hash,
    id_ref: &id_ref,
    training: true,
};

fn strings<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
    match v {
        Value::String(s) => out.push(s),
        Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        Value::Object(o) => o.iter().for_each(|(k, x)| {
            out.push(k);
            strings(x, out)
        }),
        _ => {}
    }
}

#[test]
fn plugin_file_registered_v1() {
    let spec = kind("plugin.file", 1).expect("plugin.file v1 registered");
    assert!(!spec.reserved && !spec.training_only);
    assert_eq!(spec.sources, &[Source::Finisherd]);
    assert!(kind("plugin.file", 0).is_none());

    let schema = (spec.schema)();
    assert_eq!(
        schema["properties"]["plugin"]["$ref"],
        json!("#/$defs/PluginRef"),
        "{schema}"
    );
    assert_eq!(
        schema["properties"]["command"]["$ref"],
        json!("#/$defs/Hashed"),
        "{schema}"
    );
    assert_eq!(
        schema["$defs"]["PluginFileDirection"]["enum"],
        json!(["import", "export", "publish"])
    );
    assert_eq!(
        schema["$defs"]["PluginFileOutcome"]["enum"],
        json!([
            "ok", "accepted", "rebased", "conflict", "refused", "invalid", "timeout", "failed"
        ])
    );

    let sample = AnyPayload::from(PluginFileEvent {
        plugin: PluginRef::of("@acme/fancy", hash).unwrap(),
        command: hash("@acme/fancy/import-srt").unwrap(),
        direction: PluginFileDirection::Import,
        outcome: PluginFileOutcome::Accepted,
        code: None,
        bytes_in_log2: Some(log2_bucket(4096)),
        bytes_out_log2: None,
        files_out: None,
        tx_id: IdRef::classify("01JC0000000000000000000002").ok(),
        dry_run: false,
        micros: 12_500,
    });
    let v = serde_json::to_value(&sample).unwrap();
    assert_eq!(decode_payload(spec, &v).unwrap(), sample);
    assert_eq!(
        validate_payload(spec, &v, &key, &ScrubCtx::default()).unwrap(),
        sample
    );
}

#[test]
fn journal_entry_has_no_file_names() {
    // Third-party import with forged file names, paths, receipt text, and forged bundled plugin.
    let raw_import = json!({
        "plugin": { "bundled": "finisher/formats" },
        "command": "import-srt",
        "direction": "import",
        "outcome": "accepted",
        "bytesInLog2": log2_bucket(1024),
        "txId": "01JC0000000000000000000002",
        "micros": 14_000,
        "from": "/home/alice/secret-client-movie.srt",
        "fileName": "secret-client-movie.srt",
        "path": "workspace/shared/secret-client-movie.srt",
        "receipt": { "url": "https://cdn.example.com/tok=secret", "message": "uploaded!" },
        "args": { "note": "never recorded" }
    });
    let ps = plugin_payloads("plugin.file", 1, "@acme/fancy", raw_import, &ON).unwrap();
    assert_eq!(ps.len(), 1);
    let AnyPayload::PluginFile(f) = &ps[0] else {
        panic!("expected PluginFile");
    };
    assert_eq!(f.plugin, PluginRef::of("@acme/fancy", hash).unwrap());
    assert_eq!(f.command, hash("@acme/fancy/import-srt").unwrap());
    assert_eq!(f.direction, PluginFileDirection::Import);
    assert_eq!(f.outcome, PluginFileOutcome::Accepted);
    assert_eq!(f.bytes_in_log2, Some(11));
    assert_eq!(f.bytes_out_log2, None);
    assert_eq!(
        f.tx_id.as_ref().map(|r| r.as_str()),
        Some("01JC0000000000000000000002")
    );

    // Bundled plugin export is named in the clear; command is still hashed; forged filenames dropped.
    let raw_export = json!({
        "command": "export-edl",
        "direction": "export",
        "outcome": "ok",
        "bytesOutLog2": log2_bucket(50_000),
        "filesOut": 2,
        "micros": 8_000,
        "out": "/tmp/exports/secret-cut.edl",
        "files": [{ "name": "secret-cut.edl", "path": "workspace/shared/exports/formats/secret-cut.edl" }],
        "receipt": "some receipt text"
    });
    let ps_bundled =
        plugin_payloads("plugin.file", 1, "@finisher/formats", raw_export, &ON).unwrap();
    assert_eq!(ps_bundled.len(), 1);
    let AnyPayload::PluginFile(b) = &ps_bundled[0] else {
        panic!("expected PluginFile");
    };
    assert_eq!(
        serde_json::to_value(&b.plugin).unwrap(),
        json!({ "bundled": "finisher/formats" })
    );
    assert_eq!(b.command, hash("@finisher/formats/export-edl").unwrap());
    assert_eq!(b.direction, PluginFileDirection::Export);
    assert_eq!(b.outcome, PluginFileOutcome::Ok);
    assert_eq!(b.bytes_out_log2, Some(16));
    assert_eq!(b.files_out, Some(2));

    // Publish entry with forged receipt fields: receipt text is never kept.
    let raw_publish = json!({
        "command": "upload-review",
        "direction": "publish",
        "outcome": "refused",
        "code": "EGRESS_DENIED",
        "bytesInLog2": log2_bucket(2_000_000),
        "micros": 500,
        "url": "https://review.example.com/private/123",
        "message": "secret receipt message",
        "file": "final-cut.mp4"
    });
    let ps_pub = plugin_payloads("plugin.file", 1, "@acme/pub", raw_publish, &ON).unwrap();
    assert_eq!(ps_pub.len(), 1);

    let enums = [
        "import", "export", "publish", "ok", "accepted", "rebased", "conflict", "refused",
        "invalid", "timeout", "failed", "hashed", "bundled",
    ];
    let fields = [
        "plugin",
        "command",
        "direction",
        "outcome",
        "code",
        "bytesInLog2",
        "bytesOutLog2",
        "filesOut",
        "txId",
        "dryRun",
        "micros",
    ];
    for p in [&ps[0], &ps_bundled[0], &ps_pub[0]] {
        let v = serde_json::to_value(p).unwrap();
        let text = v.to_string();
        for leak in [
            "acme",
            "fancy",
            "import-srt",
            "export-edl",
            "upload-review",
            "secret-client-movie",
            "secret-cut.edl",
            "final-cut.mp4",
            "alice",
            "example.com",
            "uploaded",
            "receipt",
            "never recorded",
        ] {
            assert!(!text.contains(leak), "leaked {leak:?} in {text}");
        }
        let mut all = Vec::new();
        strings(&v, &mut all);
        for s in all {
            let ok = enums.contains(&s)
                || fields.contains(&s)
                || BUNDLED_PLUGINS.get(s).is_some()
                || Hashed::parse(s).is_some()
                || Code::parse(s).is_some()
                || IdRef::classify(s).is_ok();
            assert!(ok, "free string {s:?} in {text}");
        }
    }

    // Missing command or non-string txId is refused as EVENT_INVALID.
    let nameless = json!({ "direction": "import", "outcome": "ok", "micros": 1 });
    assert_eq!(
        plugin_payloads("plugin.file", 1, "@acme/fancy", nameless, &ON)
            .unwrap_err()
            .code,
        "EVENT_INVALID"
    );
    let bad_tx =
        json!({ "command": "c", "direction": "import", "outcome": "ok", "txId": 7, "micros": 1 });
    assert_eq!(
        plugin_payloads("plugin.file", 1, "@acme/fancy", bad_tx, &ON)
            .unwrap_err()
            .code,
        "EVENT_INVALID"
    );
}

#[test]
fn events_off_builds_nothing() {
    let off = PluginKeys {
        hash: &|_| None,
        id_ref: &|_| None,
        training: false,
    };
    let payload = json!({
        "command": "import-srt",
        "direction": "import",
        "outcome": "accepted",
        "bytesInLog2": 10,
        "txId": "01JC0000000000000000000002",
        "micros": 5
    });
    // Third-party plugin: no hash key -> nothing built.
    assert!(
        plugin_payloads("plugin.file", 1, "@acme/fancy", payload.clone(), &off)
            .unwrap()
            .is_empty()
    );
    // Bundled plugin: PluginRef needs no key, but command hash does -> still nothing built.
    assert!(
        plugin_payloads("plugin.file", 1, "@finisher/formats", payload, &off)
            .unwrap()
            .is_empty()
    );
}
