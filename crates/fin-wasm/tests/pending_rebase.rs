//! Pending transactions rebased over foreign commits (#321, arch D50, Task 4): the sent tx is
//! predicted with the server's own rebase, the queue as one transaction after it (the concat
//! construction of the step 4.0 spike), a refusal drops a tx and what depended on it, and the
//! queue is bounded.
//!
//! fin-store stands in for the server: every send form is committed with `Store::commit`, and
//! [`catch_up`] checks, before the record of the sent tx is applied, that the session predicted
//! exactly the state the store committed (modulo the ids each allocated).
#![cfg(not(target_arch = "wasm32"))]

mod pending_support;

use fin_core::{AssetAdd, CoreError, InsertMode, VideoInfo};
use fin_wasm::core::pending::{PENDING_MAX, PENDING_MAX_BYTES};
use fin_wasm::core::session::Session;
use pending_support::*;
use serde_json::{Value, json};

/// The span of the item the pending tx `tx_id` bound to `placeholder`, in the speculative state.
fn pending_span(sess: &Session, tx_id: &str, placeholder: &str) -> (String, String) {
    let id = sess.pending_bindings(tx_id).unwrap()[placeholder].clone();
    let (_, start, dur) = spans(sess.speculative(), "t1")
        .into_iter()
        .find(|(i, ..)| *i == id)
        .unwrap_or_else(|| panic!("{id} is not drawn"));
    (start, dur)
}

fn span(start: &str, dur: &str) -> (String, String) {
    (start.to_string(), dur.to_string())
}

#[test]
fn foreign_ripple_moves_queued_trim() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 12, 2))]))
        .unwrap();
    sess.mark_sent("p1").unwrap();
    // Written right after p1's clip: an insert and a trim of it.
    let p2 = [op(clip(&a1, "$d", 14, 1)), op(trim("$d", 1))];
    sess.propose(&proposal("p2", &p2)).unwrap();
    // Another author's 1 s ripple insert at 0 moves everything after it.
    s.foreign("f1", vec![clip(&a1, "$x", 0, 1)]);
    catch_up(&mut sess, &s);
    assert_eq!(states(&sess), json!([["p1", "sent"], ["p2", "queued"]]));
    assert_eq!(of_type(&events(&mut sess), "dropped"), Vec::<String>::new());
    assert_eq!(pending_span(&sess, "p1", "$c"), span("13", "2"));
    assert_eq!(pending_span(&sess, "p2", "$d"), span("15", "2"));
    drain(&mut sess, &mut s);
    let last = spans(sess.project(), "t1").pop().unwrap();
    assert_eq!((last.1, last.2), span("15", "2"));
}

#[test]
fn sent_prediction_equals_store_commit() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    // Between c1 and c2; a foreign insert at 0 then puts 4 s inside c1.
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 4, 1))]))
        .unwrap();
    let form = sess.mark_sent("p1").unwrap();
    s.foreign("f1", vec![clip(&a1, "$x", 0, 1)]);
    catch_up(&mut sess, &s);
    assert_eq!(states(&sess), json!([["p1", "sent"]]));
    let c = s.store.commit(form.tx).unwrap();
    let p = sess.sent_prediction().expect("predicted");
    assert_eq!(p.tx_id, "p1");
    assert_same(p.project, p.bindings, &s.head(), &c.bindings, "p1");
    assert_eq!(
        sess.speculative(),
        p.project,
        "the queue is the sent tx alone"
    );
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    assert_eq!(of_type(&ev, "resolved"), ["p1"]);
    assert_converged(&sess, &s);
}

#[test]
fn allocated_ids_differ_states_equal() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    let out = sess
        .propose(&proposal("p1", &[op(clip(&a1, "$c", 12, 2))]))
        .unwrap();
    let spec = out.bindings["$c"].clone();
    let c = send(&mut sess, &mut s, "p1");
    let real = c.bindings["$c"].clone();
    assert_ne!(
        spec, real,
        "the client allocates bare ids, the store tagged ones"
    );
    assert_ne!(sess.speculative(), &s.head());
    let p = sess.sent_prediction().unwrap();
    assert_same(p.project, p.bindings, &s.head(), &c.bindings, "p1");
    catch_up(&mut sess, &s);
    assert_converged(&sess, &s);
}

