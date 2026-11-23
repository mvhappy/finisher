//! Pending transactions in the client's core (#321, arch D50, Task 3): an edit made in the client
//! is applied to a speculative copy over the committed state at once, drawn by every frame, and
//! replaced by its own record when that comes back on `ops.subscribe`.
//!
//! fin-store stands in for the server (as `tests/session.rs` does): a send form is committed with
//! `Store::commit`, and the items it then streams are applied to the session.
#![cfg(not(target_arch = "wasm32"))]

use fin_core::eval::eval_frame;
use fin_core::{
    ApplyMode, AssetAdd, CommittedTx, Edge, InsertMode, ItemBody, ItemInsert, ItemTrim, MemIds, Op,
    Project, Rational, SCHEMA_VERSION, TrimMode, Tx, VideoInfo, apply_tx_mode,
};
use fin_store::{MAIN, Store};
use fin_wasm::core::session::{Session, plan_hash, state_hash};
use serde_json::{Value, json};

const GENERATION: &str = r#"{"incarnation":"01jxyz","n":0}"#;

fn secs(n: i64) -> Rational {
    Rational::from_int(n)
}

/// The server: a store whose `main` holds an asset and three 4 s clips, `c1` [0, 4), `c2`
/// [4, 8) and `c3` [8, 12), at rev 2.
struct Server {
    _tmp: tempfile::TempDir,
    store: Store,
    tag: String,
}

impl Server {
    /// A store-minted id: `base` with the store's device tag.
    fn id(&self, base: &str) -> String {
        format!("{base}_{}", self.tag)
    }

    /// Commits `ops` as another author's tx at the head.
    fn foreign(&mut self, tx_id: &str, ops: Vec<Op>) {
        let base_rev = self.store.head(MAIN);
        self.store
            .commit(Tx {
                tx_id: tx_id.into(),
                author: "other".into(),
                branch: MAIN.into(),
                base_rev,
                schema_version: SCHEMA_VERSION,
                args_hash: None,
                via: None,
                ops,
            })
            .unwrap_or_else(|e| panic!("{tx_id}: {e:?}"));
    }

    fn head(&self) -> Project {
        self.store.snapshot(MAIN).unwrap().1
    }
}

fn server() -> Server {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::create(
        &tmp.path().join("server-data"),
        &tmp.path().join("p"),
        "Demo",
        secs(30),
        None,
    )
    .unwrap();
    let mut s = Server {
        _tmp: tmp,
        store,
        tag: String::new(),
    };
    let video = VideoInfo::coded(1920, 1080, secs(30));
    let asset = AssetAdd::media("$a", "/media/a.mov", secs(600), Some(video), None, "fp");
    s.foreign("x01", vec![asset.into()]);
    s.tag = s.store.namespace().map_or_else(
        || fin_core::ids::device_tag(s.store.project_id(), s.store.server_id(), 0),
        |(_, t)| t,
    );
    let a1 = s.id("a1");
    s.foreign(
        "x02",
        vec![
            clip(&a1, "$c", 0, 4),
            clip(&a1, "$d", 4, 4),
            clip(&a1, "$e", 8, 4),
        ],
    );
    assert_eq!(s.store.head(MAIN), 2);
    s
}

/// A ripple insert of a clip of `asset` on `t1`.
fn clip(asset: &str, id: &str, at: i64, dur: i64) -> Op {
    ItemInsert {
        id: id.into(),
        track: "t1".into(),
        at: secs(at),
        duration: secs(dur),
        mode: InsertMode::Ripple,
        body: ItemBody::Clip {
            asset: asset.into(),
            source_in: secs(0),
            speed: secs(1),
        },
    }
    .into()
}

/// A ripple trim of `item`'s end by `by` seconds.
fn trim(item: &str, by: i64) -> Op {
    ItemTrim {
        item: item.into(),
        edge: Edge::End,
        delta: secs(by),
        mode: TrimMode::Ripple,
        alone: false,
    }
    .into()
}

fn op(o: Op) -> Value {
    serde_json::to_value(o).unwrap()
}

