//! D2 (a): a write on a branch whose lease it just acquired (U2 stage 3 Task 7; spec 4 §4.9.3
//! "The ordering rule is per branch", plan D2):
//!
//! - with no directory-cache wait due it runs the ordinary import pass filtered to the branch
//!   and its ancestor chain itself, and commits (no `CATCHING_UP`); a tick pass that started
//!   after the acquisition, done or running, is used instead;
//! - the bound: a segment of the branch not imported yet refuses `CATCHING_UP`
//!   `{branch, retryAfterMs}` and the next poll finishes;
//! - the wait: refused with the remaining wait as `retryAfterMs`; a retry after it commits;
//! - the block is per branch: a branch whose chain waits for a segment keeps only itself from
//!   its idle release;
//! - several branches: one pass, `{branches, retryAfterMs}` with the largest wait, and the
//!   leases stay held;
//! - a brand-new branch needs no pass.

use crate::integration_support;
use crate::ordering_support;

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use fin_core::CoreError;
use fin_store::lease::MonoClock;
use fin_store::{MAIN, Store, StoreAccess, TickOptions, TickPoint};
use integration_support::*;
use ordering_support::*;

#[test]
fn a_write_that_just_acquired_its_branch_runs_a_filtered_pass_and_commits() {
    let e = env();
    let ids = released_branches(&e, &["side", "other"]);
    let (side, other) = (&ids[0], &ids[1]);
    let mut a = e.open("a");
    // Another server writes `other` after A's open: not imported by A yet.
    written_by(&e, "s", other, "o1");
    let rows = rows_of(&a, other);
    let passes = a.inline_passes_for_test();
    try_once(&mut a, "a1", side).unwrap();
    assert_eq!(a.inline_passes_for_test(), passes + 1);
    assert_eq!(
        rows_of(&a, other),
        rows,
        "another branch's segment was imported by the write"
    );
    e.poll(&mut a);
    assert_eq!(rows_of(&a, other), rows + 1);
}

#[test]
fn the_wait_is_retry_after_and_a_segment_not_imported_waits_for_the_poll() {
    let e = env();
    let ids = released_branches(&e, &["side"]);
    let side = &ids[0];
    let mut a = e.open("a");
    // S writes `side` after A's open.
    written_by(&e, "s", side, "s1");
    let err = try_once(&mut a, "a1", side).unwrap_err();
    assert_eq!(retry_ms(&err), 10_000, "{err:?}");
    e.advance(4);
    let err = try_once(&mut a, "a1", side).unwrap_err();
    assert_eq!(retry_ms(&err), 6_000, "{err:?}");
    // Past the wait, the inline pass finds S's segment of `side` not imported: the next poll.
    e.advance(7);
    let passes = a.inline_passes_for_test();
    let err = try_once(&mut a, "a1", side).unwrap_err();
    assert_eq!(a.inline_passes_for_test(), passes + 1);
    assert_eq!(retry_ms(&err), 2_000, "{err:?}");
    assert_eq!(err.details["branch"], side.as_str());
    e.poll(&mut a);
    try_once(&mut a, "a1", side).unwrap();
}

#[test]
fn a_retry_after_the_wait_commits_without_a_poll() {
    let e = env();
    let ids = released_branches(&e, &["side"]);
    let side = &ids[0];
    written_by(&e, "s", side, "s1");
    let mut a = e.open("a");
    let err = try_once(&mut a, "a1", side).unwrap_err();
    assert_eq!(retry_ms(&err), 10_000, "{err:?}");
    e.advance(11);
    try_once(&mut a, "a1", side).unwrap();
}

#[test]
fn a_poll_that_lifted_the_block_is_used_instead_of_a_second_pass() {
    let e = env();
    let ids = released_branches(&e, &["side"]);
    let side = &ids[0];
    written_by(&e, "s", side, "s1");
    let mut a = e.open("a");
    try_once(&mut a, "a1", side).unwrap_err();
    e.advance(11);
    e.poll(&mut a);
    let passes = a.inline_passes_for_test();
    try_once(&mut a, "a1", side).unwrap();
    assert_eq!(a.inline_passes_for_test(), passes);
}

/// A store behind a mutex, as fin-node keeps it.
#[derive(Clone)]
struct Shared(Arc<Mutex<Store>>);

impl StoreAccess for Shared {
    fn with<R>(&mut self, f: impl FnOnce(&mut Store) -> R) -> Option<R> {
        Some(f(&mut self.0.lock().unwrap()))
    }
}