#[test]
fn conflict_drops_and_names_the_step() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    let c3 = s.id("c3");
    sess.propose(&proposal("p1", &[op(trim(&c3, 1))])).unwrap();
    // At the end of the track p1 lengthened.
    sess.propose(&proposal("p2", &[op(clip(&a1, "$c", 13, 1))]))
        .unwrap();
    s.foreign("f1", vec![delete(&c3)]);
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    assert_eq!(of_type(&ev, "dropped"), ["p1"], "{ev}");
    assert_eq!(of_type(&ev, "rebased"), ["p2"], "{ev}");
    let e = ev
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["type"] == "dropped")
        .unwrap();
    let error = &e["error"];
    assert_eq!(error["code"], "CONFLICT", "{error}");
    // The conflict names p1's own op and the foreign record it met.
    assert_eq!(error["details"]["txId"], "p1", "{error}");
    assert_eq!(error["details"]["opIndex"], 0, "{error}");
    assert_eq!(error["details"]["againstTx"], "f1", "{error}");
    assert_eq!(error["details"]["conflicts"][0]["txId"], "p1", "{error}");
    // p2 was written after p1's lengthening: without p1 and c3 it lands at c2's end.
    assert_eq!(states(&sess), json!([["p2", "queued"]]));
    assert_eq!(pending_span(&sess, "p2", "$c"), span("8", "1"));
    drain(&mut sess, &mut s);
}

#[test]
fn drop_cascades_to_dependants_only() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    let (c1, c3) = (s.id("c1"), s.id("c3"));
    sess.propose(&proposal("p1", &[op(split(&c3, 2, "$r"))]))
        .unwrap();
    let p2 = naming(op(trim("x", -1)), "item", "p1", "$r");
    sess.propose(&proposal("p2", &[p2])).unwrap();
    sess.propose(&proposal("p3", &[op(clip(&a1, "$e", 11, 1))]))
        .unwrap();
    sess.propose(&proposal("p4", &[op(trim(&c1, 1))])).unwrap();
    s.foreign("f1", vec![delete(&c3)]);
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    assert_eq!(of_type(&ev, "dropped"), ["p1", "p2<p1"], "{ev:#}");
    assert_eq!(of_type(&ev, "rebased"), ["p3", "p4"], "{ev}");
    assert_eq!(states(&sess), json!([["p3", "queued"], ["p4", "queued"]]));
    // p3 was at the end p2 shortened: back by p2's second, at c2's end, then after c1's +1 s.
    assert_eq!(pending_span(&sess, "p3", "$e"), span("9", "1"));
    drain(&mut sess, &mut s);
}

#[test]
fn reject_drops_and_recomputes() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 12, 2))]))
        .unwrap();
    sess.mark_sent("p1").unwrap();
    sess.propose(&proposal("p2", &[op(clip(&a1, "$d", 14, 1))]))
        .unwrap();
    let p3 = naming(op(trim("x", 1)), "item", "p1", "$c");
    sess.propose(&proposal("p3", &[p3])).unwrap();
    s.foreign("f1", vec![clip(&a1, "$x", 0, 1)]);
    catch_up(&mut sess, &s);
    sess.take_events();

    // Not sent, or not pending: refused, nothing changes.
    let refusal = CoreError::new("POLICY_DENIED", "the server refused it");
    let e = sess.reject("p2", refusal.clone()).unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST", "{e:?}");
    assert_eq!(
        sess.reject("nope", refusal.clone()).unwrap_err().code,
        "NOT_FOUND"
    );
    assert_eq!(states(&sess).as_array().unwrap().len(), 3);

    sess.reject("p1", refusal).unwrap();
    let ev = events(&mut sess);
    assert_eq!(of_type(&ev, "dropped"), ["p1", "p3<p1"], "{ev}");
    assert_eq!(of_type(&ev, "rebased"), ["p2"], "{ev}");
    assert_eq!(
        ev[0]["error"]["code"], "POLICY_DENIED",
        "the server's error as given"
    );
    // p2 was at p1's end; without p1, at the end of c3 (moved by f1).
    assert_eq!(states(&sess), json!([["p2", "queued"]]));
    assert_eq!(pending_span(&sess, "p2", "$d"), span("13", "1"));
    assert!(sess.sent_prediction().is_none());
    drain(&mut sess, &mut s);
}

