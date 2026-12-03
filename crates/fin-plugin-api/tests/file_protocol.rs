//! The `plugin.file` v1 protocol (plan 8L Task 2, Decisions 3, 6 and 7): a file command's job
//! params ([`FileRun`], refusing unknown fields, carrying per direction exactly the fields that
//! direction reads) and its answer ([`FileResult`], checked against the run it answers and the
//! command's `produces`: names, extensions, the export limits, the receipt's bound).

use fin_plugin_api::manifest::FileDirection;
use fin_plugin_api::protocol::{CommandOut, FileTx};
use fin_plugin_api::protocol::{
    FILE_KIND, FILE_KIND_VERSION, FileResult, FileRun, MAX_EXPORT_BYTES, MAX_EXPORT_FILES,
    MAX_FILE_INPUT_BYTES, MAX_FILE_NAME_BYTES, MAX_RECEIPT_TEXT_BYTES, file_name_ok,
    receipt_url_ok,
};
use serde_json::{Value, json};

fn hash() -> String {
    "ab".repeat(32)
}

fn input(name: &str) -> Value {
    json!({ "name": name, "mediaType": "application/x-subrip", "bytes": 120, "blake3": hash() })
}

fn snapshot() -> Value {
    json!({ "project": "p1", "branch": "main", "rev": 7, "held": "s0123" })
}

fn run_json(direction: &str) -> Value {
    let mut v = json!({ "command": "srt", "direction": direction, "args": {} });
    match direction {
        "import" => {
            v["input"] = input("talk.srt");
            v["snapshot"] = snapshot();
        }
        "export" => v["snapshot"] = snapshot(),
        _ => v["input"] = input("talk.srt"),
    }
    v
}

fn run(direction: &str) -> FileRun {
    serde_json::from_value(run_json(direction)).expect("decodes")
}

fn decode_checked(v: Value) -> Result<FileRun, String> {
    let r: FileRun = serde_json::from_value(v).map_err(|e| e.to_string())?;
    r.check().map_err(|e| e.to_string())?;
    Ok(r)
}

fn result(v: Value) -> FileResult {
    serde_json::from_value(v).expect("a result decodes")
}

fn export_of(files: Value) -> FileResult {
    result(json!({ "direction": "export", "files": files }))
}

fn produces() -> Vec<String> {
    vec!["text/vtt".into(), "application/x-subrip".into()]
}

fn output_reason(r: &FileResult) -> (String, Value) {
    let e = r.check(&run("export"), &produces()).expect_err("refused");
    assert_eq!(e.code, "FILE_OUTPUT_INVALID", "{e:?}");
    (
        e.details["reason"].as_str().unwrap().to_string(),
        e.details["file"].clone(),
    )
}

#[test]
fn file_run_refuses_unknown_fields() {
    assert_eq!((FILE_KIND, FILE_KIND_VERSION), ("plugin.file", 1));
    for d in ["import", "export", "publish"] {
        assert!(decode_checked(run_json(d)).is_ok(), "{d}");
    }
    let mut top = run_json("import");
    top["path"] = json!("/srv/x.srt");
    assert!(serde_json::from_value::<FileRun>(top).is_err());
    let mut inner = run_json("import");
    inner["input"]["path"] = json!("/srv/x.srt");
    assert!(serde_json::from_value::<FileRun>(inner).is_err());
    let mut snap = run_json("export");
    snap["snapshot"]["head"] = json!(9);
    assert!(serde_json::from_value::<FileRun>(snap).is_err());
    // Round trip: what the host sends is what it reads back.
    let r = run("import");
    assert_eq!(serde_json::to_value(&r).unwrap(), run_json("import"));
    assert_eq!(r.direction, FileDirection::Import);
}