#[test]
fn a_write_during_a_tick_read_runs_its_inline_pass_beside_it_on_the_cache() {
    let e = env();
    let ids = released_branches(&e, &["side"]);
    let side = ids[0].clone();
    written_by(&e, "s", &side, "s1");
    let mut a = e.open("a");
    try_once(&mut a, "a1", &side).unwrap_err();
    e.advance(11);
    let shared = Shared(Arc::new(Mutex::new(a)));
    let call = |f: &dyn Fn(&mut Store) -> Result<(), CoreError>| f(&mut shared.0.lock().unwrap());
    let hooks = shared.0.lock().unwrap().tick_hooks();
    hooks.hang(TickPoint::ImportRead);
    shared.0.lock().unwrap().poll_now_for_test();
    let (now, mut access) = (e.clock.now(), shared.clone());
    let tick = thread::spawn(move || Store::tick_phased(&mut access, now, TickOptions::default()));
    hooks.wait_hung();
    // The tick's pass holds its snapshot of the cache; the write's pass reads beside it,
    // decoding no file the cache has verified (every chain file was, at the open).
    let passes = shared.0.lock().unwrap().inline_passes_for_test();
    let reads = fin_store::scan::reads();
    call(&|s| try_once(s, "a1", &side).map(|_| ())).unwrap();
    assert_eq!(
        shared.0.lock().unwrap().inline_passes_for_test(),
        passes + 1
    );
    assert_eq!(
        fin_store::scan::reads(),
        reads,
        "a cached file was decoded again"
    );
    hooks.release();
    tick.join().unwrap().unwrap().expect("the tick ran");
}

#[test]
fn an_unimported_branch_of_another_device_is_not_lifted_before_its_pass() {
    let e = env();
    released_branches(&e, &[]);
    // S appends to `main`, forks `phone` past it and writes it in three segments.
    let mut s = e.open("s");
    let main_before = sorted_files(&e, MAIN);
    on(&e, &mut s, "m1", MAIN);
    e.flush(&mut s);
    let m1: Vec<_> = sorted_files(&e, MAIN)
        .into_iter()
        .filter(|f| !main_before.contains(f))
        .collect();
    let phone = branch_from(&mut s, "mk", "phone", MAIN);
    let mut segs = Vec::new();
    for id in ["p1", "p2", "p3"] {
        let before = sorted_files(&e, &phone);
        on(&e, &mut s, id, &phone);
        e.flush(&mut s);
        segs.push(
            sorted_files(&e, &phone)
                .into_iter()
                .filter(|f| !before.contains(f))
                .collect::<Vec<_>>(),
        );
    }
    s.close().unwrap();
    // A sees neither S's `main` segment (so `phone` waits for its parent) nor `phone`'s second.
    for f in m1.iter().chain(&segs[1]) {
        fin_store::scan::hide_for_test(f);
    }
    let mut a = e.open("a");
    assert_eq!(rows_of(&a, &phone), 0, "phone is not imported");
    assert!(a.acquire_for_test(&phone));
    e.advance(11);
    a.acquire_for_test(&phone);
    assert_eq!(
        a.read_only_for(&phone),
        Some(fin_store::ReadOnlyReason::CatchingUp),
        "lifted before any pass resolved it"
    );
    // `main`'s segment arrives: the poll learns `phone`, its third segment waiting.
    for f in &m1 {
        fin_store::scan::unhide_for_test(f);
    }
    e.poll(&mut a);
    assert!(rows_of(&a, &phone) > 0, "phone is learnt");
    let err = try_once(&mut a, "a1", &phone).unwrap_err();
    retry_ms(&err);
    for f in &segs[1] {
        fin_store::scan::unhide_for_test(f);
    }
}

#[test]
fn a_child_commits_while_its_parent_waits_for_a_segment_above_the_fork() {
    let e = env();
    let ids = released_branches(&e, &["side"]);
    let side = &ids[0];
    // S appends twice to `main` past `side`'s fork; A never sees the first segment.
    let mut s = e.open("s");
    let before = sorted_files(&e, MAIN);
    on(&e, &mut s, "m1", MAIN);
    e.flush(&mut s);
    let first: Vec<_> = sorted_files(&e, MAIN)
        .into_iter()
        .filter(|f| !before.contains(f))
        .collect();
    on(&e, &mut s, "m2", MAIN);
    e.flush(&mut s);
    s.close().unwrap();
    for f in &first {
        fin_store::scan::hide_for_test(f);
    }
    let mut a = e.open("a");
    assert!(
        !a.status().waiting.is_empty(),
        "main has no waiting segment"
    );
    try_once(&mut a, "a1", side).unwrap();
    for f in &first {
        fin_store::scan::unhide_for_test(f);
    }
}

