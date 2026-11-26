//! The host's calls into its kill domain, in order, over the recording double (`/bin/sh` on
//! Unix and `cmd.exe` on Windows stand in for a worker; they never say `hello`).

use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use crate::domain::double::Recording;
use crate::*;

/// The OS's real domain under the recording double.
#[cfg(unix)]
type Real = crate::unix::pgroup::ProcessGroups;
#[cfg(windows)]
type Real = crate::windows::job::JobObjects;

#[cfg(unix)]
fn real(_opts: &HostOptions) -> Real {
    Real::default()
}

#[cfg(windows)]
fn real(opts: &HostOptions) -> Real {
    Real::new(opts).expect("the host Job")
}

/// A script that runs for about 30 seconds.
#[cfg(unix)]
const LONG: &str = "sleep 30";
#[cfg(windows)]
const LONG: &str = "ping -n 31 127.0.0.1 >NUL";

/// A shell running `script` (`exit 3` means the same to both).
fn sh(script: &str) -> SpawnRequest {
    #[cfg(unix)]
    let (program, flag) = (std::path::PathBuf::from("/bin/sh"), "-c");
    #[cfg(windows)]
    let (program, flag) = (
        std::path::PathBuf::from(
            std::env::var_os("ComSpec").unwrap_or_else(|| r"C:\Windows\System32\cmd.exe".into()),
        ),
        "/c",
    );
    SpawnRequest {
        role: Role::Worker,
        profile: Profile::Plugin,
        family: "sh".into(),
        program: Program::Path(program),
        args: vec![flag.into(), script.into()],
        env: Vec::new(),
        cwd: std::env::temp_dir(),
        grants: Vec::new(),
        qos: Qos::Normal,
        label: "sh".into(),
        limits: Default::default(),
    }
}

fn wait_for(rx: &mpsc::Receiver<HostEvent>, mut pred: impl FnMut(&HostEvent) -> bool) -> HostEvent {
    loop {
        let e = rx.recv_timeout(Duration::from_secs(10)).expect("an event");
        if pred(&e) {
            return e;
        }
    }
}

#[test]
fn domain_is_driven_in_order() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let opts = HostOptions::new(std::env::temp_dir());
    let domain = Box::new(Recording::new(real(&opts), calls.clone()));
    let (sink, rx) = EventSink::channel(64);
    let host = Host::start_with(opts, sink, domain).unwrap();
    let g = host.open_group(GroupSpec {
        label: "t".into(),
        memory_bytes: None,
        qos: Qos::Normal,
    });
    assert!(
        calls.lock().unwrap().is_empty(),
        "open_group only allocates"
    );
    let (tx, prx) = mpsc::channel();
    for _ in 0..2 {
        let tx = tx.clone();
        host.spawn(
            g,
            sh("exit 3"),
            Box::new(move |r| {
                let _ = tx.send(r.unwrap());
            }),
        );
    }
    let p1 = prx.recv().unwrap();
    let p2 = prx.recv().unwrap();
    // The two exits may come in either order; a GroupEmpty follows the last.
    let mut left = vec![p1, p2];
    while !left.is_empty() {
        if let HostEvent::Exit { proc, info } =
            wait_for(&rx, |e| matches!(e, HostEvent::Exit { .. }))
        {
            assert_eq!((info.reason, info.code), (ExitReason::Exited, Some(3)));
            left.retain(|p| *p != proc);
        }
    }
    wait_for(
        &rx,
        |e| matches!(e, HostEvent::GroupEmpty { group } if *group == g),
    );
    host.close_group(g);
    let (dtx, drx) = mpsc::channel();
    // A kill after the close is a no-op that still answers.
    host.kill_group(
        g,
        KillReason::Test,
        Box::new(move || {
            let _ = dtx.send(());
        }),
    );
    drx.recv_timeout(Duration::from_secs(5)).unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while !calls.lock().unwrap().iter().any(|c| c == "close_group g1") {
        assert!(std::time::Instant::now() < until, "the group is released");
        std::thread::sleep(Duration::from_millis(10));
    }
    let calls = calls.lock().unwrap().clone();
    // The first process may exit (`exit_facts`) before the second one is placed; that is the
    // exits' own order, so the placement order is read without them.
    let placing: Vec<&str> = calls
        .iter()
        .map(String::as_str)
        .filter(|c| !c.starts_with("exit_facts"))
        .collect();
    assert_eq!(
        placing[..4],
        ["open_group g1", "open_leaf g1", "place g1", "placed g1"]
    );
    assert_eq!(placing[4..6], ["open_leaf g1", "place g1"]);
    assert_eq!(
        calls.iter().filter(|c| c.starts_with("exit_facts")).count(),
        2
    );
    // Each process's leaf is released, then the group.
    assert_eq!(
        calls[calls.len() - 3..],
        ["close_leaf g1", "close_leaf g1", "close_group g1"]
    );
}

