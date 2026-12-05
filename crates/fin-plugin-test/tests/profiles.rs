//! The `command` profile on real processes: both example plugins pass it; a deliberately
//! broken one (`tests/fixtures/broken`: an undeclared permission, a slow command, a crash, a
//! leaky log) fails with the expected findings. The `hook` profile runs each declared hook
//! handler of `tests/fixtures/hooked`, which the `command` profile ignores. The `analyzer`
//! profile passes the Rust example's `echo` analyzer and the TypeScript SDK's
//! (`tests/fixtures/ts-echo`) and fails `tests/fixtures/unwritten`, whose
//! result declares an output it never wrote.
//!
//! The Node plugins run on `node` from `PATH` (or `FIN_PLUGIN_TEST_NODE`); the Rust example's
//! binary is the workspace's build of `example-rust-tools` (built here when this test runs
//! alone).

use std::path::{Path, PathBuf};
use std::process::Command;

use fin_plugin_test::fake_https::PAGE_TITLE;
use fin_plugin_test::{Finding, Options, Profile, Report};
use serde_json::json;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn examples(name: &str) -> PathBuf {
    Path::new(ROOT).join("examples/plugins").join(name)
}

fn node() -> Option<PathBuf> {
    std::env::var_os("FIN_PLUGIN_TEST_NODE").map(PathBuf::from)
}

/// The TypeScript example with its bundle built (`dist/` is git-ignored).
fn ts_tools() -> PathBuf {
    static BUILT: std::sync::Once = std::sync::Once::new();
    let dir = examples("ts-tools");
    BUILT.call_once(|| {
        let node = node().unwrap_or_else(|| PathBuf::from("node"));
        let status = Command::new(node)
            .arg(dir.join("build.mjs"))
            .status()
            .unwrap();
        assert!(status.success(), "build the ts-tools bundle");
    });
    dir
}

/// The TypeScript SDK's echo analyzer (`tests/fixtures/ts-echo`) with its bundle built.
fn ts_echo() -> PathBuf {
    static BUILT: std::sync::Once = std::sync::Once::new();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ts-echo");
    BUILT.call_once(|| {
        let node = node().unwrap_or_else(|| PathBuf::from("node"));
        let status = Command::new(node)
            .arg(dir.join("build.mjs"))
            .status()
            .unwrap();
        assert!(status.success(), "build the ts-echo bundle");
    });
    dir
}

/// `target/<profile>/rust-tools`, next to this test's `deps/` folder.
fn rust_tools() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let dir = exe.parent().unwrap().parent().unwrap();
    let bin = dir.join(format!("rust-tools{}", std::env::consts::EXE_SUFFIX));
    if !bin.is_file() {
        let mut cargo = Command::new(env!("CARGO"));
        cargo.args(["build", "-p", "example-rust-tools"]);
        if !cfg!(debug_assertions) {
            cargo.arg("--release");
        }
        assert!(
            cargo.status().unwrap().success(),
            "build example-rust-tools"
        );
    }
    bin
}

fn run(dir: PathBuf, exec: Option<PathBuf>) -> Report {
    let opts = Options {
        exec,
        node: node(),
        ..Options::new(dir)
    };
    fin_plugin_test::run(&opts).unwrap_or_else(|e| panic!("{e}: {}", json!(e.details)))
}

fn assert_passes(r: &Report) {
    assert!(
        r.ok,
        "{}",
        serde_json::to_string_pretty(&r.findings).unwrap()
    );
    for c in &r.commands {
        assert!(c.outside_args_refused, "{}", c.name);
        let warm = c.warm.as_ref().unwrap();
        assert!(
            matches!(warm.outcome, "tx" | "data"),
            "{}: {warm:?}",
            c.name
        );
        let cold = c.cold.as_ref().unwrap();
        assert_eq!(cold.outcome, warm.outcome, "{}", c.name);
        // Both SDKs make a host call first, so the cancel lands on it and ends the job.
        let cancel = c.cancel.as_ref().unwrap();
        assert_eq!(
            cancel.code.as_deref(),
            Some("JOB_CANCELLED"),
            "{}: {cancel:?}",
            c.name
        );
        assert!(cancel.after_cancel_ms.unwrap() <= 2000);
    }
    let methods: Vec<&str> = r.calls.iter().map(|c| c.method.as_str()).collect();
    for m in ["project.snapshot", "net.fetch", "net.read", "log"] {
        assert!(methods.contains(&m), "{m} in {methods:?}");
    }
    // The call a cancel lands on is still answered (the SDK drops the reply).
    assert!(
        r.calls.iter().any(|c| c.after_cancel),
        "a call after the cancel"
    );
}

