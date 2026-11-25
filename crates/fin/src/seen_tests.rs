//! `seen`'s unit tests: the list against the registry, the ack rule, the `since` document.

use serde_json::json;

use super::*;
use crate::registry::{self, Command, Mark};
use crate::registry_output::{Output, schema_of_output};

/// The reads of part 7b (plan Task 7, after #571's output pass): not marked `Mark::Sees` yet.
/// The marks are partial until then; 7b marks these and drops this list.
const LATER: &[&str] = &["fonts.ls", "listen", "log", "look"];

fn row(name: &str) -> &'static Command {
    registry::find(name).unwrap_or_else(|| panic!("{name} is not a registry command"))
}

/// The rows marked `Mark::Sees`, by name.
fn sees() -> Vec<&'static str> {
    registry::commands()
        .filter(|c| c.has(Mark::Sees))
        .map(|c| c.name)
        .collect()
}

#[test]
fn sees_marks_reads() {
    let sees = sees();
    assert!(!sees.is_empty());
    for name in sees.iter().chain(LATER) {
        assert!(!row(name).write, "{name} is a write, not a read");
    }
    for name in LATER {
        assert!(!sees.contains(name), "{name} is 7b's (drop it from LATER)");
    }
}

/// `tests/cli_seen.rs` runs every marked read (its `READS`), and nothing else.
#[test]
fn cli_seen_runs_every_marked_read() {
    let src = include_str!("../tests/cli_seen.rs");
    let start = src.find("const READS").expect("READS in tests/cli_seen.rs");
    let body = &src[start..start + src[start..].find("\n];").unwrap()];
    let reads: std::collections::BTreeSet<&str> = body
        .lines()
        .filter_map(|l| l.trim().strip_prefix("(\""))
        .filter_map(|l| l.split('"').next())
        .collect();
    let marked: std::collections::BTreeSet<&str> = sees().into_iter().collect();
    assert_eq!(
        reads, marked,
        "tests/cli_seen.rs READS and the Mark::Sees rows"
    );
}

/// Every object branch of a read's declared output takes `since`.
#[test]
fn every_read_declares_since() {
    for name in sees() {
        let Output::Document(_) = row(name).output else {
            panic!("{name}: a read declares one document");
        };
        let schema = schema_of_output(row(name));
        let defs = &schema["$defs"];
        let branches: Vec<&Value> = match schema["anyOf"].as_array().or(schema["oneOf"].as_array())
        {
            Some(bs) => bs.iter().collect(),
            None => vec![&schema],
        };
        for b in branches {
            let target = b["$ref"].as_str().and_then(|r| r.strip_prefix("#/$defs/"));
            if target.is_some_and(|t| defs[t]["type"] != "object") {
                continue;
            }
            assert!(b["properties"]["since"].is_object(), "{name}: {b}");
            let rev = b["properties"]
                .get("rev")
                .or(target.and_then(|t| defs[t]["properties"].get("rev")));
            assert!(rev.is_some(), "{name} answers its rev: {b}");
        }
    }
}

fn at(rev: u64, g: &str) -> SeenCursor {
    SeenCursor {
        rev,
        generation: json!({ "incarnation": g, "n": 0 }),
    }
}

#[test]
fn the_ack_rule_moves_only_over_a_delivered_interval() {
    let g1 = json!({ "incarnation": "g1", "n": 0 });
    // No cursor yet, or one of another generation (a rewind) that is still the one the read
    // saw: replaced.
    assert_eq!(advance(None, None, 7, 7, &g1), Some(at(7, "g1")));
    let old = at(9, "g0");
    assert_eq!(
        advance(Some(&old), Some(&old), 7, 7, &g1),
        Some(at(7, "g1"))
    );
    // Inside `[from, through)`: moved to `through`.
    let c = at(3, "g1");
    assert_eq!(advance(Some(&c), Some(&c), 3, 5, &g1), Some(at(5, "g1")));
    assert_eq!(
        advance(Some(&at(4, "g1")), Some(&c), 3, 5, &g1),
        Some(at(5, "g1"))
    );
    // Already there or past it (another read acked first): kept.
    assert_eq!(advance(Some(&at(5, "g1")), Some(&c), 3, 5, &g1), None);
    assert_eq!(advance(Some(&at(7, "g1")), Some(&c), 3, 5, &g1), None);
    // Below `from`: records in between were never told.
    assert_eq!(advance(Some(&at(2, "g1")), Some(&c), 3, 5, &g1), None);
}

