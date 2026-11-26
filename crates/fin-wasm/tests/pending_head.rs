//! The sent tx's own record when the queue was not drawn from it (#599 item 1): the head was
//! held (its prediction failed under the client's measurer, the server measuring nothing), or
//! drawn from its exact prediction over a moved frame. The rest are rebased past the head's
//! inverse in the frame, the records since, and its record (or prediction); the inverse is
//! mirrored by that own step whenever the head applied under its ids, so a later edit inside
//! the head's range, or of an edge the head moved, survives as the server's serial commit
//! keeps it.
#![cfg(not(target_arch = "wasm32"))]

mod pending_support;

use fin_core::{InsertMode, Op};
use fin_wasm::core::session::Session;
use pending_support::*;
use serde_json::{Value, json};

/// A session over `s` (captions added) measuring with the fake measurer, which the server lacks:
/// a caption that overflows only under it holds the sent tx.
fn measuring(s: &mut Server) -> Session {
    with_captions(s);
    let mut sess = session(s);
    sess.set_measurer(Some(Box::new(measurer())));
    sess
}

/// A caption that fits until [`TOO_BIG`] text: it makes the tx carrying it held after another
/// author's size change.
fn bait(s: &Server) -> Value {
    op(caption(s, "$k", 0, "abcdefghijkl"))
}

/// Another author's size change (the bait overflows for the client) and `then`, in one record.
fn overflow_and(s: &mut Server, then: Op) {
    let size = text_size(s, TOO_BIG);
    s.foreign("f1", vec![size, then]);
}

/// The dropped events as `(txId, because, againstTx)`.
fn dropped(ev: &Value) -> Vec<(Value, Value, Value)> {
    ev.as_array()
        .unwrap()
        .iter()
        .filter(|e| e["type"] == "dropped")
        .map(|e| {
            let d = &e["error"]["details"];
            (
                e["txId"].clone(),
                e["because"].clone(),
                d["againstTx"].clone(),
            )
        })
        .collect()
}

/// p1 ripple-inserts `$c` [4, 7) and is held; another author's ripple insert at 0 lands first,
/// so p1's record puts `$c` at [6, 9). p2 overwrite-inserts a 2 s clip 1 s into `$c`, cutting it
/// there: a position inside the range p1's inverse removes in the frame, which only p1's own record
/// (mirrored) gives back.
#[test]
fn held_head_record_keeps_a_split_inside_its_clip() {
    let mut s = server();
    let mut sess = measuring(&mut s);
    let a1 = s.id("a1");
    let p1 = [bait(&s), op(clip(&a1, "$c", 4, 3))];
    sess.propose(&proposal("p1", &p1)).unwrap();
    let form = sess.mark_sent("p1").unwrap();
    let cut = clip_on(&a1, "$o", "t1", 5, 2, InsertMode::Overwrite);
    sess.propose(&proposal("p2", &[op(cut)])).unwrap();
    overflow_and(&mut s, clip(&a1, "$f", 0, 2));
    catch_up(&mut sess, &s);
    assert_eq!(
        states(&sess),
        json!([["p1", "sentUnpredicted"], ["p2", "queued"]])
    );
    let c = s.store.commit(form.tx).unwrap();
    sess.take_events();
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    assert_eq!(dropped(&ev), Vec::new(), "{ev}");
    assert_eq!(of_type(&ev, "resolved"), ["p1"], "{ev}");
    assert_eq!(states(&sess), json!([["p2", "queued"]]));
    // Drawn as the server will commit it: `$c` cut at 7 by p2's clip [7, 9).
    let (cid, oid) = (
        &c.bindings["$c"],
        &sess.pending_bindings("p2").unwrap()["$o"],
    );
    let t1 = spans(sess.speculative(), "t1");
    let at = |id: &str| -> Vec<(String, String)> {
        t1.iter()
            .filter(|(i, ..)| i == id)
            .map(|(_, a, d)| (a.clone(), d.clone()))
            .collect()
    };
    assert_eq!(at(cid), [("6".into(), "1".into())], "{t1:?}");
    assert_eq!(at(oid), [("7".into(), "2".into())], "{t1:?}");
    drain(&mut sess, &mut s);
}