#[test]
fn rust_example_passes() {
    let r = run(examples("rust-tools"), Some(rust_tools()));
    assert_passes(&r);
    assert_eq!(
        (r.plugin.as_str(), r.runtime),
        ("@example/rust-tools@0.1.0", "native")
    );
    let trim = &r.commands[0];
    assert_eq!(trim.name, "trim-silence");
    assert_eq!(trim.warm.as_ref().unwrap().ops, Some(4));
    // `path` is optional: the sample is `{}` (the command fetches `/`).
    assert_eq!(r.commands[1].args, json!({}));
}

#[test]
fn ts_example_passes() {
    let r = run(ts_tools(), None);
    assert_passes(&r);
    assert_eq!(r.runtime, "node");
    // The required `url` comes from its pattern's literal prefix.
    assert_eq!(
        r.commands[1].args,
        json!({ "url": "https://api.example.org/" })
    );
    assert_eq!(r.commands[0].warm.as_ref().unwrap().ops, Some(1));
}

fn has(
    findings: &[Finding],
    check: &str,
    code: &str,
    command: Option<&str>,
    phase: Option<&str>,
) -> bool {
    findings.iter().any(|f| {
        f.check == check
            && f.code == code
            && f.command.as_deref() == command
            && (phase.is_none() || f.phase == phase)
    })
}

