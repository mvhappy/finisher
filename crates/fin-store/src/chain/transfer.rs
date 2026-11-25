//! Transfers on a branch's chain (U2 stage 2, spec 4 §4.9.4 "Branch authority"), resolved
//! after Decision 33 and before the epoch rule (§3.6.2 step 6).
//!
//! Along each line from the branch start the *effective appender* is the latest valid
//! transfer, else the `branch` record's `appender` (the line's first record on a format-4
//! branch), else `"home"` on `main` (a branch without a fork point). A transfer is valid when
//! its `from` is the effective appender before it and it is written right after `at`
//! (`seq = at.seq + 1`, its parent is `at.hash`); an invalid one is `MALFORMED`. At one seq a
//! valid transfer beats every sibling that is not one, whatever the epochs and the storage
//! kind (never a `CHAIN_FORK`); among valid transfers the lowest `txHash` wins. A transfer
//! whose parent record is set aside falls with it (it is in the losing subtree).
//!
//! The DB's unexported tail is checked the same way ([`Transfers::tail`]): its first record
//! not in the folder is a valid transfer when it is one on the line it continues.

use super::graph::{Graph, ROOT};
use super::{Auth, Known};

/// What the walk knows about each node's authority.
pub(super) struct Transfers {
    /// Per node: why it is an invalid transfer (`None`: valid, or not a transfer).
    pub(super) invalid: Vec<Option<String>>,
    /// Per node: whether it is a valid transfer.
    pub(super) valid: Vec<bool>,
    /// Per node: the effective appender after it (`None`: unknown).
    eff: Vec<Option<String>>,
}

impl Transfers {
    pub(super) fn of(g: &Graph<'_>, known: &Known) -> Transfers {
        let n = g.nodes.len();
        let mut eff: Vec<Option<&str>> = vec![None; n];
        let mut invalid = vec![None; n];
        let mut valid = vec![false; n];
        let start = known.fork.is_none().then_some(fin_core::record::FROM_HOME);
        for &i in &g.order {
            let node = &g.nodes[i];
            let p = node.parent.unwrap_or(ROOT);
            let before = if p == ROOT { start } else { eff[p] };
            eff[i] = match &node.meta.auth {
                Some(Auth::Branch { appender }) if p == ROOT => Some(appender.as_str()),
                Some(Auth::Transfer {
                    appender,
                    from,
                    at_seq,
                    at_hash,
                }) => {
                    let placed = p != ROOT
                        && g.nodes[p].meta.tx_hash == *at_hash
                        && node.meta.seq == at_seq + 1;
                    if !placed {
                        invalid[i] = Some(format!(
                            "a transfer not written right after its at (seq {at_seq})"
                        ));
                        before
                    } else if before != Some(from.as_str()) {
                        invalid[i] = Some(format!(
                            "a transfer from {from:?}, but the effective appender is {}",
                            before.map_or("unknown".to_string(), |b| format!("{b:?}"))
                        ));
                        before
                    } else {
                        valid[i] = true;
                        Some(appender.as_str())
                    }
                }
                _ => before,
            };
        }
        Transfers {
            invalid,
            valid,
            eff: eff.into_iter().map(|e| e.map(str::to_string)).collect(),
        }
    }

    /// Whether the tail record `auth` (written after node `at`; a transfer is never a branch's first record) is a
    /// valid transfer: placed right after `at` and from the effective appender there.
    pub(super) fn tail(&self, g: &Graph<'_>, at: usize, auth: Option<&Auth>) -> bool {
        let Some(Auth::Transfer {
            from,
            at_seq,
            at_hash,
            ..
        }) = auth
        else {
            return false;
        };
        if at == ROOT {
            return false;
        }
        let node = &g.nodes[at];
        node.meta.tx_hash == *at_hash
            && node.meta.seq == *at_seq
            && self.eff[at].as_deref() == Some(from.as_str())
    }
}
