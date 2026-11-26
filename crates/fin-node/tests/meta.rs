//! A call's `metaJson` (`{actor?, guard?}`): the write guard is read strictly, the actor as
//! before. The crate is a napi `cdylib` with nothing to link natively, so this includes the
//! napi-free `src/journal/ctx.rs`, as the `commit_overhead` example does.

#![allow(dead_code)]

#[path = "../src/journal/ctx.rs"]
mod ctx;

use ctx::{actor_of_meta, commit_opts_of_meta, guard_of_meta};
use fin_store::{CommitOpts, WriteGuard};

#[test]
fn no_meta_or_no_guard_is_the_default_guard() {
    assert_eq!(guard_of_meta(None).unwrap(), WriteGuard::default());
    let meta = r#"{"actor":{"kind":"agent"}}"#;
    assert_eq!(guard_of_meta(Some(meta)).unwrap(), WriteGuard::default());
}

#[test]
fn guard_decodes_beside_the_actor() {
    let meta = r#"{"actor":{"kind":"agent","session":"s1"},"guard":{"denyBranches":["main"],"allowBranches":["br2"]}}"#;
    assert_eq!(
        guard_of_meta(Some(meta)).unwrap(),
        WriteGuard {
            deny_branches: vec!["main".into()],
            allow_branches: Some(vec!["br2".into()]),
            credential: None,
        }
    );
    // The actor is read as before.
    let with = format!("{:?}", actor_of_meta(Some(meta)));
    let without = format!(
        "{:?}",
        actor_of_meta(Some(r#"{"actor":{"kind":"agent","session":"s1"}}"#))
    );
    assert_eq!(with, without);
    assert!(with.contains("agent"), "{with}");
}

#[test]
fn malformed_guard_is_refused() {
    for meta in [
        r#"{"guard":{"allowBranches":"br2"}}"#,
        r#"{"guard":{"deny":["main"]}}"#,
        r#"{"guard":null}"#,
        r#"{"guard":["main"]}"#,
        r#"["guard"]"#,
        "not json",
    ] {
        let e = guard_of_meta(Some(meta)).expect_err(meta);
        assert_eq!(e.code, "INVALID_OP", "{meta}");
        assert_eq!(e.details["field"], "metaJson.guard", "{meta}");
        assert!(e.fix.is_some(), "{meta}");
    }
}

/// 7G Decision 6: `tx.commit`'s `expectRev`, copied into the call's meta by `finisherd`, is the
/// commit's `expect_rev`; absent is none, anything but a revision number `INVALID_OP`.
#[test]
fn expect_rev_of_meta() {
    let opts = |m: Option<&str>| commit_opts_of_meta(m).unwrap();
    assert_eq!(opts(None), CommitOpts::default());
    assert_eq!(
        opts(Some(r#"{"actor":{"kind":"user"}}"#)),
        CommitOpts::default()
    );
    let want = CommitOpts {
        expect_rev: Some(12),
        ..CommitOpts::default()
    };
    assert_eq!(opts(Some(r#"{"expectRev":12,"generations":true}"#)), want);
    for meta in [
        r#"{"expectRev":-1}"#,
        r#"{"expectRev":"12"}"#,
        r#"{"expectRev":1.5}"#,
    ] {
        let e = commit_opts_of_meta(Some(meta)).expect_err(meta);
        assert_eq!(e.code, "INVALID_OP", "{meta}");
        assert_eq!(e.details["field"], "expectRev", "{meta}");
    }
}

/// Arch D41 (#303): the generation a write's `seenRev` was read at rides the meta beside
/// `expectRev` as `seenGeneration {incarnation, n}`; anything else is `INVALID_OP`.
#[test]
fn seen_generation_of_meta() {
    let opts = commit_opts_of_meta(Some(
        r#"{"expectRev":3,"seenGeneration":{"incarnation":"inc1","n":2}}"#,
    ))
    .unwrap();
    assert_eq!(
        opts,
        CommitOpts {
            expect_rev: Some(3),
            active_only: false,
            seen_generation: Some(fin_store::Generation {
                incarnation: "inc1".into(),
                n: 2,
            }),
        }
    );
    for meta in [
        r#"{"seenGeneration":2}"#,
        r#"{"seenGeneration":{"incarnation":"inc1"}}"#,
        r#"{"seenGeneration":{"incarnation":"inc1","n":-1}}"#,
        r#"{"seenGeneration":null}"#,
    ] {
        let e = commit_opts_of_meta(Some(meta)).expect_err(meta);
        assert_eq!(e.code, "INVALID_OP", "{meta}");
        assert_eq!(e.details["field"], "seenGeneration", "{meta}");
    }
}

/// #639: the server's own file facts ask for an active branch with `activeOnly` (a boolean,
/// refused on a merged branch inside the write); anything else is `INVALID_OP`.
#[test]
fn active_only_of_meta() {
    let opts = commit_opts_of_meta(Some(r#"{"expectRev":3,"activeOnly":true}"#)).unwrap();
    assert_eq!(
        opts,
        CommitOpts {
            expect_rev: Some(3),
            active_only: true,
            ..CommitOpts::default()
        }
    );
    let off = commit_opts_of_meta(Some(r#"{"activeOnly":false}"#)).unwrap();
    assert!(!off.active_only);
    for meta in [
        r#"{"activeOnly":"yes"}"#,
        r#"{"activeOnly":null}"#,
        r#"{"activeOnly":1}"#,
    ] {
        let e = commit_opts_of_meta(Some(meta)).expect_err(meta);
        assert_eq!(e.code, "INVALID_OP", "{meta}");
        assert_eq!(e.details["field"], "activeOnly", "{meta}");
    }
}