#[test]
fn queued_send_form_has_real_ids_and_new_base() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    let p1 = [
        op(clip(&a1, "$c", 4, 1)),
        json!({"op": "effect.add", "item": "$c", "id": "$f", "kind": "blur"}),
    ];
    sess.propose(&proposal("p1", &p1)).unwrap();
    let form = sess.mark_sent("p1").unwrap();
    let mut radius = json!({"op": "param.set", "item": "x", "value": 5.0,
        "path": {"pending": "p1", "placeholder": "$f", "param": "radius"}});
    radius["item"] = json!({"pending": "p1", "placeholder": "$c"});
    let p2 = [
        naming(op(trim("x", 1)), "item", "p1", "$c"),
        op(clip(&a1, "$d", 6, 1)),
        radius,
    ];
    sess.propose(&proposal("p2", &p2)).unwrap();
    s.foreign("f1", vec![clip(&a1, "$x", 0, 1)]);
    let c = s.store.commit(form.tx).unwrap();
    assert_eq!(c.rev, 4);
    catch_up(&mut sess, &s);
    assert_eq!(of_type(&events(&mut sess), "resolved"), ["p1"]);
    let form = sess.send_form("p2").unwrap();
    assert_eq!(form.tx.base_rev, 4);
    let ops = serde_json::to_value(&form.tx.ops).unwrap();
    assert_eq!(ops[0]["item"], json!(c.bindings["$c"]), "the real id");
    assert_eq!(ops[1]["id"], "$d", "its own placeholders are kept");
    assert_eq!(ops[1]["at"], "7", "mapped past f1");
    assert_eq!(ops[2]["item"], json!(c.bindings["$c"]));
    let path = format!("effects.{}.radius", c.bindings["$f"]);
    assert_eq!(
        ops[2]["path"],
        json!(path),
        "the path names the real effect id"
    );
    drain(&mut sess, &mut s);
}

/// The concat names an earlier tx's effect in a later tx's path by its namespaced placeholder
/// (`effects.$q0_f.radius`, #572): the queue is predicted as the store commits it, over a
/// foreign record and with the sent tx's own record between.
#[test]
fn concat_path_ref_predicts_store_commit() {
    let mut s = server();
    let mut sess = session(&s);
    let (a1, c2) = (s.id("a1"), s.id("c2"));
    let add = json!({"op": "effect.add", "item": c2, "id": "$f", "kind": "blur"});
    sess.propose(&proposal("p1", &[add])).unwrap();
    let form = sess.mark_sent("p1").unwrap();
    let path = json!({"pending": "p1", "placeholder": "$f", "param": "radius"});
    let p2 = [
        json!({"op": "param.set", "item": c2, "path": path, "value": 5.0}),
        json!({"op": "keyframe.set", "item": c2, "path": path, "at": "1", "value": 2.0,
            "interp": {"type": "linear"}}),
    ];
    sess.propose(&proposal("p2", &p2)).unwrap();
    s.foreign("f1", vec![clip(&a1, "$x", 0, 1)]);
    catch_up(&mut sess, &s);
    assert_eq!(states(&sess), json!([["p1", "sent"], ["p2", "queued"]]));
    let c = s.store.commit(form.tx).unwrap();
    let p = sess.sent_prediction().expect("predicted");
    assert_same(p.project, p.bindings, &s.head(), &c.bindings, "p1");
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    assert_eq!(of_type(&ev, "resolved"), ["p1"]);
    assert_eq!(of_type(&ev, "dropped"), Vec::<String>::new());
    drain(&mut sess, &mut s);
    let head = serde_json::to_value(s.head()).unwrap();
    let key = format!("effects.{}.radius", c.bindings["$f"]);
    assert!(head.to_string().contains(&key), "{key} keyed in the head");
}

#[test]
fn three_pending_and_records_between_resolutions() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    let c1 = s.id("c1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$a", 12, 1))]))
        .unwrap();
    let p1 = sess.mark_sent("p1").unwrap();
    sess.propose(&proposal("p2", &[op(clip(&a1, "$b", 13, 1))]))
        .unwrap();
    let p3 = naming(op(trim("x", 1)), "item", "p2", "$b");
    sess.propose(&proposal("p3", &[p3])).unwrap();
    sess.propose(&proposal("p4", &[op(clip(&a1, "$c", 0, 1))]))
        .unwrap();
    s.foreign("f1", vec![clip(&a1, "$x", 4, 1)]);
    s.store.commit(p1.tx).unwrap();
    s.foreign("f2", vec![trim(&c1, 1)]);
    // f1, p1's record and f2, one at a time.
    catch_up(&mut sess, &s);
    assert_eq!(
        states(&sess),
        json!([["p2", "queued"], ["p3", "queued"], ["p4", "queued"]])
    );
    // p2 at p1's end: 13 + f1 + f2 + p4.
    assert_eq!(pending_span(&sess, "p2", "$b"), span("16", "2"));
    let p2 = sess.mark_sent("p2").unwrap();
    s.foreign("f3", vec![trim(&c1, -1)]);
    sess.propose(&proposal("p5", &[op(clip(&a1, "$e", 0, 1))]))
        .unwrap();
    s.store.commit(p2.tx).unwrap();
    s.foreign("f4", vec![clip(&a1, "$y", 0, 2)]);
    catch_up(&mut sess, &s);
    assert_eq!(of_type(&events(&mut sess), "dropped"), Vec::<String>::new());
    drain(&mut sess, &mut s);
}

