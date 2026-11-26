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
                    format!("$a{i}"),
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

/// What a judging session and its twin that does not judge (both stamped `test`) make of `ops`
/// proposed as `p1` at the head once `foreign` was committed by `author`: the client's drop of
/// `p1` (its error), and the store's answer to the twin's send of it (which drops it on a
/// refusal). Both sessions have caught up.
fn judged(
    ops: impl Fn(&Server) -> Vec<Value>,
    author: &str,
    foreign: impl Fn(&Server) -> Vec<fin_core::Op>,
) -> (
    Server,
    Session,
    Option<Value>,
    Result<fin_core::CommittedTx, CoreError>,
) {
    let mut s = server();
    let mut sess = stamped(&s);
    let mut twin = stamped(&s);
    twin.set_seen_judgment(false);
    let ops = ops(&s);
    for x in [&mut sess, &mut twin] {
        x.propose(&proposal("p1", &ops)).unwrap();
    }
    let f = foreign(&s);
    s.try_foreign_as(author, "f1", f).unwrap();
    catch_up(&mut sess, &s);
    catch_up(&mut twin, &s);
    let ev = events(&mut sess);
    let dropped = ev
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["type"] == "dropped" && e["txId"] == "p1")
        .map(|e| e["error"].clone());
    let sent = try_send(&mut twin, &mut s, "p1");
    if let Err(e) = &sent {
        twin.reject("p1", e.clone()).unwrap();
    }
    (s, sess, dropped, sent)
}

/// The reason of a seen-rev refusal's first conflict.
fn reason(e: &Value) -> &Value {
    &e["details"]["conflicts"][0]["reason"]
}

/// D41 (#599 item 2): under the stamp, another author's ripple moved where the queued insert and
/// trim were written at their proposing rev. The client drops it before it is sent, with the
/// refusal the store gives the same tx sent unjudged (`MOVED_SINCE_SEEN`), not the mapped edit of
/// `foreign_ripple_moves_queued_trim`.
#[test]
fn foreign_ripple_drops_when_stamped() {
    let (s, sess, dropped, sent) = judged(
        |s| vec![op(clip(&s.id("a1"), "$d", 14, 1)), op(trim("$d", 1))],
        "other",
        |s| vec![clip(&s.id("a1"), "$x", 0, 1)],
    );
    let dropped = dropped.expect("dropped by the client");
    let refused = serde_json::to_value(sent.expect_err("refused by the store")).unwrap();
    assert_eq!(dropped["code"], "CONFLICT", "{dropped}");
    assert_eq!(reason(&dropped), "MOVED_SINCE_SEEN", "{dropped}");
    assert_eq!(reason(&dropped), reason(&refused), "{refused}");
    assert_eq!(states(&sess), json!([]));
    assert_eq!(sess.speculative(), sess.project(), "nothing is drawn");
    assert_eq!(sess.rev(), s.rev());
}

/// The same ripple by the user's own second device (the stamped author): never judged, the
/// queued tx is mapped past it and the store commits it.
#[test]
fn own_device_ripple_keeps_queued_trim_when_stamped() {
    let (s, sess, dropped, sent) = judged(
        |s| vec![op(clip(&s.id("a1"), "$d", 14, 1)), op(trim("$d", 1))],
        "test",
        |s| vec![clip(&s.id("a1"), "$x", 0, 1)],
    );
    assert_eq!(dropped, None);
    sent.expect("committed by the store");
    assert_eq!(states(&sess), json!([["p1", "queued"]]));
    assert_eq!(pending_span(&sess, "p1", "$d"), span("15", "2"));
    let mut sess = sess;
    catch_up(&mut sess, &s);
    assert_converged(&sess, &s);
}

