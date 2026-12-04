use std::sync::mpsc;

use super::link::enqueue;
use super::*;

/// A deadline already past queues nothing, even with room in the queue.
#[test]
fn enqueue_checks_the_deadline_before_the_first_attempt() {
    let (tx, rx) = mpsc::sync_channel(4);
    let past = Instant::now();
    std::thread::sleep(Duration::from_millis(2));
    assert_eq!(
        enqueue(&tx, b"x\n".to_vec(), past, || false).0,
        Sent::TimedOut
    );
    assert!(
        rx.try_recv().is_err(),
        "a line was queued after its deadline"
    );
}

/// A full queue times out at the deadline without queueing; a gone process is `Gone`.
#[test]
fn enqueue_times_out_on_a_full_queue_and_reports_gone() {
    let (tx, rx) = mpsc::sync_channel(1);
    // C is taken as `try_send` accepts the line: within the call.
    let before = Instant::now();
    let (sent, c) = enqueue(&tx, b"a\n".to_vec(), far(), || false);
    assert_eq!(sent, Sent::Ok);
    assert!(before <= c && c <= Instant::now());
    let t = Instant::now();
    let deadline = t + Duration::from_millis(30);
    assert_eq!(
        enqueue(&tx, b"b\n".to_vec(), deadline, || false).0,
        Sent::TimedOut
    );
    assert!(t.elapsed() >= Duration::from_millis(30));
    assert!(t.elapsed() < Duration::from_secs(5));
    assert_eq!(rx.try_recv().unwrap(), b"a\n");
    assert!(rx.try_recv().is_err(), "the timed-out line was queued");
    assert_eq!(enqueue(&tx, b"c\n".to_vec(), far(), || true).0, Sent::Gone);
    drop(rx);
    assert_eq!(enqueue(&tx, b"d\n".to_vec(), far(), || false).0, Sent::Gone);
}

fn far() -> Instant {
    Instant::now() + Duration::from_secs(60)
}

/// The roots in the environment are the directories the grants name (`family.ts`'s rule).
#[test]
fn roots_are_the_grants() {
    let dirs = RunDirs {
        tmp: PathBuf::from("/run/tmp"),
        data: Some((PathBuf::from("/run/data"), false)),
        job: None,
    };
    let env: Vec<(String, String)> = child_env(Path::new("/pkg"), &dirs)
        .into_iter()
        .map(|(k, v)| {
            (
                k.to_string_lossy().into_owned(),
                v.to_string_lossy().into_owned(),
            )
        })
        .collect();
    let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    assert_eq!(get("FIN_PLUGIN_PROTOCOL"), Some("1.0"));
    assert_eq!(get("FIN_PLUGIN_ROOT_PKG"), Some("/pkg"));
    assert_eq!(get("FIN_PLUGIN_ROOT_TMP"), Some("/run/tmp"));
    assert_eq!(get("FIN_PLUGIN_ROOT_DATA"), Some("/run/data"));
    // ONNX Runtime's telemetry switch, as the host sets it (#157).
    assert_eq!(get("ORT_DISABLE_TELEMETRY"), Some("1"));
    let sdk = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../fin-plugin-sdk/src/onnx_telemetry.rs"),
    )
    .unwrap();
    let (name, value) = ORT_TELEMETRY_ENV;
    assert!(sdk.contains(&format!("pub const DISABLE_ENV: &str = \"{name}\";")));
    assert!(sdk.contains(&format!("pub const DISABLE_VALUE: &str = \"{value}\";")));
    let roots: Vec<_> = env
        .iter()
        .filter(|(k, _)| k.starts_with("FIN_PLUGIN_ROOT_"))
        .collect();
    assert_eq!(roots.len(), 3);
    let args = node_args(Path::new("/pkg"), Path::new("/pkg/main.mjs"), &dirs).unwrap();
    let args: Vec<String> = args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    for (_, root) in roots {
        assert!(args.contains(&format!("--allow-fs-read={root}")), "{root}");
    }
    let none = RunDirs {
        tmp: PathBuf::from("/run/tmp"),
        data: None,
        job: None,
    };
    let env = child_env(Path::new("/pkg"), &none);
    assert!(!env.iter().any(|(k, _)| k == "FIN_PLUGIN_ROOT_DATA"));
}