/// p1 (held) inserts a clip at the end and trims `c2`'s out edge; p2 trims it again. Its own
/// p1 moved that edge: p2 is no `SAME_EDGE` conflict against it.
#[test]
fn own_record_is_not_judged_against_a_second_trim() {
    let mut s = server();
    let mut sess = measuring(&mut s);
    let (a1, c2) = (s.id("a1"), s.id("c2"));
    let p1 = [bait(&s), op(clip(&a1, "$c", 12, 1)), op(trim(&c2, 1))];
    sess.propose(&proposal("p1", &p1)).unwrap();
    let form = sess.mark_sent("p1").unwrap();
    sess.propose(&proposal("p2", &[op(trim(&c2, 1))])).unwrap();
    overflow_and(&mut s, clip(&a1, "$f", 0, 2));
    catch_up(&mut sess, &s);
    assert_eq!(
        states(&sess),
        json!([["p1", "sentUnpredicted"], ["p2", "queued"]])
    );
    s.store.commit(form.tx).unwrap();
    sess.take_events();
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    assert_eq!(dropped(&ev), Vec::new(), "{ev}");
    assert_eq!(states(&sess), json!([["p2", "queued"]]));
    drain(&mut sess, &mut s);
    let c2_span = spans(&s.head(), "t1").into_iter().find(|(i, ..)| *i == c2);
    assert_eq!(c2_span.unwrap().2, "6", "both trims committed");
}

/// #585's moved frame: p1 (an overwrite move of `c2` to 7, and a ripple insert of `$c` at 20) is
/// drawn from its exact prediction, the rest rebased past it (`draw_over_exact`), over a record
/// that also ripples p1's positions on by 1 s. p2 overwrite-inserts a clip from inside `$c` to
/// its end: a position p1's inverse removes in the frame, which only p1's own prediction
/// (mirrored) gives back.
#[test]
fn exact_drawn_head_keeps_its_dependants() {
    let mut s = server();
    let (a1, c2, c3) = (s.id("a1"), s.id("c2"), s.id("c3"));
    s.foreign("x03", vec![mode(trim(&c2, 1), "overwrite")]);
    let mut sess = session(&s);
    let moved = move_to(&c2, "t1", 7, InsertMode::Overwrite);
    let p1 = [op(moved), op(clip(&a1, "$c", 20, 3))];
    sess.propose(&proposal("p1", &p1)).unwrap();
    let form = sess.mark_sent("p1").unwrap();
    s.foreign("f1", vec![mode(trim(&c2, -1), "overwrite")]);
    catch_up(&mut sess, &s);
    let inside = clip_on(&a1, "$o", "t1", 21, 2, InsertMode::Overwrite);
    sess.propose(&proposal("p2", &[op(inside)])).unwrap();
    s.foreign("f2", vec![delete(&c3), clip(&a1, "$g", 0, 1)]);
    sess.take_events();
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    assert_eq!(dropped(&ev), Vec::new(), "{ev}");
    assert_eq!(states(&sess), json!([["p1", "sent"], ["p2", "queued"]]));
    let expect = drawn(&sess);
    s.store.commit(form.tx).unwrap();
    catch_up(&mut sess, &s);
    send(&mut sess, &mut s, "p2");
    catch_up(&mut sess, &s);
    assert_converged(&sess, &s);
    assert_drawn_committed(expect, &mut sess, &s);
}

/// `op` with its `mode` set to `mode`.
fn mode(o: Op, mode: &str) -> Op {
    let mut v = op(o);
    v["mode"] = mode.into();
    serde_json::from_value(v).unwrap()
}

/// p1 (held) inserts a clip at the end; p2 trims `c2`'s end, which the record that holds p1
/// trims too. At p1's record p2 is dropped `SAME_EDGE` against that record, as the server's
/// serial commit refuses it; p1 committed and is not its `because` (#599).
#[test]
fn a_conflict_with_another_record_is_not_because_of_the_head() {
    let mut s = server();
    let mut sess = measuring(&mut s);
    let (a1, c2) = (s.id("a1"), s.id("c2"));
    let p1 = [bait(&s), op(clip(&a1, "$c", 12, 1))];
    sess.propose(&proposal("p1", &p1)).unwrap();
    let form = sess.mark_sent("p1").unwrap();
    sess.propose(&proposal("p2", &[op(trim(&c2, 1))])).unwrap();
    overflow_and(&mut s, trim(&c2, 1));
    catch_up(&mut sess, &s);
    assert_eq!(
        states(&sess),
        json!([["p1", "sentUnpredicted"], ["p2", "queued"]])
    );
    s.store.commit(form.tx).unwrap();
    sess.take_events();
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    let expect = vec![(json!("p2"), Value::Null, json!("f1"))];
    assert_eq!(dropped(&ev), expect, "{ev}");
    assert_eq!(states(&sess), json!([]));
    assert_converged(&sess, &s);
}

