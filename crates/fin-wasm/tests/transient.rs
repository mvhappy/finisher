//! Transient overlays in the client's core (#321, arch D50, Task 6): a drag's candidate ops,
//! drawn over the pending queue by every frame and never sent, queued or reported.
//!
//! fin-store stands in for the server, as in `tests/pending_rebase.rs`.
#![cfg(not(target_arch = "wasm32"))]

mod pending_support;

use fin_core::InsertMode;
use fin_wasm::core::session::{Session, plan_hash, state_hash};
use fin_wasm::core::transient::{TRANSIENT_MAX, TRANSIENT_MAX_BYTES, TRANSIENT_MAX_OPS};
use pending_support::*;
use serde_json::{Value, json};

/// The ops of an overlay as `setTransient` takes them: a JSON array.
fn ops(ops: &[Value]) -> String {
    Value::Array(ops.to_vec()).to_string()
}

/// What a frame shows at 7 s, and the timeline's end: changed by any edit of `c2` or `c3`.
fn looks(sess: &Session) -> (String, String) {
    let frame = plan_hash(&sess.frame("tl1", secs(7)).unwrap());
    let end = sess.timeline("tl1").unwrap().end.to_string();
    (frame, end)
}

/// Everything an overlay must leave as it was: the queue, the events, both state hashes and the
/// send form of the head of the queue.
fn trace(sess: &mut Session) -> (Value, Value, String, String, Option<String>) {
    let head = sess.pending().first().map(|r| r.tx_id.clone());
    let form = head.map(|t| serde_json::to_string(&sess.send_form(&t).unwrap()).unwrap());
    (
        states(sess),
        events(sess),
        state_hash(sess.project()),
        sess.speculative_hash(),
        form,
    )
}

fn drawn_spans(sess: &Session) -> Vec<(String, String, String)> {
    spans(sess.drawn(), "t1")
}

fn span(id: &str, start: &str, dur: &str) -> (String, String, String) {
    (id.into(), start.into(), dur.into())
}

#[test]
fn transient_draws_and_leaves_no_trace() {
    let s = server();
    let mut sess = session(&s);
    let c1 = s.id("c1");
    sess.propose(&proposal("p1", &[op(trim(&c1, -1))])).unwrap();
    let before = trace(&mut sess);
    let looked = looks(&sess);
    assert!(std::ptr::eq(sess.drawn(), sess.speculative()));

    let c2 = s.id("c2");
    sess.set_transient("self", &ops(&[op(trim(&c2, -2))]))
        .unwrap();
    assert_ne!(looks(&sess), looked, "the overlay is drawn");
    assert_eq!(audio_hash(&sess), {
        let mut fresh = session(&s);
        fresh
            .propose(&proposal("p1", &[op(trim(&c1, -1))]))
            .unwrap();
        fresh
            .propose(&proposal("p2", &[op(trim(&c2, -2))]))
            .unwrap();
        audio_hash(&fresh)
    });
    assert_eq!(trace(&mut sess), before, "nothing but frames sees it");

    sess.clear_transient("self");
    assert_eq!(looks(&sess), looked);
    assert_eq!(trace(&mut sess), before);
    assert!(std::ptr::eq(sess.drawn(), sess.speculative()));
    // Clearing what is not there changes nothing.
    sess.clear_transient("self");
    assert_eq!(trace(&mut sess), before);
}

fn audio_hash(sess: &Session) -> String {
    plan_hash(&sess.audio("tl1", secs(0), secs(12)).unwrap())
}

#[test]
fn transient_replaced_not_stacked() {
    let s = server();
    let mut sess = session(&s);
    let c2 = s.id("c2");
    sess.set_transient("self", &ops(&[op(trim(&c2, -1))]))
        .unwrap();
    sess.set_transient("self", &ops(&[op(trim(&c2, -2))]))
        .unwrap();
    let (c1, c3) = (s.id("c1"), s.id("c3"));
    assert_eq!(
        drawn_spans(&sess),
        [
            span(&c1, "0", "4"),
            span(&c2, "4", "2"),
            span(&c3, "6", "4")
        ]
    );
}

#[test]
fn invalid_transient_is_not_drawn() {
    let s = server();
    let mut sess = session(&s);
    let looked = looks(&sess);
    sess.set_transient("self", &ops(&[op(trim("nothing", -1))]))
        .unwrap();
    assert_eq!(looks(&sess), looked);
    assert!(std::ptr::eq(sess.drawn(), sess.speculative()));
    assert_eq!(events(&mut sess), json!([]));
}