#[test]
fn run_fields_by_direction() {
    // import: `input` and a held `snapshot`.
    let mut v = run_json("import");
    v.as_object_mut().unwrap().remove("snapshot");
    assert!(decode_checked(v).is_err(), "import without snapshot");
    let mut v = run_json("import");
    v.as_object_mut().unwrap().remove("input");
    assert!(decode_checked(v).is_err(), "import without input");
    // export: a `snapshot` and no `input`.
    let mut v = run_json("export");
    v.as_object_mut().unwrap().remove("snapshot");
    assert!(decode_checked(v).is_err(), "export without snapshot");
    let mut v = run_json("export");
    v["input"] = input("talk.srt");
    assert!(decode_checked(v).is_err(), "export with input");
    // publish: an `input` and no `snapshot`.
    let mut v = run_json("publish");
    v.as_object_mut().unwrap().remove("input");
    assert!(decode_checked(v).is_err(), "publish without input");
    let mut v = run_json("publish");
    v["snapshot"] = snapshot();
    assert!(decode_checked(v).is_err(), "publish with snapshot");
    // The input's type is the host's table's, and its name's extension is that type's.
    let mut v = run_json("import");
    v["input"]["mediaType"] = json!("text/x-unknown");
    assert!(decode_checked(v).is_err(), "unknown media type");
    let mut v = run_json("import");
    v["input"]["name"] = json!("talk.vtt");
    assert!(decode_checked(v).is_err(), "extension of another type");
    let mut v = run_json("import");
    v["input"]["name"] = json!("TALK.SRT");
    assert!(decode_checked(v).is_ok(), "extension case is ignored");
    let mut v = run_json("import");
    v["input"]["blake3"] = json!("XYZ");
    assert!(decode_checked(v).is_err(), "malformed blake3");
    // The hash is lower-case hex only, as an analyzer's `contentBlake3`: upper case is refused.
    let mut v = run_json("import");
    v["input"]["blake3"] = json!("AB".repeat(32));
    assert!(decode_checked(v).is_err(), "upper-case blake3");
    // The input cap is 2 GiB: exactly it is staged, one byte more is not.
    assert_eq!(MAX_FILE_INPUT_BYTES, 2 << 30);
    let mut v = run_json("publish");
    v["input"]["bytes"] = json!(MAX_FILE_INPUT_BYTES);
    assert!(decode_checked(v).is_ok(), "exactly the cap");
    let mut v = run_json("publish");
    v["input"]["bytes"] = json!(MAX_FILE_INPUT_BYTES + 1);
    assert!(decode_checked(v).is_err(), "over the cap");
}

#[test]
fn file_tx_matches_command_out_tx() {
    // A full `FileTx` read as a command's `tx` and back: the same fields, the same names.
    let tx = json!({
        "ops": [{ "op": "item.delete", "item": "c1", "mode": "ripple" }],
        "schemaVersion": 3,
        "minSchemaVersion": 2
    });
    let file_tx: FileTx = serde_json::from_value(tx.clone()).expect("a FileTx");
    let mut tagged = tx.clone();
    tagged["kind"] = json!("tx");
    let out: CommandOut = serde_json::from_value(tagged.clone()).expect("a CommandOut::Tx");
    assert_eq!(file_tx.clone().into_command_out(), out);
    assert_eq!(serde_json::to_value(&out).unwrap(), tagged);
    let CommandOut::Tx {
        ops,
        schema_version,
        min_schema_version,
    } = out
    else {
        panic!("tx")
    };
    let back = FileTx {
        ops,
        schema_version,
        min_schema_version,
    };
    assert_eq!(back, file_tx);
    assert_eq!(serde_json::to_value(&back).unwrap(), tx);
}

#[test]
fn result_decoded_and_checked_without_echo() {
    let p = produces();
    let ok = json!({ "direction": "export", "files": [{ "name": "a.vtt", "mediaType": "text/vtt", "bytes": 1 }] });
    assert!(FileResult::decode_checked(&ok.to_string(), &run("export"), &p).is_ok());
    for bad in [
        "not json".to_string(),
        json!({ "direction": "export", "files": [], "secret-host-path": 1 }).to_string(),
        json!({ "direction": "teleport" }).to_string(),
    ] {
        let e = FileResult::decode_checked(&bad, &run("export"), &p).expect_err("refused");
        assert_eq!(e.code, "PLUGIN_OUTPUT_INVALID");
        assert_eq!(e.details["reason"], json!("schema"));
        assert_eq!(e.details["rule"], json!("decode"));
        assert!(
            !e.message.contains("secret-host-path") && !e.message.contains("teleport"),
            "{}",
            e.message
        );
    }
    // A decoded answer is then checked: the check's refusal comes through.
    let wrong = json!({ "direction": "import", "tx": { "ops": [] } });
    let e =
        FileResult::decode_checked(&wrong.to_string(), &run("export"), &p).expect_err("direction");
    assert_eq!(e.details["rule"], json!("direction"));
}

#[test]
fn input_name_checked() {
    assert_eq!(MAX_FILE_NAME_BYTES, 128);
    let longest = format!("{}.srt", "a".repeat(124));
    assert_eq!(longest.len(), 128);
    for ok in ["talk.srt", "Talk_2-final.v1.srt", longest.as_str()] {
        assert!(file_name_ok(ok), "{ok}");
        let mut v = run_json("import");
        v["input"]["name"] = json!(ok);
        assert!(decode_checked(v).is_ok(), "{ok}");
    }
    let too_long = format!("{}.srt", "a".repeat(125));
    for bad in [
        "../x",
        "a/b",
        "a\\b",
        "",
        too_long.as_str(),
        ".",
        "..",
        "x.srt.",
        "CON.srt",
        "a b.srt",
        ".srt",
        ".hidden.srt",
        "é.srt",
    ] {
        assert!(!file_name_ok(bad), "{bad:?}");
        let mut v = run_json("import");
        v["input"]["name"] = json!(bad);
        assert!(decode_checked(v).is_err(), "{bad:?}");
    }
}

