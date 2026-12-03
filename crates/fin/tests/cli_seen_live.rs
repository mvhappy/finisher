//! The seen-rev loop end to end against a real `finisherd` (arch D41, #303/#634; the plan's
//! Batch 3 "live check", automated): the server announces `tx.seenRev`, so `fin`'s reads under
//! an agent credential call `branch.seen` and ack it (Task 7a), and the server stamps and the
//! store judges every agent write (#634). Another author's change refuses the agent's write
//! over it until the agent reads; after `fin view` names the change (`since`) and acks, the
//! same write commits. A person's write is judged the same way (Task 8): from the cursor its
//! reads keep in `fin-config.json`, sent as `seenRev`; `fin log` is one of those reads (#688).

use crate::support;

use std::path::Path;

use serde_json::Value;
use support::agent_host::AgentHost;
use support::ok;

#[test]
fn server_tests_ran_or_explicitly_skipped() {
    support::server_tests_ran_or_explicitly_skipped();
}

/// The author a person's records carry: `$FIN_AUTHOR`, else `fin`.
fn person() -> String {
    std::env::var("FIN_AUTHOR")
        .ok()
        .filter(|a| !a.is_empty())
        .unwrap_or_else(|| "fin".to_string())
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
    let theirs = ok(host.fin(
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
    assert_eq!(since["rev"], theirs["rev"], "{e}");
    assert_eq!(since["author"], person(), "{e}");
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

#[test]
fn a_persons_write_is_refused_until_read_then_commits() {
    let Some(host) = AgentHost::start("seen_live_person") else {
        return;
    };
    let (dir, project) = host.project();
    let asset = asset_of(&host, &dir);
    let s = host.open(&project, "draft");
    let root = s.root.clone().unwrap();
    let ws = host.workspace(&dir, &s);
    let made = ok(host.agent(
        &s,
        &ws,
        &[
            "clip", "insert", "--track", "t1", "--at", "0", "--asset", &asset, "--dur", "4s",
        ],
    ));
    let clip = made["bindings"]["$clip"].as_str().unwrap().to_string();
    // The person reads the agent's root: its cursor there is the head.
    ok(host.fin(&dir, &["view", "--branch", &root]));
    // The agent trims the clip after that read.
    let theirs = ok(host.agent(&s, &ws, &["clip", "trim", &clip, "--end", "-1s"]));
    // The person's trim of the same clip, planned at the head, is refused: it never read that.
    let trim = [
        "clip",
        "trim",
        clip.as_str(),
        "--start",
        "+1s",
        "--branch",
        root.as_str(),
    ];
    let refused = host.fin(&dir, &trim);
    assert_eq!(refused.code, 4, "{}", refused.stdout);
    let e = &refused.json["error"];
    assert_eq!(e["code"], "CONFLICT", "{e}");
    let conflict = &e["details"]["conflicts"][0];
    assert_eq!(conflict["reason"], "CHANGED_SINCE_SEEN", "{e}");
    let since = &conflict["details"]["since"];
    assert_eq!(since["rev"], theirs["rev"], "{e}");
    let agent = since["author"].as_str().unwrap_or_default();
    assert!(agent.starts_with("agent:") && agent.ends_with(&s.id), "{e}");
    // The refusal names who changed what, and says to read.
    let fix = e["fix"].as_str().unwrap_or_default();
    assert!(fix.starts_with(&format!("{agent} changed it")), "{fix}");
    assert!(fix.contains("fin view"), "{fix}");
    let lines = e["details"]["lines"].to_string();
    assert!(
        lines.contains(&format!("rev {} by {agent}", theirs["rev"])),
        "{lines}"
    );
    // `fin view` names the change (`since`) and moves the person's cursor.
    let read = ok(host.fin(&dir, &["view", "--branch", &root]));
    let others = read["since"]["others"]
        .as_array()
        .unwrap_or_else(|| panic!("{read}"));
    assert!(
        others
            .iter()
            .any(|o| o["rev"] == theirs["rev"] && o["author"] == agent),
        "{read}"
    );
    // The same write now commits.
    let done = ok(host.fin(&dir, &trim));
    assert!(done["txId"].is_string(), "{done}");
}

#[test]
fn after_a_rebuild_a_write_says_which_read_moves_the_cursor_then_commits() {
    let Some(host) = AgentHost::start("seen_live_rebuild") else {
        return;
    };
    let (dir, _project) = host.project();
    // The person reads, then the database is rebuilt from the folder (a new incarnation).
    ok(host.fin(&dir, &["view"]));
    ok(host.fin(&dir, &["project", "rebuild"]));
    let add = ["marker", "add", "--at", "1s", "--label", "x"];
    let refused = host.fin(&dir, &add);
    let e = &refused.json["error"];
    assert_eq!(e["code"], "HISTORY_REWOUND", "{}", refused.stdout);
    let rev = &e["details"]["seenRev"];
    assert!(rev.is_u64(), "{e}");
    let fix = e["fix"].as_str().unwrap_or_default();
    assert!(
        fix.starts_with(&format!(
            "your last read of the branch (rev {rev}) was before it was rebuilt or rewound"
        )),
        "{fix}"
    );
    assert!(
        fix.contains("fin view") && fix.contains("fin status"),
        "{fix}"
    );
    // A read moves the cursor to the rebuilt history; the same write commits.
    ok(host.fin(&dir, &["view"]));
    let done = ok(host.fin(&dir, &add));
    assert!(done["txId"].is_string(), "{done}");
}

/// 7b (#688): `fin log` is a read. Against the real server its page answers `rev`, names the
/// other author's record in `since` and moves the person's cursor at the generation
/// `history.log` read with its head: the write it refused then commits.
#[test]
fn a_log_page_moves_a_persons_cursor() {
    let Some(host) = AgentHost::start("seen_live_log") else {
        return;
    };
    let (dir, project) = host.project();
    let asset = asset_of(&host, &dir);
    let s = host.open(&project, "draft");
    let root = s.root.clone().unwrap();
    let ws = host.workspace(&dir, &s);
    let insert = [
        "clip", "insert", "--track", "t1", "--at", "0", "--asset", &asset, "--dur", "4s",
    ];
    let clip = ok(host.agent(&s, &ws, &insert))["bindings"]["$clip"]
        .as_str()
        .unwrap()
        .to_string();
    ok(host.fin(&dir, &["log", "--branch", &root]));
    let theirs = ok(host.agent(&s, &ws, &["clip", "trim", &clip, "--end", "-1s"]));
    let trim = ["clip", "trim", &clip, "--start", "+1s", "--branch", &root];
    assert_eq!(host.fin(&dir, &trim).code, 4, "unread: refused");
    let page = ok(host.fin(&dir, &["log", "--branch", &root, "--limit", "1"]));
    assert_eq!(page["rev"], page["head"], "{page}");
    assert_eq!(page["rev"], theirs["rev"], "{page}");
    let others = page["since"]["others"]
        .as_array()
        .unwrap_or_else(|| panic!("{page}"));
    assert!(others.iter().any(|o| o["rev"] == theirs["rev"]), "{page}");
    let done = ok(host.fin(&dir, &trim));
    assert!(done["txId"].is_string(), "{done}");
}
