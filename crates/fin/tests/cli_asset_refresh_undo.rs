//! `fin asset refresh <aN> --undo` (owner, 2026-11-28) against a scripted server holding two
//! automatic refreshes of `a1`: the dry run names the latest still in effect, a person confirms on
//! a terminal (or with `--yes`), then `media.refresh {action: undo}` is sent with what was shown.
//! A second `--undo` goes one refresh further back; with none left the server's
//! `nothingToUndo` is the answer. Under an agent credential `fin` refuses first (exit 7).

use crate::support;

use std::io::Write as _;
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use support::scripted::{Reply, Scripted, basics};
use support::{Run, assert_error};

/// A server whose `a1` was refreshed by `t1` (`fp-0` → `fp-1`) and then `t2` (→ `fp-2`).
fn server() -> Scripted {
    let left = Arc::new(Mutex::new(vec!["t1", "t2"]));
    Scripted::start(move |tag, payload| {
        if tag != "media.refresh" {
            return basics(tag).unwrap_or_else(|| Reply::fail("INTERNAL", json!({})));
        }
        assert_eq!(payload["action"], "undo", "{payload}");
        let mut left = left.lock().unwrap();
        let Some(&tx) = left.last() else {
            return Reply::fail(
                "INVALID_REQUEST",
                json!({ "field": "action", "reason": "nothingToUndo", "asset": "a1" }),
            );
        };
        let n = left.len();
        let mut a = json!({ "asset": "a1", "fingerprint": format!("fp-{n}"), "to": format!("fp-{}", n - 1), "refreshUndone": { "refreshTxId": tx } });
        if payload["dryRun"] == true {
            return Reply::Ok(json!({ "assets": [a], "dryRun": true }));
        }
        assert_eq!(
            payload["expect"],
            json!([{ "asset": "a1", "fingerprint": format!("fp-{n}"), "refreshTxId": tx }])
        );
        left.pop();
        a["refreshUndone"]["txId"] =
            json!(format!("refresh-undo-01jf00000000000000000000zz.a1.{tx}"));
        a["refreshUndone"]["rev"] = json!(10 + n);
        Reply::Ok(json!({ "assets": [a] }))
    })
}

fn refresh_calls(s: &Scripted) -> Vec<Value> {
    s.requests()
        .into_iter()
        .filter(|f| f["tag"] == "media.refresh")
        .map(|f| f["payload"].clone())
        .collect()
}

/// `fin args` with `answer` typed on what `fin` takes for a terminal (`FIN_TEST_TERMINAL`).
fn on_terminal(s: &Scripted, args: &[&str], answer: &str) -> (Run, String) {
    let mut cmd = s.cmd(args);
    cmd.env("FIN_TEST_TERMINAL", "1").stdin(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(answer.as_bytes()).unwrap();
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    // The question is on stderr, so not `support::finish` (it wants none on success).
    let stdout = String::from_utf8(out.stdout).unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    let json: Value =
        serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("{e}: {stdout}"));
    support::check_error_details(args, &json);
    let code = out.status.code().unwrap();
    let run = Run {
        code,
        json,
        stdout,
        stderr: stderr.clone(),
    };
    (run, stderr)
}

#[test]
fn fin_asset_refresh_undo_asks_then_undoes_the_latest() {
    let s = server();
    let (run, shown) = on_terminal(&s, &["asset", "refresh", "a1", "--undo"], "y\n");
    assert_eq!(run.code, 0, "{}", run.stdout);
    assert!(shown.contains("t2") && shown.contains("[y/N]"), "{shown}");
    assert_eq!(run.json["kind"], "undone", "{}", run.json);
    assert_eq!(
        run.json["assets"][0]["refreshUndone"],
        json!({ "refreshTxId": "t2", "txId": "refresh-undo-01jf00000000000000000000zz.a1.t2", "rev": 12 })
    );
    assert_eq!(run.json["assets"][0]["to"], "fp-1");
    let calls = refresh_calls(&s);
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(
        (&calls[0]["dryRun"], &calls[0]["asset"]),
        (&json!(true), &json!("a1"))
    );
    assert_eq!(calls[1]["dryRun"], Value::Null);

    // Any answer but y: nothing is sent after the dry run.
    let (run, _) = on_terminal(&s, &["asset", "refresh", "a1", "--undo"], "n\n");
    assert_error(&run, 7, "CONFIRMATION_REQUIRED");
    assert_eq!(refresh_calls(&s).len(), 3);
}

#[test]
fn fin_asset_refresh_undo_twice_goes_further_back_then_nothing() {
    let s = server();
    let args = ["asset", "refresh", "a1", "--undo", "--yes"];
    let first = s.run(&args);
    assert_eq!(
        first.json["assets"][0]["refreshUndone"]["refreshTxId"],
        "t2"
    );
    let second = s.run(&args);
    assert_eq!(second.code, 0, "{}", second.stdout);
    assert_eq!(
        second.json["assets"][0]["refreshUndone"]["refreshTxId"],
        "t1"
    );
    assert_eq!(second.json["assets"][0]["to"], "fp-0");
    let lines = second.json["lines"].to_string();
    assert!(lines.contains("t1") && lines.contains("undone"), "{lines}");
    let none = s.run(&args);
    assert_error(&none, 3, "INVALID_REQUEST");
    assert_eq!(none.json["error"]["details"]["reason"], "nothingToUndo");
}

#[test]
fn fin_asset_refresh_undo_dry_run_lists_only() {
    let s = server();
    let run = s.run(&["asset", "refresh", "a1", "--undo", "--dry-run"]);
    assert_eq!(run.code, 0, "{}", run.stdout);
    assert_eq!(run.json["kind"], "planned");
    assert_eq!(
        run.json["assets"][0]["refreshUndone"],
        json!({ "refreshTxId": "t2" })
    );
    assert_eq!(refresh_calls(&s).len(), 1);
}

#[test]
fn fin_asset_refresh_undo_refusals() {
    let s = server();
    // Without a terminal and without --yes: nothing sent.
    let run = s.run(&["asset", "refresh", "a1", "--undo"]);
    assert_error(&run, 7, "CONFIRMATION_REQUIRED");
    // It conflicts with the other actions and with --all.
    for other in ["--keep", "--relink", "--all"] {
        let run = s.run(&["asset", "refresh", "a1", "--undo", other, "--yes"]);
        assert_error(&run, 2, "USAGE");
    }
    assert!(refresh_calls(&s).is_empty());
    // An agent's or MCP client's credential: refused first, nothing sent.
    let file = s.sd.join("agent.json");
    let key = support::auth::FAKE_SERVER_KEY;
    for kind in ["agent", "mcp"] {
        let cred = json!({ "v": 1, "kind": kind, "id": "01agent000000000000000000a", "key": key });
        support::auth::write_private(&file, &cred.to_string());
        let args = ["asset", "refresh", "a1", "--undo", "--yes"];
        let mut cmd = s.cmd(&args);
        cmd.env("FIN_CREDENTIAL", &file);
        let run = support::finish(&args, cmd.output().unwrap());
        assert_error(&run, 7, "SCOPE_DENIED");
        assert_eq!(run.json["error"]["details"]["reason"], "agentSession");
    }
    assert!(s.requests().is_empty(), "nothing sent: {:?}", s.tags());
}
