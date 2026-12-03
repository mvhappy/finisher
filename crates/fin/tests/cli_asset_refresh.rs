//! `fin asset refresh <aN> | --all` (6E plan Task 28) against a scripted server: the dry run is
//! listed, a person confirms on a terminal (or with `--yes`), and only then is `media.refresh`
//! sent again with `expect` from the dry run. Without a terminal and without `--yes` it refuses;
//! under an agent credential `fin` refuses first (exit 7) and sends nothing.

use crate::support;

use std::io::Write as _;
use std::process::Stdio;

use serde_json::{Value, json};
use support::scripted::{Reply, Scripted, basics};
use support::{Run, assert_error};

/// The changed file of `a1` as the dry run lists it (it refreshes on its own).
fn changed(asset: &str) -> Value {
    json!({
        "asset": asset,
        "fingerprint": format!("fp-{asset}-old"),
        "to": format!("fp-{asset}-new"),
        "differs": [{ "what": "duration", "from": "10", "to": "12" }],
        "auto": false,
        "holds": [{ "reason": "noVettedRow" }],
    })
}

/// A file `asset.update` refuses (OD2b): the notice and its two actions.
fn refused(asset: &str) -> Value {
    json!({
        "asset": asset,
        "fingerprint": format!("fp-{asset}-old"),
        "to": format!("fp-{asset}-new"),
        "differs": [{ "what": "frameRate", "from": "30", "to": "25" }],
        "auto": false,
        "holds": [],
        "refusal": {
            "code": "ASSET_UPDATE_INVALID",
            "reason": "frameRateChanged",
            "from": "30",
            "to": "25",
            "notice": "the frame rate changed 30 → 25",
            "actions": ["relink", "keep"],
        },
    })
}

