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
//! - `judges_as_the_store` (#599 item 2, arch D41): a stamped session's own proposals between
//!   another author's (or its own second device's) random edits, a sent tx in flight between
//!   them; once the client drops a tx by the seen-rev judgment (or at the end), a tx it dropped
//!   is one the store refuses at that head, and one it keeps the store commits (a twin session
//!   that does not judge sends every tx, the store judging `seenRev`), with the same reason while
//!   the queues were the same.
//!
//! - `own_commits_drop_nothing` (#599 item 1): `converges`' acts, with another author's caption
//!   size changes, for a session that measures captions where the server does not, so a sent tx
//!   carrying one is held and its record differs from what the rest were written over; no tx is
//!   dropped because of, or in conflict with, an own tx the store committed (save one naming a
//!   placeholder that tx did not bind, and the accepted degradation past an own record that
//!   removes a range another author moved). Every drop's `because` is judged, also one with no
//!   record to blame. `queued_equals_serial` runs such a session too, one proposal held by
//!   another author's caption record committed just before it is sent.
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
/// (#572); kind 11 is two ops, a ripple insert at `at` and a trim of the `pick`-th item, so a
/// head has two shifts on `t1` (#599).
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
    /// Another author sets the caption text size: `true` [`TOO_BIG`], so a caption fits only
    /// for the server, which measures nothing (`own_commits_drop_nothing`).
    Size(bool),
}