#[test]
fn broken_plugin_fails_with_its_findings() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/broken");
    let r = run(dir, None);
    assert!(!r.ok);
    let f = &r.findings;
    let shown = serde_json::to_string_pretty(f).unwrap();
    // The undeclared permission: refused, and a finding.
    assert!(
        has(
            f,
            "permission",
            "PLUGIN_PERMISSION_DENIED",
            Some("sneaky"),
            Some("warm")
        ),
        "{shown}"
    );
    let denied = f
        .iter()
        .find(|x| x.code == "PLUGIN_PERMISSION_DENIED")
        .unwrap();
    assert_eq!(
        denied.details,
        json!({ "perm": "project:read", "missing": "grant" })
    );
    // The slow command: past its timeout, and deaf to the cancel.
    assert!(
        has(f, "answer", "PLUGIN_TIMEOUT", Some("slow"), Some("warm")),
        "{shown}"
    );
    assert!(
        has(f, "cancel", "PLUGIN_TIMEOUT", Some("slow"), Some("cancel")),
        "{shown}"
    );
    // The crash, reported as PLUGIN_CRASHED with its exit code; the next command still ran.
    assert!(
        has(f, "answer", "PLUGIN_CRASHED", Some("crash"), Some("warm")),
        "{shown}"
    );
    let crash = f.iter().find(|x| x.code == "PLUGIN_CRASHED").unwrap();
    assert_eq!(crash.details, json!({ "exitCode": 3 }));
    assert!(r.commands[3].warm.is_some(), "leaky ran after the crash");
    // The leaky log: the fake API's secret cookie and a path.
    let leaks: Vec<_> = f
        .iter()
        .filter(|x| {
            x.code == "LOG_LEAK" && x.command.as_deref() == Some("leaky") && x.phase == Some("warm")
        })
        .map(|x| x.details["reason"].clone())
        .collect();
    assert!(
        leaks.contains(&json!("secret")) && leaks.contains(&json!("path")),
        "{shown}"
    );
    // The secret itself is in no finding.
    assert!(!shown.contains("fin-test-secret-"));
    // Every command's out-of-schema arguments stayed with the host.
    assert!(r.commands.iter().all(|c| c.outside_args_refused));
    // The fetch went through the broker to the fake API.
    assert!(
        r.calls
            .iter()
            .any(|c| c.command == "leaky" && c.method == "net.fetch" && c.code.is_none())
    );
    // A transaction fin-core refuses, and one from a read-only command.
    let tx_invalid = |cmd: &str| {
        f.iter().find(|x| {
            x.code == "PLUGIN_TX_INVALID"
                && x.command.as_deref() == Some(cmd)
                && x.phase == Some("warm")
        })
    };
    assert_eq!(
        tx_invalid("bad-tx").map(|x| x.check),
        Some("ops"),
        "{shown}"
    );
    assert!(tx_invalid("bad-tx").unwrap().details["problems"].is_array());
    assert_eq!(
        tx_invalid("readonly-tx").unwrap().details,
        json!({ "reason": "readOnlyCommand" })
    );
    // An origin the manifest does not name.
    assert!(
        has(
            f,
            "permission",
            "EGRESS_DENIED",
            Some("far-fetch"),
            Some("warm")
        ),
        "{shown}"
    );
    // A later batch's method, an unknown one, and params that do not decode.
    let odd: Vec<_> = f
        .iter()
        .filter(|x| x.command.as_deref() == Some("odd-calls") && x.phase == Some("warm"))
        .map(|x| {
            (
                x.check,
                x.code.as_str(),
                x.details
                    .get("feature")
                    .or(x.details.get("reason"))
                    .cloned(),
            )
        })
        .collect();
    assert_eq!(
        odd,
        [
            (
                "protocol",
                "INVALID_REQUEST",
                Some(json!("call:analysis.get"))
            ),
            ("protocol", "INVALID_REQUEST", Some(json!("unknownMethod"))),
            ("protocol", "PLUGIN_PROTOCOL", None),
        ],
        "{shown}"
    );
    // No `ready` after a job in a warm process.
    let ready = f
        .iter()
        .find(|x| x.command.as_deref() == Some("no-ready") && x.phase == Some("warm"))
        .unwrap();
    assert_eq!(
        (ready.check, ready.code.as_str(), &ready.details),
        ("protocol", "PLUGIN_PROTOCOL", &json!({ "reason": "ready" }))
    );
    // The secret written to stderr.
    assert!(
        f.iter()
            .any(|x| x.code == "LOG_LEAK" && x.details["stream"] == "stderr"),
        "{shown}"
    );
    // Every job sent carried arguments inside its schema.
    assert!(!f.iter().any(|x| x.code == "ARGS_DELIVERED"));
    // Nothing that failed warm runs cold (`leaky` answered: its leaks are the logs').
    let cold: Vec<_> = r
        .commands
        .iter()
        .filter(|c| c.cold.is_some())
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(cold, ["leaky"]);
}

#[test]
fn fixture_file_and_refusals() {
    // A fixture file is served in place of the built-in one.
    let tmp = tempfile::tempdir().unwrap();
    let fixture = tmp.path().join("snapshot.json");
    let mut p = fin_plugin_test::fixtures::Snapshot::builtin().project;
    p.timelines[0].tracks[1].items.clear();
    std::fs::write(&fixture, json!({ "rev": 7, "project": p }).to_string()).unwrap();
    let opts = Options {
        fixture: Some(fixture),
        exec: Some(rust_tools()),
        ..Options::new(examples("rust-tools"))
    };
    let r = fin_plugin_test::run(&opts).unwrap();
    assert!(r.ok, "{:?}", r.findings);
    assert_eq!(r.fixture, json!({ "source": "file", "rev": 7 }));
    assert_eq!(r.commands[0].warm.as_ref().unwrap().ops, Some(3));

    // A source tree without its build output names what to do.
    let e = fin_plugin_test::run(&Options::new(examples("rust-tools"))).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("PLUGIN_RUNTIME_UNAVAILABLE", &json!("noExecutable"))
    );
    assert!(e.fix.is_some());

    // Later batches' profiles.
    let e = Profile::parse("provider").unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["availableFrom"]),
        ("USAGE", &json!("8G"))
    );
    assert_eq!(Profile::parse("analyzer"), Ok(Profile::Analyzer));
    assert_eq!(Profile::parse("command"), Ok(Profile::Command));
    assert_eq!(Profile::parse("hook"), Ok(Profile::Hook));
    assert!(PAGE_TITLE.contains("Finisher"));
}