/// Another author's trim of the item a queued effect is added to: the rebase maps it, the
/// seen-rev judgment refuses it (`CHANGED_SINCE_SEEN`), client and store alike.
#[test]
fn foreign_change_drops_when_stamped() {
    let add = |s: &Server| {
        vec![json!({"op": "effect.add", "item": s.id("c2"), "id": "$f", "kind": "blur"})]
    };
    let (_, sess, dropped, sent) = judged(add, "other", |s| vec![trim(&s.id("c2"), -1)]);
    let dropped = dropped.expect("dropped by the client");
    let refused = serde_json::to_value(sent.expect_err("refused by the store")).unwrap();
    assert_eq!(reason(&dropped), "CHANGED_SINCE_SEEN", "{dropped}");
    assert_eq!(reason(&dropped), reason(&refused), "{refused}");
    assert_eq!(states(&sess), json!([]));
}

/// A stamped session sends `seenRev`, the rev each tx was proposed at, for its whole life (also
/// once an earlier own edit resolving advanced its `baseRev`), with the generation it was read
/// at; an unstamped one sends neither.
#[test]
fn seen_rev_is_the_proposing_rev() {
    let mut s = server();
    let mut sess = stamped(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 12, 1))]))
        .unwrap();
    sess.propose(&proposal("p2", &[op(clip(&a1, "$d", 0, 1))]))
        .unwrap();
    send(&mut sess, &mut s, "p1");
    catch_up(&mut sess, &s);
    let form = sess.mark_sent("p2").unwrap();
    assert_eq!((form.tx.base_rev, form.tx.seen_rev), (3, Some(2)));
    let g = s.store.generation_token(fin_store::MAIN);
    let sg = form.seen_generation.clone().expect("seenGeneration");
    assert_eq!((sg.incarnation, sg.n), (g.incarnation, g.n));
    let wire = serde_json::to_value(&form).unwrap();
    assert_eq!(wire["tx"]["seenRev"], 2, "{wire}");
    assert_eq!(wire["seenGeneration"]["n"], g.n, "{wire}");
    commit_form(&mut s, form).unwrap();
    catch_up(&mut sess, &s);
    assert_converged(&sess, &s);

    let mut plain = session(&s);
    plain
        .propose(&proposal("p3", &[op(clip(&a1, "$e", 0, 1))]))
        .unwrap();
    let form = plain.mark_sent("p3").unwrap();
    assert_eq!((form.tx.seen_rev, form.seen_generation), (None, None));
}

/// The stamp needs the snapshot's generation: `seenRev` is never sent without it.
#[test]
fn stamp_needs_a_generation() {
    let s = server();
    let (rev, project) = s.store.snapshot(fin_store::MAIN).unwrap();
    let json = serde_json::to_string(&project).unwrap();
    let mut sess = Session::from_snapshot(&json, rev, None).unwrap();
    let e = sess.set_author(Some("test")).unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST", "{e:?}");
    sess.set_author(None).unwrap();
}

/// Past the records the session holds (the window), a tx is not judged: it is sent as it is and
/// the server decides.
#[test]
fn unheld_window_sends_as_is() {
    let mut s = server();
    let mut sess = stamped(&s);
    sess.set_prediction_window(1);
    let a1 = s.id("a1");
    sess.propose(&proposal(
        "p1",
        &[op(clip(&a1, "$d", 14, 1)), op(trim("$d", 1))],
    ))
    .unwrap();
    // The user's second device first (nothing to judge), then another author: the window of
    // one record no longer holds the first.
    s.try_foreign_as("test", "f1", vec![clip(&a1, "$x", 0, 1)])
        .unwrap();
    s.foreign("f2", vec![clip(&a1, "$y", 0, 1)]);
    catch_up(&mut sess, &s);
    assert_eq!(of_type(&events(&mut sess), "dropped"), Vec::<String>::new());
    let e = try_send(&mut sess, &mut s, "p1").unwrap_err();
    let refused = serde_json::to_value(&e).unwrap();
    assert_eq!(reason(&refused), "MOVED_SINCE_SEEN", "{refused}");
    sess.reject("p1", e).unwrap();
    assert_eq!(of_type(&events(&mut sess), "dropped"), ["p1"]);
}

/// The `dropped` events of `ev`: `(txId, reason of its first conflict, because)`.
fn drops_of(ev: &Value) -> Vec<(String, Value, Value)> {
    ev.as_array()
        .unwrap()
        .iter()
        .filter(|e| e["type"] == "dropped")
        .map(|e| {
            let id = e["txId"].as_str().unwrap().to_string();
            (id, reason(&e["error"]).clone(), e["because"].clone())
        })
        .collect()
}

