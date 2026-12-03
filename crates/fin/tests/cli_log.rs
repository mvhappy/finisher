//! Review batch L against a real `finisherd`: `fin log` (pages of a branch's records from
//! `history.log`, newest first, and one record from `tx.get`), and a refused merge's conflicts
//! listed 20 at a time with the exact dry-run that shows the next page. Tests print
//! `SKIPPED <test>: <reason>` and pass when Node or fin-node is missing.

use crate::minted;
use crate::support;

use std::path::{Path, PathBuf};

use serde_json::Value;
use support::{Run, Server, assert_error, fin, ok};

fn project(test: &str) -> Option<(Server, PathBuf)> {
    let server = Server::start(test)?;
    let dir = server.root.join("film");
    ok(fin(
        &server.sd,
        &server.root,
        &["project", "create", "film", "--name", "Film"],
    ));
    Some((server, dir))
}

fn run(s: &Server, dir: &Path, args: &[&str]) -> Value {
    ok(fin(&s.sd, dir, args))
}

fn raw(s: &Server, dir: &Path, args: &[&str]) -> Run {
    fin(&s.sd, dir, args)
}

/// The words of a `next` command after `fin`.
fn argv(next: &Value) -> Vec<String> {
    let s = next.as_str().unwrap_or_else(|| panic!("no next: {next}"));
    s.split(' ').skip(1).map(str::to_string).collect()
}

#[test]
fn log_pages_newest_first_and_shows_one_record() {
    let Some((s, dir)) = project("log_pages_newest_first_and_shows_one_record") else {
        return;
    };
    run(&s, &dir, &["checkpoint", "zero"]);
    for i in 0..25 {
        let at = i.to_string();
        let label = format!("M{i}");
        let key = format!("m-{i}");
        run(
            &s,
            &dir,
            &[
                "--idem-key",
                &key,
                "marker",
                "add",
                "--at",
                &at,
                "--label",
                &label,
            ],
        );
    }
    run(&s, &dir, &["checkpoint", "base"]);
    let head = run(&s, &dir, &["log", "--limit", "10"]);
    let records = head["records"].as_array().unwrap();
    assert_eq!(records.len(), 10);
    assert_eq!(head["branch"], "main");
    let top = head["head"].as_u64().unwrap();
    assert_eq!(records[0]["rev"], top, "newest first");
    assert_eq!(records[0]["kind"], "checkpoint");
    assert_eq!(records[0]["name"], "base");
    assert_eq!(records[1]["txId"], "m-24");
    assert_eq!(records[1]["kind"], "edit");
    assert_eq!(records[1]["opsTotal"], 1);
    assert_eq!(records[1]["author"], "fin");
    let lowest = records[9]["rev"].as_u64().unwrap();
    assert_eq!(
        head["next"],
        format!("fin log --before {lowest} --limit 10")
    );

    // Paging through `next` lists every record once, down to rev 1.
    let mut seen: Vec<u64> = records.iter().map(|r| r["rev"].as_u64().unwrap()).collect();
    let mut next = head["next"].clone();
    while !next.is_null() {
        let words = argv(&next);
        let args: Vec<&str> = words.iter().map(String::as_str).collect();
        let page = run(&s, &dir, &args);
        seen.extend(
            page["records"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["rev"].as_u64().unwrap()),
        );
        next = page["next"].clone();
    }
    let want: Vec<u64> = (1..=top).rev().collect();
    assert_eq!(seen, want);

    // The default page is 20, and stays small.
    let page = raw(&s, &dir, &["log"]);
    assert_eq!(page.json["records"].as_array().unwrap().len(), 20);
    assert!(page.stdout.chars().count() < 6_000, "{}", page.stdout);

    // One record: its ops and changes; unknown → NOT_FOUND.
    let one = run(&s, &dir, &["log", "m-3"]);
    assert_eq!(one["tx"]["txId"], "m-3");
    assert_eq!(one["tx"]["ops"][0]["op"], "marker.add");
    assert_eq!(one["tx"]["changes"][0]["kind"], "marker");
    assert_error(&raw(&s, &dir, &["log", "nope"]), 3, "NOT_FOUND");
    assert_error(&raw(&s, &dir, &["log", "--limit", "101"]), 2, "USAGE");

    // An undo of 25 records names them all in the log, cut to 20 with the total.
    let undo = run(&s, &dir, &["undo", "--to", "zero"]);
    let rec = run(&s, &dir, &["log", "--limit", "1"]);
    let u = &rec["records"][0];
    assert_eq!(u["kind"], "undo", "{rec}");
    assert_eq!(u["txId"], undo["txId"]);
    assert_eq!(u["undoes"].as_array().unwrap().len(), 20, "{u}");
    assert_eq!(u["undoesTotal"], 25);
}

