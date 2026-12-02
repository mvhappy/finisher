//! `client.rs`'s unit tests (kept apart so the module stays under the size limit).
use super::*;

fn fixture(name: &str) -> Vec<Frame> {
    let path = format!(
        "{}/tests/fixtures/rpc/{name}.response.ndjson",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap();
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| parse_frame(l).unwrap())
        .collect()
}

fn only_exit(name: &str) -> Result<Value, CoreError> {
    match fixture(name).as_slice() {
        [Frame::Exit { request_id, result }] => {
            assert_eq!(request_id, "1");
            result.clone()
        }
        other => panic!("{name}: {other:?}"),
    }
}

#[test]
fn success_fixtures_decode_to_their_values() {
    let hello = only_exit("hello").unwrap();
    assert_eq!(hello["protocolVersion"], 2);
    assert!(
        hello["capabilities"]
            .as_array()
            .unwrap()
            .contains(&json!("tx.commit"))
    );
    assert_eq!(
        only_exit("project-create").unwrap()["projectId"],
        "01fixtureproject0000000000"
    );
    let committed: fin_core::CommittedTx =
        serde_json::from_value(only_exit("tx-commit").unwrap()).unwrap();
    assert_eq!(committed.rev, 1);
    // Fixtures carry minted ids under the placeholder tag `fxtg` (the capture script).
    assert_eq!(committed.bindings["$a"], "a1_fxtg");
    // Arch D40 review S2: `asset.hash` of an asset without a hash answers the job reading its
    // file (`fin asset hash` without `--wait`), and `asset.relink` of one that is not `legacy`
    // answers `unchanged`.
    let hash = only_exit("asset-hash-job").unwrap();
    assert!(
        hash["asset"].as_str().is_some_and(|a| a.ends_with("_fxtg")),
        "{hash}"
    );
    assert!(
        hash["job"].as_str().is_some_and(|j| !j.is_empty()),
        "{hash}"
    );
    assert_eq!(hash.as_object().map(|o| o.len()), Some(2), "{hash}");
    let relink = only_exit("asset-relink").unwrap();
    assert_eq!(relink, json!({ "asset": "a1_fxtg", "unchanged": true }));
}

#[test]
fn failure_fixtures_decode_to_fin_errors() {
    let conflict = only_exit("conflict").unwrap_err();
    assert_eq!(conflict.code, "CONFLICT");
    assert_eq!(conflict.details["againstTx"], "tx-3");
    assert_eq!(conflict.details["txId"], "tx-late");
    assert!(conflict.fix.is_some());
    let missing = only_exit("subscribe-error").unwrap_err();
    assert_eq!(missing.code, "PROJECT_NOT_FOUND");
    assert_eq!(missing.details["projectId"], "nope");
}

