//! Properties of pending transactions under random interleavings (#321, arch D50, Task 4), with
//! fin-store as the server, as the 4B `props_*` suites run theirs:
//!
//! - `converges`: own proposals, withdrawals, sends (committed or refused) and foreign commits in
//!   any order; once everything is answered and applied, the queue is empty and the committed
//!   state is the store head's.
//! - `predicts`: for every sent transaction the store commits, the prediction just before its
//!   record equals the record's result (modulo allocated ids); the client and the server measure
//!   alike here, so a prediction never fails where the store commits. And once caught up,
//!   the queue drawn (`speculative()`) is the state the store ends with when every pending
//!   transaction then commits in order (#585).
//! - `queued_equals_serial`: one own script proposed all at once, or each edit once the one
//!   before it committed, ends with the same head (modulo ids) and the same txs committed,
//!   refused at propose and dropped: whether an earlier edit is pending or committed does not
//!   change what a later one does (#623).
//!
//! Throughout, no pending form names another tx's entity without a reference to it, and no send
//! form fails closed on one (#623).
#![cfg(not(target_arch = "wasm32"))]

mod pending_support;

use fin_core::{InsertMode, Project};
use fin_wasm::core::session::Session;
use pending_support::*;
use proptest::prelude::*;
use serde_json::Value;

fn config(default: u32) -> proptest::test_runner::Config {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default);
    proptest::test_runner::Config {
        cases,
        failure_persistence: None,
        ..proptest::test_runner::Config::default()
    }
}

/// One edit: an insert at `at` (`dur` long), or a trim (by `by`), split or delete of the
/// `pick`-th item there is; kinds 4–7 are their overwrite or lift forms and a move to `at`;
/// kind 8 adds a blur to the `pick`-th item, 9 and 10 set (`param.set`) or key (`keyframe.set`
/// at `at`) the radius of the `pick`-th effect there is, a pending one's by a path reference
/// (#572).
#[derive(Debug, Clone)]
struct Edit {
    kind: u8,
    at: i64,
    dur: i64,
    pick: usize,
    by: i64,
}

#[derive(Debug, Clone)]
enum Act {
    Propose(Edit),
    Foreign(Edit),
    /// Sends the head; `true`: the server receives it at once, else at the next `Deliver`.
    Send(bool),
    Deliver,
    CatchUp(u64),
    Withdraw(usize),
}

fn edit() -> impl Strategy<Value = Edit> {
    (
        0u8..11,
        0i64..16,
        1i64..4,
        0usize..8,
        prop_oneof![Just(-1i64), Just(1), Just(2)],
    )
        .prop_map(|(kind, at, dur, pick, by)| Edit {
            kind,
            at,
            dur,
            pick,
            by,
        })
}

/// An own script for `queued_equals_serial`: a blur first, then mostly keys and sets of its
/// radius (keys at four times, so a later key often meets an earlier pending one, #623).
fn keyed_script() -> impl Strategy<Value = Vec<Edit>> {
    let keyed = prop_oneof![
        4 => edit().prop_map(|e| Edit { kind: 10, ..e }),
        1 => edit().prop_map(|e| Edit { kind: 9, ..e }),
        1 => edit().prop_map(|e| Edit { kind: 8, ..e }),
        2 => edit(),
    ];
    (
        edit().prop_map(|e| Edit { kind: 8, ..e }),
        prop::collection::vec(keyed, 1..12),
    )
        .prop_map(|(first, rest)| std::iter::once(first).chain(rest).collect())
}

fn act() -> impl Strategy<Value = Act> {
    prop_oneof![
        4 => edit().prop_map(Act::Propose),
        3 => edit().prop_map(Act::Foreign),
        2 => any::<bool>().prop_map(Act::Send),
        1 => Just(Act::Deliver),
        2 => (1u64..4).prop_map(Act::CatchUp),
        1 => (0usize..4).prop_map(Act::Withdraw),
    ]
}