/// One that fails is skipped; the others still apply.
#[test]
fn invalid_transient_skipped_others_drawn() {
    let s = server();
    let mut sess = session(&s);
    let c2 = s.id("c2");
    sess.set_transient("a", &ops(&[op(trim("nothing", -1))]))
        .unwrap();
    sess.set_transient("b", &ops(&[op(delete(&c2))])).unwrap();
    let (c1, c3) = (s.id("c1"), s.id("c3"));
    assert_eq!(
        drawn_spans(&sess),
        [span(&c1, "0", "4"), span(&c3, "4", "4")]
    );
}

/// Overlays apply in key order, each over the one before.
#[test]
fn transients_apply_in_key_order() {
    let s = server();
    let mut sess = session(&s);
    let (a1, c1, c2, c3) = (s.id("a1"), s.id("c1"), s.id("c2"), s.id("c3"));
    let insert = op(clip_on(&a1, "$x", "t1", 3, 2, InsertMode::Overwrite));
    // Set in the other order: "b" first.
    sess.set_transient("b", &ops(&[op(delete(&c2))])).unwrap();
    sess.set_transient("a", &ops(&[insert])).unwrap();
    let got = drawn_spans(&sess);
    // "a" (the overwrite) then "b" (the ripple delete of c2's remaining 3 s).
    assert_eq!(got[0], span(&c1, "0", "3"));
    assert_eq!(got[1].1, "3");
    assert_eq!(got[2], span(&c3, "5", "4"));
    assert_eq!(got.len(), 3);
}

#[test]
fn transient_bounds_refused() {
    let s = server();
    let mut sess = session(&s);
    let c2 = s.id("c2");
    let one = ops(&[op(trim(&c2, -1))]);
    for k in 0..TRANSIENT_MAX {
        sess.set_transient(&format!("k{k}"), &one).unwrap();
    }
    let drawn = drawn_spans(&sess);
    let full = |e: fin_core::CoreError, what: &str, limit: usize| {
        let code = if what == "overlays" {
            "PENDING_FULL"
        } else {
            "TRANSIENT_TOO_LARGE"
        };
        assert_eq!(e.code, code, "{e:?}");
        assert_eq!(e.details["what"], what, "{e:?}");
        assert_eq!(e.details["limit"], limit, "{e:?}");
    };
    let e = sess.set_transient("k9", &one).unwrap_err();
    full(e, "overlays", TRANSIENT_MAX);
    // Replacing one of the eight is not a ninth.
    sess.set_transient("k0", &ops(&[op(trim(&c2, -2))]))
        .unwrap();
    sess.set_transient("k0", &one).unwrap();
    assert_eq!(drawn_spans(&sess), drawn);

    let many = vec![op(trim(&c2, -1)); TRANSIENT_MAX_OPS + 1];
    full(
        sess.set_transient("k0", &ops(&many)).unwrap_err(),
        "ops",
        TRANSIENT_MAX_OPS,
    );
    // The bytes as passed: whitespace counts, and nothing is parsed past the bound.
    let padded = format!("{one}{}", " ".repeat(TRANSIENT_MAX_BYTES));
    full(
        sess.set_transient("k0", &padded).unwrap_err(),
        "bytes",
        TRANSIENT_MAX_BYTES,
    );
    let e = sess
        .set_transient("k0", &"[".repeat(TRANSIENT_MAX_BYTES + 1))
        .unwrap_err();
    assert_eq!(e.code, "TRANSIENT_TOO_LARGE", "{e:?}");
    // Malformed: as a malformed proposal is.
    let e = sess.set_transient("k0", "{\"op\": 1").unwrap_err();
    assert_eq!(e.code, "INVALID_FORMAT", "{e:?}");
    let e = sess
        .set_transient("k0", r#"[{"op": "no.such"}]"#)
        .unwrap_err();
    assert_eq!(e.code, "INVALID_FORMAT", "{e:?}");
    let e = sess.set_transient("", &one).unwrap_err();
    assert_eq!(e.code, "INVALID_FORMAT", "{e:?}");
    // Every refusal left "k0" as it was.
    assert_eq!(drawn_spans(&sess), drawn);
}

/// An overlay names a pending entity as a proposal does, and a bare speculative id is refused;
/// once the tx resolves the overlay names its real id.
#[test]
fn transient_names_pending_entity() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    let p = sess
        .propose(&proposal("p1", &[op(clip(&a1, "$n", 12, 4))]))
        .unwrap();
    let n = p.bindings["$n"].clone();
    let e = sess
        .set_transient("self", &ops(&[op(trim(&n, -1))]))
        .unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST", "{e:?}");

    let drag = ops(&[naming(op(trim("x", -1)), "item", "p1", "$n")]);
    sess.set_transient("self", &drag).unwrap();
    let last = |sess: &Session| drawn_spans(sess).last().unwrap().clone();
    assert_eq!(last(&sess), span(&n, "12", "3"));

    send(&mut sess, &mut s, "p1");
    catch_up(&mut sess, &s);
    let real = s.id("c4");
    assert_eq!(sess.pending(), []);
    assert_eq!(last(&sess), span(&real, "12", "3"), "drawn over its record");
}