fn recording(calls: &Arc<Mutex<Vec<String>>>) -> Recording<Real> {
    Recording::new(real(&HostOptions::new(std::env::temp_dir())), calls.clone())
}

fn test_host(domain: Recording<Real>) -> (Host, mpsc::Receiver<HostEvent>) {
    let (sink, rx) = EventSink::channel(64);
    let host = Host::start_with(
        HostOptions::new(std::env::temp_dir()),
        sink,
        Box::new(domain),
    );
    (host.unwrap(), rx)
}

fn group(host: &Host) -> GroupId {
    host.open_group(GroupSpec {
        label: "t".into(),
        memory_bytes: None,
        qos: Qos::Normal,
    })
}

fn spawn(host: &Host, g: GroupId, req: SpawnRequest) -> Result<ProcId, HostError> {
    let (tx, rx) = mpsc::channel();
    host.spawn(
        g,
        req,
        Box::new(move |r| {
            let _ = tx.send(r);
        }),
    );
    rx.recv_timeout(Duration::from_secs(5)).unwrap()
}

/// A failed first registration kills the process's own group and leaves no pgid behind: the
/// next spawn makes a fresh group.
#[cfg(unix)]
#[test]
fn failed_first_registration_leaves_no_stale_pgid() {
    let d = recording(&Arc::new(Mutex::new(Vec::new())));
    d.fail_placed.store(1, std::sync::atomic::Ordering::Release);
    let (host, _rx) = test_host(d);
    let g = group(&host);
    assert!(matches!(
        spawn(&host, g, sh("sleep 5")),
        Err(HostError::Spawn(_))
    ));
    let p = spawn(&host, g, sh("sleep 5")).expect("the second spawn works");
    let pid = host.inner.proc(p).unwrap().pid as i32;
    // SAFETY: getpgid only reads.
    assert_eq!(unsafe { libc::getpgid(pid) }, pid, "a group of its own");
}

/// A failed spawn settles its group like an exit: `GroupEmpty`, then the release.
#[test]
fn failed_spawn_settles_the_group() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let (host, rx) = test_host(recording(&calls));
    let g = group(&host);
    let mut req = sh("exit 0");
    req.program = Program::Path(
        std::env::temp_dir()
            .join("fin-nonexistent")
            .join("fin-test"),
    );
    assert!(spawn(&host, g, req).is_err());
    wait_for(
        &rx,
        |e| matches!(e, HostEvent::GroupEmpty { group } if *group == g),
    );
}

/// A panicking `kill_group` callback skips no release: the group is still closed and the
/// shutdown still ends.
#[test]
fn panicking_callback_skips_nothing() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let (host, rx) = test_host(recording(&calls));
    let g = group(&host);
    spawn(&host, g, sh(LONG)).unwrap();
    host.kill_group(g, KillReason::Test, Box::new(|| panic!("a caller's bug")));
    wait_for(
        &rx,
        |e| matches!(e, HostEvent::GroupEmpty { group } if *group == g),
    );
    host.close_group(g);
    let (tx, drx) = mpsc::channel();
    host.shutdown(
        0,
        Box::new(move || {
            let _ = tx.send(());
        }),
    );
    drx.recv_timeout(Duration::from_secs(5))
        .expect("the shutdown ends");
    assert!(calls.lock().unwrap().iter().any(|c| c == "close_group g1"));
}