/// `(name, duration in whole seconds)` of each item on `t1` of `p`.
fn items(p: &Project) -> Vec<(String, i64)> {
    spans(p, "t1")
        .into_iter()
        .map(|(id, _, d)| (id, d.parse::<f64>().map_or(1, |d| d as i64)))
        .collect()
}

/// The op `e` stands for, naming its item as `name`.
fn edit_op(e: &Edit, asset: &str, name: Value, len: i64) -> Option<Value> {
    let mut v = match e.kind {
        0 => return Some(op(clip(asset, "$n", e.at, e.dur))),
        4 => {
            let o = clip_on(asset, "$n", "t1", e.at, e.dur, InsertMode::Overwrite);
            return Some(op(o));
        }
        _ if name.is_null() => return None,
        1 => op(trim("x", e.by)),
        5 => {
            let mut t = op(trim("x", e.by));
            t["mode"] = "overwrite".into();
            t
        }
        2 if len > 1 => op(split("x", 1, "$r")),
        2 => return None,
        6 => {
            let mut d = op(delete("x"));
            d["mode"] = "lift".into();
            d
        }
        7 => op(move_to("x", "t1", e.at, InsertMode::Overwrite)),
        8 => serde_json::json!({"op": "effect.add", "item": "x", "id": "$f", "kind": "blur"}),
        9 | 10 => return None,
        _ => op(delete("x")),
    };
    v["item"] = name;
    Some(v)
}

/// The client's edit of the `pick`-th item drawn (in timeline order): one of the committed
/// state by id, or a pending one by `{pending, placeholder}`.
fn propose(sess: &mut Session, s: &Server, e: &Edit, n: usize) {
    if matches!(e.kind, 9 | 10) {
        return propose_radius(sess, e, n);
    }
    let names: Vec<(Value, i64)> = items(sess.speculative())
        .into_iter()
        .filter_map(|(id, d)| Some((name_of(sess, &id, None)?, d)))
        .collect();
    let (name, len) = if names.is_empty() {
        (Value::Null, 0)
    } else {
        names[e.pick % names.len()].clone()
    };
    if let Some(o) = edit_op(e, &s.id("a1"), name, len) {
        // A refused proposal queues nothing; either is fine here.
        let _ = sess.propose(&proposal(&format!("p{n}"), &[o]));
    }
}

/// `(effect, item)` ids of every effect of the items on `t1` of `p`.
fn effects(p: &Project) -> Vec<(String, String)> {
    let tl = &p.timelines[0];
    let t = tl.tracks.iter().find(|t| t.id == "t1").unwrap();
    t.items
        .iter()
        .flat_map(|i| {
            i.common
                .effects
                .iter()
                .map(|f| (f.id.clone(), i.id.clone()))
        })
        .collect()
}

/// How the client names `id` of the speculative state: its committed id, or
/// `{pending, placeholder}` (with `param`: the path form) when a pending tx made it.
fn name_of(sess: &Session, id: &str, param: Option<&str>) -> Option<Value> {
    for row in sess.pending() {
        let Some(b) = sess.pending_bindings(&row.tx_id) else {
            continue;
        };
        if let Some((ph, _)) = b.iter().find(|(_, v)| v.as_str() == id) {
            let mut v = serde_json::json!({"pending": row.tx_id, "placeholder": ph});
            if let Some(p) = param {
                v["param"] = p.into();
            }
            return Some(v);
        }
    }
    let committed = effects(sess.project()).iter().any(|(f, _)| f == id)
        || items(sess.project()).iter().any(|(i, _)| i == id);
    committed.then(|| match param {
        Some(p) => Value::String(format!("effects.{id}.{p}")),
        None => Value::String(id.to_string()),
    })
}