/// A fake whose dry run lists `dry` and whose real call answers each asset of its `expect` as
/// refreshed (`kept` with `action: keep`).
fn server(dry: Vec<Value>) -> Scripted {
    Scripted::start(move |tag, payload| {
        if tag != "media.refresh" {
            return basics(tag).unwrap_or_else(|| Reply::fail("INTERNAL", json!({})));
        }
        if payload["dryRun"] == true {
            return Reply::Ok(json!({ "assets": dry, "dryRun": true }));
        }
        let keep = payload["action"] == "keep";
        let relink = payload["action"] == "relink";
        let assets: Vec<Value> = payload["expect"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                let mut a =
                    json!({ "asset": e["asset"], "fingerprint": "old", "to": e["fingerprint"] });
                if keep {
                    a["kept"] = json!(true);
                } else if relink {
                    a["relinkedTo"] = json!({ "asset": format!("{}_new", e["asset"].as_str().unwrap()), "txId": "tx1", "rev": 2, "items": ["c1", "c2"] });
                } else {
                    a["refreshed"] = json!({ "txId": "tx1", "rev": 2 });
                }
                a
            })
            .collect();
        Reply::Ok(json!({ "assets": assets }))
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
    child
        .stdin
        .take()
        .unwrap()
        .write_all(answer.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    let json: Value =
        serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("{e}: {stdout}"));
    support::check_error_details(args, &json);
    let code = out.status.code().unwrap();
    (
        Run {
            code,
            json,
            stdout,
            stderr: stderr.clone(),
        },
        stderr,
    )
}

#[test]
fn fin_asset_refresh_asks_on_a_terminal() {
    let s = server(vec![changed("a1")]);
    let (run, shown) = on_terminal(&s, &["asset", "refresh", "a1"], "y\n");
    assert_eq!(run.code, 0, "{}", run.stdout);
    assert!(shown.contains("a1"), "the list is shown: {shown}");
    assert!(shown.contains("10 → 12"), "what differs is shown: {shown}");
    assert!(shown.contains("[y/N]"), "the question is asked: {shown}");
    assert_eq!(run.json["kind"], "refreshed", "{}", run.json);
    assert_eq!(run.json["assets"][0]["refreshed"]["rev"], 2);
    let calls = refresh_calls(&s);
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(
        (&calls[0]["dryRun"], &calls[0]["asset"], &calls[0]["branch"]),
        (&json!(true), &json!("a1"), &json!("main"))
    );
    assert_eq!(calls[1]["dryRun"], Value::Null, "{}", calls[1]);
    assert_eq!(
        calls[1]["expect"],
        json!([{ "asset": "a1", "fingerprint": "fp-a1-new" }])
    );
    assert_eq!(calls[1]["action"], Value::Null);

    // Any answer but y: nothing is sent after the dry run.
    let s = server(vec![changed("a1")]);
    let (run, _) = on_terminal(&s, &["asset", "refresh", "a1"], "n\n");
    assert_error(&run, 7, "CONFIRMATION_REQUIRED");
    assert_eq!(run.json["error"]["details"]["reason"], "cancelled");
    assert_eq!(refresh_calls(&s).len(), 1);
}

#[test]
fn fin_asset_refresh_yes_skips_the_question() {
    let s = server(vec![
        changed("a1"),
        changed("a2"),
        json!({ "asset": "a3", "fingerprint": "f", "unchanged": true }),
    ]);
    let run = s.run(&["asset", "refresh", "--all", "--yes"]);
    assert_eq!(run.code, 0, "{}", run.stdout);
    assert_eq!(run.json["kind"], "refreshed");
    let calls = refresh_calls(&s);
    assert_eq!(calls.len(), 2);
    assert_eq!(
        (&calls[0]["all"], &calls[0]["asset"]),
        (&json!(true), &Value::Null)
    );
    assert_eq!(calls[1]["all"], true);
    assert_eq!(
        calls[1]["expect"],
        json!([
            { "asset": "a1", "fingerprint": "fp-a1-new" },
            { "asset": "a2", "fingerprint": "fp-a2-new" },
        ])
    );
    let lines = run.json["lines"].to_string();
    assert!(
        lines.contains("a1") && lines.contains("refreshed"),
        "{lines}"
    );
}

#[test]
fn fin_asset_refresh_without_a_terminal_refuses() {
    let s = server(vec![changed("a1")]);
    let run = s.run(&["asset", "refresh", "a1"]);
    assert_error(&run, 7, "CONFIRMATION_REQUIRED");
    assert_eq!(run.json["error"]["details"]["reason"], "noTerminal");
    assert!(run.json["error"]["fix"].as_str().unwrap().contains("--yes"));
    assert!(refresh_calls(&s).is_empty(), "nothing sent");
}

/// `--dry-run` lists what would refresh and asks nothing.
#[test]
fn fin_asset_refresh_dry_run_lists_only() {
    let s = server(vec![changed("a1")]);
    let run = s.run(&["asset", "refresh", "a1", "--dry-run"]);
    assert_eq!(run.code, 0, "{}", run.stdout);
    assert_eq!(run.json["kind"], "planned");
    assert_eq!(run.json["assets"][0]["to"], "fp-a1-new");
    assert_eq!(refresh_calls(&s).len(), 1);
}

/// A file `asset.update` refuses: its notice and the two actions are listed, nothing is asked
/// or sent again.
#[test]
fn fin_asset_refresh_lists_the_refusal_notice() {
    let s = server(vec![refused("a1")]);
    let run = s.run(&["asset", "refresh", "a1", "--yes"]);
    assert_eq!(run.code, 0, "{}", run.stdout);
    assert_eq!(run.json["kind"], "nothing");
    let lines = run.json["lines"].to_string();
    assert!(lines.contains("the frame rate changed 30 → 25"), "{lines}");
    assert!(lines.contains("fin asset refresh a1 --keep"), "{lines}");
    assert!(lines.contains("fin asset refresh a1 --relink"), "{lines}");
    assert_eq!(refresh_calls(&s).len(), 1);
}

#[test]
fn fin_asset_refresh_keep_declines_what_was_seen() {
    let s = server(vec![refused("a1")]);
    let run = s.run(&["asset", "refresh", "a1", "--keep", "--yes"]);
    assert_eq!(run.code, 0, "{}", run.stdout);
    assert_eq!(run.json["kind"], "kept");
    let calls = refresh_calls(&s);
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0]["action"],
        Value::Null,
        "the dry run declines nothing"
    );
    assert_eq!(calls[1]["action"], "keep");
    assert_eq!(
        calls[1]["expect"],
        json!([{ "asset": "a1", "fingerprint": "fp-a1-new" }])
    );
}

