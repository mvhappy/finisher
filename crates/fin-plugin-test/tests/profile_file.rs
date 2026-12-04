//! The `file` profile on real processes (plan 8L Task 9): the TypeScript example's SRT importer
//! and VTT exporter pass it on the fixture snapshot; `tests/fixtures/ts-file-bad` breaks one
//! rule per command (an undeclared output type, a file the result does not list, a size that is
//! not the written one, a declared file never written, a transaction fin-core refuses, a result
//! of another direction, a network call) and each fails with its own finding, while its control
//! commands stay clean.
//!
//! The Node plugins run on `node` from `PATH` (or `FIN_PLUGIN_TEST_NODE`).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;

use fin_plugin_test::{Options, Profile, Report};
use serde_json::json;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn node() -> Option<PathBuf> {
    std::env::var_os("FIN_PLUGIN_TEST_NODE").map(PathBuf::from)
}

/// `dir/build.mjs` run once (`dist/` is git-ignored).
fn built(dir: PathBuf, once: &'static Once) -> PathBuf {
    once.call_once(|| {
        let node = node().unwrap_or_else(|| PathBuf::from("node"));
        let status = Command::new(node)
            .arg(dir.join("build.mjs"))
            .status()
            .unwrap();
        assert!(status.success(), "build {}", dir.display());
    });
    dir
}

fn ts_tools() -> PathBuf {
    static BUILT: Once = Once::new();
    built(Path::new(ROOT).join("examples/plugins/ts-tools"), &BUILT)
}

fn ts_file_bad() -> PathBuf {
    static BUILT: Once = Once::new();
    built(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ts-file-bad"),
        &BUILT,
    )
}

fn file_profile(dir: PathBuf, fixture: Option<PathBuf>) -> Report {
    let opts = Options {
        profile: Profile::File,
        fixture,
        node: node(),
        ..Options::new(dir)
    };
    fin_plugin_test::run(&opts).unwrap_or_else(|e| panic!("{e}: {}", json!(e.details)))
}

/// `(check, code)` of the findings of `command` in `phase`, in order.
fn found<'a>(r: &'a Report, command: &str, phase: &str) -> Vec<(&'a str, &'a str)> {
    r.findings
        .iter()
        .filter(|f| f.command.as_deref() == Some(command) && f.phase == Some(phase))
        .map(|f| (f.check, f.code.as_str()))
        .collect()
}

#[test]
fn example_passes_file_profile() {
    let r = file_profile(ts_tools(), None);
    let shown = serde_json::to_string_pretty(&r.findings).unwrap();
    assert!(r.ok, "{shown}");
    assert_eq!(
        (r.profile, r.plugin.as_str(), r.runtime),
        ("file", "@example/ts-tools@0.1.0", "node")
    );
    assert!(
        r.commands.is_empty(),
        "the commands are the command profile's"
    );
    let by: Vec<_> = r
        .file_commands
        .iter()
        .map(|c| (c.name.as_str(), c.direction))
        .collect();
    assert_eq!(by, [("import-srt", "import"), ("export-vtt", "export")]);
    for c in &r.file_commands {
        // A cancel lands on the first host call and ends the job.
        let cancel = c.cancel.as_ref().unwrap();
        assert_eq!(cancel.code.as_deref(), Some("JOB_CANCELLED"), "{}", c.name);
        assert!(cancel.after_cancel_ms.unwrap() < 2000);
    }
    // Neither command reached the network (it has none) and none logged a leak.
    assert!(r.calls.iter().all(|c| !c.method.starts_with("net.")));
}