#[test]
fn result_direction_must_match_run() {
    let import = result(json!({ "direction": "import", "tx": { "ops": [] } }));
    let export = export_of(json!([{ "name": "talk.vtt", "mediaType": "text/vtt", "bytes": 10 }]));
    let publish =
        result(json!({ "direction": "publish", "receipt": { "url": "https://example.com/v/1" } }));
    let p = produces();
    assert!(import.check(&run("import"), &[]).is_ok());
    assert!(export.check(&run("export"), &p).is_ok());
    assert!(publish.check(&run("publish"), &[]).is_ok());
    for (r, d) in [
        (&import, "export"),
        (&import, "publish"),
        (&export, "import"),
        (&export, "publish"),
        (&publish, "import"),
        (&publish, "export"),
    ] {
        let e = r.check(&run(d), &p).expect_err("direction mismatch");
        assert_eq!(e.code, "PLUGIN_OUTPUT_INVALID");
        assert_eq!(e.details["reason"], json!("schema"));
        assert_eq!(e.details["rule"], json!("direction"));
    }
    // The answer refuses unknown fields at every level, and a `tx` reads as a command's.
    for bad in [
        json!({ "direction": "import", "tx": { "ops": [] }, "extra": 1 }),
        json!({ "direction": "import", "tx": { "ops": [], "extra": 1 } }),
        json!({ "direction": "export", "files": [{ "name": "a.vtt", "mediaType": "text/vtt", "bytes": 1, "path": "/x" }] }),
        json!({ "direction": "publish", "receipt": { "token": "t" } }),
        json!({ "direction": "data", "value": 1 }),
    ] {
        assert!(
            serde_json::from_value::<FileResult>(bad.clone()).is_err(),
            "{bad}"
        );
    }
    let FileResult::Import { tx } = import else {
        panic!("import")
    };
    assert!(matches!(
        tx.into_command_out(),
        fin_plugin_api::protocol::CommandOut::Tx { .. }
    ));
}

#[test]
fn export_file_names_and_extensions_checked() {
    // A name outside the grammar is named by its index, never echoed.
    let r = export_of(json!([
        { "name": "ok.vtt", "mediaType": "text/vtt", "bytes": 1 },
        { "name": "../etc/passwd.vtt", "mediaType": "text/vtt", "bytes": 1 }
    ]));
    assert_eq!(output_reason(&r), ("name".into(), json!("#1")));
    // An extension that is not its type's, or a type the command does not produce.
    let r = export_of(json!([{ "name": "talk.srt", "mediaType": "text/vtt", "bytes": 1 }]));
    assert_eq!(output_reason(&r), ("extension".into(), json!("talk.srt")));
    let r = export_of(json!([{ "name": "cut.edl", "mediaType": "text/x-edl", "bytes": 1 }]));
    assert_eq!(output_reason(&r), ("extension".into(), json!("cut.edl")));
    let r = export_of(json!([{ "name": "noext", "mediaType": "text/vtt", "bytes": 1 }]));
    assert_eq!(output_reason(&r), ("extension".into(), json!("noext")));
    // The same name twice, compared without case (a case-insensitive exports folder).
    let r = export_of(json!([
        { "name": "talk.vtt", "mediaType": "text/vtt", "bytes": 1 },
        { "name": "TALK.vtt", "mediaType": "text/vtt", "bytes": 1 }
    ]));
    assert_eq!(output_reason(&r), ("duplicate".into(), json!("TALK.vtt")));
    // Upper-case extensions map as lower-case ones; both declared types are served.
    let r = export_of(json!([
        { "name": "talk.VTT", "mediaType": "text/vtt", "bytes": 1 },
        { "name": "talk.srt", "mediaType": "application/x-subrip", "bytes": 1 }
    ]));
    assert!(r.check(&run("export"), &produces()).is_ok());
    // An export answering no file is refused: an export makes at least one.
    let r = export_of(json!([]));
    let e = r.check(&run("export"), &produces()).expect_err("empty");
    assert_eq!(e.code, "PLUGIN_OUTPUT_INVALID");
    assert_eq!(e.details["rule"], json!("files"));
}