/// OD2d: `--relink` imports the refused file as a new asset and prints its id: the dry run
/// without `action`, then `action: relink` with what was shown.
#[test]
fn fin_asset_refresh_relink_imports_and_prints_the_new_asset() {
    let s = server(vec![refused("a1")]);
    let run = s.run(&["asset", "refresh", "a1", "--relink", "--yes"]);
    assert_eq!(run.code, 0, "{}", run.stdout);
    assert_eq!(run.json["kind"], "relinked");
    assert_eq!(run.json["assets"][0]["relinkedTo"]["asset"], "a1_new");
    assert_eq!(
        run.json["assets"][0]["relinkedTo"]["items"],
        json!(["c1", "c2"])
    );
    let lines = run.json["lines"].to_string();
    assert!(lines.contains("asset a1_new"), "{lines}");
    let calls = refresh_calls(&s);
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0]["action"],
        Value::Null,
        "the dry run relinks nothing"
    );
    assert_eq!(calls[1]["action"], "relink");
    assert_eq!(
        calls[1]["expect"],
        json!([{ "asset": "a1", "fingerprint": "fp-a1-new" }])
    );
}

/// `--json`: the assets alone, without the lines.
#[test]
fn fin_asset_refresh_json_leaves_out_the_lines() {
    let s = server(vec![changed("a1")]);
    let run = s.run(&["asset", "refresh", "a1", "--yes", "--json"]);
    assert_eq!(run.code, 0, "{}", run.stdout);
    assert_eq!(
        run.json,
        json!({ "kind": "refreshed", "assets": [{ "asset": "a1", "fingerprint": "old", "to": "fp-a1-new", "refreshed": { "txId": "tx1", "rev": 2 } }] })
    );
    let run = s.run(&["asset", "refresh", "a1", "--dry-run", "--json"]);
    assert_eq!(
        run.json["assets"][0],
        json!({ "asset": "a1", "fingerprint": "fp-a1-old", "to": "fp-a1-new", "differs": [{ "what": "duration", "from": "10", "to": "12" }], "auto": false, "needs": ["noVettedRow"] })
    );
}

#[test]
fn fin_asset_refresh_needs_an_asset_or_all() {
    let s = server(vec![]);
    let run = s.run(&["asset", "refresh", "--yes"]);
    assert_error(&run, 2, "USAGE");
    let run = s.run(&["asset", "refresh", "a1", "--all", "--yes"]);
    assert_error(&run, 2, "USAGE");
    let run = s.run(&["asset", "refresh", "a1", "--keep", "--relink", "--yes"]);
    assert_error(&run, 2, "USAGE");
    assert!(refresh_calls(&s).is_empty());
}