/// [`a_conflict_with_another_record_is_not_because_of_the_head`] with p1 refused: p2, rebased
/// as if p1 had never been, is still dropped `SAME_EDGE` against the other author's record, and
/// p1 is not its `because` (#599). (A head the seen-rev judgment drops is rebased past from the
/// head, with no record after it to conflict with.)
#[test]
fn a_conflict_with_another_record_is_not_because_of_a_refused_head() {
    let mut s = server();
    let mut sess = measuring(&mut s);
    let (a1, c2) = (s.id("a1"), s.id("c2"));
    let p1 = [bait(&s), op(clip(&a1, "$c", 12, 1))];
    sess.propose(&proposal("p1", &p1)).unwrap();
    sess.mark_sent("p1").unwrap();
    sess.propose(&proposal("p2", &[op(trim(&c2, 1))])).unwrap();
    overflow_and(&mut s, trim(&c2, 1));
    catch_up(&mut sess, &s);
    assert_eq!(
        states(&sess),
        json!([["p1", "sentUnpredicted"], ["p2", "queued"]])
    );
    sess.take_events();
    let refused = fin_core::CoreError::new("CONFLICT", "refused");
    sess.reject("p1", refused).unwrap();
    let ev = events(&mut sess);
    let expect = vec![(json!("p2"), Value::Null, json!("f1"))];
    assert_eq!(dropped(&ev)[1..], expect, "{ev}");
    assert_eq!(states(&sess), json!([]));
    assert_converged(&sess, &s);
}

/// p1 ripple-inserts `$c` [4, 7); p2 overwrite-inserts a clip 1 s into it. The server refuses
/// p1: p2, rebased as if p1 had never been, is `REMOVED` against p1, `because` it.
#[test]
fn a_drop_past_a_refused_head_is_because_of_it() {
    let s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 4, 3))]))
        .unwrap();
    sess.mark_sent("p1").unwrap();
    let cut = clip_on(&a1, "$o", "t1", 5, 2, InsertMode::Overwrite);
    sess.propose(&proposal("p2", &[op(cut)])).unwrap();
    sess.take_events();
    let refused = fin_core::CoreError::new("CONFLICT", "refused");
    sess.reject("p1", refused).unwrap();
    let ev = events(&mut sess);
    let expect = vec![(json!("p2"), json!("p1"), json!("p1"))];
    assert_eq!(dropped(&ev)[1..], expect, "{ev}");
    assert_eq!(states(&sess), json!([]));
}

/// p1 (held) deletes c1; the record that holds it overwrite-extends c2 over c3's first second,
/// and the next overwrites c3's second one. p2 splits c3 1 s in, a point those records cut off:
/// at p1's record p2 is dropped `INVALID_RANGE` with no record to blame (a conflict with the
/// state at the head), and the store refuses the same split written at p2's base too. p1
/// committed and is not its `because` (#599; `own_commits_drop_nothing`'s seed 1 shrunk).
#[test]
fn a_conflict_with_the_head_state_is_not_because_of_the_head() {
    let mut s = server();
    let mut sess = measuring(&mut s);
    let (a1, c1, c2, c3) = (s.id("a1"), s.id("c1"), s.id("c2"), s.id("c3"));
    let base = s.rev();
    sess.propose(&proposal("p1", &[bait(&s), op(delete(&c1))]))
        .unwrap();
    let form = sess.mark_sent("p1").unwrap();
    sess.propose(&proposal("p2", &[op(split(&c3, 1, "$r"))]))
        .unwrap();
    overflow_and(&mut s, mode(trim(&c2, 1), "overwrite"));
    let over = clip_on(&a1, "$n", "t1", 8, 2, InsertMode::Overwrite);
    s.foreign("f2", vec![over]);
    catch_up(&mut sess, &s);
    assert_eq!(
        states(&sess),
        json!([["p1", "sentUnpredicted"], ["p2", "queued"]])
    );
    s.store.commit(form.tx).unwrap();
    sess.take_events();
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    assert_eq!(
        dropped(&ev),
        vec![(json!("p2"), Value::Null, Value::Null)],
        "{ev}"
    );
    let e = s
        .try_at("test", "p2", base, vec![split(&c3, 1, "$r")])
        .expect_err("the store refuses the split");
    assert_eq!(
        e.details["conflicts"][0]["reason"], "INVALID_RANGE",
        "{e:?}"
    );
    assert_converged(&sess, &s);
}