#[test]
fn refused_merge_lists_conflicts_a_page_at_a_time() {
    let Some((s, dir)) = project("refused_merge_lists_conflicts_a_page_at_a_time") else {
        return;
    };
    let added = run(&s, &dir, &["marker", "add", "--at", "0", "--label", "Here"]);
    let m1 = minted::Tag::find(&added, "m").id("m1");
    run(&s, &dir, &["branch", "new", "work"]);
    run(&s, &dir, &["marker", "set", &m1, "label", "Main"]);
    for i in 0..45 {
        let label = format!("Other {i}");
        run(
            &s,
            &dir,
            &["--branch", "work", "marker", "set", &m1, "label", &label],
        );
    }
    let r = raw(&s, &dir, &["--dry-run", "merge", "work"]);
    assert_error(&r, 4, "CONFLICT");
    let d = &r.json["error"]["details"];
    assert_eq!(d["conflicts"].as_array().unwrap().len(), 20);
    assert_eq!(d["conflictsTotal"], 45);
    assert_eq!(d["conflictsFrom"], 0);
    assert_eq!(
        d["conflictsNext"],
        "fin merge work --into main --dry-run --conflicts-from 20"
    );
    assert!(
        r.stdout.chars().count() < 6_000,
        "{}",
        r.stdout.chars().count()
    );
    let first: Vec<Value> = d["conflicts"].as_array().unwrap().clone();

    let mut all = first;
    let mut next = d["conflictsNext"].clone();
    while !next.is_null() {
        let words = argv(&next);
        let args: Vec<&str> = words.iter().map(String::as_str).collect();
        let page = raw(&s, &dir, &args);
        assert_error(&page, 4, "CONFLICT");
        let pd = &page.json["error"]["details"];
        all.extend(pd["conflicts"].as_array().unwrap().iter().cloned());
        next = pd["conflictsNext"].clone();
    }
    assert_eq!(all.len(), 45);
    let mut ids: Vec<&str> = all.iter().map(|c| c["txId"].as_str().unwrap()).collect();
    ids.dedup();
    assert_eq!(ids.len(), 45, "each conflict once");
    // Follow-ups carry the global --branch (review fix 3).
    let r = raw(
        &s,
        &dir,
        &["--branch", "main", "--dry-run", "merge", "work"],
    );
    assert_eq!(
        r.json["error"]["details"]["conflictsNext"],
        "fin --branch main merge work --into main --dry-run --conflicts-from 20"
    );
    let work = run(&s, &dir, &["--branch", "work", "log", "--limit", "5"]);
    let lowest = work["records"][4]["rev"].as_u64().unwrap();
    assert_eq!(
        work["next"],
        format!("fin --branch work log --before {lowest} --limit 5")
    );
    // Nothing was merged by paging.
    let log = run(&s, &dir, &["log", "--limit", "1"]);
    assert_eq!(log["records"][0]["kind"], "edit");
}