/// Task 28: an agent's request is refused, and `fin` refuses first (exit 7), sending nothing.
#[test]
fn agent_refresh_refused_with_fix() {
    let s = server(vec![changed("a1")]);
    let file = s.sd.join("agent.json");
    let key = support::auth::FAKE_SERVER_KEY;
    for kind in ["agent", "mcp"] {
        let cred = json!({ "v": 1, "kind": kind, "id": "01agent000000000000000000a", "key": key });
        support::auth::write_private(&file, &cred.to_string());
        for args in [
            &["asset", "refresh", "a1", "--yes"][..],
            &["asset", "refresh", "--all", "--yes"],
        ] {
            let mut cmd = s.cmd(args);
            cmd.env("FIN_CREDENTIAL", &file);
            let run = support::finish(args, cmd.output().unwrap());
            assert_error(&run, 7, "SCOPE_DENIED");
            let e = &run.json["error"];
            assert_eq!(e["details"]["reason"], "agentSession", "{e}");
            assert_eq!(e["details"]["principal"], kind, "{e}");
            let fix = e["fix"].as_str().unwrap();
            assert!(
                fix.contains("ask a person to run `fin asset refresh a1` (or `--all`)")
                    || fix.contains("ask a person to run `fin asset refresh --all`"),
                "{fix}"
            );
        }
    }
    assert!(s.requests().is_empty(), "nothing sent: {:?}", s.tags());
}

/// Offline (no server) it refuses as `fin asset reprobe` does.
#[test]
fn fin_asset_refresh_offline_refused() {
    let snap = support::scripted::empty_snapshot();
    let run = support::offline(&snap, &["asset", "refresh", "a1", "--yes"]);
    assert_error(&run, 5, "SERVER_UNAVAILABLE");
    assert_eq!(run.json["error"]["details"]["operation"], "media.refresh");
}

/// The exit-code parity of the refresh's refusals (the error catalogue, `fin-errors`, is the
/// one table `fin` and finisherd's console read: arch D51).
#[test]
fn refresh_refusal_exit_codes() {
    for (code, exit) in [
        ("SCOPE_DENIED", 7),
        ("CONFIRMATION_REQUIRED", 7),
        ("INVALID_REQUEST", 3),
        ("ASSET_UPDATE_INVALID", 3),
        ("SERVER_UNAVAILABLE", 5),
    ] {
        let row = fin_errors::find(code).unwrap_or_else(|| panic!("{code}"));
        assert_eq!(row.class.exit(), exit, "{code}");
    }
}

/// `kept: false` (no vetted row): the keep was not saved, and fin says so.
#[test]
fn fin_asset_refresh_keep_not_saved_is_said() {
    let s = Scripted::start(|tag, payload| {
        if tag != "media.refresh" {
            return basics(tag).unwrap_or_else(|| Reply::fail("INTERNAL", json!({})));
        }
        if payload["dryRun"] == true {
            return Reply::Ok(json!({ "assets": [refused("a1")], "dryRun": true }));
        }
        Reply::Ok(
            json!({ "assets": [{ "asset": "a1", "fingerprint": "old", "to": "fp-a1-new", "kept": false, "holds": [{ "reason": "noVettedRow" }] }] }),
        )
    });
    let run = s.run(&["asset", "refresh", "a1", "--keep", "--yes"]);
    assert_eq!(run.code, 0, "{}", run.stdout);
    let lines = run.json["lines"].to_string();
    assert!(
        lines.contains("not saved") && lines.contains("noVettedRow"),
        "{lines}"
    );
}

/// An asset answered with `error`: the others are listed, and the command fails with its code.
#[test]
fn fin_asset_refresh_asset_error_fails() {
    let s = Scripted::start(|tag, payload| {
        if tag != "media.refresh" {
            return basics(tag).unwrap_or_else(|| Reply::fail("INTERNAL", json!({})));
        }
        if payload["dryRun"] == true {
            return Reply::Ok(
                json!({ "assets": [changed("a1"), { "asset": "a2", "fingerprint": "f", "error": { "code": "MEDIA_CORRUPT", "message": "the file cannot be read" } }], "dryRun": true }),
            );
        }
        Reply::Ok(
            json!({ "assets": [{ "asset": "a1", "fingerprint": "old", "to": "fp-a1-new", "refreshed": { "txId": "tx1", "rev": 2 } }] }),
        )
    });
    let run = s.run(&["asset", "refresh", "--all", "--yes"]);
    assert_error(&run, 3, "MEDIA_CORRUPT");
    let message = run.json["error"]["message"].as_str().unwrap();
    assert!(message.contains("a2: the file cannot be read"), "{message}");
    assert!(
        message.contains("a1: refreshed"),
        "the others are answered: {message}"
    );
    let calls = refresh_calls(&s);
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[1]["expect"],
        json!([{ "asset": "a1", "fingerprint": "fp-a1-new" }])
    );
}