fn hooked(profile: Profile) -> Report {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hooked");
    let opts = Options {
        profile,
        node: node(),
        ..Options::new(dir)
    };
    fin_plugin_test::run(&opts).unwrap_or_else(|e| panic!("{e}: {}", json!(e.details)))
}

/// A plugin whose `hello` names no plugin protocol (a pre-release build) is refused, as the
/// job host refuses it (arch D46, #312): the `hooked` fixture with its `plugin` field cut.
#[test]
fn prerelease_hello_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hooked");
    for e in std::fs::read_dir(&src).unwrap() {
        let e = e.unwrap();
        if e.file_type().unwrap().is_file() {
            std::fs::copy(e.path(), tmp.path().join(e.file_name())).unwrap();
        }
    }
    let main = tmp.path().join("main.mjs");
    let text = std::fs::read_to_string(&main).unwrap();
    let cut = text.replace(r#"plugin: { protocol: "1.0" }, "#, "");
    assert_ne!(cut, text, "the fixture's hello names its protocol");
    std::fs::write(&main, cut).unwrap();
    for e in std::fs::read_dir(src.join("messages"))
        .into_iter()
        .flatten()
    {
        let e = e.unwrap();
        std::fs::create_dir_all(tmp.path().join("messages")).unwrap();
        std::fs::copy(e.path(), tmp.path().join("messages").join(e.file_name())).unwrap();
    }
    let opts = Options {
        profile: Profile::Command,
        node: node(),
        ..Options::new(tmp.path().to_path_buf())
    };
    let r = fin_plugin_test::run(&opts).unwrap_or_else(|e| panic!("{e}: {}", json!(e.details)));
    assert!(!r.ok);
    let shown = serde_json::to_string(&r.findings).unwrap();
    assert!(
        shown.contains("PLUGIN_PROTOCOL") && shown.contains("prerelease"),
        "{shown}"
    );
}

#[test]
fn command_profile_ignores_hooks() {
    let r = hooked(Profile::Command);
    assert!(r.ok, "{:?}", r.findings);
    assert_eq!(r.commands.len(), 1);
    assert_eq!(r.commands[0].warm.as_ref().unwrap().outcome, "data");
    assert_eq!(r.commands[0].cold.as_ref().unwrap().outcome, "data");
    assert!(r.hooks.is_empty());
    assert!(r.calls.is_empty(), "no hook ran: {:?}", r.calls);
}