/// An effect added to `item` as `$f`.
fn blur(item: &str) -> Value {
    json!({"op": "effect.add", "item": item, "id": "$f", "kind": "blur"})
}

/// Review fix (#599): a queued tx is not judged while the sent tx is in flight, as the judgment
/// counts it committed. Here the sent move of c2 to 14 and the queued insert at 14 meet another
/// author's trim of c2: with the move committed the insert would be refused, but the store
/// refuses the move, and the insert, judged again without it, is committed.
#[test]
fn in_flight_sent_premise_drops_nothing() {
    let mut s = server();
    let mut sess = stamped(&s);
    let (a1, c2) = (s.id("a1"), s.id("c2"));
    let moved = op(move_to(&c2, "t1", 14, InsertMode::Overwrite));
    sess.propose(&proposal("p1", &[moved])).unwrap();
    let form = sess.mark_sent("p1").unwrap();
    sess.propose(&proposal("p2", &[op(clip(&a1, "$n", 14, 1))]))
        .unwrap();
    s.foreign("f1", vec![trim(&c2, -1)]);
    catch_up(&mut sess, &s);
    assert_eq!(drops_of(&events(&mut sess)), []);
    assert_eq!(states(&sess), json!([["p1", "sent"], ["p2", "queued"]]));
    let e = commit_form(&mut s, form).expect_err("the store refuses the move");
    assert!(
        serde_json::to_value(&e).unwrap()["details"]["seen"].is_object(),
        "{e:?}"
    );
    sess.reject("p1", e).unwrap();
    let ev = events(&mut sess);
    assert_eq!(of_type(&ev, "dropped"), ["p1"], "{ev}");
    assert_eq!(states(&sess), json!([["p2", "queued"]]));
    drain(&mut sess, &mut s);
    assert_converged(&sess, &s);
}

/// Review fix (#599): the queued tx behind an in-flight sent one is judged once the sent tx
/// resolves; another author's trim of c3 refuses the effect queued on it then, not before.
#[test]
fn judged_once_the_sent_tx_resolves() {
    let mut s = server();
    let mut sess = stamped(&s);
    let (c1, c3) = (s.id("c1"), s.id("c3"));
    sess.propose(&proposal("p1", &[blur(&c1)])).unwrap();
    let form = sess.mark_sent("p1").unwrap();
    sess.propose(&proposal("p2", &[blur(&c3)])).unwrap();
    s.foreign("f1", vec![trim(&c3, -1)]);
    catch_up(&mut sess, &s);
    assert_eq!(drops_of(&events(&mut sess)), []);
    commit_form(&mut s, form).expect("the store commits p1");
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    let changed = json!("CHANGED_SINCE_SEEN");
    assert_eq!(drops_of(&ev), [("p2".into(), changed, Value::Null)], "{ev}");
    assert_eq!(states(&sess), json!([]));
    assert_converged(&sess, &s);
}

/// Review fix (#599): a judged drop of the head is answered as the server's refusal of it sent
/// now (frame moved to the head, the rest rebased past it), not removed in the frame (as a
/// withdrawal is): there p3's overwrite at 13 meets p0's extension of c3 to 13 and is dropped,
/// though the store commits it. (`judges_as_the_store`'s shrunk case.)
#[test]
fn judged_head_drop_keeps_what_the_store_commits() {
    let mut s = server();
    let mut sess = stamped(&s);
    let (a1, c1, c3) = (s.id("a1"), s.id("c1"), s.id("c3"));
    let mut extend = op(trim(&c3, 1));
    extend["mode"] = "overwrite".into();
    sess.propose(&proposal("p0", &[extend])).unwrap();
    let moved = op(move_to(&c1, "t1", 14, InsertMode::Overwrite));
    sess.propose(&proposal("p1", &[moved])).unwrap();
    s.try_foreign_as("test", "f2", vec![split(&c1, 1, "$r")])
        .unwrap();
    catch_up(&mut sess, &s);
    let over = clip_on(&a1, "$n", "t1", 13, 1, InsertMode::Overwrite);
    sess.propose(&proposal("p3", &[op(over)])).unwrap();
    s.foreign("f4", vec![clip(&a1, "$x", 13, 1)]);
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    let drops = drops_of(&ev);
    assert_eq!(drops.len(), 1, "{ev}");
    assert_eq!(drops[0].0, "p0", "{ev}");
    assert_eq!(states(&sess), json!([["p1", "queued"], ["p3", "queued"]]));
    drain(&mut sess, &mut s);
    assert_converged(&sess, &s);
    let records = s.store.ops_since(fin_store::MAIN, 4).unwrap();
    let ids: Vec<String> = records.into_iter().map(|c| c.tx.tx_id).collect();
    assert_eq!(ids, ["p1", "p3"]);
}