/// `op` with its `field` naming the entity `placeholder` of the pending tx `tx_id`.
fn naming(mut op: Value, field: &str, tx_id: &str, placeholder: &str) -> Value {
    op[field] = json!({ "pending": tx_id, "placeholder": placeholder });
    op
}

/// What the client proposes: a tx without `baseRev` or `argsHash` (the core's).
fn proposal(tx_id: &str, ops: &[Value]) -> String {
    json!({
        "txId": tx_id,
        "author": "test",
        "branch": MAIN,
        "schemaVersion": SCHEMA_VERSION,
        "ops": ops,
    })
    .to_string()
}

/// The session of the server's head, with a generation.
fn session(s: &Server) -> Session {
    let (rev, project) = s.store.snapshot(MAIN).unwrap();
    let json = serde_json::to_string(&project).unwrap();
    Session::from_snapshot(&json, rev, Some(GENERATION)).unwrap()
}

/// Applies every item the server committed after the session's rev.
fn catch_up(sess: &mut Session, s: &Server) {
    let items: Vec<CommittedTx> = s.store.ops_since(MAIN, sess.rev()).unwrap();
    for c in items {
        let rev = sess.apply(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(rev, c.rev);
    }
}

/// Sends `tx_id` as the sender would: marks it sent and has the server commit the form
/// `mark_sent` returned.
fn send(sess: &mut Session, s: &mut Server, tx_id: &str) {
    let form = sess.mark_sent(tx_id).unwrap();
    s.store
        .commit(form.tx)
        .unwrap_or_else(|e| panic!("{tx_id}: {e:?}"));
}

/// `tx`'s ops applied to `p` as the core applies a pending tx, for an independent expectation.
fn predicted(p: &Project, ops: Vec<Op>) -> Project {
    let tx = Tx {
        tx_id: "expect".into(),
        author: "test".into(),
        branch: MAIN.into(),
        base_rev: 0,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        ops,
    };
    apply_tx_mode(p, &tx, &mut MemIds::after(p), ApplyMode::Client)
        .unwrap()
        .project
}

fn events(sess: &mut Session) -> Value {
    serde_json::to_value(sess.take_events()).unwrap()
}

fn states(sess: &Session) -> Value {
    let rows = serde_json::to_value(sess.pending()).unwrap();
    rows.as_array()
        .unwrap()
        .iter()
        .map(|r| json!([r["txId"], r["state"]]))
        .collect()
}

/// The duration of item `id`, as its JSON holds it.
fn duration(p: &Project, id: &str) -> Value {
    let v = serde_json::to_value(p).unwrap();
    let tracks = v["timelines"].as_array().unwrap().iter();
    let items = tracks.flat_map(|tl| tl["tracks"].as_array().unwrap().iter());
    items
        .flat_map(|tr| tr["items"].as_array().unwrap().iter())
        .find(|i| i["id"] == id)
        .map(|i| i["duration"].clone())
        .unwrap_or_else(|| panic!("no item {id}"))
}

fn frame_hash(p: &Project, t: i64) -> String {
    plan_hash(&eval_frame(p, "tl1", secs(t), None).unwrap())
}

#[test]
fn propose_shows_in_frames_not_in_state_hash() {
    let s = server();
    let mut sess = session(&s);
    let committed = sess.project().clone();
    let a1 = s.id("a1");
    let out = sess
        .propose(&proposal("p1", &[op(clip(&a1, "$c", 12, 2))]))
        .unwrap();
    assert_eq!(
        serde_json::to_value(&out).unwrap(),
        json!({"txId": "p1", "bindings": {"$c": "c4"}}),
        "a speculative id is a bare MemIds id"
    );
    assert_eq!(states(&sess), json!([["p1", "queued"]]));

    let want = predicted(&committed, vec![clip(&a1, "$c", 12, 2)]);
    assert_eq!(sess.speculative(), &want);
    assert_eq!(sess.speculative_hash(), state_hash(&want));
    // Frames draw the pending clip; the state hash stays the committed one (the D49 run).
    assert_eq!(
        plan_hash(&sess.frame("tl1", secs(13)).unwrap()),
        frame_hash(&want, 13)
    );
    assert_ne!(frame_hash(&want, 13), frame_hash(&committed, 13));
    assert_eq!(state_hash(sess.project()), state_hash(&committed));
    assert_ne!(sess.speculative_hash(), state_hash(sess.project()));
    assert_eq!(sess.rev(), 2);
}

#[test]
fn empty_queue_hashes_equal() {
    let s = server();
    let mut sess = session(&s);
    assert_eq!(sess.speculative_hash(), state_hash(sess.project()));
    // With nothing pending the speculative state is the committed one, not a copy.
    assert!(std::ptr::eq(sess.speculative(), sess.project()));
    sess.propose(&proposal("p1", &[op(clip(&s.id("a1"), "$c", 12, 2))]))
        .unwrap();
    assert_ne!(sess.speculative_hash(), state_hash(sess.project()));
    sess.withdraw("p1").unwrap();
    assert_eq!(sess.speculative_hash(), state_hash(sess.project()));
    assert!(std::ptr::eq(sess.speculative(), sess.project()));
    assert_eq!(states(&sess), json!([]));
}

#[test]
fn own_commit_resolves_with_real_ids() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 12, 2))]))
        .unwrap();
    send(&mut sess, &mut s, "p1");
    assert_eq!(states(&sess), json!([["p1", "sent"]]));
    catch_up(&mut sess, &s);
    assert_eq!(
        events(&mut sess),
        json!([{"type": "resolved", "txId": "p1", "rev": 3, "bindings": {"$c": s.id("c4")}}])
    );
    assert_eq!(states(&sess), json!([]));
    let head = s.head();
    assert_eq!(sess.project(), &head);
    assert_eq!(sess.speculative_hash(), state_hash(&head));
    assert!(std::ptr::eq(sess.speculative(), sess.project()));
    assert_eq!(sess.pending_bindings("p1"), None);
}

