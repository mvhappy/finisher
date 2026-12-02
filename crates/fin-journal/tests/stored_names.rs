//! The typed write boundary and the tolerant stored read (arch D51, agent spec §12.2): a
//! payload decoded by `decode_payload` may hold a name outside the tables, and nothing of it
//! reaches the journal; it is written as `other`, like the wire path.

mod support;

use std::time::Duration;

use fin_core::events::{Source, decode_payload, kind};
use fin_journal::Journal;
use serde_json::{Value, json};
use support::*;

const CALL: &str = "01JC0000000000000000000006";
const TURN: &str = "01JC0000000000000000000005";

fn stored(tool: &str, commands: &[&str]) -> Value {
    json!({
        "callId": CALL, "turnId": TURN, "tool": tool, "commands": commands,
        "argsHash": format!("k1:{}", "a".repeat(32)),
        "args": { "inline": { "raw": { "tool": "Bash" } } },
    })
}

/// The payload of the one entry `record` or `record_sync` wrote for `stored`.
fn written(v: &Value, sync: bool) -> Value {
    let spec = kind("agent.toolCall", 2).unwrap();
    let p = decode_payload(spec, v).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let c = clock();
    let j = Journal::open(&events(&dir), training(), opts(&c));
    if sync {
        assert!(j.record_sync(Source::Agent, None, p, Duration::from_secs(5)));
    } else {
        j.record(Source::Agent, None, p);
    }
    j.flush().unwrap();
    let all = raw_lines(&events(&dir));
    assert_eq!(all.len(), 1);
    let on_disk = std::fs::read_to_string(files(&events(&dir))[0].clone()).unwrap();
    assert!(
        !on_disk.contains("futureTool") && !on_disk.contains("future.cmd"),
        "{on_disk}"
    );
    all[0].payload.clone()
}

#[test]
fn a_stored_name_outside_the_tables_is_written_as_other() {
    let v = stored("futureTool", &["future.cmd", "item.trim"]);
    for sync in [false, true] {
        let w = written(&v, sync);
        assert_eq!(w["tool"], "other");
        assert_eq!(w["commands"], json!(["other", "item.trim"]));
    }
}

#[test]
fn known_names_are_written_unchanged() {
    let v = stored("shell", &["clip.insert", "item.trim"]);
    for sync in [false, true] {
        let w = written(&v, sync);
        assert_eq!(w["tool"], "shell");
        assert_eq!(w["commands"], json!(["clip.insert", "item.trim"]));
    }
}