/// A withdrawn tx takes the overlay that names it off the picture, with no error.
#[test]
fn transient_on_withdrawn_entity_not_drawn() {
    let s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$n", 12, 4))]))
        .unwrap();
    let drag = ops(&[naming(op(trim("x", -1)), "item", "p1", "$n")]);
    sess.set_transient("self", &drag).unwrap();
    assert_ne!(drawn_spans(&sess), spans(sess.speculative(), "t1"));
    sess.withdraw("p1").unwrap();
    assert!(std::ptr::eq(sess.drawn(), sess.speculative()));
}

/// After a foreign record the overlay is drawn over the new state, never over the old one; one
/// the record makes invalid is not drawn until it is valid again.
#[test]
fn transient_follows_foreign_commit() {
    let mut s = server();
    let mut sess = session(&s);
    let (a1, c1, c2, c3) = (s.id("a1"), s.id("c1"), s.id("c2"), s.id("c3"));
    sess.set_transient("self", &ops(&[op(trim(&c2, -2))]))
        .unwrap();
    s.foreign("f1", vec![clip(&a1, "$z", 0, 1)]);
    catch_up(&mut sess, &s);
    let z = s.id("c4");
    assert_eq!(
        drawn_spans(&sess),
        [
            span(&z, "0", "1"),
            span(&c1, "1", "4"),
            span(&c2, "5", "2"),
            span(&c3, "7", "4"),
        ]
    );

    s.foreign("f2", vec![delete(&c2)]);
    catch_up(&mut sess, &s);
    assert!(std::ptr::eq(sess.drawn(), sess.speculative()), "c2 is gone");
    sess.set_transient("self", &ops(&[op(trim(&c3, -2))]))
        .unwrap();
    assert_eq!(drawn_spans(&sess).last().unwrap(), &span(&c3, "5", "2"));
}

/// A propose and a re-measure redraw the overlay over the new queue.
#[test]
fn transient_redrawn_over_new_queue() {
    let s = server();
    let mut sess = session(&s);
    let (c1, c2, c3) = (s.id("c1"), s.id("c2"), s.id("c3"));
    sess.set_transient("self", &ops(&[op(trim(&c3, -2))]))
        .unwrap();
    sess.propose(&proposal("p1", &[op(delete(&c2))])).unwrap();
    assert_eq!(
        drawn_spans(&sess),
        [span(&c1, "0", "4"), span(&c3, "4", "2")]
    );
    sess.set_measurer(Some(Box::new(measurer())));
    assert_eq!(
        drawn_spans(&sess),
        [span(&c1, "0", "4"), span(&c3, "4", "2")]
    );
    assert_eq!(sess.pending().len(), 1);
}

/// `"self"` is drawn last, over the others' overlays (in key order): "z" sorts after it.
#[test]
fn transient_self_drawn_last() {
    let s = server();
    let mut sess = session(&s);
    let (a1, c1, c2, c3) = (s.id("a1"), s.id("c1"), s.id("c2"), s.id("c3"));
    let insert = op(clip_on(&a1, "$x", "t1", 3, 2, InsertMode::Overwrite));
    sess.set_transient("self", &ops(&[insert])).unwrap();
    sess.set_transient("z", &ops(&[op(delete(&c2))])).unwrap();
    let got = drawn_spans(&sess);
    // "z" (the ripple delete of c2) then "self" (the overwrite, cutting c3 at 5 s).
    assert_eq!(got[0], span(&c1, "0", "3"));
    assert_eq!(got[1].1, "3");
    assert_eq!(got[2], span(&c3, "5", "3"));
    assert_eq!(got.len(), 3);
}

/// What is sent is the same with and without an overlay.
#[test]
fn transient_never_in_send_form() {
    let s = server();
    let (a1, c2) = (s.id("a1"), s.id("c2"));
    let p1 = proposal("p1", &[op(clip(&a1, "$n", 12, 4))]);
    let mut plain = session(&s);
    let mut drag = session(&s);
    plain.propose(&p1).unwrap();
    drag.propose(&p1).unwrap();
    drag.set_transient("self", &ops(&[op(trim(&c2, -1))]))
        .unwrap();
    let json = |f| serde_json::to_string(&f).unwrap();
    assert_eq!(
        json(drag.send_form("p1").unwrap()),
        json(plain.send_form("p1").unwrap())
    );
    assert_eq!(
        json(drag.mark_sent("p1").unwrap()),
        json(plain.mark_sent("p1").unwrap())
    );
}

