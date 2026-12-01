//! The seen-rev judgment of `track.closeRange` (#724, lane C §6): it reads the items it removes
//! or trims (its footprint), `from` with the range's span (every item in the range) and `to`
//! with none, so an edit after the range is not read.

use crate::common;
use crate::seen_support;

use common::*;
use fin_core::rebase::reasons;
use fin_core::{Edge, ItemTrim, Op, TrackCloseRange, TrimMode};
use seen_support::*;

fn close(from: i64, to: i64) -> Op {
    TrackCloseRange {
        track: "t1".into(),
        from: secs(from),
        to: secs(to),
    }
    .into()
}

fn overwrite_trim(item: &str, delta: i64) -> Op {
    ItemTrim {
        item: item.into(),
        edge: Edge::End,
        delta: secs(delta),
        mode: TrimMode::Overwrite,
        alone: false,
    }
    .into()
}

/// c1 [0,4) c2 [4,8) c3 [8,12) c4 [12,16) on t1.
fn four() -> fin_core::Project {
    with_clips(&[4, 4, 4, 4])
}

/// Bob, unseen, shortened c3, which starts at alice's `to`: its end lies in `[to, to + len)`,
/// which `to` does not read (a span applies to `from` alone).
#[test]
fn an_edit_after_the_range_is_not_read() {
    let mut log = Log::new(four());
    log.commit("bob", "b1", vec![overwrite_trim("c3", -1)]);
    assert_eq!(log.judge(0, 1, vec![close(4, 8)]), None);
}

/// Bob, unseen, lifted c2 out of the range alice closes: what she saw there is gone, read
/// through `from`'s span (her footprint, at the base, names nothing there).
#[test]
fn a_lift_inside_the_range_is_read_through_from() {
    let mut log = Log::new(four());
    log.commit("bob", "b1", vec![lift("c2")]);
    let (op, reason, rec) = one(log.judge(0, 1, vec![close(4, 8)]));
    assert_eq!(
        (op, reason.as_str(), rec.as_deref()),
        (0, reasons::MOVED_SINCE_SEEN, Some("b1"))
    );
}

/// Bob, unseen, lifted c3, wholly inside alice's range and at neither of its ends: only the
/// span `from` reads covers it.
#[test]
fn a_lift_away_from_both_ends_is_read_through_the_span() {
    let mut log = Log::new(four());
    log.commit("bob", "b1", vec![lift("c3")]);
    let (op, reason, rec) = one(log.judge(0, 1, vec![close(4, 16)]));
    assert_eq!(
        (op, reason.as_str(), rec.as_deref()),
        (0, reasons::MOVED_SINCE_SEEN, Some("b1"))
    );
}

/// Bob, unseen, trimmed c2's end inside the range: c2 is an item alice removes (her footprint).
#[test]
fn an_edit_of_an_item_it_removes_is_read() {
    let mut log = Log::new(four());
    log.commit("bob", "b1", vec![overwrite_trim("c2", -1)]);
    let (op, _, rec) = one(log.judge(0, 1, vec![close(4, 8)]));
    assert_eq!((op, rec.as_deref()), (0, Some("b1")));
}

/// A close and an open of the same range in one record pair as a put-back: a position after
/// the range reads back to where it was (#723 B). Over two records (a close and its undo) the
/// shifts are read one by one, as a ripple delete's and its undo's are.
#[test]
fn a_close_and_its_open_put_back_the_range_as_a_ripple_delete_does() {
    let open: Op = fin_core::TrackOpenRange {
        track: "t1".into(),
        at: secs(4),
        duration: secs(4),
    }
    .into();
    let mut log = Log::new(four());
    log.commit_in(
        "bob",
        "b1",
        vec![close(4, 8), open],
        fin_core::ApplyMode::Internal,
    );
    assert_eq!(log.judge(0, 1, vec![ins("$x", 12, 1)]), None);
    let judged = |first: Op| {
        let mut log = Log::new(four());
        log.commit("bob", "b1", vec![first]);
        let inverse = log.inverses[0].clone();
        log.commit_in("bob", "b2", inverse, fin_core::ApplyMode::Internal);
        one(log.judge(0, 2, vec![ins("$x", 12, 1)]))
    };
    assert_eq!(judged(close(4, 8)), judged(delete("c2")));
}