#[test]
fn a_block_waiting_for_a_segment_keeps_only_its_own_branch_from_idle_release() {
    let e = env();
    let ids = released_branches(&e, &["side", "other"]);
    let (side, other) = (&ids[0], &ids[1]);
    // S writes `side` twice; the first segment is not visible to A (never arrives).
    let before = sorted_files(&e, side);
    let mut s = e.open("s");
    on(&e, &mut s, "s1", side);
    e.flush(&mut s);
    let first = sorted_files(&e, side);
    on(&e, &mut s, "s2", side);
    e.flush(&mut s);
    s.close().unwrap();
    let away = e.root.join("never-arrives");
    let moved = hide_new(&e, side, &before, &away);
    let second: Vec<_> = moved
        .iter()
        .filter(|f| !first.contains(f))
        .cloned()
        .collect();
    arrive(&second, &away);
    let mut a = e.open("a");
    assert!(a.acquire_for_test(side));
    assert!(a.acquire_for_test(other));
    assert_eq!(a.read_only_for(other), None, "other's block lifted");
    // Stepped: a heartbeat thread starved on a loaded host would self-fence `side` over these
    // 50 s, and the assertion below would read that as an idle release (#228).
    let leases = tables(&[&a]);
    for _ in 0..25 {
        e.advance_stepped(&leases, 2);
        e.poll(&mut a);
    }
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while held(&a, other).is_some() && std::time::Instant::now() < until {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(held(&a, other).is_none(), "other was kept for side's block");
    assert!(
        held(&a, side).is_some(),
        "a pending block was idle-released"
    );
    assert_eq!(
        a.read_only_for(side),
        Some(fin_store::ReadOnlyReason::CatchingUp)
    );
}

#[test]
fn a_set_runs_one_pass_and_waits_for_its_longest_wait_keeping_its_leases() {
    let e = env();
    let ids = released_branches(&e, &["x", "y", "p", "q"]);
    let (x, y, p, q) = (&ids[0], &ids[1], &ids[2], &ids[3]);
    let mut s = e.open("s");
    assert!(s.acquire_for_test(x));
    assert!(s.acquire_for_test(y));
    s.close().unwrap();
    let mut a = e.open("a");
    // Our own records: one pass for both, and the write commits.
    let passes = a.inline_passes_for_test();
    let set = [vec![p.clone(), q.clone()]];
    a.write_set_for_test("pq", &[p, q], &set).unwrap();
    assert_eq!(a.inline_passes_for_test(), passes + 1);
    // `x` waits from now, `y` from 3 s later.
    assert!(a.acquire_for_test(x));
    e.advance(3);
    let set = [vec![x.clone(), y.clone()]];
    let err = a
        .write_set_for_test("xy", &[x, y], &set)
        .map_err(CoreError::from)
        .unwrap_err();
    assert_eq!(retry_ms(&err), 10_000, "{err:?}");
    assert_eq!(
        err.details["branches"],
        serde_json::json!([x, y]),
        "{err:?}"
    );
    assert!(held(&a, x).is_some() && held(&a, y).is_some());
    e.advance(11);
    a.write_set_for_test("xy", &[x, y], &set).unwrap();
}

#[test]
fn a_brand_new_branch_needs_no_pass() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let passes = a.inline_passes_for_test();
    let fresh = branch_from(&mut a, "mk", "fresh", MAIN);
    try_once(&mut a, "f1", &fresh).unwrap();
    assert_eq!(a.inline_passes_for_test(), passes);
    assert_eq!(a.read_only_for(&fresh), None);
}

#[test]
fn the_inline_pass_lists_only_the_chains_directories() {
    let e = env();
    let ids = released_branches(&e, &["side", "other"]);
    let side = &ids[0];
    let mut a = e.open("a");
    fin_store::scan::branch_dirs_listed_for_test();
    try_once(&mut a, "a1", side).unwrap();
    assert_eq!(
        fin_store::scan::branch_dirs_listed_for_test(),
        [MAIN.to_string(), side.clone()]
    );
}

#[test]
fn a_child_commits_while_its_parent_has_a_segment_not_imported() {
    let e = env();
    let ids = released_branches(&e, &["side"]);
    let side = &ids[0];
    let mut a = e.open("a");
    // Another server appends to `main` (past `side`'s fork) after A's open.
    written_by(&e, "s", MAIN, "m1");
    let rows = rows_of(&a, MAIN);
    let passes = a.inline_passes_for_test();
    try_once(&mut a, "a1", side).unwrap();
    assert_eq!(a.inline_passes_for_test(), passes + 1);
    assert_eq!(
        rows_of(&a, MAIN),
        rows,
        "the inline pass applied the parent's segment"
    );
    e.poll(&mut a);
    assert_eq!(rows_of(&a, MAIN), rows + 1);
}