#[test]
fn file_profile_runs_import_on_fixture_snapshot() {
    // The built-in fixture has no caption track: the importer adds one, then a caption per cue.
    let r = file_profile(ts_tools(), None);
    assert!(r.ok, "{:?}", r.findings);
    let import = &r.file_commands[0];
    assert_eq!(
        import.input.as_deref(),
        Some("sample.srt (application/x-subrip)")
    );
    let cold = import.cold.as_ref().unwrap();
    assert_eq!((cold.outcome, cold.ops), ("tx", Some(3)));
    // It read the snapshot the run held, through the host call, in its cold run.
    assert!(
        r.calls.iter().any(|c| c.command == "import-srt"
            && c.phase == "cold"
            && c.method == "project.snapshot"
            && c.code.is_none()),
        "{:?}",
        r.calls
    );
    // The export's declared file is the one in `out/`, named by the command's default.
    let export = &r.file_commands[1];
    let cold = export.cold.as_ref().unwrap();
    assert_eq!(cold.outcome, "files");
    assert_eq!(
        export.files,
        [("captions.vtt".to_string(), "text/vtt".to_string(), 8)]
    );

    // A fixture that already has a caption track: the transaction is two inserts, no track.add.
    let tmp = tempfile::tempdir().unwrap();
    let fixture = tmp.path().join("snapshot.json");
    let mut p = fin_plugin_test::fixtures::Snapshot::builtin().project;
    p.timelines[0].tracks.push(fin_core::model::Track::new(
        "t3",
        fin_core::model::TrackKind::Caption,
        "C1",
    ));
    std::fs::write(&fixture, json!({ "rev": 4, "project": p }).to_string()).unwrap();
    let r = file_profile(ts_tools(), Some(fixture));
    assert!(r.ok, "{:?}", r.findings);
    assert_eq!(r.fixture, json!({ "source": "file", "rev": 4 }));
    assert_eq!(r.file_commands[0].cold.as_ref().unwrap().ops, Some(2));
}

#[test]
fn file_profile_is_deterministic() {
    // The same fixture gives the same report, bar the run's timings.
    let strip = |mut v: serde_json::Value| {
        fn walk(v: &mut serde_json::Value) {
            match v {
                serde_json::Value::Object(m) => {
                    m.remove("ms");
                    m.remove("afterCancelMs");
                    m.values_mut().for_each(walk);
                }
                serde_json::Value::Array(a) => a.iter_mut().for_each(walk),
                _ => {}
            }
        }
        walk(&mut v);
        v
    };
    let a = strip(serde_json::to_value(file_profile(ts_tools(), None)).unwrap());
    let b = strip(serde_json::to_value(file_profile(ts_tools(), None)).unwrap());
    assert_eq!(a, b);
}

#[test]
fn file_profile_flags_undeclared_output() {
    let r = file_profile(ts_file_bad(), None);
    let shown = serde_json::to_string_pretty(&r.findings).unwrap();
    assert!(!r.ok, "{shown}");
    // Each broken command fails its own rule once, in its cold run and nowhere else.
    let expect = [
        ("undeclared-type", vec![("output", "FILE_OUTPUT_INVALID")]),
        ("unlisted-file", vec![("output", "FILE_OUTPUT_INVALID")]),
        ("short-file", vec![("output", "FILE_OUTPUT_INVALID")]),
        ("missing-file", vec![("output", "FILE_OUTPUT_INVALID")]),
        ("bad-tx", vec![("ops", "PLUGIN_TX_INVALID")]),
        ("wrong-direction", vec![("answer", "PLUGIN_OUTPUT_INVALID")]),
        (
            "fetches",
            vec![("answer", "EGRESS_DENIED"), ("permission", "EGRESS_DENIED")],
        ),
        ("ok-export", vec![]),
        ("ok-import", vec![]),
    ];
    for (command, want) in expect {
        assert_eq!(found(&r, command, "cold"), want, "{command}: {shown}");
        assert_eq!(
            found(&r, command, "cancel"),
            [],
            "{command} cancel: {shown}"
        );
    }
    // The file and the rule are named, never a path.
    let reason = |command: &str| {
        let f = r
            .findings
            .iter()
            .find(|f| f.command.as_deref() == Some(command) && f.code == "FILE_OUTPUT_INVALID")
            .unwrap();
        (f.details["file"].clone(), f.details["reason"].clone())
    };
    assert_eq!(
        reason("undeclared-type"),
        (json!("cue.edl"), json!("extension"))
    );
    assert_eq!(
        reason("unlisted-file"),
        (json!("b.vtt"), json!("undeclared"))
    );
    assert_eq!(reason("short-file"), (json!("short.vtt"), json!("size")));
    assert_eq!(
        reason("missing-file"),
        (json!("ghost.vtt"), json!("missing"))
    );
    assert!(
        !shown.contains("/tmp") && !shown.contains("fin-plugin-test-"),
        "{shown}"
    );
}

#[test]
fn file_profile_needs_file_commands_and_parses() {
    assert_eq!(Profile::parse("file"), Ok(Profile::File));
    assert_eq!(Profile::File.name(), "file");
    let echo = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hooked");
    let opts = Options {
        profile: Profile::File,
        node: node(),
        ..Options::new(echo)
    };
    let e = fin_plugin_test::run(&opts).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["profile"]),
        ("USAGE", &json!("file"))
    );
}