/// Review fix (#599): a judged drop of a queued tx behind the head takes what names its
/// entities with it (`because` it); the head stays and the store commits it.
#[test]
fn judged_drop_takes_its_dependants() {
    let mut s = server();
    let mut sess = stamped(&s);
    let (c1, c3) = (s.id("c1"), s.id("c3"));
    sess.propose(&proposal("p1", &[blur(&c1)])).unwrap();
    sess.propose(&proposal("p2", &[blur(&c3)])).unwrap();
    let path = json!({"pending": "p2", "placeholder": "$f", "param": "radius"});
    let set = json!({"op": "param.set", "item": c3, "path": path, "value": 5.0});
    sess.propose(&proposal("p3", &[set])).unwrap();
    s.foreign("f1", vec![trim(&c3, -1)]);
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    let changed = json!("CHANGED_SINCE_SEEN");
    let expect = [
        ("p2".to_string(), changed, Value::Null),
        ("p3".to_string(), Value::Null, json!("p2")),
    ];
    assert_eq!(drops_of(&ev), expect, "{ev}");
    assert_eq!(states(&sess), json!([["p1", "queued"]]));
    drain(&mut sess, &mut s);
    assert_converged(&sess, &s);
}

/// Review fix (#599): a window longer than `SEEN_WINDOW_MAX` records is refused `SEEN_TOO_OLD`
/// by the store whoever wrote them, the user's own second device too; the client drops it alike
/// (and not one record earlier).
#[test]
fn too_old_window_drops_as_the_store() {
    use fin_core::rebase::SEEN_WINDOW_MAX;
    let mut s = server();
    let mut sess = stamped(&s);
    let mut twin = stamped(&s);
    twin.set_seen_judgment(false);
    let (c1, c3) = (s.id("c1"), s.id("c3"));
    for x in [&mut sess, &mut twin] {
        x.propose(&proposal("p1", &[blur(&c1)])).unwrap();
    }
    for n in 0..SEEN_WINDOW_MAX {
        let by = if n % 2 == 0 { 1 } else { -1 };
        s.try_foreign_as("test", &format!("f{n}"), vec![trim(&c3, by)])
            .unwrap();
    }
    catch_up(&mut sess, &s);
    assert_eq!(drops_of(&events(&mut sess)), []);
    s.try_foreign_as("test", "last", vec![trim(&c3, 1)])
        .unwrap();
    catch_up(&mut sess, &s);
    catch_up(&mut twin, &s);
    let ev = events(&mut sess);
    let old = json!("SEEN_TOO_OLD");
    assert_eq!(
        drops_of(&ev),
        [("p1".into(), old.clone(), Value::Null)],
        "{ev}"
    );
    let e = try_send(&mut twin, &mut s, "p1").expect_err("refused by the store");
    let refused = serde_json::to_value(&e).unwrap();
    assert_eq!(reason(&refused), &old, "{refused}");
    let dropped = &ev
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["type"] == "dropped")
        .unwrap()["error"];
    assert_eq!(dropped["details"]["seen"], refused["details"]["seen"]);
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