/// After `mark_sent` the overlay is drawn over the sent prediction; after `reject` the
/// entity it names is gone and it is not drawn.
#[test]
fn transient_redrawn_after_mark_sent_and_reject() {
    let s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    let n = sess
        .propose(&proposal("p1", &[op(clip(&a1, "$n", 12, 4))]))
        .unwrap()
        .bindings["$n"]
        .clone();
    let drag = ops(&[naming(op(trim("x", -1)), "item", "p1", "$n")]);
    sess.set_transient("self", &drag).unwrap();
    sess.mark_sent("p1").unwrap();
    let n = sess.pending_bindings("p1").map_or(n, |b| b["$n"].clone());
    assert_eq!(drawn_spans(&sess).last().unwrap(), &span(&n, "12", "3"));
    let refusal = fin_core::CoreError::new("POLICY_DENIED", "refused");
    sess.reject("p1", refusal).unwrap();
    assert_eq!(sess.pending(), []);
    assert!(std::ptr::eq(sess.drawn(), sess.speculative()));
}

/// A queued tx whose own record arrives before it is marked sent (another connection sent it):
/// the overlay names its real ids from then on.
#[test]
fn transient_follows_queued_txs_own_record() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$n", 12, 4))]))
        .unwrap();
    let drag = ops(&[naming(op(trim("x", -1)), "item", "p1", "$n")]);
    sess.set_transient("self", &drag).unwrap();
    commit_form(&mut s, sess.send_form("p1").unwrap()).unwrap();
    catch_up(&mut sess, &s);
    assert_eq!(of_type(&events(&mut sess), "resolved"), ["p1"]);
    let real = s.id("c4");
    assert_eq!(drawn_spans(&sess).last().unwrap(), &span(&real, "12", "3"));
}

/// The path form is rewritten to the effect's real id once its tx resolves.
#[test]
fn transient_path_ref_rewritten_after_resolution() {
    let mut s = server();
    let mut sess = session(&s);
    let c2 = s.id("c2");
    let add = json!({"op": "effect.add", "item": c2, "id": "$f", "kind": "blur"});
    sess.propose(&proposal("p1", &[add])).unwrap();
    let path = json!({"pending": "p1", "placeholder": "$f", "param": "radius"});
    let set = json!({"op": "param.set", "item": c2, "path": path, "value": 5.0});
    sess.set_transient("self", &ops(&[set])).unwrap();
    assert!(!std::ptr::eq(sess.drawn(), sess.speculative()));
    let c = send(&mut sess, &mut s, "p1");
    catch_up(&mut sess, &s);
    assert_eq!(sess.pending(), []);
    // The overlay as it would be written against the head.
    let mut fresh = session(&s);
    let real = format!("effects.{}.radius", c.bindings["$f"]);
    let set = json!({"op": "param.set", "item": c2, "path": real, "value": 5.0});
    fresh.propose(&proposal("q1", &[set])).unwrap();
    assert_eq!(sess.drawn(), fresh.speculative());
}

/// At set time: a reference to a tx that resolved is written as its real ids (events taken or
/// not); a placeholder a drawn or resolved tx does not bind is refused; a tx unknown now is let
/// through, every op still checked.
#[test]
fn transient_references_checked_when_set() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$n", 12, 4))]))
        .unwrap();
    let missing = ops(&[naming(op(trim("x", -1)), "item", "p1", "$nope")]);
    let e = sess.set_transient("self", &missing).unwrap_err();
    assert_eq!(e.code, "NOT_FOUND", "{e:?}");

    send(&mut sess, &mut s, "p1");
    catch_up(&mut sess, &s);
    let real = s.id("c4");
    let drag = ops(&[naming(op(trim("x", -1)), "item", "p1", "$n")]);
    sess.set_transient("self", &drag).unwrap();
    assert_eq!(drawn_spans(&sess).last().unwrap(), &span(&real, "12", "3"));
    events(&mut sess);
    sess.clear_transient("self");
    sess.set_transient("self", &drag).unwrap();
    assert_eq!(drawn_spans(&sess).last().unwrap(), &span(&real, "12", "3"));
    let e = sess.set_transient("k", &missing).unwrap_err();
    assert_eq!(e.code, "NOT_FOUND", "{e:?}");

    // Unknown now: kept, not drawn; but every other op is still checked.
    let unknown = naming(op(trim("x", -1)), "item", "p9", "$n");
    sess.set_transient("k", &ops(std::slice::from_ref(&unknown)))
        .unwrap();
    assert_eq!(drawn_spans(&sess).len(), 4);
    let bad = json!({"op": "item.trim", "item": "x"});
    let e = sess
        .set_transient("k", &ops(&[unknown.clone(), bad]))
        .unwrap_err();
    assert_eq!(e.code, "INVALID_FORMAT", "{e:?}");
    let misplaced = naming(op(trim("x", -1)), "edge", "p9", "$n");
    let e = sess
        .set_transient("k", &ops(&[unknown, misplaced]))
        .unwrap_err();
    assert_eq!(e.code, "INVALID_FORMAT", "{e:?}");
}
