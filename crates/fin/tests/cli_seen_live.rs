//! The seen-rev loop end to end against a real `finisherd` (arch D41, #303/#634; the plan's
//! Batch 3 "live check", automated): the server announces `tx.seenRev`, so `fin`'s reads under
//! an agent credential call `branch.seen` and ack it (Task 7a), and the server stamps and the
//! store judges every agent write (#634). Another author's change refuses the agent's write
//! over it until the agent reads; after `fin view` names the change (`since`) and acks, the
//! same write commits.

mod support;

use std::path::Path;

use serde_json::Value;
use support::agent_host::AgentHost;
use support::ok;

#[test]
fn server_tests_ran_or_explicitly_skipped() {
    support::server_tests_ran_or_explicitly_skipped();
}

/// The asset id `fin status` lists (it carries the device tag).
fn asset_of(host: &AgentHost, dir: &Path) -> String {
    let status = ok(host.fin(dir, &["status"]));
    status["assets"][0].as_str().unwrap().to_string()
}

#[test]
fn another_authors_change_refuses_until_read_then_the_write_commits() {
    let Some(host) = AgentHost::start("seen_live_loop") else {
        return;
    };
    let (dir, project) = host.project();
    let asset = asset_of(&host, &dir);
    let s = host.open(&project, "draft");
    let root = s.root.clone().unwrap();
    let ws = host.workspace(&dir, &s);
    // The agent's first write on its root: blind, and its own record moves its cursor.
    let made = ok(host.agent(
        &s,
        &ws,
        &[
            "clip", "insert", "--track", "t1", "--at", "0", "--asset", &asset, "--dur", "4s",
        ],
    ));
    let clip = made["bindings"]["$clip"].as_str().unwrap().to_string();
    // Another author (the person) trims the clip on the agent's root.
    ok(host.fin(
        &dir,
        &["clip", "trim", &clip, "--end", "-1s", "--branch", &root],
    ));
    // Without a read, the agent's trim of the same clip is refused, naming that author.
    let trim = ["clip", "trim", clip.as_str(), "--start", "+1s"];
    let refused = host.agent(&s, &ws, &trim);
    assert_eq!(refused.code, 4, "{}", refused.stdout);
    let e = &refused.json["error"];
    assert_eq!(e["code"], "CONFLICT", "{e}");
    let reason = |e: &Value| e["details"]["conflicts"][0]["reason"].clone();
    assert_eq!(reason(e), "CHANGED_SINCE_SEEN", "{e}");
    let since = &e["details"]["conflicts"][0]["details"]["since"];
    assert!(
        since["author"]
            .as_str()
            .is_some_and(|a| !a.starts_with("agent:")),
        "{since}"
    );
    // `fin view` names the change (`since`) and acks it.
    let read = ok(host.agent(&s, &ws, &["view"]));
    let others = read["since"]["others"]
        .as_array()
        .unwrap_or_else(|| panic!("{read}"));
    assert!(
        others
            .iter()
            .any(|o| o["rev"] == since["rev"] && o["author"] == since["author"]),
        "{read}"
    );
    // The same write now commits.
    let done = ok(host.agent(&s, &ws, &trim));
    assert!(done["txId"].is_string(), "{done}");
}