#[test]
fn own_commit_differing_from_prediction_wins() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 12, 2))]))
        .unwrap();
    sess.mark_sent("p1").unwrap();
    // The server commits something else under the same txId (it decides, whatever was drawn).
    s.store
        .commit(Tx {
            tx_id: "p1".into(),
            author: "test".into(),
            branch: MAIN.into(),
            base_rev: 2,
            schema_version: SCHEMA_VERSION,
            args_hash: None,
            via: None,
            ops: vec![clip(&a1, "$c", 20, 3)],
        })
        .unwrap();
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    assert_eq!(ev[0]["type"], "resolved");
    assert_eq!(ev[0]["bindings"], json!({"$c": s.id("c4")}));
    let head = s.head();
    assert_eq!(sess.project(), &head);
    assert_eq!(sess.speculative(), &head, "the prediction is gone");
    assert_eq!(
        plan_hash(&sess.frame("tl1", secs(21)).unwrap()),
        frame_hash(&head, 21)
    );
}

#[test]
fn refused_propose_queues_nothing() {
    let s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    let refused = |sess: &mut Session, json: &str, code: &str| {
        let e = sess.propose(json).unwrap_err();
        assert_eq!(e.code, code, "{e:?}");
        assert_eq!(states(sess), json!([]));
        assert_eq!(events(sess), json!([]));
        assert!(std::ptr::eq(sess.speculative(), sess.project()));
    };
    // The apply's own error.
    refused(
        &mut sess,
        &proposal("p1", &[op(trim("nope", 1))]),
        "NOT_FOUND",
    );
    // A pending tx that does not exist.
    let named = naming(op(trim("x", 1)), "item", "p0", "$c");
    refused(&mut sess, &proposal("p2", &[named]), "NOT_FOUND");
    // Not a proposal.
    refused(&mut sess, "{", "INVALID_FORMAT");
    refused(
        &mut sess,
        &proposal("", &[op(trim("x", 1))]),
        "INVALID_FORMAT",
    );

    // A pending reference stands only where an id does.
    sess.propose(&proposal("p3", &[op(clip(&a1, "$c", 12, 2))]))
        .unwrap();
    let mut bad = op(clip(&a1, "$d", 20, 2));
    bad["body"]["sourceIn"] = json!({"pending": "p3", "placeholder": "$c"});
    let e = sess.propose(&proposal("p4", &[bad])).unwrap_err();
    assert_eq!(e.code, "INVALID_FORMAT", "{e:?}");
    // A txId already pending.
    let e = sess
        .propose(&proposal("p3", &[op(clip(&a1, "$c", 20, 2))]))
        .unwrap_err();
    assert_eq!(e.code, "IDEM_KEY_REUSED", "{e:?}");
    assert_eq!(states(&sess), json!([["p3", "queued"]]));
}