#[test]
fn hook_profile_runs_each_declared_handler() {
    let r = hooked(Profile::Hook);
    let f = &r.findings;
    let shown = serde_json::to_string_pretty(f).unwrap();
    assert_eq!(r.profile, "hook");
    assert!(!r.ok);
    assert!(
        r.commands.is_empty(),
        "the commands are the command profile's"
    );
    let by: Vec<_> = r
        .hooks
        .iter()
        .map(|h| (h.event.as_str(), h.handler.as_str(), h.timeout_s, h.reply))
        .collect();
    assert_eq!(
        by,
        [
            ("PreCommand", "guard", 10, Some("block")),
            ("PreCommand", "audit", 5, Some("context")),
            ("PreCommand", "long-reason", 10, None),
            ("PreCommand", "long-text", 10, None),
            ("PreCommand", "edge", 10, Some("block")),
            ("SessionStart", "note", 10, Some("allow")),
            ("JobDone", "audit", 10, Some("context")),
            ("PreMerge", "rewrite", 10, None),
            ("PreMerge", "slow", 1, None),
        ],
        "{shown}"
    );
    // A sample request of the hook's own event, as the engine sends it (protocol v1).
    assert_eq!(r.hooks[0].request["event"], json!("PreCommand"));
    assert_eq!(r.hooks[0].request["v"], json!(1));
    assert_eq!(
        r.hooks[0].request["payload"]["command"],
        json!("history list")
    );
    assert!(
        r.hooks[6].request.get("session").is_none(),
        "JobDone has no session"
    );
    // A handler's request names the project without its folder (#439): no host path.
    for h in &r.hooks {
        let project = h.request["project"].as_object().unwrap();
        assert_eq!(project.keys().collect::<Vec<_>>(), ["id"], "{}", h.handler);
    }
    // A host call inside a hook is answered and recorded under its handler.
    assert!(
        r.calls
            .iter()
            .any(|c| c.command == "guard" && c.method == "project.view" && c.code.is_none()),
        "{:?}",
        r.calls
    );
    // `modify` is no reply in v1; a slow handler times out.
    assert!(
        has(
            f,
            "reply",
            "HOOK_REPLY_INVALID",
            Some("rewrite"),
            Some("warm")
        ),
        "{shown}"
    );
    assert!(
        has(f, "answer", "PLUGIN_TIMEOUT", Some("slow"), Some("warm")),
        "{shown}"
    );
    // Decision 2's limits, in UTF-8 bytes after control characters are stripped.
    for (hook, field, bytes, max) in [
        ("long-reason", "reason", 1025, 1024),
        ("long-text", "text", 16385, 16384),
    ] {
        let x = f
            .iter()
            .find(|x| x.command.as_deref() == Some(hook) && x.phase == Some("warm"))
            .unwrap_or_else(|| panic!("{hook}: {shown}"));
        assert_eq!((x.check, x.code.as_str()), ("reply", "HOOK_REPLY_INVALID"));
        assert_eq!(
            x.details,
            json!({ "reason": "tooLarge", "field": field, "bytes": bytes, "max": max })
        );
    }
    assert_eq!(f.len(), 4, "{shown}");
    // Only the handlers that passed warm run cold, and pass there too.
    let cold: Vec<_> = r
        .hooks
        .iter()
        .filter_map(|h| Some((h.handler.as_str(), h.cold.as_ref()?.outcome)))
        .collect();
    assert_eq!(
        cold,
        [
            ("guard", "reply"),
            ("audit", "reply"),
            ("edge", "reply"),
            ("note", "reply"),
            ("audit", "reply")
        ]
    );
}

#[test]
fn the_fake_host_announces_what_it_serves() {
    // Arch D39 (#300): the host table less the 8C methods this harness does not serve (it serves
    // `media.pcm` since the analyzer profile, 8C Task 26), as
    // the real host's `contextOf` does.
    let f: Vec<String> = fin_plugin_test::calls::announced_features()
        .iter()
        .map(ToString::to_string)
        .collect();
    let mut sorted = f.clone();
    sorted.sort();
    assert_eq!(f, sorted);
    for id in [
        "kind:commands",
        "kind:hooks",
        "call:log",
        "call:project.snapshot",
        "call:media.pcm",
        "model:asset.update",
    ] {
        assert!(f.iter().any(|x| x == id), "{id}: {f:?}");
    }
    for id in ["call:analysis.get", "call:job.submit", "call:media.frames"] {
        assert!(!f.iter().any(|x| x == id), "{id}: {f:?}");
    }
}

fn analyzer_profile(dir: PathBuf, exec: Option<PathBuf>) -> Report {
    let opts = Options {
        profile: Profile::Analyzer,
        exec,
        node: node(),
        ..Options::new(dir)
    };
    fin_plugin_test::run(&opts).unwrap_or_else(|e| panic!("{e}: {}", json!(e.details)))
}

