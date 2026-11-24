//! `seen`'s unit tests: the list against the registry, the ack rule, the `since` document.

use serde_json::json;

use super::*;
use crate::registry::{self, Command};
use crate::registry_output::{Output, schema_of_output};

/// The reads of part 7b (plan Task 7, after #571's output pass): not in [`SEES`] yet. The list
/// is partial until then; 7b moves these into it and drops this one.
const LATER: &[&str] = &["fonts.ls", "listen", "log", "look"];

fn row(name: &str) -> &'static Command {
    registry::find(name).unwrap_or_else(|| panic!("{name} is not a registry command"))
}

#[test]
fn sees_matches_the_registry() {
    let mut sorted = SEES.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted, SEES, "SEES is sorted, without duplicates");
    for name in SEES.iter().chain(LATER) {
        let c = row(name);
        assert!(!c.write, "{name} is a write, not a read");
        assert_eq!(c.id(), *name, "{name}: listed by its registry name");
    }
    for name in LATER {
        assert!(!SEES.contains(name), "{name} is 7b's (drop it from LATER)");
    }
}

/// Every object branch of a read's declared output takes `since`.
#[test]
fn every_read_declares_since() {
    for name in SEES {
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
    // No cursor yet, or one of another generation (a rewind): replaced.
    assert_eq!(advance(None, 7, 7, &g1), Some(at(7, "g1")));
    assert_eq!(advance(Some(&at(9, "g0")), 7, 7, &g1), Some(at(7, "g1")));
    // Inside `[from, through)`: moved to `through`.
    assert_eq!(advance(Some(&at(3, "g1")), 3, 5, &g1), Some(at(5, "g1")));
    assert_eq!(advance(Some(&at(4, "g1")), 3, 5, &g1), Some(at(5, "g1")));
    // Already there or past it (another read acked first): kept.
    assert_eq!(advance(Some(&at(5, "g1")), 3, 5, &g1), None);
    assert_eq!(advance(Some(&at(7, "g1")), 3, 5, &g1), None);
    // Below `from`: records in between were never told.
    assert_eq!(advance(Some(&at(2, "g1")), 3, 5, &g1), None);
}

#[test]
fn since_says_what_is_left() {
    let n = json!({ "rev": 6, "author": "agent:editor:s2", "txId": "01tx6",
        "ids": ["c1", "c2"], "idsTotal": 5 });
    let s = since(4, 6, 9, std::slice::from_ref(&n), 3);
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
    let cut = since(4, 6, 9, &[], 0);
    assert_eq!(
        cut["lines"],
        json!(["revs 7..9 were not checked for other authors' records: read again"])
    );
    serde_json::from_value::<crate::registry_output::Since>(s).unwrap();
}