/// Spike 4.0's hard case: our group move of `c1` (linked with an audio clip), another author's
/// unlink of the group, then our overwrite strictly inside the moved clip. Rebased as one tx
/// after the move (as the server would rebase both in one) it is no conflict.
#[test]
fn group_move_after_foreign_unlink_then_overwrite_inside() {
    let mut s = server();
    let a1 = s.id("a1");
    let c1 = s.id("c1");
    s.foreign(
        "x03",
        vec![
            clip_on(&a1, "$s", "t2", 0, 4, InsertMode::Ripple),
            link(&[&c1, "$s"], "$lk"),
        ],
    );
    let mut sess = session(&s);
    sess.propose(&proposal(
        "p1",
        &[op(move_to(&c1, "t1", 12, InsertMode::Ripple))],
    ))
    .unwrap();
    sess.mark_sent("p1").unwrap();
    let (_, start, _) = spans(sess.speculative(), "t1")
        .into_iter()
        .find(|(i, ..)| *i == c1)
        .unwrap();
    let start: i64 = start.parse().unwrap();
    // From inside the moved clip past its end.
    let inside = clip_on(&a1, "$o", "t1", start + 1, 4, InsertMode::Overwrite);
    sess.propose(&proposal("p2", &[op(inside)])).unwrap();
    s.foreign("f1", vec![unlink(&s.id("lk1"))]);
    catch_up(&mut sess, &s);
    assert_eq!(of_type(&events(&mut sess), "dropped"), Vec::<String>::new());
    assert_eq!(states(&sess), json!([["p1", "sent"], ["p2", "queued"]]));
    drain(&mut sess, &mut s);
}

#[test]
fn pending_full() {
    let s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    for i in 0..PENDING_MAX {
        let at = 12 + i64::try_from(i).unwrap();
        sess.propose(&proposal(&format!("p{i}"), &[op(clip(&a1, "$c", at, 1))]))
            .unwrap();
    }
    let e = sess
        .propose(&proposal("over", &[op(clip(&a1, "$c", 0, 1))]))
        .unwrap_err();
    assert_eq!(e.code, "PENDING_FULL", "{e:?}");
    assert_eq!(
        e.details,
        json!({"limit": PENDING_MAX, "have": PENDING_MAX + 1, "what": "transactions"})
    );
    assert_eq!(sess.pending().len(), PENDING_MAX);
    sess.withdraw("p63").unwrap();
    sess.propose(&proposal("over", &[op(clip(&a1, "$c", 0, 1))]))
        .unwrap();

    // 1 MiB of op JSON, across the queue.
    let mut sess = session(&s);
    // A location's path holds at most 4 KiB (arch D40): `n` bytes are spread over many adds.
    let big = |n: usize| -> Vec<Value> {
        let video = VideoInfo::coded(64, 64, secs(30));
        (0..=n / 4000)
            .map(|i| {
                let path = format!("media/{i}/{}.mov", "x".repeat(4000));
                let at = fin_core::AssetLocation::project(path);
                let fp = format!("fp2:{}", "0".repeat(64));
                op(AssetAdd::media(
                    &format!("$a{i}"),
                    at,
                    secs(10),
                    Some(video.clone()),
                    None,
                    fp,
                )
                .into())
            })
            .collect()
    };
    sess.propose(&proposal("b1", &big(PENDING_MAX_BYTES / 2)))
        .unwrap();
    let e = sess
        .propose(&proposal("b2", &big(PENDING_MAX_BYTES / 2)))
        .unwrap_err();
    assert_eq!(e.code, "PENDING_FULL", "{e:?}");
    assert_eq!(e.details["limit"], PENDING_MAX_BYTES);
    assert_eq!(e.details["what"], "bytes");
    assert!(
        e.details["have"].as_u64().unwrap() > PENDING_MAX_BYTES as u64,
        "{e:?}"
    );
}