#[test]
fn later_pending_names_earlier_entity() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 12, 2))]))
        .unwrap();
    let named = naming(op(trim("x", 1)), "item", "p1", "$c");
    sess.propose(&proposal("p2", &[named])).unwrap();
    assert_eq!(
        serde_json::to_value(sess.pending_bindings("p1")).unwrap(),
        json!({"$c": "c4"})
    );
    let committed = sess.project().clone();
    let want = predicted(&committed, vec![clip(&a1, "$c", 12, 2), trim("c4", 1)]);
    assert_eq!(sess.speculative(), &want);

    // Not sendable before the one it follows resolved.
    let e = sess.send_form("p2").unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST", "{e:?}");
    assert!(sess.mark_sent("p2").is_err());

    send(&mut sess, &mut s, "p1");
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    assert_eq!(ev[0]["type"], "resolved");
    // The later one now names the real id.
    let form = sess.send_form("p2").unwrap();
    let ops = serde_json::to_value(&form.tx.ops).unwrap();
    assert_eq!(ops[0]["item"], json!(s.id("c4")));
    assert_eq!(form.tx.base_rev, 3);
    send(&mut sess, &mut s, "p2");
    catch_up(&mut sess, &s);
    assert_eq!(states(&sess), json!([]));
    let head = s.head();
    assert_eq!(sess.project(), &head);
    assert_eq!(duration(&head, &s.id("c4")), json!("3"));
}

#[test]
fn withdraw_recomputes_the_rest() {
    let s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 12, 2))]))
        .unwrap();
    sess.propose(&proposal("p2", &[op(clip(&a1, "$d", 20, 1))]))
        .unwrap();
    let named = naming(op(trim("x", 1)), "item", "p1", "$c");
    sess.propose(&proposal("p3", &[named])).unwrap();
    assert_eq!(events(&mut sess), json!([]));

    sess.withdraw("p1").unwrap();
    let ev = events(&mut sess);
    assert_eq!(ev.as_array().unwrap().len(), 2, "{ev}");
    // p2 survives, its bindings recomputed: rebased.
    assert_eq!(ev[0], json!({"type": "rebased", "txId": "p2"}));
    assert_eq!(ev[1]["type"], "dropped");
    assert_eq!(ev[1]["txId"], "p3");
    assert_eq!(ev[1]["because"], "p1");
    assert_eq!(ev[1]["error"]["code"], "NOT_FOUND");
    assert_eq!(states(&sess), json!([["p2", "queued"]]));
    let want = predicted(sess.project(), vec![clip(&a1, "$d", 20, 1)]);
    assert_eq!(sess.speculative(), &want);
    assert_eq!(
        serde_json::to_value(sess.pending_bindings("p2")).unwrap(),
        json!({"$d": "c4"}),
        "recomputed without the withdrawn one"
    );

    // Unknown, or already sent: refused.
    assert_eq!(sess.withdraw("p1").unwrap_err().code, "NOT_FOUND");
    sess.mark_sent("p2").unwrap();
    let e = sess.withdraw("p2").unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST", "{e:?}");
    // The message names the state as `details` does.
    assert_eq!(e.details["state"], "sent");
    assert!(e.message.contains("is sent;"), "{}", e.message);
    assert_eq!(states(&sess), json!([["p2", "sent"]]));
}