/// Sets or keys (at `at mod 4` s) the radius of the `pick`-th effect drawn (kinds 9 and 10). A
/// later tx's time-form key at the time of an earlier pending tx's key binds to that key
/// (#623).
fn propose_radius(sess: &mut Session, e: &Edit, n: usize) {
    let all = effects(sess.speculative());
    let Some((fx, item)) = all.get(e.pick % all.len().max(1)).cloned() else {
        return;
    };
    let (Some(path), Some(item)) = (
        name_of(sess, &fx, Some("radius")),
        name_of(sess, &item, None),
    ) else {
        return;
    };
    let value = (e.at + e.dur) as f64;
    let at = fin_core::Rational::from_int(e.at % 4);
    let o = if e.kind == 9 {
        serde_json::json!({"op": "param.set", "item": item, "path": path, "value": value})
    } else {
        serde_json::json!({"op": "keyframe.set", "item": item, "path": path,
            "at": at.to_string(), "value": value, "interp": {"type": "linear"}})
    };
    let _ = sess.propose(&proposal(&format!("p{n}"), &[o]));
}

fn foreign(s: &mut Server, e: &Edit, n: usize) {
    let head = items(&s.head());
    let (name, len) = if head.is_empty() {
        (Value::Null, 0)
    } else {
        let (id, d) = head[e.pick % head.len()].clone();
        (Value::String(id), d)
    };
    if let Some(o) = edit_op(e, &s.id("a1"), name, len) {
        let o = serde_json::from_value(o).unwrap();
        let _ = s.try_foreign(&format!("f{n}"), vec![o]);
    }
}

/// The sent tx the server has not received yet.
type Flight = Option<(String, fin_core::Tx)>;

/// Sends the head of the queue when nothing is in flight; with `now` the server receives it at
/// once.
fn send_head(sess: &mut Session, s: &mut Server, flight: &mut Flight, now: bool) {
    let in_flight = sess.pending().iter().any(|r| r.state != pending_queued());
    let Some(head) = sess.pending().first().cloned().filter(|_| !in_flight) else {
        return;
    };
    let form = match sess.mark_sent(&head.tx_id) {
        Ok(form) => form,
        Err(e) if e.code == "INTERNAL" => panic!("{}: {e:?}", head.tx_id),
        Err(_) => return,
    };
    *flight = Some((head.tx_id, form.tx));
    if now {
        deliver(sess, s, flight);
    }
}

/// The server commits the sent tx in flight; a refusal comes back as `reject`.
fn deliver(sess: &mut Session, s: &mut Server, flight: &mut Flight) {
    if let Some((tx_id, tx)) = flight.take()
        && let Err(e) = s.store.commit(tx).map_err(core)
    {
        sess.reject(&tx_id, e).unwrap();
    }
}

/// Applies the server's next `n` records; with `strict`, a sent tx the store committed must
/// have been predicted (the comparison itself is [`catch_up_to`]'s).
fn catch_up_some(sess: &mut Session, s: &Server, n: u64, strict: bool) {
    let to = sess.rev() + n;
    if strict {
        let records = s.store.ops_since(fin_store::MAIN, sess.rev()).unwrap();
        for c in records.iter().filter(|c| c.rev <= to) {
            if let Some(row) = sess.pending().first()
                && row.tx_id == c.tx.tx_id
            {
                assert!(
                    sess.sent_prediction().is_some(),
                    "{}: committed by the store, not predicted ({:?})",
                    row.tx_id,
                    row.state
                );
            }
            catch_up_to(sess, s, c.rev);
        }
    } else {
        catch_up_to(sess, s, to);
    }
}