#[test]
fn prediction_window_overflow_keeps_drawing() {
    let mut s = server();
    let mut sess = session(&s);
    sess.set_prediction_window(4);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 12, 2))]))
        .unwrap();
    let form = sess.mark_sent("p1").unwrap();
    sess.propose(&proposal("p2", &[op(clip(&a1, "$d", 14, 1))]))
        .unwrap();
    for i in 0..4 {
        let at = 10 * i;
        s.foreign(
            &format!("f{i}"),
            vec![clip_on(&a1, "$x", "t2", at, 1, InsertMode::Ripple)],
        );
    }
    catch_up(&mut sess, &s);
    assert!(
        sess.sent_prediction().is_some(),
        "4 records: still predicted"
    );
    s.foreign(
        "f4",
        vec![clip_on(&a1, "$x", "t2", 40, 1, InsertMode::Ripple)],
    );
    catch_up(&mut sess, &s);
    // Past the window: no longer predicted, still sent and drawn.
    assert!(sess.sent_prediction().is_none());
    assert_eq!(states(&sess), json!([["p1", "sent"], ["p2", "queued"]]));
    assert_eq!(pending_span(&sess, "p1", "$c"), span("12", "2"));
    assert_eq!(pending_span(&sess, "p2", "$d"), span("14", "1"));
    s.store.commit(form.tx).unwrap();
    catch_up(&mut sess, &s);
    assert_eq!(of_type(&events(&mut sess), "resolved"), ["p1"]);
    drain(&mut sess, &mut s);
}

/// A refusal only the server can make (caption overflow under its fonts) arrives as `reject`.
#[test]
fn server_only_refusal_drops() {
    let mut s = server();
    with_captions(&mut s);
    s.store.set_measurer(Some(std::sync::Arc::new(measurer())));
    let mut sess = session(&s);
    let a1 = s.id("a1");
    let long = caption(
        &s,
        "$k",
        0,
        "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz",
    );
    sess.propose(&proposal("p1", &[op(long)])).unwrap();
    sess.propose(&proposal("p2", &[op(clip(&a1, "$c", 12, 1))]))
        .unwrap();
    let e = try_send(&mut sess, &mut s, "p1").unwrap_err();
    assert_eq!(e.code, "CAPTION_OVERFLOW", "{e:?}");
    sess.reject("p1", e).unwrap();
    let ev = events(&mut sess);
    assert_eq!(of_type(&ev, "dropped"), ["p1"], "{ev}");
    assert_eq!(ev[0]["error"]["code"], "CAPTION_OVERFLOW");
    assert_eq!(states(&sess), json!([["p2", "queued"]]));
    drain(&mut sess, &mut s);
}

/// D41 follow-up (seen-rev plan Tasks 1–3): once the server refuses a position another author
/// moved since the proposing rev (`MOVED_SINCE_SEEN`), the core runs the same judgment on every
/// foreign record and drops such a tx before it is sent.
#[test]
#[ignore = "seen-rev judgment (seen-rev plan Tasks 1–3)"]
fn foreign_ripple_drops_when_stamped() {
    unimplemented!("drop a queued tx whose position a stamped foreign record moved");
}

/// A sent caption that fits, a queued clip, then another author's size change that makes the
/// caption overflow under the client's measurer (the server measures nothing): the client's
/// prediction of the sent tx fails, though the server will commit it.
fn held() -> (Server, Session, fin_core::CommittedTx) {
    let mut s = server();
    with_captions(&mut s);
    let mut sess = session(&s);
    sess.set_measurer(Some(Box::new(measurer())));
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(caption(&s, "$k", 0, "abcdefghijkl"))]))
        .unwrap();
    let form = sess.mark_sent("p1").unwrap();
    sess.propose(&proposal("p2", &[op(clip(&a1, "$c", 12, 1))]))
        .unwrap();
    s.foreign("f1", vec![text_size(&s, TOO_BIG)]);
    catch_up(&mut sess, &s);
    let c = s.store.commit(form.tx).unwrap();
    (s, sess, c)
}

