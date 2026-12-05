//! The content language against another author's edit of it (arch D41, `rebase::seen`;
//! sub-project 9 O19): `project.setContentLanguage` is judged like any other setter. A set or
//! unset raced by another author's inside the seen window or after the base is refused, and
//! the conflict names that author's change.

use crate::common;
use crate::seen_support;

use common::*;
use fin_core::rebase::reasons;
use fin_core::{ChangeKind, Op};
use seen_support::*;
use serde_json::json;

fn set(language: Option<&str>) -> Op {
    let mut v = json!({ "op": "project.setContentLanguage" });
    if let Some(l) = language {
        v["language"] = json!(l);
    }
    serde_json::from_value(v).unwrap()
}

/// A branch at rev 5 whose project says `en` (records of an author who is neither of the two
/// that race).
fn at_rev_5() -> Log {
    let mut log = Log::new(with_clips(&[10, 10]));
    log.commit("carol", "c1", vec![set(Some("en"))]);
    for (n, v) in [0.9, 0.8, 0.7, 0.6].into_iter().enumerate() {
        log.commit("carol", &format!("c{}", n + 2), vec![opacity("c1", v)]);
    }
    log
}

/// The one conflict of `all` names record `b1` as a change of the same parameter, and its
/// `since.changes` is that record's change of the project's language.
#[track_caller]
fn same_param_naming_the_language(all: Option<Vec<fin_core::rebase::Conflict>>) {
    let c = all.clone().expect("a conflict")[0].clone();
    assert_eq!(one(all), (0, reasons::SAME_PARAM.into(), Some("b1".into())));
    let changes: Vec<_> = since(&c)
        .changes
        .into_iter()
        .map(|ch| (json!(ch.kind), ch.id, ch.change, ch.path))
        .collect();
    assert_eq!(
        changes,
        [(
            json!("project"),
            "contentLanguage".to_string(),
            ChangeKind::Updated,
            Some("contentLanguage".to_string())
        )]
    );
}

/// Ann read the project at rev 5 (`en`); Bob set `de` at rev 6; Ann sends `fr` with
/// `seenRev: 5` at `baseRev: 6`. Her set would overwrite a value she never saw.
#[test]
fn a_set_raced_by_another_authors_set_since_seen_is_refused() {
    let mut log = at_rev_5();
    log.commit("bob", "b1", vec![set(Some("de"))]);
    same_param_naming_the_language(log.judge(5, 6, vec![set(Some("fr"))]));
    // Seen after it: nothing to judge.
    assert_eq!(log.judge(6, 6, vec![set(Some("fr"))]), None);
}

#[test]
fn a_set_raced_by_another_authors_unset_since_seen_is_refused() {
    let mut log = at_rev_5();
    log.commit("bob", "b1", vec![set(None)]);
    same_param_naming_the_language(log.judge(5, 6, vec![set(Some("fr"))]));
}

#[test]
fn an_unset_raced_by_another_authors_set_since_seen_is_refused() {
    let mut log = at_rev_5();
    log.commit("bob", "b1", vec![set(Some("de"))]);
    same_param_naming_the_language(log.judge(5, 6, vec![set(None)]));
}

/// After the base (Ann planned at rev 5, Bob's set is above it) the conflict names the change
/// too.
#[test]
fn a_set_raced_after_the_base_names_the_change() {
    let mut log = at_rev_5();
    log.commit("bob", "b1", vec![set(Some("de"))]);
    same_param_naming_the_language(log.judge(5, 5, vec![set(Some("fr"))]));
}

/// Her own records are never judged: two sets of one value by one author pass, inside the
/// seen window and after the base.
#[test]
fn two_sets_of_one_value_by_one_author_pass() {
    let mut log = at_rev_5();
    log.commit("alice", "a1", vec![set(Some("fr"))]);
    assert_eq!(log.judge(5, 6, vec![set(Some("fr"))]), None);
    assert_eq!(log.judge(5, 5, vec![set(Some("fr"))]), None);
}

/// An edit of anything else by another author is no conflict with a set of the language.
#[test]
fn another_authors_edit_of_something_else_passes() {
    let mut log = at_rev_5();
    log.commit("bob", "b1", vec![opacity("c1", 0.5)]);
    assert_eq!(log.judge(5, 6, vec![set(Some("fr"))]), None);
    assert_eq!(log.judge(5, 5, vec![set(Some("fr"))]), None);
}