fn edit() -> impl Strategy<Value = Edit> {
    (
        0u8..12,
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
/// radius (keys at four times, so a later key often meets an earlier pending one, #623); and
/// which proposal another author's caption record holds in the measuring session (modulo the
/// script's length, [`script_run`]).
fn keyed_script() -> impl Strategy<Value = (Vec<Edit>, usize)> {
    let keyed = prop_oneof![
        4 => edit().prop_map(|e| Edit { kind: 10, ..e }),
        1 => edit().prop_map(|e| Edit { kind: 9, ..e }),
        1 => edit().prop_map(|e| Edit { kind: 8, ..e }),
        2 => edit(),
    ];
    (
        edit().prop_map(|e| Edit { kind: 8, ..e }),
        prop::collection::vec(keyed, 1..12),
        0usize..12,
    )
        .prop_map(|(first, rest, held)| {
            let script: Vec<Edit> = std::iter::once(first).chain(rest).collect();
            let held = held % script.len();
            (script, held)
        })
}

/// [`act`] with another author's caption size changes, which hold a sent tx carrying a caption
/// for a client that measures.
fn mis_act() -> impl Strategy<Value = Act> {
    prop_oneof![
        8 => act(),
        1 => any::<bool>().prop_map(Act::Size),
    ]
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

/// The ops `e` stands for, naming its item as `name`.
fn edit_ops(e: &Edit, asset: &str, name: Value, len: i64) -> Option<Vec<Value>> {
    if e.kind == 11 && !name.is_null() {
        let mut t = op(trim("x", e.by));
        t["item"] = name;
        return Some(vec![op(clip(asset, "$n", e.at, e.dur)), t]);
    }
    edit_op(e, asset, name, len).map(|o| vec![o])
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
        9..=11 => return None,
        _ => op(delete("x")),
    };
    v["item"] = name;
    Some(v)
}

/// The client's edit of the `pick`-th item drawn (in timeline order): one of the committed
/// state by id, or a pending one by `{pending, placeholder}`.
fn propose(sess: &mut Session, s: &Server, e: &Edit, n: usize) {
    if let Some(p) = proposal_of(sess, s, e, n) {
        // A refused proposal queues nothing; either is fine here.
        let _ = sess.propose(&p);
    }
}

/// What [`propose`] proposes for `e` over what `sess` draws, if anything.
fn proposal_of(sess: &Session, s: &Server, e: &Edit, n: usize) -> Option<String> {
    if matches!(e.kind, 9 | 10) {
        return radius_of(sess, e, n);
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
    let ops = edit_ops(e, &s.id("a1"), name, len)?;
    Some(proposal(&format!("p{n}"), &ops))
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
fn radius_of(sess: &Session, e: &Edit, n: usize) -> Option<String> {
    let all = effects(sess.speculative());
    let (fx, item) = all.get(e.pick % all.len().max(1)).cloned()?;
    let path = name_of(sess, &fx, Some("radius"))?;
    let item = name_of(sess, &item, None)?;
    let value = (e.at + e.dur) as f64;
    let at = fin_core::Rational::from_int(e.at % 4);
    let o = if e.kind == 9 {
        serde_json::json!({"op": "param.set", "item": item, "path": path, "value": value})
    } else {
        serde_json::json!({"op": "keyframe.set", "item": item, "path": path,
            "at": at.to_string(), "value": value, "interp": {"type": "linear"}})
    };
    Some(proposal(&format!("p{n}"), &[o]))
}

fn foreign(s: &mut Server, e: &Edit, n: usize) {
    foreign_as(s, e, n, "other");
}

/// [`foreign`] by `author` (`test`: the user's own second device).
fn foreign_as(s: &mut Server, e: &Edit, n: usize, author: &str) {
    let head = items(&s.head());
    let (name, len) = if head.is_empty() {
        (Value::Null, 0)
    } else {
        let (id, d) = head[e.pick % head.len()].clone();
        (Value::String(id), d)
    };
    if let Some(ops) = edit_ops(e, &s.id("a1"), name, len) {
        let ops = ops.into_iter().map(|o| serde_json::from_value(o).unwrap());
        let _ = s.try_foreign_as(author, &format!("f{n}"), ops.collect());
    }
}

/// The sent tx the server has not received yet.
type Flight = Option<(String, fin_wasm::core::pending::SendForm)>;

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
    *flight = Some((head.tx_id, form));
    if now {
        deliver(sess, s, flight);
    }
}

/// The server commits the sent tx in flight; a refusal comes back as `reject`.
fn deliver(sess: &mut Session, s: &mut Server, flight: &mut Flight) {
    if let Some((tx_id, form)) = flight.take()
        && let Err(e) = commit_form(s, form)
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

/// Plays the `n`-th act; with `bait`, a proposal whose `by` is 2 also writes [`bait`].
fn play(
    sess: &mut Session,
    s: &mut Server,
    flight: &mut Flight,
    n: usize,
    a: &Act,
    strict: bool,
    bait: bool,
) {
    match a {
        Act::Propose(e) if bait => {
            if let Some(p) = proposal_of(sess, s, e, n) {
                let _ = sess.propose(&baited(p, s, e));
            }
        }
        Act::Propose(e) => propose(sess, s, e, n),
        Act::Foreign(e) => foreign(s, e, n),
        Act::Size(big) => {
            let size = text_size(s, if *big { TOO_BIG } else { 64.0 });
            let _ = s.try_foreign(&format!("f{n}"), vec![size]);
        }
        Act::Send(now) => send_head(sess, s, flight, *now),
        Act::Deliver => deliver(sess, s, flight),
        Act::CatchUp(k) => catch_up_some(sess, s, *k, strict),
        Act::Withdraw(i) => {
            if let Some(r) = sess.pending().get(*i).cloned() {
                let _ = sess.withdraw(&r.tx_id);
            }
        }
    }
}

/// A caption that fits until another author's [`TOO_BIG`] text: for a client that measures, a
/// sent tx carrying it is then held, though the server commits it.
fn bait(s: &Server) -> Value {
    op(caption(s, "$k", 0, "abcdefghijkl"))
}

/// Proposal `p` (of `e`) with [`bait`] first when `e.by` is 2.
fn baited(p: String, s: &Server, e: &Edit) -> String {
    if e.by != 2 {
        return p;
    }
    let mut v: Value = serde_json::from_str(&p).unwrap();
    v["ops"].as_array_mut().unwrap().insert(0, bait(s));
    v.to_string()
}

/// The server's state with captions, and a session that measures them (the fake measurer)
/// where the server measures nothing.
fn mismeasuring() -> (Server, Session) {
    let mut s = server();
    with_captions(&mut s);
    let mut sess = session(&s);
    sess.set_measurer(Some(Box::new(measurer())));
    (s, sess)
}

/// Answers everything: delivers what is in flight, then catches up and sends what is next until
/// nothing is pending; `each` sees the session after every step.
fn answer(
    sess: &mut Session,
    s: &mut Server,
    flight: &mut Flight,
    strict: bool,
    each: &mut dyn FnMut(&mut Session),
) {
    deliver(sess, s, flight);
    each(sess);
    for _ in 0..200 {
        catch_up_some(sess, s, u64::MAX / 2, strict);
        each(sess);
        if sess.pending().is_empty() {
            break;
        }
        send_head(sess, s, flight, true);
        each(sess);
    }
}

fn run(acts: &[Act], strict: bool) {
    let mut s = server();
    let mut sess = session(&s);
    let mut flight: Flight = None;
    for (n, a) in acts.iter().enumerate() {
        play(&mut sess, &mut s, &mut flight, n, a, strict, false);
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
    // With `strict`, what was drawn once caught up is what the store ends with.
    catch_up_some(&mut sess, &s, u64::MAX / 2, strict);
    let expect = drawn(&sess).filter(|_| strict);
    answer(&mut sess, &mut s, &mut flight, strict, &mut |_| {});
    assert_converged(&sess, &s);
    assert_drawn_committed(expect, &mut sess, &s);
}

/// The `dropped` events of `sess` since the last call, into `out`.
fn dropped_events(sess: &mut Session, out: &mut Vec<Value>) {
    let ev = serde_json::to_value(sess.take_events()).unwrap();
    out.extend(
        ev.as_array()
            .unwrap()
            .iter()
            .filter(|e| e["type"] == "dropped")
            .cloned(),
    );
}

/// `converges`' acts (and caption size changes) for a session that measures where the server
/// does not, so a sent tx is held or its record differs from what was drawn: no tx is dropped
/// because of, or in conflict with, an own tx the store committed, save one naming a
/// placeholder that tx did not bind (#599 item 1).
fn own_run(acts: &[Act]) {
    let (mut s, mut sess) = mismeasuring();
    let mut flight: Flight = None;
    let mut drops = Vec::new();
    for (n, a) in acts.iter().enumerate() {
        play(&mut sess, &mut s, &mut flight, n, a, false, true);
        dropped_events(&mut sess, &mut drops);
    }
    answer(&mut sess, &mut s, &mut flight, false, &mut |sess| {
        dropped_events(sess, &mut drops)
    });
    assert_converged(&sess, &s);
    // Each own tx the store committed, and whether its record has the accepted degradation's
    // shape ([`removes_moved`]).
    let log = s.store.ops_since(fin_store::MAIN, 0).unwrap();
    let own: std::collections::BTreeMap<String, bool> = (log.iter())
        .filter(|c| c.tx.author == "test")
        .map(|c| (c.tx.tx_id.clone(), removes_moved(&s, c, &log)))
        .collect();
    for d in &drops {
        if d["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("binds no such placeholder"))
        {
            continue;
        }
        let details = &d["error"]["details"];
        let conflicts = match details["conflicts"].as_array() {
            Some(all) => all.clone(),
            None => vec![details.clone()],
        };
        // Accepted degradation (#599, fin-core's `Mapping`): an own record, rebased by the
        // store, that removes a range another author's record before it moved (changed). Its
        // inverse re-inserts the range where the frame had it, and a mirror recovers only what
        // the earlier step of the pair removed, so a position the move carried the range over
        // is `REMOVED` against the record
        // (`own_record_removing_a_moved_range_drops_what_lies_there`).
        let residual = |name: &str| {
            own.get(name) == Some(&true)
                && conflicts
                    .iter()
                    .any(|c| c["reason"] == "REMOVED" && c["againstTx"] == name)
        };
        // `because` is the tx the drop follows from: never an own one the store committed. A
        // conflict with no record to blame (the state at the head) is judged by it too.
        if let Some(b) = d["because"].as_str() {
            assert!(
                !own.contains_key(b) || residual(b),
                "dropped because of own committed {b}: {d}"
            );
        }
        for c in &conflicts {
            if let Some(name) = c["againstTx"].as_str() {
                assert!(
                    !own.contains_key(name) || residual(name),
                    "dropped against own committed {name}: {d}"
                );
            }
        }
    }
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
/// servers: the device tag only as an id's suffix (a random tag can occur in other text, such
/// as the asset's fingerprint).
fn shape(s: &Server) -> String {
    let mut head = s.head();
    head.id = String::new();
    // Only the tag as an id suffix (`Server::id`): a bare 4-letter tag can occur inside a
    // key (`eyfr` in `keyframes`), which only one of the two servers would rewrite.
    serde_json::to_string(&head)
        .unwrap()
        .replace(&format!("_{}", s.tag), "_TAG")
}

/// Sends and commits until nothing is pending, a refusal rejected; the drops. Before `hold` is
/// sent (once), another author's [`holding`] record is committed; with `strict`, every sent tx
/// the store commits must have been predicted.
fn settle(
    sess: &mut Session,
    s: &mut Server,
    dropped: &mut Vec<String>,
    hold: &mut Option<String>,
    strict: bool,
) {
    let mut flight: Flight = None;
    for _ in 0..200 {
        catch_up_some(sess, s, u64::MAX / 2, strict);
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
        if let Some(head) = sess.pending().first()
            && hold.as_ref() == Some(&head.tx_id)
        {
            *hold = None;
            holding(s);
        }
        send_head(sess, s, &mut flight, true);
    }
    panic!("not settled: {:?}", sess.pending());
}

/// Another author's record that holds a sent tx carrying [`bait`] for a client that measures:
/// the caption size [`TOO_BIG`], and a ripple caption at 0, which moves the bait (so the held
/// tx's record differs from its form) and nothing on `t1` (so the own script means the same
/// whether it is written before the record or after it).
fn holding(s: &mut Server) {
    let mut cap = op(caption(s, "$z", 0, "ab"));
    cap["mode"] = "ripple".into();
    let ops = vec![text_size(s, TOO_BIG), serde_json::from_value(cap).unwrap()];
    s.foreign("fz", ops);
}

/// Proposes `script` (own edits only) all at once (`queued`), or each once the one before it
/// committed; the head and the proposals' fates. `held`: in a [`mismeasuring`] session, the
/// `held`-th proposal carries [`bait`] and another author's [`holding`] record is committed
/// just before it is sent, so it is held and the rest (when queued) are rebased past its
/// record, which differs from its form (#599).
fn script_run(script: &[Edit], queued: bool, held: Option<usize>) -> (String, Fates) {
    let measuring = held.is_some();
    let mut hold = held.map(|k| format!("p{k}"));
    let (mut s, mut sess) = if measuring {
        mismeasuring()
    } else {
        let s = server();
        let sess = session(&s);
        (s, sess)
    };
    let mut refused = Vec::new();
    let mut dropped = Vec::new();
    for (n, e) in script.iter().enumerate() {
        let before = sess.pending().len();
        match proposal_of(&sess, &s, e, n) {
            Some(p) if held == Some(n) => {
                let mut v: Value = serde_json::from_str(&p).unwrap();
                v["ops"].as_array_mut().unwrap().insert(0, bait(&s));
                let _ = sess.propose(&v.to_string());
            }
            Some(p) => {
                let _ = sess.propose(&p);
            }
            None => {}
        }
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
            settle(&mut sess, &mut s, &mut dropped, &mut hold, !measuring);
        }
    }
    settle(&mut sess, &mut s, &mut dropped, &mut hold, !measuring);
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

/// One step of `judges_as_the_store`.
#[derive(Debug, Clone)]
enum Seen {
    Propose(Edit),
    /// A record the sessions apply at once; `true`: by the user's own second device (the
    /// stamped author).
    Foreign(Edit, bool),
    /// Both send the head (the twin's form goes to the server at the next `Deliver`): nothing
    /// queued is judged while it is in flight.
    Send,
    Deliver,
}

fn seen_act() -> impl Strategy<Value = Seen> {
    prop_oneof![
        3 => edit().prop_map(Seen::Propose),
        4 => (edit(), prop::bool::weighted(0.2)).prop_map(|(e, own)| Seen::Foreign(e, own)),
        2 => Just(Seen::Send),
        1 => Just(Seen::Deliver),
    ]
}

/// The txIds and errors of the `dropped` events of `sess` since the last call, into `out`.
fn drops(sess: &mut Session, out: &mut std::collections::BTreeMap<String, Value>) {
    for e in serde_json::to_value(sess.take_events())
        .unwrap()
        .as_array()
        .unwrap()
    {
        if e["type"] == "dropped" {
            out.insert(e["txId"].as_str().unwrap().into(), e["error"].clone());
        }
    }
}

fn tx_ids(sess: &Session) -> Vec<String> {
    sess.pending().into_iter().map(|r| r.tx_id).collect()
}

/// Both send the head of their (same) queues; the twin's form is kept for the server.
fn send_both(sess: &mut Session, twin: &mut Session, flight: &mut Flight) {
    let Some(head) = twin.pending().first().cloned() else {
        return;
    };
    if flight.is_some() || tx_ids(sess) != tx_ids(twin) {
        return;
    }
    let (a, b) = (sess.mark_sent(&head.tx_id), twin.mark_sent(&head.tx_id));
    assert_eq!(a.is_ok(), b.is_ok(), "{}: {a:?} {b:?}", head.tx_id);
    if let Ok(form) = b {
        *flight = Some((head.tx_id, form));
    }
}

/// The server takes the twin's sent form; a refusal is answered to both.
fn deliver_both(sess: &mut Session, twin: &mut Session, s: &mut Server, flight: &mut Flight) {
    if let Some((tx_id, form)) = flight.take()
        && let Err(e) = commit_form(s, form)
    {
        sess.reject(&tx_id, e.clone()).unwrap();
        twin.reject(&tx_id, e).unwrap();
    }
    catch_up(sess, s);
    catch_up(twin, s);
}

/// A judging session and a twin that does not judge take the same proposals, sends and records
/// (each applied as it is committed: the client judges at the store's head); once the client
/// drops a tx by the judgment, or at the end, the twin sends everything in order (the store
/// judging each, as of that head: a later record may change a verdict, #599), the judging one
/// following.
fn judge_run(acts: &[Seen]) {
    let mut s = server();
    let mut sess = stamped(&s);
    let mut twin = stamped(&s);
    twin.set_seen_judgment(false);
    let (mut dropped, mut ignored) = Default::default();
    let mut queued = Vec::new();
    let mut flight: Flight = None;
    for (n, a) in acts.iter().enumerate() {
        match a {
            // Proposals stop once the two queues differ: they would be written over other states.
            Seen::Propose(e) if tx_ids(&sess) == tx_ids(&twin) => {
                if let Some(p) = proposal_of(&twin, &s, e, n)
                    && sess.propose(&p).is_ok()
                {
                    queued.push(format!("p{n}"));
                    let _ = twin.propose(&p);
                }
            }
            Seen::Propose(_) => {}
            Seen::Foreign(e, own) => {
                foreign_as(&mut s, e, n, if *own { "test" } else { "other" });
                catch_up(&mut sess, &s);
                catch_up(&mut twin, &s);
            }
            Seen::Send => send_both(&mut sess, &mut twin, &mut flight),
            Seen::Deliver => deliver_both(&mut sess, &mut twin, &mut s, &mut flight),
        }
        drops(&mut sess, &mut dropped);
        drops(&mut twin, &mut ignored);
        if dropped.values().any(|e| e["details"]["seen"].is_object()) {
            break;
        }
    }
    let mut refused = std::collections::BTreeMap::new();
    if let Some((tx_id, form)) = flight.take()
        && let Err(e) = commit_form(&mut s, form)
    {
        refused.insert(tx_id.clone(), serde_json::to_value(&e).unwrap());
        sess.reject(&tx_id, e.clone()).unwrap();
        twin.reject(&tx_id, e).unwrap();
    }
    for _ in 0..200 {
        catch_up(&mut twin, &s);
        catch_up(&mut sess, &s);
        drops(&mut sess, &mut dropped);
        let Some(head) = twin.pending().first().cloned() else {
            break;
        };
        match try_send(&mut twin, &mut s, &head.tx_id) {
            Ok(_) => {}
            Err(e) => {
                refused.insert(head.tx_id.clone(), serde_json::to_value(&e).unwrap());
                twin.reject(&head.tx_id, e).unwrap();
            }
        }
    }
    catch_up(&mut sess, &s);
    drops(&mut sess, &mut dropped);
    let committed: std::collections::BTreeSet<String> = s
        .store
        .ops_since(fin_store::MAIN, 2)
        .unwrap()
        .into_iter()
        .map(|c| c.tx.tx_id)
        .collect();
    // Reasons are compared while every earlier tx committed: the two queues were the same.
    let mut same = true;
    for tx_id in &queued {
        let kept = !dropped.contains_key(tx_id);
        assert_eq!(
            kept,
            committed.contains(tx_id),
            "{tx_id}: kept by the client {kept}; dropped {:?}; refused {:?}",
            dropped.get(tx_id),
            refused.get(tx_id)
        );
        if let (true, Some(d), Some(r)) = (same, dropped.get(tx_id), refused.get(tx_id)) {
            let reason = |e: &Value| e["details"]["conflicts"][0]["reason"].clone();
            assert_eq!(reason(d), reason(r), "{tx_id}: dropped {d}, refused {r}");
        }
        same &= kept;
    }
    assert_eq!(states(&sess), serde_json::json!([]));
    assert_eq!(sess.project(), &s.head());
}

proptest! {
    #![proptest_config(config(48))]

    #[test]
    fn judges_as_the_store(acts in prop::collection::vec(seen_act(), 1..24)) {
        judge_run(&acts);
    }

    #[test]
    fn queued_equals_serial((script, held) in keyed_script()) {
        for held in [None, Some(held)] {
            let serial = script_run(&script, false, held);
            let queued = script_run(&script, true, held);
            prop_assert_eq!(queued, serial, "held: {:?}", held);
        }
    }

    #[test]
    fn own_commits_drop_nothing(acts in prop::collection::vec(mis_act(), 1..24)) {
        own_run(&acts);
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