#[test]
fn failed_prediction_keeps_sent_and_holds_successors() {
    let (s, mut sess, _) = held();
    assert_eq!(sess.rev(), s.rev() - 1, "p1's record is not applied yet");
    assert_eq!(
        states(&sess),
        json!([["p1", "sentUnpredicted"], ["p2", "queued"]])
    );
    let ev = events(&mut sess);
    assert_eq!(of_type(&ev, "dropped"), Vec::<String>::new());
    // Held, nothing was recomputed (#585).
    assert_eq!(of_type(&ev, "rebased"), Vec::<String>::new(), "{ev}");
    assert_eq!(sess.speculative(), sess.project(), "neither is drawn");
    assert!(sess.sent_prediction().is_none());
    assert_eq!(sess.send_form("p2").unwrap_err().code, "INVALID_REQUEST");
    assert_eq!(sess.pending_bindings("p1"), None, "no prediction, no ids");
    // What the user sees is the committed state: an edit cannot be written on the held queue.
    let a1 = s.id("a1");
    let e = sess
        .propose(&proposal("p3", &[op(clip(&a1, "$e", 0, 1))]))
        .unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST", "{e:?}");
    assert_eq!(e.details["txId"], "p1", "{e:?}");
}

#[test]
fn own_record_after_failed_prediction_resolves() {
    let (mut s, mut sess, c) = held();
    sess.take_events();
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    assert_eq!(of_type(&ev, "resolved"), ["p1"], "{ev}");
    assert_eq!(ev[0]["bindings"], json!(c.bindings));
    assert_eq!(sess.project(), &s.head());
    // The held clip is released and drawn.
    assert_eq!(states(&sess), json!([["p2", "queued"]]));
    assert_eq!(pending_span(&sess, "p2", "$c"), span("12", "1"));
    drain(&mut sess, &mut s);
}

#[test]
fn sent_unpredicted_recovers_to_sent() {
    let mut s = server();
    with_captions(&mut s);
    let mut sess = session(&s);
    sess.set_measurer(Some(Box::new(measurer())));
    sess.propose(&proposal("p1", &[op(caption(&s, "$k", 0, "abcdefghijkl"))]))
        .unwrap();
    sess.mark_sent("p1").unwrap();
    s.foreign("f1", vec![text_size(&s, TOO_BIG)]);
    catch_up(&mut sess, &s);
    assert_eq!(states(&sess), json!([["p1", "sentUnpredicted"]]));
    s.foreign("f2", vec![text_size(&s, 64.0)]);
    catch_up(&mut sess, &s);
    assert_eq!(states(&sess), json!([["p1", "sent"]]));
    let ev = events(&mut sess);
    assert!(
        ev.as_array()
            .unwrap()
            .iter()
            .all(|e| e["type"] == "rebased"),
        "{ev}"
    );
    assert!(sess.pending_bindings("p1").is_some(), "drawn again");
    assert!(sess.sent_prediction().is_some());
    drain(&mut sess, &mut s);
}

#[test]
fn gone_reference_dropped_behind_sent_unpredicted() {
    let (_s, mut sess, _) = {
        let mut s = server();
        with_captions(&mut s);
        let mut sess = session(&s);
        sess.set_measurer(Some(Box::new(measurer())));
        let a1 = s.id("a1");
        sess.propose(&proposal("p1", &[op(caption(&s, "$k", 0, "abcdefghijkl"))]))
            .unwrap();
        sess.mark_sent("p1").unwrap();
        sess.propose(&proposal("p2", &[op(clip(&a1, "$c", 12, 1))]))
            .unwrap();
        let named = naming(op(trim("x", 1)), "item", "p2", "$c");
        sess.propose(&proposal("p3", &[named])).unwrap();
        s.foreign("f1", vec![text_size(&s, TOO_BIG)]);
        catch_up(&mut sess, &s);
        (s, sess, ())
    };
    assert_eq!(
        states(&sess),
        json!([
            ["p1", "sentUnpredicted"],
            ["p2", "queued"],
            ["p3", "queued"]
        ])
    );
    sess.take_events();
    // p3 names an entity of a withdrawn tx: it can never apply, held or not.
    sess.withdraw("p2").unwrap();
    let ev = events(&mut sess);
    assert_eq!(of_type(&ev, "dropped"), ["p3<p2"], "{ev}");
    assert_eq!(states(&sess), json!([["p1", "sentUnpredicted"]]));
}

/// `op` with its `mode` set to `mode`.
fn mode(o: fin_core::Op, mode: &str) -> fin_core::Op {
    let mut v = op(o);
    v["mode"] = mode.into();
    serde_json::from_value(v).unwrap()
}

