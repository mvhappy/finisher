//! `Builder`'s check of `fin apply`'s `expect.rev` against the snapshot it read (plan 7G
//! Decision 6), before any edit is planned: a head that moved is the answer, not an edit it
//! broke; and [`Builder::placeholder_of`], the reference an op names for a working-copy id.

use fin_core::CoreError;

use super::super::{Globals, lookup};
use super::Builder;
use crate::output::{USAGE, VALIDATION, exit_code};

impl Builder<'_> {
    /// The reference an op names for `id`, an id read from the working copy: the placeholder
    /// that bound it when an earlier step of this tx made it, else `id` (a committed id). A
    /// working id (`MemIds`) never reaches a record (#670 review; `push_composed` does the same
    /// for composed ops).
    pub(crate) fn placeholder_of(&self, id: &str) -> String {
        (self.bound.iter())
            .find(|(_, bound)| bound.as_str() == id)
            .map_or_else(|| id.to_owned(), |(placeholder, _)| placeholder.clone())
    }

    /// `CONFLICT {reason: headMoved, expected, head, txId, branch}` (exit 4, the store's own
    /// error) when the snapshot's head is not `expected`, checked after [`Builder::look_up`]:
    /// a key that already committed answers its commit instead. A dry run compares with `!=`
    /// (it predicts the commit's refusal from the snapshot); a commit refuses here only a head
    /// past `expected` (revs only grow), and leaves a snapshot behind it (a lagging read) to
    /// the server's `expectRev`, unless an edit fails against it ([`Builder::refuse_behind`]).
    pub(crate) fn expect_head(
        &mut self,
        globals: &Globals,
        expected: Option<u64>,
    ) -> Result<(), CoreError> {
        let head = self.base.rev;
        let dry = globals.dry_run || self.backend.dry_run_only();
        let Some(expected) = expected.filter(|e| if dry { *e != head } else { *e < head }) else {
            return Ok(());
        };
        if self.replay.is_some() {
            return Ok(());
        }
        // A keyed attempt whose key committed since it was looked up (another attempt's
        // commit moved the head): that commit is the answer.
        if let Some(key) = self.tx_key.clone().filter(|_| !self.backend.dry_run_only()) {
            match lookup(self.backend, &key) {
                Ok(Some(c)) => return self.adopt(c),
                Err(aside) if aside.code == "TX_SET_ASIDE" => return Err(aside),
                _ => {}
            }
        }
        Err(self.head_moved(globals, expected))
    }

    /// Notes a commit whose snapshot is behind `expected` (a lagging read, another server's
    /// rev, a typo): an edit that fails against it locally is then answered `headMoved`
    /// ([`Builder::moved_or`]). Nothing for a snapshot at or past `expected`, or for a dry run
    /// (refused before planning).
    pub(crate) fn refuse_behind(&mut self, globals: &Globals, expected: Option<u64>) {
        let dry = globals.dry_run || self.backend.dry_run_only();
        self.behind = expected.filter(|e| !dry && *e > self.base.rev);
    }

    /// `e`, an edit's failure in local planning before anything is sent: against a snapshot
    /// behind `expect.rev` ([`Builder::refuse_behind`]) a usage or validation error is
    /// `headMoved`, as a dry run answers before planning, since the edit failed against a state
    /// older than the spec's (#477). A server's answer to a commit sent with `expectRev` is not
    /// passed here: the server took that rev, so its rejection is the edit's own.
    pub(crate) fn moved_or(&self, globals: &Globals, e: CoreError) -> CoreError {
        match self.behind {
            Some(expected)
                if e.details.get("line").is_some()
                    && matches!(exit_code(&e.code, e.class.as_deref()), USAGE | VALIDATION) =>
            {
                self.head_moved(globals, expected)
            }
            _ => e,
        }
    }

    /// `CONFLICT {reason: headMoved, expected, head, txId, branch}` for the snapshot's head.
    fn head_moved(&self, globals: &Globals, expected: u64) -> CoreError {
        let mut tx = self.tx(Vec::new());
        tx.tx_id = (globals.idem_key.clone()).unwrap_or_else(|| ulid::Ulid::new().to_string());
        // The store names the branch by id; the reference resolves to it when it can.
        if let Some(id) = (super::super::branch::list(self.backend, true).ok())
            .and_then(|views| super::super::branch::find(&views, &self.branch).ok())
            .and_then(|v| v["id"].as_str().map(str::to_string))
        {
            tx.branch = id;
        }
        fin_store::head_moved(&tx, expected, self.base.rev)
    }
}
