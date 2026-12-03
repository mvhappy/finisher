//! CLI-1 (owner decision D3), by behaviour rather than by the registry's classification: every
//! registry command run with `--idem-key` against a fake server that records what it is sent
//! either refuses the key with `USAGE {flag: idem-key}` before sending anything, or sends the key
//! on to the server (a `txId`, an `idemKey`, a `tx.get` lookup), where the dedupe hears it. A
//! key a command accepts and then drops (review comment did: two runs, two comments) fails here.

use crate::support;

use std::io::Write;
use std::process::Stdio;

use serde_json::{Value, json};
use support::scripted::{Reply, Scripted, basics};

const KEY: &str = "idemprobe7f3a";

fn script(tag: &str, _payload: &Value) -> Reply {
    if let Some(r) = basics(tag) {
        return r;
    }
    match tag {
        // `review decide|merge` read the item's snapshot first.
        "review.get" => Reply::Ok(json!({
            "item": { "id": "r1", "snapshot": { "sourceSeq": 1, "targetSeq": 1, "plannedAt": 1 } }
        })),
        // Anything else: refused by the fake, after it was recorded.
        _ => Reply::fail("NOT_FOUND", json!({})),
    }
}

/// What one sample's stdin is: a batch of one write, an apply spec of one edit.
fn stdin_of(sample: &str) -> &'static str {
    match sample {
        "batch" => r#"{"cmd":"clip.delete","args":{"clip":"c1"}}"#,
        "apply -" => r#"{"version":1,"edits":[{"cmd":"clip.delete","args":{"clip":"c1"}}]}"#,
        _ => "",
    }
}

/// Every registry row's sample command line, in registry order (its row's `sample`, through
/// the `FIN_TEST_SAMPLES` hook).
fn samples() -> Vec<String> {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_fin"))
        .env("FIN_TEST_SAMPLES", "1")
        .output()
        .expect("run fin");
    let doc: Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stdout)));
    doc["samples"]
        .as_array()
        .expect("samples")
        .iter()
        .map(|s| s.as_str().expect("a sample").to_string())
        .collect()
}

#[test]
fn every_command_sends_the_key_or_refuses_it() {
    let fake = Scripted::start(script);
    let samples = samples();
    assert!(!samples.is_empty());
    let (mut honoured, mut refused, mut unheard) = (Vec::new(), Vec::new(), Vec::new());
    for sample in &samples {
        fake.clear();
        let mut args = vec!["--idem-key", KEY];
        args.extend(sample.split_whitespace());
        let mut child = fake
            .cmd(&args)
            .stdin(Stdio::piped())
            .spawn()
            .expect("spawn fin");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin_of(sample).as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        let doc: Value = stdout
            .lines()
            .next()
            .and_then(|l| serde_json::from_str(l).ok())
            .unwrap_or_else(|| panic!("{sample}: no JSON: {stdout}"));
        let sent = fake.requests();
        let error = &doc["error"];
        if error["code"] == "USAGE" && error["details"]["flag"] == "idem-key" {
            assert!(
                sent.is_empty(),
                "{sample}: refused the key after sending {:?}",
                fake.tags()
            );
            refused.push(sample.as_str());
        } else if sent.iter().any(|r| r["payload"].to_string().contains(KEY)) {
            honoured.push(sample.as_str());
        } else {
            unheard.push(format!("{sample}: sent {:?}, answered {doc}", fake.tags()));
        }
    }
    assert!(
        unheard.is_empty(),
        "commands that took --idem-key and never sent it:\n{}",
        unheard.join("\n")
    );
    // The review's case, and that both sides of the rule are exercised.
    for s in [
        "review comment r1 hello --tx tx1 --at 1s",
        "review request --title t --into main --summary s",
        "review decide r1 --accept tx1,tx2 --reject tx3 --reason why",
        "job cancel 01job",
    ] {
        assert!(refused.contains(&s), "{s} must refuse the key");
    }
    for s in [
        "review merge r1 --accept-pending",
        "clip trim c1 --end -1s",
        "checkpoint cp",
        "project create d --name n",
    ] {
        assert!(honoured.contains(&s), "{s} must send the key");
    }
    assert_eq!(honoured.len() + refused.len(), samples.len());
}