/// #585: a propose while a tx is sent moves the queue's frame to the head, and the sent tx's
/// form becomes its rebased part there. Rebased again from that frame it can differ from the
/// server's one rebase from its `baseRev`: here our overwrite move of `c2`, rebased over another
/// author's shrink of `c2` and then over a ripple delete of `c3`, conflicts from the moved
/// frame though the server commits it. The queue drawn must be what the store commits.
#[test]
fn drawn_head_is_the_exact_prediction_after_a_moved_frame() {
    let mut s = server();
    let a1 = s.id("a1");
    let (c2, c3) = (s.id("c2"), s.id("c3"));
    s.foreign("x03", vec![mode(trim(&c2, 1), "overwrite")]);
    let mut sess = session(&s);
    let moved = move_to(&c2, "t1", 7, InsertMode::Overwrite);
    sess.propose(&proposal("p1", &[op(moved)])).unwrap();
    let form = sess.mark_sent("p1").unwrap();
    s.foreign("f1", vec![mode(trim(&c2, -1), "overwrite")]);
    catch_up(&mut sess, &s);
    sess.propose(&proposal("p2", &[op(clip(&a1, "$d", 20, 1))]))
        .unwrap();
    s.foreign("f2", vec![delete(&c3)]);
    catch_up(&mut sess, &s);
    assert!(sess.sent_prediction().is_some());
    assert_eq!(states(&sess), json!([["p1", "sent"], ["p2", "queued"]]));
    assert_eq!(
        spans(sess.speculative(), "t1")[..2],
        spans(sess.sent_prediction().unwrap().project, "t1")[..2],
        "p1 drawn as the server will commit it"
    );
    let expect = drawn(&sess);
    sess.take_events();
    s.store.commit(form.tx).unwrap();
    catch_up(&mut sess, &s);
    send(&mut sess, &mut s, "p2");
    catch_up(&mut sess, &s);
    assert_converged(&sess, &s);
    assert_drawn_committed(expect, &mut sess, &s);
}

/// #586: a later tx's own record (an earlier connection sent it) counts toward the sent tx's
/// prediction window like any record.
#[test]
fn later_own_record_counts_toward_the_window() {
    let mut s = server();
    let mut sess = session(&s);
    sess.set_prediction_window(1);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 12, 1))]))
        .unwrap();
    sess.mark_sent("p1").unwrap();
    sess.propose(&proposal("p2", &[op(clip(&a1, "$d", 0, 1))]))
        .unwrap();
    s.foreign("f1", vec![trim(&s.id("c1"), 1)]);
    s.store
        .commit(fin_core::Tx {
            tx_id: "p2".into(),
            author: "test".into(),
            branch: fin_store::MAIN.into(),
            base_rev: s.rev(),
            schema_version: fin_core::SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
            ops: vec![clip(&a1, "$d", 0, 1)],
        })
        .unwrap();
    catch_up(&mut sess, &s);
    assert_eq!(states(&sess), json!([["p1", "sent"]]));
    assert!(
        sess.sent_prediction().is_none(),
        "two records since p1's baseRev, past a window of 1"
    );
    drain(&mut sess, &mut s);
}

/// #586: a held queue cannot move its frame, so the records since it would grow without bound;
/// past the window the txs held behind the sent one are dropped (`PENDING_FULL` of records), and
/// the sent one stays held until its answer.
#[test]
fn held_queue_drops_successors_past_the_window() {
    let mut s = server();
    with_captions(&mut s);
    let mut sess = session(&s);
    sess.set_measurer(Some(Box::new(measurer())));
    sess.set_prediction_window(2);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(caption(&s, "$k", 0, "abcdefghijkl"))]))
        .unwrap();
    let form = sess.mark_sent("p1").unwrap();
    sess.propose(&proposal("p2", &[op(clip(&a1, "$c", 12, 1))]))
        .unwrap();
    s.foreign("f1", vec![text_size(&s, TOO_BIG)]);
    s.foreign("f2", vec![clip(&a1, "$x", 0, 1)]);
    catch_up(&mut sess, &s);
    assert_eq!(
        states(&sess),
        json!([["p1", "sentUnpredicted"], ["p2", "queued"]])
    );
    sess.take_events();
    s.foreign("f3", vec![clip(&a1, "$y", 0, 1)]);
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    assert_eq!(of_type(&ev, "dropped"), ["p2<p1"], "{ev}");
    assert_eq!(ev[0]["error"]["code"], "PENDING_FULL");
    assert_eq!(
        ev[0]["error"]["details"],
        json!({"limit": 2, "have": 3, "what": "records"})
    );
    // Smaller again, the sent one is still not drawn: its frame is gone.
    s.foreign("f4", vec![text_size(&s, 64.0)]);
    catch_up(&mut sess, &s);
    assert_eq!(states(&sess), json!([["p1", "sentUnpredicted"]]));
    s.store.commit(form.tx).unwrap();
    catch_up(&mut sess, &s);
    assert_converged(&sess, &s);
}

