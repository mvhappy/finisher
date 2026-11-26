//! A recovered record is a copy, as a cherry-pick's: the judge never saw it, so it carries no
//! `seenRev` (nor the original's stack or subject), even when the quarantined one did (#746).

use fin_core::{SCHEMA_VERSION, Tx};
use fin_store::{CommitOpts, MAIN};

use super::integration_support::diverge::Split;
use super::integration_support::*;
use super::tagged_recover::{a0, diverged};
use super::{create_all, kinds};

#[test]
fn a_recovered_copy_carries_no_seen_rev() {
    let e = env();
    let Split { mut a, .. } = diverged(&e, |a| {
        let a1 = a0(a);
        let base = a.head(MAIN);
        let opts = CommitOpts {
            expect_rev: None,
            active_only: false,
            seen_generation: Some(a.generation_token(MAIN)),
        };
        let t = Tx {
            tx_id: "x1".into(),
            author: "test".into(),
            branch: MAIN.into(),
            base_rev: base,
            schema_version: SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: Some(base),
            stack: None,
            subject: None,
            ops: vec![insert(0, &a1)],
        };
        let c = a.commit_expecting(t, None, &opts).unwrap();
        assert_eq!(c.tx.seen_rev, Some(base));
    });
    let r = create_all(&mut a, "rec1");
    assert_eq!(kinds(&r.committed), ["branch", "cherryPick"]);
    assert_eq!(r.committed[1].tx.seen_rev, None);
}