/// Review B1: a cursor of another generation that another read wrote after this one asked (a
/// rewind, then a newer read's ack) is never overwritten with an older generation's rev.
#[test]
fn a_cursor_written_since_the_read_asked_is_not_replaced() {
    let g1 = json!({ "incarnation": "g1", "n": 0 });
    assert_eq!(advance(Some(&at(5, "g2")), None, 7, 10, &g1), None);
    assert_eq!(
        advance(Some(&at(5, "g2")), Some(&at(3, "g0")), 7, 10, &g1),
        None
    );
    assert_eq!(
        advance(Some(&at(5, "g2")), Some(&at(4, "g2")), 7, 10, &g1),
        None
    );
}

#[test]
fn since_says_what_is_left() {
    let n = json!({ "rev": 6, "author": "agent:editor:s2", "txId": "01tx6",
        "ids": ["c1", "c2"], "idsTotal": 5 });
    let s = since(true, 4, 6, 9, std::slice::from_ref(&n), 3);
    assert_eq!(s["othersTotal"], 4);
    assert_eq!(
        s["lines"][0],
        "rev 6: agent:editor:s2 changed c1, c2 and 3 more (fin log 01tx6)"
    );
    assert!(
        s["lines"][1]
            .as_str()
            .unwrap()
            .starts_with("3 more records by others after rev 6")
    );
    // A person's `more` may count its own records too: the line does not call them others'.
    let person = since(false, 4, 6, 9, &[], 3);
    assert_eq!(
        person["lines"],
        json!(["3 more records after rev 6: read again or `fin log`"])
    );
    let cut = since(true, 4, 6, 9, &[], 0);
    assert_eq!(
        cut["lines"],
        json!(["revs 7..9 were not checked for other authors' records: read again"])
    );
    serde_json::from_value::<crate::registry_output::Since>(s).unwrap();
}

/// One ack of `(3, through]` at g1 by a read that found the cursor at 3.
fn ack(sd: &std::path::Path, through: u64) -> bool {
    let g1 = json!({ "incarnation": "g1", "n": 0 });
    config::update_seen(sd, "p", "main", |c| {
        advance(c.as_ref(), Some(&at(3, "g1")), 3, through, &g1)
    })
    .unwrap()
}

/// Review should-fix 2: acks of one cursor land in any order; the furthest delivered interval
/// wins and the cursor never goes back. In order (7 then 5), and from many threads at once.
#[test]
fn acks_in_any_order_leave_the_furthest_cursor() {
    let dir = tempfile::tempdir().unwrap();
    let sd = dir.path().to_path_buf();
    let reset = || config::update_seen(&sd, "p", "main", |_| Some(at(3, "g1"))).unwrap();
    reset();
    assert!(ack(&sd, 7));
    assert!(!ack(&sd, 5), "a shorter interval acked later moves nothing");
    assert_eq!(
        config::seen_cursor(&sd, "p", "main").unwrap(),
        Some(at(7, "g1"))
    );
    reset();
    let threads: Vec<_> = (0..16)
        .map(|i| {
            let sd = sd.clone();
            std::thread::spawn(move || ack(&sd, if i % 2 == 0 { 5 } else { 7 }))
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    assert_eq!(
        config::seen_cursor(&sd, "p", "main").unwrap(),
        Some(at(7, "g1"))
    );
}