/// Review fix 7: one record's bindings are cut to 20 with the total.
#[test]
fn log_record_caps_bindings() {
    let Some((s, dir)) = project("log_record_caps_bindings") else {
        return;
    };
    support::media(&dir.join("clip.mp4"), 4);
    let added = run(&s, &dir, &["asset", "add", "clip.mp4"]);
    let a1 = minted::Tag::find(&added, "a").id("a1");
    let lines: Vec<String> = (0..25)
        .map(|_| {
            serde_json::json!({
                "cmd": "clip.insert",
                "args": {"asset": a1, "track": "t1", "at": "end", "dur": "1s"}
            })
            .to_string()
        })
        .collect();
    let mut cmd = support::fin_cmd(&s.sd, &dir, &["--idem-key", "many", "batch"]);
    let out = {
        use std::io::Write;
        let mut child = cmd
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(lines.join("\n").as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    };
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let one = run(&s, &dir, &["log", "many"]);
    let tx = &one["tx"];
    assert_eq!(tx["bindings"].as_object().unwrap().len(), 20, "{tx}");
    assert!(tx["bindingsTotal"].as_u64().unwrap() > 20, "{tx}");
    assert_eq!(tx["ops"].as_array().unwrap().len(), 20);
    assert_eq!(tx["opsTotal"], 25);
}

/// `(seq, txHash)` of `branch`'s head in `db`.
fn head_pos(db: &Path, branch: &str) -> fin_core::record::LogPos {
    let c = rusqlite::Connection::open(db).unwrap();
    let (seq, hash): (i64, String) = c
        .query_row(
            "SELECT seq, tx_hash FROM txs WHERE branch = ?1 ORDER BY seq DESC LIMIT 1",
            [branch],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    fin_core::record::LogPos {
        seq: seq as u64,
        hash,
    }
}

/// A transfer's and a foreign archive's link field `at` (`{seq, hash}`) is printed as `atHead`
/// in both forms of `fin log`: `at` is a string in other fin outputs (one type per key, #571).
/// No command writes either record yet (stage 2), so the test appends them with the server
/// stopped, through the store's test hook, then reads them back through a fresh `finisherd`.
#[test]
fn log_prints_a_link_at_as_at_head() {
    let Some((mut s, dir)) = project("log_prints_a_link_at_as_at_head") else {
        return;
    };
    let one = run(&s, &dir, &["try", "one"])["branchInfo"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    s.stop();
    let (transfer_at, archive_at) = {
        let mut store = fin_store::Store::open(&s.sd, &dir).unwrap();
        store.set_test_lease(1_000, true);
        let me = store.device_hash_for_test();
        let other = fin_store::devices::device_hash(store.project_id(), "another-server");
        let at = head_pos(store.db_path(), &one);
        let transfer = fin_core::Link::BranchSet {
            branch_id: one.clone(),
            name: None,
            archived: None,
            recovers: None,
            appender: Some(other),
            from: Some(me),
            at: Some(at.clone()),
        };
        store.append_link_for_test("xfer", &one, transfer).unwrap();
        let archive_at = head_pos(store.db_path(), &one);
        let archive = fin_core::Link::BranchSet {
            branch_id: one.clone(),
            name: None,
            archived: Some(true),
            recovers: None,
            appender: None,
            from: None,
            at: Some(archive_at.clone()),
        };
        store
            .append_link_for_test("farch", fin_store::MAIN, archive)
            .unwrap();
        (at, archive_at)
    };
    s.restart();
    let head = |at: &fin_core::record::LogPos| serde_json::json!({"seq": at.seq, "hash": at.hash});
    let find = |page: &Value, tx: &str| -> Value {
        page["records"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["txId"] == tx)
            .unwrap_or_else(|| panic!("no {tx} in {page}"))
            .clone()
    };
    for (branch, tx, at) in [
        (one.as_str(), "xfer", &transfer_at),
        ("main", "farch", &archive_at),
    ] {
        let listed = find(&run(&s, &dir, &["--branch", branch, "log"]), tx);
        assert_eq!(listed["atHead"], head(at), "{listed}");
        assert!(listed.get("at").is_none(), "{listed}");
        let single = run(&s, &dir, &["log", tx]);
        assert_eq!(single["tx"]["atHead"], head(at), "{single}");
        assert!(single["tx"].get("at").is_none(), "{single}");
    }
}

#[test]
fn server_tests_ran_or_explicitly_skipped() {
    support::server_tests_ran_or_explicitly_skipped();
}