#[test]
fn withdraw_rebases_only_later_ones() {
    let s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    for (tx, at) in [("p1", 12), ("p2", 20), ("p3", 24)] {
        sess.propose(&proposal(tx, &[op(clip(&a1, "$c", at, 1))]))
            .unwrap();
    }
    sess.withdraw("p2").unwrap();
    assert_eq!(
        events(&mut sess),
        json!([{"type": "rebased", "txId": "p3"}])
    );
    sess.withdraw("p3").unwrap();
    assert_eq!(events(&mut sess), json!([]), "nothing after it");
    assert_eq!(states(&sess), json!([["p1", "queued"]]));
}

/// `INVALID_REQUEST` for a bare speculative id, its fix pointing at `{pending, placeholder}`;
/// nothing queued.
fn refused_speculative(sess: &mut Session, json: &str, id: &str) {
    let before = states(sess);
    let e = sess.propose(json).unwrap_err();
    assert_eq!(e.code, "INVALID_REQUEST", "{e:?}");
    assert_eq!(e.details["id"], id, "{e:?}");
    let fix = e.fix.clone().unwrap_or_default();
    assert!(
        fix.contains("pending") && fix.contains("placeholder"),
        "{fix}"
    );
    assert_eq!(states(sess), before);
    assert_eq!(events(sess), json!([]));
}

#[test]
fn bare_speculative_id_refused() {
    let s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    let out = sess
        .propose(&proposal("p1", &[op(clip(&a1, "$c", 12, 2))]))
        .unwrap();
    let c = out.bindings["$c"].clone();
    refused_speculative(&mut sess, &proposal("p2", &[op(trim(&c, 1))]), &c);
    let e = sess
        .propose(&proposal("p2", &[op(trim(&c, 1))]))
        .unwrap_err();
    assert_eq!(e.details["pending"], "p1");
    assert_eq!(e.details["placeholder"], "$c");
}

#[test]
fn bare_speculative_effect_id_in_path_refused() {
    let s = server();
    let mut sess = session(&s);
    let c1 = s.id("c1");
    let add = json!({"op": "effect.add", "item": c1, "id": "$f", "kind": "blur"});
    let out = sess.propose(&proposal("p1", &[add])).unwrap();
    let fx = out.bindings["$f"].clone();
    let set = json!({"op": "param.set", "item": c1, "path": format!("effects.{fx}.enabled"), "value": false});
    refused_speculative(&mut sess, &proposal("p2", &[set]), &fx);
}

/// The review's repro: p1 adds A, p2 adds B, p3 trims A by its bare id. Were p3 queued,
/// withdrawing p1 would give B A's id, and p3 would trim B. It cannot be proposed.
#[test]
fn withdraw_cannot_retarget_a_bare_id() {
    let s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    let a = sess
        .propose(&proposal("p1", &[op(clip(&a1, "$c", 12, 2))]))
        .unwrap();
    sess.propose(&proposal("p2", &[op(clip(&a1, "$d", 20, 1))]))
        .unwrap();
    let a = a.bindings["$c"].clone();
    refused_speculative(&mut sess, &proposal("p3", &[op(trim(&a, 1))]), &a);
    sess.withdraw("p1").unwrap();
    assert_eq!(states(&sess), json!([["p2", "queued"]]));
    assert_eq!(
        sess.pending_bindings("p2").unwrap()["$d"],
        a,
        "B now has A's speculative id"
    );
}

#[test]
fn pending_mark_in_input_refused() {
    let s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 12, 2))]))
        .unwrap();
    // The reference sits in a label, the core's own mark (as a string) where an id stands.
    let label = json!({"op": "marker.add", "id": "$m", "timeline": "tl1", "at": "1",
        "label": {"pending": "p1", "placeholder": "$c"}});
    let forged = op(trim("\u{1}pending\u{1}0", 1));
    let e = sess.propose(&proposal("p2", &[label, forged])).unwrap_err();
    assert_eq!(e.code, "INVALID_FORMAT", "{e:?}");
    assert_eq!(states(&sess), json!([["p1", "queued"]]));
}