/// A request's `limits.openFiles` is the child's `RLIMIT_NOFILE`, soft and hard (sp8b
/// Decision 9), whatever the spawner does; without it the host's own limit is inherited.
#[cfg(target_os = "linux")]
#[test]
fn request_open_files_limit_is_the_childs_rlimit() {
    let d = recording(&Arc::new(Mutex::new(Vec::new())));
    let (host, rx) = test_host(d);
    let g = group(&host);
    let mut req = sh(r#"[ "$(ulimit -n)" = 64 ] && [ "$(ulimit -Hn)" = 64 ] && exit 7; exit 9"#);
    req.limits = ProcessLimits {
        processes: Some(8),
        open_files: Some(64),
    };
    let p = spawn(&host, g, req).expect("spawned");
    let HostEvent::Exit { info, .. } = wait_for(
        &rx,
        |e| matches!(e, HostEvent::Exit { proc, .. } if *proc == p),
    ) else {
        unreachable!()
    };
    assert_eq!(info.code, Some(7), "ulimit -n is 64 in the child");
    let p = spawn(&host, g, sh(r#"[ "$(ulimit -n)" = 64 ] && exit 7; exit 9"#)).expect("spawned");
    let HostEvent::Exit { info, .. } = wait_for(
        &rx,
        |e| matches!(e, HostEvent::Exit { proc, .. } if *proc == p),
    ) else {
        unreachable!()
    };
    assert_eq!(info.code, Some(9), "no limit asked: the host's own");
}

/// A `/bin/sh` helper speaking `lines`, one `printf` each, with `read` (wait for the host's
/// next message) wherever a line is `None`; it then waits on stdin until it is killed.
#[cfg(unix)]
fn sh_helper(lines: &[Option<fin_jobs::WorkerMsg>]) -> SpawnRequest {
    let mut seq = 0;
    let mut script = String::new();
    for l in lines {
        match l {
            Some(m) => {
                seq += 1;
                let json = fin_jobs::codec::encode(seq, m).unwrap();
                let json = std::str::from_utf8(&json).unwrap().trim_end();
                assert!(!json.contains('\''), "{json}");
                script += &format!("printf '%s\\n' '{json}'; ");
            }
            None => script += "read -r line; ",
        }
    }
    script += "read -r line; sleep 30";
    SpawnRequest {
        role: Role::Helper {
            kind: fin_jobs::HelperKind::Codec,
            id: "h1".into(),
        },
        ..sh(&script)
    }
}

#[cfg(unix)]
fn helper_hello() -> fin_jobs::WorkerMsg {
    fin_jobs::WorkerMsg::Hello(Hello {
        v: fin_jobs::PROTOCOL,
        minor: 0,
        role: fin_jobs::Role::Helper,
        family: "sh".into(),
        kinds: Vec::new(),
        warm: false,
        envelope: None,
        self_sandbox: None,
        pid: 1,
        kind: Some(fin_jobs::HelperKind::Codec),
        id: Some("h1".into()),
        plugin: None,
    })
}

#[cfg(unix)]
fn attach(job: &str) -> fin_jobs::HostMsg {
    let tmp = std::env::temp_dir();
    fin_jobs::HostMsg::Attach(fin_jobs::Attach {
        job: job.into(),
        files: Vec::new(),
        dirs: fin_jobs::Dirs {
            job: tmp.clone(),
            tmp,
        },
    })
}

#[cfg(unix)]
fn result(job: &str) -> fin_jobs::WorkerMsg {
    fin_jobs::WorkerMsg::Result {
        job: job.into(),
        value: serde_json::json!(1),
    }
}

/// The messages `proc` sends until its exit, and the exit's reason.
#[cfg(unix)]
fn messages_until_exit(
    rx: &mpsc::Receiver<HostEvent>,
    proc: ProcId,
) -> (Vec<fin_jobs::WorkerMsg>, ExitReason) {
    let mut msgs = Vec::new();
    loop {
        match wait_for(
            rx,
            |e| matches!(e, HostEvent::Message { proc: p, .. } | HostEvent::Exit { proc: p, .. } if *p == proc),
        ) {
            HostEvent::Message { msg, .. } => msgs.push(msg),
            HostEvent::Exit { info, .. } => return (msgs, info.reason),
            _ => unreachable!(),
        }
    }
}

/// An `attach` names the helper's job as a `start` names a worker's (Gitea #482): its
/// progress, error and result about that job reach the caller; one about another job is
/// still a protocol error, and a later `attach` of another job replaces the first.
#[cfg(unix)]
#[test]
fn attach_names_the_helpers_job() {
    use fin_jobs::WorkerMsg;
    use fin_jobs::msg_worker::{Progress, ProgressUnit};
    let (host, rx) = test_host(recording(&Arc::new(Mutex::new(Vec::new()))));
    let g = group(&host);
    let mut progress = Progress::new(1.0, ProgressUnit::Frames);
    progress.job = "j1".into();
    let error = WorkerMsg::Error {
        job: "j1".into(),
        error: fin_jobs::JobError::new("TEST_FAIL", "the helper failed"),
        item_errors: None,
    };
    let about_j1 = [WorkerMsg::Progress(progress), error, result("j1")];
    let mut lines = vec![Some(helper_hello()), None];
    lines.extend(about_j1.iter().cloned().map(Some));
    lines.extend([None, Some(result("j1"))]);
    let p = spawn(&host, g, sh_helper(&lines)).expect("spawned");
    host.send(p, &attach("j1")).unwrap();
    for want in &about_j1 {
        let e = wait_for(
            &rx,
            |e| matches!(e, HostEvent::Message { proc, .. } | HostEvent::Exit { proc, .. } if *proc == p),
        );
        assert!(
            matches!(&e, HostEvent::Message { msg, .. } if msg == want),
            "{e:?}"
        );
    }
    // Once it was sent the second `attach` names the job: `j1` is no longer this helper's.
    host.send(p, &attach("j2")).unwrap();
    let (msgs, reason) = messages_until_exit(&rx, p);
    assert_eq!(msgs, []);
    assert_eq!(reason, ExitReason::ProtocolError("otherJob".into()));
    // Attached to `j1`, a message about `j2` is refused.
    let lines = [Some(helper_hello()), None, Some(result("j2"))];
    let p = spawn(&host, g, sh_helper(&lines)).expect("spawned");
    host.send(p, &attach("j1")).unwrap();
    let (msgs, reason) = messages_until_exit(&rx, p);
    assert_eq!(msgs, []);
    assert_eq!(reason, ExitReason::ProtocolError("otherJob".into()));
}
