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