#[test]
fn txid_resolved_or_pending_is_idempotent() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    let p1 = proposal("p1", &[op(clip(&a1, "$c", 12, 2))]);
    let first = sess.propose(&p1).unwrap();
    // The same proposal again (a retry): the pending one, not a second.
    assert_eq!(sess.propose(&p1).unwrap(), first);
    assert_eq!(states(&sess), json!([["p1", "queued"]]));
    let other = proposal("p1", &[op(clip(&a1, "$c", 20, 2))]);
    assert_eq!(sess.propose(&other).unwrap_err().code, "IDEM_KEY_REUSED");

    send(&mut sess, &mut s, "p1");
    catch_up(&mut sess, &s);
    sess.take_events();
    // Resolved this session: refused, same ops or not.
    for json in [&p1, &other] {
        let e = sess.propose(json).unwrap_err();
        assert_eq!(e.code, "IDEM_KEY_REUSED", "{e:?}");
        assert_eq!(e.details["txId"], "p1");
    }
    assert_eq!(states(&sess), json!([]));
}

#[test]
fn rows_carry_proposed_rev() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 12, 2))]))
        .unwrap();
    s.foreign("f1", vec![clip(&a1, "$c", 20, 1)]);
    catch_up(&mut sess, &s);
    sess.propose(&proposal("p2", &[op(clip(&a1, "$c", 24, 1))]))
        .unwrap();
    let rows = serde_json::to_value(sess.pending()).unwrap();
    assert_eq!(rows[0]["proposedRev"], 2);
    assert_eq!(rows[1]["proposedRev"], 3);
}

#[test]
fn queued_dropped_by_foreign_record() {
    let mut s = server();
    let mut sess = session(&s);
    let c3 = s.id("c3");
    sess.propose(&proposal("p1", &[op(trim(&c3, 1))])).unwrap();
    s.foreign(
        "f1",
        vec![
            serde_json::from_value(json!({"op": "item.delete", "item": c3, "mode": "ripple"}))
                .unwrap(),
        ],
    );
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    assert_eq!(ev.as_array().unwrap().len(), 1, "{ev}");
    assert_eq!(ev[0]["type"], "dropped");
    assert_eq!(ev[0]["txId"], "p1");
    assert_eq!(ev[0]["error"]["code"], "NOT_FOUND");
    assert!(ev[0].get("because").is_none(), "{ev}");
    assert_eq!(states(&sess), json!([]));
    assert!(std::ptr::eq(sess.speculative(), sess.project()));
}

#[test]
fn drop_cascades_from_a_dropped_predecessor() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    // An insert at 4 s (between c1 and c2) and a trim of what it inserts; then a foreign 1 s
    // ripple insert at 0 puts 4 s inside c1.
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 4, 1))]))
        .unwrap();
    let named = naming(op(trim("x", 1)), "item", "p1", "$c");
    sess.propose(&proposal("p2", &[named])).unwrap();
    s.foreign("f1", vec![clip(&a1, "$c", 0, 1)]);
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    assert_eq!(ev.as_array().unwrap().len(), 2, "{ev}");
    assert_eq!(ev[0]["type"], "dropped");
    assert_eq!(ev[0]["txId"], "p1");
    assert!(ev[0].get("because").is_none(), "{ev}");
    assert_eq!(ev[1]["type"], "dropped");
    assert_eq!(ev[1]["txId"], "p2");
    assert_eq!(ev[1]["because"], "p1");
    assert_eq!(states(&sess), json!([]));
}

#[test]
fn events_drain_once() {
    let mut s = server();
    let mut sess = session(&s);
    sess.propose(&proposal("p1", &[op(clip(&s.id("a1"), "$c", 12, 2))]))
        .unwrap();
    send(&mut sess, &mut s, "p1");
    catch_up(&mut sess, &s);
    assert_eq!(events(&mut sess).as_array().unwrap().len(), 1);
    assert_eq!(events(&mut sess), json!([]));
}