fn run(acts: &[Act], strict: bool) {
    let mut s = server();
    let mut sess = session(&s);
    let mut flight: Flight = None;
    for (n, a) in acts.iter().enumerate() {
        match a {
            Act::Propose(e) => propose(&mut sess, &s, e, n),
            Act::Foreign(e) => foreign(&mut s, e, n),
            Act::Send(now) => send_head(&mut sess, &mut s, &mut flight, *now),
            Act::Deliver => deliver(&mut sess, &mut s, &mut flight),
            Act::CatchUp(k) => catch_up_some(&mut sess, &s, *k, strict),
            Act::Withdraw(i) => {
                if let Some(r) = sess.pending().get(*i).cloned() {
                    let _ = sess.withdraw(&r.tx_id);
                }
            }
        }
        sess.take_events();
        let untracked = sess.pending_untracked();
        assert!(
            untracked.is_empty(),
            "names without a reference: {untracked:?}"
        );
        // The sent tx predicted by the server's function holds nothing back (#585).
        if strict && sess.sent_prediction().is_some() {
            assert!(
                drawn(&sess).is_some(),
                "predicted, yet held: {:?}",
                sess.pending()
            );
        }
    }
    // Answer everything: catch up, send what is next, until nothing is pending. With `strict`,
    // what was drawn once caught up is what the store ends with.
    catch_up_some(&mut sess, &s, u64::MAX / 2, strict);
    let expect = drawn(&sess).filter(|_| strict);
    deliver(&mut sess, &mut s, &mut flight);
    for _ in 0..200 {
        catch_up_some(&mut sess, &s, u64::MAX / 2, strict);
        if sess.pending().is_empty() {
            break;
        }
        send_head(&mut sess, &mut s, &mut flight, true);
    }
    assert_converged(&sess, &s);
    assert_drawn_committed(expect, &mut sess, &s);
}

fn pending_queued() -> fin_wasm::core::pending::State {
    fin_wasm::core::pending::State::Queued
}

/// What became of each proposal of a script: committed, refused at propose, or dropped.
#[derive(Debug, PartialEq)]
struct Fates {
    committed: Vec<String>,
    refused: Vec<String>,
    dropped: Vec<String>,
}

/// The head of `s` with its project id cleared and its store-minted ids comparable across
/// servers.
fn shape(s: &Server) -> String {
    let mut head = s.head();
    head.id = String::new();
    serde_json::to_string(&head).unwrap().replace(&s.tag, "TAG")
}

/// Sends and commits until nothing is pending, a refusal rejected; the drops.
fn settle(sess: &mut Session, s: &mut Server, dropped: &mut Vec<String>) {
    let mut flight: Flight = None;
    for _ in 0..200 {
        catch_up_some(sess, s, u64::MAX / 2, true);
        for e in serde_json::to_value(sess.take_events())
            .unwrap()
            .as_array()
            .unwrap()
        {
            if e["type"] == "dropped" {
                dropped.push(e["txId"].as_str().unwrap().to_string());
            }
        }
        if sess.pending().is_empty() {
            return;
        }
        send_head(sess, s, &mut flight, true);
    }
    panic!("not settled: {:?}", sess.pending());
}

/// Proposes `script` (own edits only) all at once (`queued`), or each once the one before it
/// committed; the head and the proposals' fates.
fn script_run(script: &[Edit], queued: bool) -> (String, Fates) {
    let mut s = server();
    let mut sess = session(&s);
    let mut refused = Vec::new();
    let mut dropped = Vec::new();
    for (n, e) in script.iter().enumerate() {
        let before = sess.pending().len();
        propose(&mut sess, &s, e, n);
        let tx_id = format!("p{n}");
        if sess.pending().len() == before && sess.pending().iter().all(|r| r.tx_id != tx_id) {
            refused.push(tx_id);
        }
        let untracked = sess.pending_untracked();
        assert!(
            untracked.is_empty(),
            "names without a reference: {untracked:?}"
        );
        if !queued {
            settle(&mut sess, &mut s, &mut dropped);
        }
    }
    settle(&mut sess, &mut s, &mut dropped);
    assert_converged(&sess, &s);
    let committed = s
        .store
        .ops_since(fin_store::MAIN, 2)
        .unwrap()
        .into_iter()
        .map(|c| c.tx.tx_id)
        .collect();
    let fates = Fates {
        committed,
        refused,
        dropped,
    };
    (shape(&s), fates)
}

proptest! {
    #![proptest_config(config(48))]

    #[test]
    fn queued_equals_serial(script in keyed_script()) {
        let serial = script_run(&script, false);
        let queued = script_run(&script, true);
        prop_assert_eq!(queued, serial);
    }

    #[test]
    fn converges(acts in prop::collection::vec(act(), 1..24)) {
        run(&acts, false);
    }

    #[test]
    fn predicts(acts in prop::collection::vec(act(), 1..24)) {
        run(&acts, true);
    }
}
