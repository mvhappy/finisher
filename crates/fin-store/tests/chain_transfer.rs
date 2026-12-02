//! Transfers in chain resolution (U2 stage 2, spec 4 §4.9.4 "Branch authority"): a server's
//! own unexported transfer competes as a transfer (never by epoch, never a fork), the verdict
//! a follower that sees it exported reaches; an invalid transfer never competes.

use crate::chain_support;

use chain_support::*;
use fin_store::chain::Auth;
use serde_json::json;

/// A transfer of `main` from `from` to `to`, written right after `at` (`seq`, `hash`).
fn transfer(tx: &str, at: (u64, &str), from: &str, to: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "txId": tx,
        "seq": at.0 + 1,
        "parentHash": at.1,
        "kind": "branchSet",
        "appender": to,
        "from": from,
        "at": {"seq": at.0, "hash": at.1},
    }))
    .unwrap()
}

fn seg(prev: &SegRef, epoch: u64, records: Vec<Vec<u8>>) -> SegRef {
    build(epoch, Some(prev.hash().to_string()), records, vec![], 0)
}

/// `(txId, reason)` of each quarantined record.
fn reasons(r: &Resolution) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = r
        .quarantine
        .iter()
        .flat_map(|(s, q)| {
            let why = match q {
                QuarantineReason::StaleEpoch => "STALE_EPOCH",
                QuarantineReason::Transferred => "TRANSFERRED",
                QuarantineReason::Malformed(_) => "MALFORMED",
            };
            s.txs()
                .iter()
                .map(move |m| (m.tx_id.clone(), why.to_string()))
        })
        .collect();
    out.sort();
    out
}

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

/// `main` with `t1` exported; the tail is a transfer `T` from home after it, at `tail_epoch`;
/// the folder holds `R2`, an ordinary record at `t1`'s next seq, at `folder_epoch`.
fn tail_transfer(
    kind: fin_store::storage_kind::StorageKind,
    lease: bool,
    tail_epoch: u64,
    folder_epoch: u64,
) -> (Vec<SegRef>, Known) {
    let s1 = next(None, 1, &["t1"]);
    let t1 = s1.txs()[0].tx_hash.clone();
    let t = build(
        1,
        Some(s1.hash().into()),
        vec![transfer("T", (1, &t1), "home", "x")],
        vec![],
        0,
    );
    let r2 = next(Some(&s1), folder_epoch, &["R2"]);
    let mut k = with_tail(known(&[&s1], kind), &t, tail_epoch);
    k.holds_lease = lease;
    k.tail_auth.insert(
        t.txs()[0].tx_hash.clone(),
        Auth::Transfer {
            appender: "x".into(),
            from: "home".into(),
            at_seq: 1,
            at_hash: t1,
        },
    );
    (vec![s1, r2], k)
}

/// The holder's unexported transfer beats a higher-epoch ordinary sibling, with or without
/// the lease, on any storage, and an equal epoch is no fork.
#[test]
fn an_unexported_transfer_competes_as_a_transfer() {
    for (kind, lease, tail_epoch, folder_epoch) in [
        (LOCAL, true, 1, 5),
        (LOCAL, false, 1, 5),
        (LOCAL, true, 3, 3),
        (SYNC, true, 1, 5),
        (SYNC, false, 1, 5),
        (SYNC, false, 3, 3),
    ] {
        let case = format!("{kind:?} lease {lease} epochs {tail_epoch}/{folder_epoch}");
        let (segs, k) = tail_transfer(kind, lease, tail_epoch, folder_epoch);
        let r = resolve(&segs, &k);
        no_fork(&r);
        assert!(!r.local_tail_diverged, "{case}: {r:#?}");
        assert!(applied(&r).is_empty(), "{case}: {r:#?}");
        assert_eq!(reasons(&r), pairs(&[("R2", "TRANSFERRED")]), "{case}");
    }
}

/// A follower that sees the transfer exported reaches the same verdict.
#[test]
fn a_follower_agrees_with_the_holder() {
    let s1 = next(None, 1, &["t1"]);
    let t1 = s1.txs()[0].tx_hash.clone();
    let t = build(
        1,
        Some(s1.hash().into()),
        vec![transfer("T", (1, &t1), "home", "x")],
        vec![],
        0,
    );
    let r2 = next(Some(&s1), 5, &["R2"]);
    let r = resolve(&[s1.clone(), t, r2], &known(&[&s1], LOCAL));
    no_fork(&r);
    assert_eq!(applied(&r), ids(&["T"]));
    assert_eq!(reasons(&r), pairs(&[("R2", "TRANSFERRED")]));
}

/// A tail record that is not a valid transfer (its `from` is not the effective appender)
/// competes by the epoch rule as before.
#[test]
fn an_invalid_tail_transfer_competes_by_epoch() {
    let (segs, mut k) = tail_transfer(LOCAL, true, 1, 5);
    for a in k.tail_auth.values_mut() {
        if let Auth::Transfer { from, .. } = a {
            *from = "someone".into();
        }
    }
    let r = resolve(&segs, &k);
    no_fork(&r);
    assert!(r.local_tail_diverged, "{r:#?}");
    assert_eq!(applied(&r), ids(&["R2"]));
}

/// An invalid (`MALFORMED`) transfer never competes: beside an ordinary record it does not
/// win the epoch rule, and beside a valid transfer it is `MALFORMED`, not `TRANSFERRED`.
#[test]
fn a_malformed_transfer_is_no_candidate() {
    let s1 = next(None, 1, &["t1"]);
    let t1 = s1.txs()[0].tx_hash.clone();
    let bad = seg(&s1, 9, vec![transfer("M", (1, &t1), "someone", "y")]);
    let ok = seg(&s1, 1, vec![transfer("V", (1, &t1), "home", "x")]);
    let r2 = next(Some(&s1), 5, &["R2"]);
    let k = known(&[&s1], LOCAL);

    let r = resolve(&[s1.clone(), bad.clone(), r2.clone()], &k);
    no_fork(&r);
    assert_eq!(applied(&r), ids(&["R2"]));
    assert_eq!(reasons(&r), pairs(&[("M", "MALFORMED")]));

    let r = resolve(&[s1.clone(), bad, ok, r2], &k);
    no_fork(&r);
    assert_eq!(applied(&r), ids(&["V"]));
    assert_eq!(
        reasons(&r),
        pairs(&[("M", "MALFORMED"), ("R2", "TRANSFERRED")])
    );
}