#[test]
fn args_hash_is_stable_across_recompute() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 12, 2))]))
        .unwrap();
    let named = naming(op(trim("x", 1)), "item", "p1", "$c");
    sess.propose(&proposal("p2", &[named])).unwrap();
    let hashes = |sess: &Session| -> Vec<String> {
        sess.pending().iter().map(|r| r.args_hash.clone()).collect()
    };
    let before = hashes(&sess);
    for h in &before {
        assert!(
            h.strip_prefix("blake3:")
                .is_some_and(|x| x.len() == 64 && x.bytes().all(|b| b.is_ascii_hexdigit())),
            "{h}"
        );
    }
    assert_ne!(before[0], before[1]);

    // A foreign clip takes c4: the pending ids move, the hashes do not.
    s.foreign("f1", vec![clip(&a1, "$c", 20, 1)]);
    catch_up(&mut sess, &s);
    assert_eq!(
        events(&mut sess),
        json!([{"type": "rebased", "txId": "p1"}, {"type": "rebased", "txId": "p2"}])
    );
    assert_eq!(
        serde_json::to_value(sess.pending_bindings("p1")).unwrap(),
        json!({"$c": "c5"})
    );
    assert_eq!(hashes(&sess), before);

    send(&mut sess, &mut s, "p1");
    catch_up(&mut sess, &s);
    let form = sess.send_form("p2").unwrap();
    assert_eq!(form.tx.args_hash.as_deref(), Some(before[1].as_str()));
    assert_eq!(hashes(&sess), vec![before[1].clone()]);
}

#[test]
fn send_form_frozen_after_mark_sent() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 12, 2))]))
        .unwrap();
    let first = sess.send_form("p1").unwrap();
    assert_eq!(first.tx.base_rev, 2);
    assert_eq!(first.tx.tx_id, "p1");
    assert_eq!(
        serde_json::to_value(&first.generation).unwrap(),
        serde_json::from_str::<Value>(GENERATION).unwrap()
    );
    assert_eq!(
        serde_json::to_value(&first.tx.ops).unwrap(),
        json!([op(clip(&a1, "$c", 12, 2))]),
        "placeholders are kept for the server to bind"
    );
    // Not yet sent: a foreign record moves its base.
    s.foreign("f1", vec![clip(&a1, "$c", 20, 1)]);
    catch_up(&mut sess, &s);
    let moved = sess.send_form("p1").unwrap();
    assert_eq!(moved.tx.base_rev, 3);
    assert_eq!(moved.tx.args_hash, first.tx.args_hash);

    // Sent: `mark_sent` returns the form to send, and every retry sends these bytes.
    let sent = sess.mark_sent("p1").unwrap();
    assert_eq!(sent.tx.base_rev, 3);
    let frozen = serde_json::to_string(&sent).unwrap();
    assert_eq!(
        serde_json::to_string(&sess.send_form("p1").unwrap()).unwrap(),
        frozen
    );
    s.foreign("f2", vec![clip(&a1, "$c", 24, 1)]);
    catch_up(&mut sess, &s);
    assert_eq!(
        serde_json::to_string(&sess.send_form("p1").unwrap()).unwrap(),
        frozen
    );
    assert_eq!(sess.mark_sent("p1").unwrap_err().code, "INVALID_REQUEST");
}

/// A sent insert at 4 s (between `c1` and `c2`) and a queued trim of what it inserts; then a
/// foreign 1 s ripple insert at 0 that the server commits first, so that 4 s is inside `c1`.
fn failed_prediction() -> (Server, Session) {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 4, 1))]))
        .unwrap();
    let form = sess.mark_sent("p1").unwrap();
    let named = naming(op(trim("x", 1)), "item", "p1", "$c");
    sess.propose(&proposal("p2", &[named])).unwrap();
    s.foreign("f1", vec![clip(&a1, "$c", 0, 1)]);
    catch_up(&mut sess, &s);
    // The server then commits p1, rebased past the foreign insert (to 5 s).
    s.store.commit(form.tx).unwrap();
    (s, sess)
}