#[test]
fn a_fork_in_the_parent_still_refuses_the_child() {
    let e = env();
    let ids = released_branches(&e, &["side"]);
    let side = &ids[0];
    let mut a = e.open("a");
    // Two servers append to `main` at the same seq and epoch (test leases), T in a copy of the
    // folder it never saw S's append in: a fork once T's segment lands beside S's.
    let copy = e.root.join("copy");
    copy_dir(&e.dir, &copy);
    let mut s = e.open("s");
    s.set_test_lease(9, true);
    try_once(&mut s, "x1", MAIN).unwrap();
    e.flush(&mut s);
    let mut t = e.try_open_at("t", &copy).unwrap();
    t.set_test_lease(9, true);
    try_once(&mut t, "y1", MAIN).unwrap();
    e.flush(&mut t);
    let theirs = copy.join(".finisher").join("segments").join(MAIN);
    let ours = sorted_files(&e, MAIN);
    for f in std::fs::read_dir(theirs).unwrap() {
        let f = f.unwrap().path();
        let to = branch_dir(&e, MAIN).join(f.file_name().unwrap());
        if !ours.contains(&to) {
            std::fs::copy(&f, to).unwrap();
        }
    }
    let err = try_once(&mut a, "a1", side).unwrap_err();
    assert_eq!(err.details["branch"], side.as_str(), "{err:?}");
    retry_ms(&err);
    e.poll(&mut a);
    assert_eq!(
        a.read_only_for(MAIN),
        Some(fin_store::ReadOnlyReason::ChainFork)
    );
}

/// F holds `side`, forked inside a line of `main` that loses (A's late write after B's
/// takeover), blocked: its write after the lost line and B's winner arrived was refused.
struct Rewound {
    e: Env,
    b: Store,
    f: Store,
    side: String,
}

fn rewound_below_the_fork() -> Rewound {
    use integration_support::diverge::{freeze, poll_until_held};
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    e.flush(&mut a);
    let mut f = e.open("f");
    let mut b = e.open("b");
    // A pauses; B takes `main` over (epoch 2).
    freeze(&a);
    poll_until_held(&e, &mut b, 80);
    e.advance(10);
    e.poll(&mut b);
    // A's late write (still epoch 1) reaches F, not B.
    a.set_test_lease(1, true);
    let before = segments(&e.dir).len();
    commit(&mut a, "t1", vec![asset("/m/1.mov")]);
    e.flush(&mut a);
    let late: Vec<_> = segments(&e.dir)[before..]
        .iter()
        .map(|s| s.0.clone())
        .collect();
    e.poll(&mut f);
    assert_eq!(f.head(MAIN), 2, "F applied the late line");
    // F forks `side` inside the line that loses, and lets its lease go.
    let side = branch_from(&mut f, "mk", "side", MAIN);
    f.release_for_test(&side);
    for p in &late {
        fin_store::scan::hide_for_test(p);
    }
    on(&e, &mut b, "u1", MAIN);
    e.flush(&mut b);
    for p in &late {
        fin_store::scan::unhide_for_test(p);
    }
    // `main` rewinds below `side`'s fork: the inline pass refuses `side`.
    let err = try_once(&mut f, "s1", &side).unwrap_err();
    retry_ms(&err);
    Rewound { e, b, f, side }
}

#[test]
fn a_parent_rewound_below_the_fork_refuses_the_child_until_the_poll_settles_it() {
    let Rewound { e, b, mut f, side } = rewound_below_the_fork();
    // The poll rewinds `main` and orphans `side`: what the full pass leaves.
    e.poll(&mut f);
    assert_eq!(f.snapshot(MAIN).unwrap(), b.snapshot(MAIN).unwrap());
    let err = try_once(&mut f, "s1", &side).unwrap_err();
    assert_eq!(err.code, "BRANCH_NOT_FOUND", "{err:?}");
}

#[test]
fn a_blocked_branch_the_poll_orphans_is_lifted_and_idle_released() {
    let Rewound {
        e,
        b: _b,
        mut f,
        side,
    } = rewound_below_the_fork();
    e.poll(&mut f);
    assert!(held(&f, &side).is_some());
    // Its block guards nothing now: the lease goes idle like any.
    for _ in 0..20 {
        e.advance(2);
        e.poll(&mut f);
    }
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while held(&f, &side).is_some() && std::time::Instant::now() < until {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(
        held(&f, &side).is_none(),
        "kept by a block that guards nothing"
    );
}