/// Accepted degradation (#599, fin-core's `Mapping`): p0 ripple-deletes c1 [0, 4) and is sent;
/// p1, written past it, moves c2 to 11 (3 s past c3's end there). Another author moves c1 to
/// 12 (overwrite, past the end), so p0's record deletes c1 at [12, 16). Past that record p1's
/// target (15 once p0's inverse re-inserts c1) lies in the range the move carried c1 over, and
/// the record removes it: `REMOVED` against p0 (blamed on its exact prediction, once the move
/// arrives). The store commits p1 written at its base, but that is p1's op read in the base
/// frame, a different edit; the pair as one tx is refused by the store exactly as the queue
/// drops it (sub-project 4 §4.3 *Recover rule*, decided 2026-11-26, #783).
#[test]
fn own_record_removing_a_moved_range_drops_what_lies_there() {
    let mut s = server();
    let mut sess = session(&s);
    let (c1, c2) = (s.id("c1"), s.id("c2"));
    let base = s.rev();
    sess.propose(&proposal("p0", &[op(delete(&c1))])).unwrap();
    let form = sess.mark_sent("p0").unwrap();
    let moved = move_to(&c2, "t1", 11, InsertMode::Overwrite);
    sess.propose(&proposal("p1", &[op(moved.clone())])).unwrap();
    s.foreign("f1", vec![move_to(&c1, "t1", 12, InsertMode::Overwrite)]);
    let c = commit_form(&mut s, form).unwrap();
    let log = s.store.ops_since(fin_store::MAIN, 0).unwrap();
    assert!(
        removes_moved(&s, &c, &log),
        "own_commits_drop_nothing exempts it"
    );
    sess.take_events();
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    let expect = vec![(json!("p1"), Value::Null, json!("p0"))];
    assert_eq!(dropped(&ev), expect, "{ev}");
    s.try_at("test", "p1", base, vec![moved])
        .expect("the store commits p1's op read in the base frame");
    // The store's own rebase of the two as one transaction refuses p1's op the same way.
    let mut s = server();
    let (c1, c2) = (s.id("c1"), s.id("c2"));
    let base = s.rev();
    s.foreign("f1", vec![move_to(&c1, "t1", 12, InsertMode::Overwrite)]);
    let moved = move_to(&c2, "t1", 11, InsertMode::Overwrite);
    let e = s
        .try_at("test", "q", base, vec![delete(&c1), moved])
        .expect_err("the store refuses the pair as one tx");
    assert_eq!(e.details["conflicts"][0]["reason"], "REMOVED", "{e:?}");
    assert_eq!(e.details["conflicts"][0]["opIndex"], 1, "{e:?}");
}

/// #783 review B1, in the queue: c1 [0, 4), a gap [4, 6), c2 [6, 10), c3 [20, 24). p0
/// ripple-deletes c1 and is sent; p1, written past it, overwrite-moves c3 to 1, 1 s before c2
/// (at [2, 6) there). Another author overwrite-moves c1 to 2, over the gap. p0's record deletes
/// c1 at [2, 6); p1's target (5 once p0's inverse re-inserts c1) lies strictly inside it, so p1
/// is `REMOVED` against p0: collapsing it to 2 would carve all of c2, which nobody touched.
#[test]
fn own_record_removing_a_moved_range_never_collapses_what_lies_there() {
    let mut s = server();
    let (c1, c2, c3) = (s.id("c1"), s.id("c2"), s.id("c3"));
    s.foreign("g1", vec![move_to(&c3, "t1", 20, InsertMode::Overwrite)]);
    s.foreign("g2", vec![move_to(&c2, "t1", 6, InsertMode::Overwrite)]);
    let mut sess = session(&s);
    sess.propose(&proposal("p0", &[op(delete(&c1))])).unwrap();
    let form = sess.mark_sent("p0").unwrap();
    let moved = move_to(&c3, "t1", 1, InsertMode::Overwrite);
    sess.propose(&proposal("p1", &[op(moved)])).unwrap();
    s.foreign("f1", vec![move_to(&c1, "t1", 2, InsertMode::Overwrite)]);
    commit_form(&mut s, form).unwrap();
    sess.take_events();
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    let expect = vec![(json!("p1"), Value::Null, json!("p0"))];
    assert_eq!(dropped(&ev), expect, "{ev}");
    assert_eq!(states(&sess), json!([]));
    assert_converged(&sess, &s);
    let at = |id: &str, start: &str, len: &str| (id.to_string(), start.into(), len.into());
    assert_eq!(
        spans(&s.head(), "t1"),
        [at(&c2, "2", "4"), at(&c3, "16", "4")]
    );
}