#[test]
fn failed_prediction_keeps_sent_and_holds_successors() {
    let (s, mut sess) = failed_prediction();
    assert_eq!(
        sess.rev(),
        3,
        "the session has the foreign record, not p1's"
    );
    // Re-applied at 4 s, p1 lands inside c1: its prediction fails, yet it stays sent (the
    // server may still commit it), and the trim after it is held, not dropped.
    assert_eq!(
        states(&sess),
        json!([["p1", "sentUnpredicted"], ["p2", "queued"]])
    );
    let ev = events(&mut sess);
    assert!(
        ev.as_array()
            .unwrap()
            .iter()
            .all(|e| e["type"] != "dropped"),
        "{ev}"
    );
    assert_eq!(sess.speculative(), sess.project(), "neither is drawn");
    assert_eq!(sess.send_form("p2").unwrap_err().code, "INVALID_REQUEST");
    assert_eq!(sess.pending_bindings("p1"), None, "no prediction, no ids");
    drop(s);
}

#[test]
fn own_record_after_failed_prediction_resolves() {
    let (s, mut sess) = failed_prediction();
    sess.take_events();
    catch_up(&mut sess, &s);
    let ev = events(&mut sess);
    assert_eq!(ev[0]["type"], "resolved");
    assert_eq!(ev[0]["txId"], "p1");
    assert_eq!(ev[0]["bindings"], json!({"$c": s.id("c5")}));
    let head = s.head();
    assert_eq!(sess.project(), &head);
    // The held trim is released onto the real clip and drawn.
    assert_eq!(states(&sess), json!([["p2", "queued"]]));
    let want = predicted(&head, vec![trim(&s.id("c5"), 1)]);
    assert_eq!(sess.speculative(), &want);
    let form = sess.send_form("p2").unwrap();
    assert_eq!(
        serde_json::to_value(&form.tx.ops).unwrap()[0]["item"],
        json!(s.id("c5"))
    );
}

#[test]
fn sent_unpredicted_recovers_to_sent() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 4, 1))]))
        .unwrap();
    sess.mark_sent("p1").unwrap();
    // A foreign 1 s ripple insert at 0 puts 4 s inside c1: the prediction fails.
    s.foreign("f1", vec![clip(&a1, "$c", 0, 1)]);
    catch_up(&mut sess, &s);
    assert_eq!(states(&sess), json!([["p1", "sentUnpredicted"]]));
    // Another shortens c1 by 1 s (ripple): 4 s is a cut again, and p1 predicts once more.
    s.foreign("f2", vec![trim(&s.id("c1"), -1)]);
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
    let committed = sess.project().clone();
    assert_eq!(
        sess.speculative(),
        &predicted(&committed, vec![clip(&a1, "$c", 4, 1)])
    );
}

#[test]
fn gone_reference_dropped_behind_sent_unpredicted() {
    let mut s = server();
    let mut sess = session(&s);
    let a1 = s.id("a1");
    sess.propose(&proposal("p1", &[op(clip(&a1, "$c", 4, 1))]))
        .unwrap();
    sess.mark_sent("p1").unwrap();
    sess.propose(&proposal("p2", &[op(clip(&a1, "$c", 20, 1))]))
        .unwrap();
    let named = naming(op(trim("x", 1)), "item", "p2", "$c");
    sess.propose(&proposal("p3", &[named])).unwrap();
    s.foreign("f1", vec![clip(&a1, "$c", 0, 1)]);
    catch_up(&mut sess, &s);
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
    let dropped: Vec<&Value> = ev
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["type"] == "dropped")
        .collect();
    assert_eq!(dropped.len(), 1, "{ev}");
    assert_eq!(dropped[0]["txId"], "p3");
    assert_eq!(dropped[0]["because"], "p2");
    assert_eq!(states(&sess), json!([["p1", "sentUnpredicted"]]));
}

/// A session on a partial branch (gates plan Task 6) refuses `propose` with
/// `NEWER_FORMAT {class: "additive"}`; [`Session::writable`] is a stub until then.
#[test]
#[ignore = "gates-plan Task 6: Session::writable()"]
fn propose_on_partial_branch_refused() {
    unimplemented!("open a session on a partial branch once gates-plan Task 6 lands");
}