/// #573: a new measurer recomputes the queue: a caption accepted unmeasured that overflows
/// under the measurer is dropped, and a sent one held by the old measurer is drawn again.
#[test]
fn new_measurer_recomputes_the_queue() {
    let mut s = server();
    with_captions(&mut s);
    let mut sess = session(&s);
    let a1 = s.id("a1");
    let long = caption(
        &s,
        "$k",
        0,
        "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz",
    );
    sess.propose(&proposal("p1", &[op(long)])).unwrap();
    sess.propose(&proposal("p2", &[op(clip(&a1, "$c", 12, 1))]))
        .unwrap();
    sess.take_events();
    sess.set_measurer(Some(Box::new(measurer())));
    let ev = events(&mut sess);
    assert_eq!(of_type(&ev, "dropped"), ["p1"], "{ev}");
    assert_eq!(ev[0]["error"]["code"], "CAPTION_OVERFLOW", "{ev}");
    assert_eq!(states(&sess), json!([["p2", "queued"]]));

    // Held under the measurer, drawn again without it.
    let (_s, mut sess, _) = held();
    sess.set_measurer(None);
    assert_eq!(states(&sess), json!([["p1", "sent"], ["p2", "queued"]]));
    assert!(sess.sent_prediction().is_some());
}

/// #599: a new measurer that changes nothing drawn reports nothing.
#[test]
fn remeasure_without_change_reports_nothing() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 12, 2))]))
        .unwrap();
    sess.mark_sent("p1").unwrap();
    sess.propose(&proposal("p2", &[op(clip(&a1, "$d", 14, 1))]))
        .unwrap();
    sess.take_events();
    sess.set_measurer(Some(Box::new(measurer())));
    assert_eq!(events(&mut sess), json!([]));
    sess.set_measurer(None);
    assert_eq!(events(&mut sess), json!([]));
    drain(&mut sess, &mut s);
}

/// #599: a new measurer reports `rebased` only for the txs whose drawn part changed: the
/// overflowing caption is dropped, the caption after it is drawn with another id, and the clip
/// after both is drawn as it was.
#[test]
fn remeasure_reports_only_the_changed() {
    let mut s = server();
    with_captions(&mut s);
    let mut sess = session(&s);
    let a1 = s.id("a1");
    let long = caption(
        &s,
        "$k",
        0,
        "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz",
    );
    sess.propose(&proposal("p1", &[op(long)])).unwrap();
    sess.propose(&proposal("p2", &[op(caption(&s, "$k", 4, "abcdefghijkl"))]))
        .unwrap();
    sess.propose(&proposal("p3", &[op(clip(&a1, "$c", 12, 1))]))
        .unwrap();
    let before = sess.pending_bindings("p2").unwrap().clone();
    sess.take_events();
    sess.set_measurer(Some(Box::new(measurer())));
    let ev = events(&mut sess);
    assert_eq!(of_type(&ev, "dropped"), ["p1"], "{ev}");
    assert_ne!(sess.pending_bindings("p2").unwrap(), &before);
    assert_eq!(of_type(&ev, "rebased"), ["p2"], "{ev}");
    drain(&mut sess, &mut s);
}

/// #574: a schema-1 proposal is normalized as the store commits it (its `clip.*` aliases
/// become `item.*` ops, schema current) before it is applied; one holding a later op kind is
/// `SCHEMA_VERSION`, as the store refuses it.
#[test]
fn schema_one_proposal_is_normalized() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    let p1 = json!({
        "txId": "p1",
        "author": "test",
        "branch": fin_store::MAIN,
        "schemaVersion": 1,
        "ops": [{"op": "clip.insert", "id": "$c", "track": "t1", "at": "12", "asset": a1,
                 "sourceIn": "0", "duration": "2"}],
    });
    sess.propose(&p1.to_string()).unwrap();
    assert_eq!(pending_span(&sess, "p1", "$c"), span("12", "2"));
    let form = sess.send_form("p1").unwrap();
    assert_eq!(form.tx.schema_version, fin_core::SCHEMA_VERSION);
    assert_eq!(op(form.tx.ops[0].clone())["op"], "item.insert");
    let mut p2 = p1.clone();
    p2["txId"] = "p2".into();
    p2["ops"] = json!([op(trim(&s.id("c1"), 1))]);
    let e = sess.propose(&p2.to_string()).unwrap_err();
    assert_eq!(e.code, "SCHEMA_VERSION", "{e:?}");
    drain(&mut sess, &mut s);
}