/// #599: a held queue (the sent tx's prediction failed under the measurer) that a new measurer
/// predicts again is drawn again, each tx reported `rebased` once; its record then resolves it.
/// Beyond `new_measurer_recomputes_the_queue`: the events (each `rebased` once, none dropped),
/// the successor's drawn span, and the resolve after.
#[test]
fn remeasure_releases_a_held_queue() {
    let (mut s, mut sess, _) = held();
    sess.take_events();
    sess.set_measurer(None);
    assert_eq!(states(&sess), json!([["p1", "sent"], ["p2", "queued"]]));
    let ev = events(&mut sess);
    assert_eq!(of_type(&ev, "rebased"), ["p1", "p2"], "{ev}");
    assert_eq!(of_type(&ev, "dropped"), Vec::<String>::new(), "{ev}");
    assert!(sess.sent_prediction().is_some());
    assert_eq!(pending_span(&sess, "p2", "$c"), span("12", "1"));
    catch_up(&mut sess, &s);
    assert_eq!(of_type(&events(&mut sess), "resolved"), ["p1"]);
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

/// What happens between T1 (a pending insert of a key at 1 s) and T2 (a later time-form set or
/// remove at 1 s), #623.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Then {
    /// T1 commits as predicted.
    Commits,
    /// Once T1 committed, another author edits, moves or removes its key before T2 lands.
    Edits,
    Moves,
    Removes,
}

/// The radius path of the blur committed on `c2`.
fn radius(s: &Server) -> String {
    let fx = s.head().timelines[0].tracks[0].items[1].common.effects[0]
        .id
        .clone();
    format!("effects.{fx}.radius")
}

/// A server whose `c2` has a committed blur.
fn blurred() -> Server {
    let mut s = server();
    let add = json!({"op": "effect.add", "item": s.id("c2"), "id": "$f", "kind": "blur"});
    s.foreign("f0", vec![serde_json::from_value(add).unwrap()]);
    s
}

fn t1(s: &Server) -> Value {
    json!({"op": "keyframe.set", "item": s.id("c2"), "path": radius(s), "at": "1",
        "value": 2.0, "interp": {"type": "linear"}})
}

/// T2: a time-form set (`remove`: a remove) of the key at 1 s.
fn t2(s: &Server, remove: bool) -> Value {
    if remove {
        json!({"op": "keyframe.remove", "item": s.id("c2"), "path": radius(s), "at": "1"})
    } else {
        json!({"op": "keyframe.set", "item": s.id("c2"), "path": radius(s), "at": "1",
            "value": 7.0, "interp": {"type": "linear"}})
    }
}

/// Another author's edit of the key `key` (T1's, committed).
fn foreign_on(s: &mut Server, then: Then, key: &str) {
    let (item, path) = (s.id("c2"), radius(s));
    let o = match then {
        Then::Commits => return,
        Then::Edits => json!({"op": "keyframe.set", "item": item, "path": path, "key": key,
            "value": 3.0, "interp": {"type": "linear"}}),
        Then::Moves => json!({"op": "keyframe.set", "item": item, "path": path, "key": key,
            "at": "2", "value": 2.0, "interp": {"type": "linear"}}),
        Then::Removes => json!({"op": "keyframe.remove", "item": item, "path": path, "key": key}),
    };
    s.foreign("g1", vec![serde_json::from_value(o).unwrap()]);
}

/// Sends what is pending, in order, until nothing is: a refusal is rejected. The drops, as
/// `of_type` gives them, with their error codes.
fn settle(sess: &mut Session, s: &mut Server) -> Vec<(String, String)> {
    let mut dropped = Vec::new();
    let mut take = |sess: &mut Session| {
        let ev = events(sess);
        for e in ev
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["type"] == "dropped")
        {
            let mut who = e["txId"].as_str().unwrap().to_string();
            if let Some(b) = e["because"].as_str() {
                who = format!("{who}<{b}");
            }
            dropped.push((who, e["error"]["code"].as_str().unwrap().to_string()));
        }
    };
    catch_up(sess, s);
    take(sess);
    while let Some(row) = sess.pending().first().cloned() {
        if let Err(e) = try_send(sess, s, &row.tx_id) {
            sess.reject(&row.tx_id, e).unwrap();
        }
        catch_up(sess, s);
        take(sess);
    }
    assert_converged(sess, s);
    dropped
}