#[test]
fn export_limits_16_files_1_gib() {
    assert_eq!(MAX_EXPORT_FILES, 16);
    assert_eq!(MAX_EXPORT_BYTES, 1 << 30);
    let files = |n: usize, bytes: u64| -> Value {
        Value::Array(
            (0..n)
                .map(|i| json!({ "name": format!("f{i}.vtt"), "mediaType": "text/vtt", "bytes": bytes }))
                .collect(),
        )
    };
    assert!(
        export_of(files(16, 1))
            .check(&run("export"), &produces())
            .is_ok()
    );
    assert_eq!(
        output_reason(&export_of(files(17, 1))),
        ("tooMany".into(), json!("f16.vtt"))
    );
    // 1 GiB together is the limit; one byte more is refused, naming the file that crosses it.
    let quarter = MAX_EXPORT_BYTES / 4;
    assert!(
        export_of(files(4, quarter))
            .check(&run("export"), &produces())
            .is_ok()
    );
    let mut over = files(4, quarter);
    over[3]["bytes"] = json!(quarter + 1);
    assert_eq!(
        output_reason(&export_of(over)),
        ("tooLarge".into(), json!("f3.vtt"))
    );
    // A size that would overflow a sum is refused, not wrapped.
    let mut huge = files(2, u64::MAX);
    huge[0]["bytes"] = json!(1);
    assert_eq!(
        output_reason(&export_of(huge)),
        ("tooLarge".into(), json!("f1.vtt"))
    );
}

#[test]
fn receipt_text_bounded_4_kib() {
    assert_eq!(MAX_RECEIPT_TEXT_BYTES, 4096);
    let receipt = |url: &str, id: &str, message: &str| -> FileResult {
        result(
            json!({ "direction": "publish", "receipt": { "url": url, "id": id, "message": message } }),
        )
    };
    let p = run("publish");
    // An empty receipt is valid: the target may answer nothing to show.
    assert!(
        result(json!({ "direction": "publish", "receipt": {} }))
            .check(&p, &[])
            .is_ok()
    );
    // 4 KiB together, url, id and message.
    let url = format!("https://{}", "u".repeat(992));
    let at = receipt(&url, &"i".repeat(1096), &"m".repeat(2000));
    assert!(at.check(&p, &[]).is_ok());
    let over = receipt(&url, &"i".repeat(1097), &"m".repeat(2000));
    let e = over.check(&p, &[]).expect_err("over 4 KiB");
    assert_eq!(e.code, "PLUGIN_OUTPUT_INVALID");
    assert_eq!(e.details["rule"], json!("receipt"));
    assert!(!e.message.contains("iiii"), "{}", e.message);
    // Bytes, not characters.
    let wide = receipt("https://a", "", &"é".repeat(2049));
    assert!(wide.check(&p, &[]).is_err());
}

#[test]
fn receipt_url_is_an_https_link() {
    let p = run("publish");
    let with_url = |url: &str| result(json!({ "direction": "publish", "receipt": { "url": url } }));
    for url in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "data:text/html,x",
        "http://example.com",
        "HTTPS://example.com",
        "https://",
        "https:///p",
        "https://a b",
        "https://a\\b",
        "https://a\n",
        "https://:",
        "https://:443/p",
        "https://a:x",
        "https://a:65536",
        "https://user@example.com",
        "https://example.com/\u{FEFF}",
        "https://example.com/\u{202E}gpj.exe",
        "https://[::1",
        "https://[::1]x",
        "https://a]b",
        "https://[not-ip]/",
        "https://%/",
        "https://[]/",
        "https://example.com/\u{61C}x",
        "https://exam\u{AD}ple.com",
        "https://example.com/\u{E0041}",
        "https://a:1:2",
        "",
    ] {
        assert!(!receipt_url_ok(url), "{url:?}");
        let e = with_url(url).check(&p, &[]).expect_err(url);
        assert_eq!(e.code, "PLUGIN_OUTPUT_INVALID");
        assert_eq!(e.details["rule"], json!("receiptUrl"));
        assert!(url.is_empty() || !e.message.contains(url), "{}", e.message);
    }
    for url in [
        "https://example.com",
        "https://example.com/v/1?x=1#y",
        "https://例え.jp/動画",
    ] {
        assert!(receipt_url_ok(url), "{url:?}");
        assert!(with_url(url).check(&p, &[]).is_ok(), "{url:?}");
    }
    // An array is not a receipt: the decode refuses it.
    let e = FileResult::decode_checked(r#"{"direction":"publish","receipt":[]}"#, &p, &[])
        .expect_err("array");
    assert_eq!(e.details["rule"], json!("decode"));
    // A repeated key is refused, as the derived decoder refuses one.
    let e = FileResult::decode_checked(
        r#"{"direction":"publish","receipt":{"id":"first","id":"second"}}"#,
        &p,
        &[],
    )
    .expect_err("duplicate");
    assert_eq!(e.details["rule"], json!("decode"));
}