/// Review 1: a refused asset is listed but never confirmed: `expect` names only what is asked.
#[test]
fn fin_asset_refresh_all_never_confirms_a_refused_asset() {
    let s = server(vec![changed("a1"), refused("a2")]);
    let run = s.run(&["asset", "refresh", "--all", "--yes"]);
    assert_eq!(run.code, 0, "{}", run.stdout);
    let calls = refresh_calls(&s);
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[1]["expect"],
        json!([{ "asset": "a1", "fingerprint": "fp-a1-new" }])
    );
}

/// Review 2: an asset's error keeps its details, so a code whose row needs some is whole.
#[test]
fn fin_asset_refresh_asset_error_keeps_its_details() {
    let s = Scripted::start(|tag, payload| {
        if tag != "media.refresh" {
            return basics(tag).unwrap_or_else(|| Reply::fail("INTERNAL", json!({})));
        }
        assert_eq!(
            payload["dryRun"], true,
            "nothing is confirmed past a failed dry run"
        );
        Reply::Ok(
            json!({ "assets": [{ "asset": "a1", "fingerprint": "f", "error": { "code": "MEDIA_LIMIT", "message": "the file is too large to probe here", "details": { "limit": "memory" } } }], "dryRun": true }),
        )
    });
    let run = s.run(&["asset", "refresh", "a1", "--yes"]);
    assert_error(&run, 3, "MEDIA_LIMIT");
    assert_eq!(run.json["error"]["details"]["limit"], "memory");
}

/// Re-check B1: `--all --relink` relinks only the assets whose refusal offers it.
#[test]
fn fin_asset_refresh_all_relinks_only_what_offers_it() {
    let mut keep_only = refused("a2");
    keep_only["refusal"]["actions"] = json!(["keep"]);
    let s = server(vec![refused("a1"), keep_only]);
    let run = s.run(&["asset", "refresh", "--all", "--relink", "--yes"]);
    assert_eq!(run.code, 0, "{}", run.stdout);
    let calls = refresh_calls(&s);
    assert_eq!(
        calls[1]["expect"],
        json!([{ "asset": "a1", "fingerprint": "fp-a1-new" }])
    );
}

/// `--relink` is a change like any other: without a terminal and without `--yes` it is refused
/// before anything is sent.
#[test]
fn fin_asset_refresh_relink_asks_a_person() {
    let s = server(vec![refused("a1")]);
    let run = s.run(&["asset", "refresh", "a1", "--relink"]);
    assert_error(&run, 7, "CONFIRMATION_REQUIRED");
    assert_eq!(refresh_calls(&s).len(), 0);
}

/// Review 4: a file that changed again during the call fails as one that changed before it.
#[test]
fn fin_asset_refresh_changed_during_the_call_fails() {
    let s = Scripted::start(|tag, payload| {
        if tag != "media.refresh" {
            return basics(tag).unwrap_or_else(|| Reply::fail("INTERNAL", json!({})));
        }
        if payload["dryRun"] == true {
            return Reply::Ok(json!({ "assets": [changed("a1")], "dryRun": true }));
        }
        Reply::Ok(
            json!({ "assets": [{ "asset": "a1", "fingerprint": "old", "to": "fp-a1-newer", "changed": true }] }),
        )
    });
    let run = s.run(&["asset", "refresh", "a1", "--yes"]);
    assert_error(&run, 3, "INVALID_REQUEST");
    assert_eq!(run.json["error"]["details"]["reason"], "changed");
    assert_eq!(run.json["error"]["details"]["field"], "expect");
}