/// The head, its store-minted ids made comparable across servers (the device tag only as an
/// id's suffix: a random tag can occur in other text, such as the asset's fingerprint).
fn shape(s: &Server) -> String {
    let mut head = s.head();
    head.id = String::new();
    // Only the tag as an id suffix (`Server::id`): a bare 4-letter tag can occur inside a
    // key (`eyfr` in `keyframes`), which only one of the two servers would rewrite.
    serde_json::to_string(&head)
        .unwrap()
        .replace(&format!("_{}", s.tag), "_TAG")
}

/// T1 then T2 under `then`; with `queued`, T2 is proposed while T1 is pending, else once T1
/// committed (the control). The head and the drops.
fn bind_once(remove: bool, then: Then, queued: bool) -> (String, Vec<(String, String)>) {
    let mut s = blurred();
    let mut sess = session(&s);
    sess.propose(&proposal("p1", &[t1(&s)])).unwrap();
    if queued {
        sess.propose(&proposal("p2", &[t2(&s, remove)])).unwrap();
    }
    let c = send(&mut sess, &mut s, "p1");
    if !queued {
        catch_up(&mut sess, &s);
        sess.propose(&proposal("p2", &[t2(&s, remove)])).unwrap();
    }
    foreign_on(&mut s, then, &c.bindings["$kf0"]);
    let dropped = settle(&mut sess, &mut s);
    (shape(&s), dropped)
}

/// A time-form op is bound once, in the frame its author wrote it over (#623): T2 proposed
/// over T1 pending ends as T2 proposed over T1 committed, whatever happens to T1's key.
#[test]
fn time_form_binds_once_over_pending_key() {
    for remove in [false, true] {
        for then in [Then::Commits, Then::Edits, Then::Moves, Then::Removes] {
            let control = bind_once(remove, then, false);
            let queued = bind_once(remove, then, true);
            assert_eq!(queued, control, "remove: {remove}, {then:?}");
            let refused = control.1.iter().any(|(_, code)| code == "KEYFRAME_EXISTS");
            assert!(!refused, "remove: {remove}, {then:?}: {:?}", control.1);
            if then == Then::Commits {
                assert_eq!(control.1, Vec::<(String, String)>::new());
            }
        }
    }
}

/// When T1 is lost (refused by the server, or withdrawn), T2 bound to its key is dropped
/// because of it, never refused as a second insert at the time (#623).
#[test]
fn time_form_bound_to_lost_key_drops_because() {
    for remove in [false, true] {
        // Refused: another author keyed 1 s first.
        let mut s = blurred();
        let mut sess = session(&s);
        sess.propose(&proposal("p1", &[t1(&s)])).unwrap();
        sess.propose(&proposal("p2", &[t2(&s, remove)])).unwrap();
        let form = sess.mark_sent("p1").unwrap();
        let mut theirs = t1(&s);
        theirs["value"] = 9.0.into();
        s.foreign("g1", vec![serde_json::from_value(theirs).unwrap()]);
        let before = shape(&s);
        let e = s.store.commit(form.tx).map_err(core).unwrap_err();
        assert_eq!(e.code, "CONFLICT", "{e:?}");
        sess.reject("p1", e).unwrap();
        let dropped = settle(&mut sess, &mut s);
        let who: Vec<&str> = dropped.iter().map(|(w, _)| w.as_str()).collect();
        assert_eq!(who, ["p1", "p2<p1"], "remove: {remove}: {dropped:?}");
        assert_eq!(dropped[1].1, "NOT_FOUND", "remove: {remove}");
        assert_eq!(shape(&s), before, "their key stands as they set it");

        // Withdrawn before it was sent.
        let mut s = blurred();
        let mut sess = session(&s);
        let before = shape(&s);
        sess.propose(&proposal("p1", &[t1(&s)])).unwrap();
        sess.propose(&proposal("p2", &[t2(&s, remove)])).unwrap();
        sess.withdraw("p1").unwrap();
        let dropped = settle(&mut sess, &mut s);
        assert_eq!(
            dropped,
            [("p2<p1".to_string(), "NOT_FOUND".to_string())],
            "remove: {remove}"
        );
        assert_eq!(shape(&s), before);
    }
}