/// A shell that leaves a grandchild holding its stdout open and exits 3.
fn exits_leaving_stdout_held() -> fin_jobhost::TreeCommand {
    let env: Vec<(OsString, OsString)> = ["PATH", "Path", "SystemRoot"]
        .iter()
        .filter_map(|k| std::env::var_os(k).map(|v| (OsString::from(*k), v)))
        .collect();
    let (program, args): (PathBuf, Vec<&str>) = if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").expect("SystemRoot");
        (
            Path::new(&root).join("System32").join("cmd.exe"),
            // The grandchild waits on stdin, printing nothing, with stdout inherited.
            vec![
                "/d", "/c", "start", "/b", "cmd", "/d", "/c", "set", "/p", "x=", "&", "exit", "3",
            ],
        )
    } else {
        (PathBuf::from("/bin/sh"), vec!["-c", "sleep 30 & exit 3"])
    };
    fin_jobhost::TreeCommand {
        program,
        args: args.into_iter().map(OsString::from).collect(),
        env,
        cwd: std::env::temp_dir(),
    }
}

/// Smoke: the plugin exits while a grandchild still holds its stdout's write end, so stdout
/// never reaches EOF: the harness reports the crash, with its exit code, at the exit grace, not
/// a `hello` timeout at the 15 s deadline.
#[test]
fn an_exit_with_stdout_held_open_is_a_crash_not_a_timeout() {
    let tree = ProcessTree::spawn(&exits_leaving_stdout_held()).unwrap();
    let mut p = PluginProcess::from_tree(tree, false);
    let t = Instant::now();
    let err = crate::fake_host::FakeHost::hello(&mut p).unwrap_err();
    let took = t.elapsed();
    assert_eq!(err.0, "PLUGIN_CRASHED", "{err:?}");
    assert!(err.1.contains("exit Some(3)"), "{err:?}");
    assert!(took < Duration::from_secs(10), "the crash took {took:?}");
    // The output has ended for good: once killed, later reads answer the end.
    p.kill();
    assert_eq!(p.recv(far()), Some(Event::Eof));
}

/// A shell writing well-formed `alive` lines (increasing `seq`) as fast as it can; with
/// `after_exit` the flood runs in a subshell the leader leaves behind as it exits 3.
#[cfg(unix)]
fn alive_flood(after_exit: bool) -> fin_jobhost::TreeCommand {
    let flood =
        r#"i=1; while :; do printf '{"v":1,"t":"alive","seq":%d}\n' "$i"; i=$((i+1)); done"#;
    let script = if after_exit {
        format!("( {flood} ) & exit 3")
    } else {
        flood.to_string()
    };
    fin_jobhost::TreeCommand {
        program: PathBuf::from("/bin/sh"),
        args: vec!["-c".into(), script.into()],
        env: std::env::var_os("PATH")
            .map(|v| (OsString::from("PATH"), v))
            .into_iter()
            .collect(),
        cwd: std::env::temp_dir(),
    }
}

/// Smoke: a running plugin flooding `alive` (skipped) does not hold `hello` past its 2 s
/// deadline: the first line stamped past it settles the reader, and it times out.
#[cfg(unix)]
#[test]
fn an_alive_flood_does_not_extend_hellos_deadline() {
    let tree = ProcessTree::spawn(&alive_flood(false)).unwrap();
    let mut p = PluginProcess::from_tree(tree, false);
    let t = Instant::now();
    let deadline = t + Duration::from_secs(2);
    let err =
        crate::fake_host::FakeHost::hello_by(&mut p, deadline, Duration::from_secs(2)).unwrap_err();
    let took = t.elapsed();
    p.kill();
    assert_eq!(err.0, "PLUGIN_TIMEOUT", "{err:?}");
    assert!(took < Duration::from_secs(10), "hello took {took:?}");
}

/// Smoke: a descendant flooding `alive` after the plugin exited does not hold `hello` past the
/// exit grace: the crash is reported with its exit code, long before the 60 s deadline.
#[cfg(unix)]
#[test]
fn an_alive_flood_after_the_exit_does_not_extend_the_grace() {
    let tree = ProcessTree::spawn(&alive_flood(true)).unwrap();
    let mut p = PluginProcess::from_tree(tree, false);
    let t = Instant::now();
    let err =
        crate::fake_host::FakeHost::hello_by(&mut p, far(), Duration::from_secs(60)).unwrap_err();
    let took = t.elapsed();
    p.kill();
    assert_eq!(err.0, "PLUGIN_CRASHED", "{err:?}");
    assert!(err.1.contains("exit Some(3)"), "{err:?}");
    assert!(took < Duration::from_secs(10), "the crash took {took:?}");
}