#[test]
fn stream_fixture_has_chunks_then_an_interrupt() {
    let frames = fixture("ops-subscribe");
    let revs: Vec<u64> = frames
        .iter()
        .filter_map(|f| match f {
            Frame::Chunk { values, .. } => Some(
                values
                    .iter()
                    .map(|v| v["rev"].as_u64().unwrap())
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(revs, [2, 3, 4]);
    match frames.last().unwrap() {
        Frame::Exit { result: Err(e), .. } => assert_eq!(e.code, "CANCELLED"),
        other => panic!("{other:?}"),
    }
    assert_eq!(fixture("ping"), [Frame::Pong]);
}

#[test]
fn a_commit_that_may_have_landed_carries_its_tx_id() {
    let cancelled = r#"{"_tag":"Exit","requestId":"1","exit":{"_tag":"Failure","cause":[{"_tag":"Interrupt"}]}}"#;
    let Frame::Exit { result: Err(e), .. } = parse_frame(cancelled).unwrap() else {
        panic!("not a failure");
    };
    for e in [e, CoreError::new("SERVER_TIMEOUT", "slow")] {
        let e = in_flight(e, "tx-9");
        assert_eq!(e.details["txId"], "tx-9", "{}", e.code);
        assert!(e.fix.unwrap().contains("--idem-key tx-9"));
    }
    let settled = in_flight(CoreError::new("CONFLICT", "no"), "tx-9");
    assert!(settled.details.get("txId").is_none());
}

#[test]
fn odd_frames_are_typed_errors_not_panics() {
    for line in [
        "",
        "{",
        "[]",
        r#"{"_tag":"Nope"}"#,
        r#"{"_tag":"Exit"}"#,
        r#"{"_tag":"Chunk","requestId":"1"}"#,
    ] {
        assert_eq!(
            parse_frame(line).unwrap_err().code,
            "PROTOCOL_ERROR",
            "{line}"
        );
    }
    let die = r#"{"_tag":"Exit","requestId":2,"exit":{"_tag":"Failure","cause":[{"_tag":"Interrupt"},{"_tag":"Die","defect":"x"}]}}"#;
    match parse_frame(die).unwrap() {
        Frame::Exit {
            request_id,
            result: Err(e),
        } => assert_eq!((request_id.as_str(), e.code.as_str()), ("2", "INTERNAL")),
        other => panic!("{other:?}"),
    }
    let bare = r#"{"_tag":"Exit","requestId":"1","exit":{"_tag":"Failure","cause":[{"_tag":"Fail","error":{"message":"m"}}]}}"#;
    assert!(
        matches!(parse_frame(bare).unwrap(), Frame::Exit { result: Err(e), .. } if e.code == "INTERNAL")
    );
}

/// Runs on Unix (socket files) and Windows (named pipes, which have no OS I/O timeouts).
#[test]
fn a_silent_server_is_a_typed_timeout_and_a_missing_one_is_unavailable() {
    use interprocess::local_socket::{Listener, ListenerOptions};
    use std::io::{BufRead, BufReader, Write};

    let dir = tempfile::tempdir().unwrap();
    let endpoint = |name: &str| {
        if cfg!(windows) {
            Endpoint::Pipe(format!(
                r"\\.\pipe\fin-client-test-{}-{name}",
                std::process::id()
            ))
        } else {
            Endpoint::Socket(dir.path().join(format!("{name}.sock")))
        }
    };
    let listen = |ep: &Endpoint| -> Listener {
        let name = match ep {
            Endpoint::Socket(p) => p.as_path().to_fs_name::<GenericFilePath>(),
            Endpoint::Pipe(p) => p.as_str().to_fs_name::<GenericFilePath>(),
            Endpoint::Tcp(_) => unreachable!("local sockets only"),
        };
        ListenerOptions::new()
            .name(name.unwrap())
            .create_sync()
            .unwrap()
    };

    let silent = endpoint("silent");
    let listener = listen(&silent);
    let held = std::thread::spawn(move || listener.accept());
    let mut client = Client::open(&silent, Duration::from_millis(200), None).unwrap();
    let server_side = held.join().unwrap().unwrap();
    let hello = client.call("server.hello", json!({})).unwrap_err();
    assert_eq!(hello.code, "SERVER_TIMEOUT");
    assert!(hello.details.get("txId").is_none());
    let commit = client.commit(json!({}), "tx-9").unwrap_err();
    assert_eq!(
        (commit.code.as_str(), &commit.details["txId"]),
        ("SERVER_TIMEOUT", &json!("tx-9"))
    );
    assert!(commit.fix.unwrap().contains("again with `--idem-key tx-9`"));
    drop(server_side);
    // The server reads the request, writes half a frame and goes away: unavailable, not a
    // protocol error, and the commit's fate is unknown.
    let half = endpoint("half");
    let listener = listen(&half);
    let server = std::thread::spawn(move || {
        let stream = listener.accept().unwrap();
        let mut reader = BufReader::new(stream);
        reader.read_line(&mut String::new()).unwrap();
        reader
            .get_mut()
            .write_all(br#"{"_tag":"Exit","requestId":"1""#)
            .unwrap();
        reader.get_mut().flush().unwrap();
    });
    let mut client = Client::open(&half, Duration::from_secs(5), None).unwrap();
    let cut = client.commit(json!({}), "tx-10").unwrap_err();
    server.join().unwrap();
    assert_eq!(
        (cut.code.as_str(), &cut.details["txId"]),
        ("SERVER_UNAVAILABLE", &json!("tx-10"))
    );
    assert_eq!(
        cut.details["reason"],
        "the server closed the connection mid-frame"
    );
    let gone = endpoint("none");
    assert_eq!(
        Client::open(&gone, Duration::from_millis(200), None)
            .err()
            .unwrap()
            .code,
        "SERVER_UNAVAILABLE"
    );
}

/// The write of a fire-and-forget event is capped: against a server that never reads, a
/// frame the socket buffer cannot take gives up after the budget (`fin` then exits). The
/// server holds the connection open until the call has returned, so only the budget can end
/// it: without one the write blocks until the hang guard drops the connection, and the call
/// ends with a broken pipe instead of `SERVER_TIMEOUT` (#1031: no wall-clock bound to miss).
#[cfg(unix)]
#[test]
fn a_full_socket_buffer_costs_at_most_the_budget() {
    use interprocess::local_socket::ListenerOptions;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("never-reads.sock");
    let name = path.as_path().to_fs_name::<GenericFilePath>().unwrap();
    let listener = ListenerOptions::new().name(name).create_sync().unwrap();
    let (call_returned_tx, call_returned) = std::sync::mpsc::channel::<()>();
    let held = std::thread::spawn(move || {
        let conn = listener.accept().unwrap();
        // A hang guard, not a budget: the call returns long before it on any host.
        let _ = call_returned.recv_timeout(Duration::from_secs(60));
        drop(conn);
    });
    let mut client = Client::open(&Endpoint::Socket(path), Duration::from_secs(5), None).unwrap();
    // Far past any socket buffer (a few hundred KiB).
    let big = json!({ "filler": "a".repeat(4 << 20) });
    let err = client
        .send_only("diagnostics.record", &big, Duration::from_millis(50))
        .unwrap_err();
    let _ = call_returned_tx.send(()); // The guard may already have dropped it.
    assert_eq!(err.code, "SERVER_TIMEOUT", "{err:?}");
    drop(client);
    held.join().unwrap();
}

/// The agent listener's transport (plan 7C Task 6): `fin` opens loopback TCP with the same
/// framing, and a port nobody listens on is `SERVER_UNAVAILABLE`.
#[test]
fn tcp_endpoint_connects_and_frames() {
    use std::io::BufRead;
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (s, _) = l.accept().unwrap();
        let mut r = std::io::BufReader::new(s.try_clone().unwrap());
        let mut line = String::new();
        r.read_line(&mut line).unwrap();
        line
    });
    let mut c = Client::open(&Endpoint::Tcp(addr), Duration::from_secs(5), None).unwrap();
    c.conn.write_all(b"{\"x\":1}\n").unwrap();
    assert_eq!(server.join().unwrap(), "{\"x\":1}\n");
    drop(c);
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let gone = closed.local_addr().unwrap();
    drop(closed);
    let e = Client::open(&Endpoint::Tcp(gone), Duration::from_secs(5), None)
        .err()
        .unwrap();
    assert_eq!(e.code, "SERVER_UNAVAILABLE");
}

/// CLI-6 (D3): a request over the server's frame limit is refused here, before anything is
/// written, as `FRAME_TOO_LARGE {max, size}` (exit 2), not sent to break the pipe and be
/// reported as `SERVER_UNAVAILABLE` ("may have landed, retry with the same key").
#[cfg(unix)]
#[test]
fn an_oversized_request_is_refused_before_it_is_written() {
    use std::io::Read;
    use std::os::unix::net::UnixListener;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let got = std::thread::spawn(move || {
        let (mut conn, _) = listener.accept().unwrap();
        let mut all = Vec::new();
        let _ = conn.read_to_end(&mut all);
        all.len()
    });
    let ep = Endpoint::Socket(path);
    let mut client = Client::open(&ep, Duration::from_secs(5), None).unwrap();
    let big = "x".repeat(MAX_LINE);
    let err = client
        .call("tx.commit", json!({ "blob": big }))
        .unwrap_err();
    assert_eq!(err.code, "FRAME_TOO_LARGE", "{err:?}");
    assert_eq!(err.details["max"], MAX_LINE);
    assert!(err.details["size"].as_u64().unwrap() > MAX_LINE as u64);
    assert!(err.fix.as_deref().unwrap_or("").contains("smaller"));
    assert_eq!(crate::output::exit_code(&err.code, err.class.as_deref()), 2);
    drop(client);
    assert_eq!(got.join().unwrap(), 0, "nothing reached the server");
    // A request at the limit is sent.
    assert!(frame_size_check(&"y".repeat(MAX_LINE)).is_ok());
    assert!(frame_size_check(&"y".repeat(MAX_LINE + 1)).is_err());
}

/// CLI-3 (D4): a server that holds its answer past fin's ordinary read timeout. Answers the
/// first request after `hold`.
#[cfg(unix)]
fn held_server(hold: Duration) -> (tempfile::TempDir, Endpoint) {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.sock");
    let listener = UnixListener::bind(&path).unwrap();
    std::thread::spawn(move || {
        let (conn, _) = listener.accept().unwrap();
        let mut io = BufReader::new(conn);
        let mut line = String::new();
        io.read_line(&mut line).unwrap();
        let req: Value = serde_json::from_str(&line).unwrap();
        std::thread::sleep(hold);
        let exit = json!({ "_tag": "Exit", "requestId": req["id"], "exit": { "_tag": "Success", "value": { "held": req["tag"] } } });
        let _ = io.get_mut().write_all(format!("{exit}\n").as_bytes());
        let _ = io.read_line(&mut line);
    });
    (dir, Endpoint::Socket(path))
}

/// Each call the server legitimately holds (`look`, with or without `--no-wait`, `media probe`,
/// `asset reprobe` with or without `--deep` (a file over the in-process sample limit is probed by a
/// job, #224), an SVG `asset add`'s probe, `media caps`) is read past the ordinary timeout; an
/// ordinary call held as long is `SERVER_TIMEOUT`.
#[cfg(unix)]
#[test]
fn a_held_answer_outlives_the_ordinary_read_timeout() {
    let ordinary = Duration::from_millis(200);
    let hold = Duration::from_millis(700);
    for (tag, payload) in [
        ("media.look", json!({ "at": ["0"] })),
        // `--no-wait`: the server still waits for the capability answer first (one deadline).
        ("media.look", json!({ "at": ["0"], "wait": false })),
        ("media.probeDeep", json!({ "asset": "a1" })),
        ("asset.reprobe", json!({ "asset": "a1", "deep": true })),
        ("asset.reprobe", json!({ "asset": "a1" })),
        ("asset.probe", json!({ "path": "/m/logo.svg" })),
        ("media.capabilities", json!({})),
    ] {
        let (_dir, ep) = held_server(hold);
        let mut c = Client::open(&ep, ordinary, None).unwrap();
        let v = c
            .call(tag, payload)
            .unwrap_or_else(|e| panic!("{tag}: {e:?}"));
        assert_eq!(v["held"], tag);
    }
    for (tag, payload) in [
        ("tx.get", json!({ "txId": "t" })),
        ("asset.relink", json!({ "asset": "a1", "path": "/m/a.mov" })),
    ] {
        let (_dir, ep) = held_server(hold);
        let mut c = Client::open(&ep, ordinary, None).unwrap();
        let e = c.call(tag, payload).unwrap_err();
        assert_eq!(e.code, "SERVER_TIMEOUT", "{tag}: {e:?}");
    }
}

/// Task 3b (#323): the server's `class` survives the decode, so `output::error` can exit by it
/// for a code this `fin` does not know; a frame without one decodes to `None`.
#[test]
fn a_failure_keeps_its_wire_class() {
    let line = r#"{"_tag":"Exit","requestId":"1","exit":{"_tag":"Failure","cause":[{"_tag":"Fail","error":{"_tag":"FinError","code":"NEWER_CODE","message":"m","details":{},"class":"unavailable"}}]}}"#;
    let Frame::Exit { result, .. } = parse_frame(line).unwrap() else {
        panic!("not an exit")
    };
    let e = result.unwrap_err();
    assert_eq!(
        (e.code.as_str(), e.class.as_deref()),
        ("NEWER_CODE", Some("unavailable"))
    );
    assert_eq!(crate::output::exit_code(&e.code, e.class.as_deref()), 5);
    let bare = line.replace(r#","class":"unavailable""#, "");
    let Frame::Exit { result, .. } = parse_frame(&bare).unwrap() else {
        panic!("not an exit")
    };
    assert_eq!(result.unwrap_err().class, None);
}