#[test]
fn analyzer_profile_passes_echo_analyzer() {
    let r = analyzer_profile(examples("rust-tools"), Some(rust_tools()));
    assert!(
        r.ok,
        "{}",
        serde_json::to_string_pretty(&r.findings).unwrap()
    );
    assert_eq!(r.profile, "analyzer");
    assert!(
        r.commands.is_empty(),
        "the analyzer profile runs no command"
    );
    let [a] = r.analyzers.as_slice() else {
        panic!("one analyzer: {:?}", r.analyzers)
    };
    assert_eq!((a.id.as_str(), a.artifact.as_str()), ("echo", "transcript"));
    assert_eq!(a.cold.as_ref().unwrap().outcome, "artifact");
    assert_eq!(a.progress, 2);
    assert!(a.longest_gap_ms.unwrap() <= 10_000);
    // Cancelled at its `media.pcm` call, which is still answered: the job ends cancelled.
    let cancel = a.cancel.as_ref().unwrap();
    assert_eq!(cancel.code.as_deref(), Some("JOB_CANCELLED"), "{cancel:?}");
    assert!(cancel.after_cancel_ms.unwrap() <= 2_000);
    let pcm: Vec<_> = r.calls.iter().filter(|c| c.method == "media.pcm").collect();
    assert_eq!(pcm.len(), 2, "{:?}", r.calls);
    assert!(pcm.iter().all(|c| c.code.is_none()), "{pcm:?}");
}

#[test]
fn analyzer_profile_passes_ts_echo_analyzer() {
    // The TypeScript SDK's `defineAnalyzer`, held to the same profile as the Rust example.
    let r = analyzer_profile(ts_echo(), None);
    assert!(
        r.ok,
        "{}",
        serde_json::to_string_pretty(&r.findings).unwrap()
    );
    assert_eq!(r.runtime, "node");
    let [a] = r.analyzers.as_slice() else {
        panic!("one analyzer: {:?}", r.analyzers)
    };
    assert_eq!((a.id.as_str(), a.artifact.as_str()), ("echo", "transcript"));
    assert_eq!(a.cold.as_ref().unwrap().outcome, "artifact");
    assert_eq!(a.progress, 2);
    assert!(a.longest_gap_ms.unwrap() <= 10_000);
    let cancel = a.cancel.as_ref().unwrap();
    assert_eq!(cancel.code.as_deref(), Some("JOB_CANCELLED"), "{cancel:?}");
    assert!(cancel.after_cancel_ms.unwrap() <= 2_000);
    let pcm: Vec<_> = r.calls.iter().filter(|c| c.method == "media.pcm").collect();
    assert_eq!(pcm.len(), 2, "{:?}", r.calls);
    assert!(pcm.iter().all(|c| c.code.is_none()), "{pcm:?}");
}

#[test]
fn analyzer_profile_fails_undeclared_output() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/unwritten");
    let r = analyzer_profile(dir, None);
    assert!(!r.ok);
    let codes: Vec<_> = r
        .findings
        .iter()
        .map(|f| (f.check, f.code.as_str(), f.phase))
        .collect();
    assert_eq!(
        codes,
        [
            ("output", "PLUGIN_OUTPUT_INVALID", Some("cold")),
            ("args", "ANALYZER_NOT_RUN", None)
        ],
        "{}",
        serde_json::to_string_pretty(&r.findings).unwrap()
    );
    let f = &r.findings[0];
    assert_eq!(f.command.as_deref(), Some("unwritten"));
    assert_eq!(
        f.details,
        json!({ "reason": "missing", "file": "artifact.json" })
    );
    let a = &r.analyzers[0];
    assert_eq!(a.cold.as_ref().unwrap().outcome, "invalid");
    assert_eq!(a.progress, 1);
    // The analyzer that reads artifacts is not run, and says why.
    let skipped = &r.analyzers[1];
    assert_eq!(skipped.id, "rereads");
    assert!(skipped.cold.is_none() && skipped.skipped.is_some());
    assert_eq!(r.findings[1].command.as_deref(), Some("rereads"));
}

#[test]
fn analyzer_profile_refuses_a_plugin_without_analyzers() {
    // Nothing to test is not a pass.
    let opts = Options {
        profile: Profile::Analyzer,
        node: node(),
        ..Options::new(ts_tools())
    };
    let e = fin_plugin_test::run(&opts).unwrap_err();
    assert_eq!(e.code, "USAGE");
    assert_eq!(e.details["profile"], "analyzer");
}
