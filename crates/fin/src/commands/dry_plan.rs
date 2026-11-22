//! `--dry-run`'s answer for a write (spec 4 §4.9.7 question 10): the server's plan, which
//! names the ids the commit mints (`t3_<tag>`), when a server plans (`tx.commit {dryRun:
//! true}`, announced as `tx.commit.dryRun`); offline, or on a server without it, the local plan
//! with `MemIds`, which names bare ids.

use fin_core::{CoreError, MemIds, Tx, apply_tx};
use serde_json::{Value, json};

use super::{Builder, batch_fonts};

impl Builder<'_> {
    /// The dry run's document for `tx` (`pins`: the font pins before the steps' ops): its
    /// bindings and diff, and the minted keyframe keys echoed into `resolved` as a commit's are.
    pub(super) fn dry_answer(
        &self,
        tx: &Tx,
        pins: usize,
        mut resolved: Value,
        fonts: Option<Value>,
    ) -> Result<Value, CoreError> {
        let planned = match self.backend.dry_run_only() {
            true => None,
            false => (self.backend.plan_commit(tx, self.base.generation.as_ref()))
                .map_err(|e| self.at_line(e, pins))?,
        };
        let (bindings, diff) = match planned {
            Some(c) => {
                let sent = Some((tx.ops.as_slice(), pins, self.step_ops.as_slice()));
                let ops = &c.tx.ops;
                let owner =
                    super::super::echo_owner::owner(resolved.is_array(), sent, ops, &self.inputs);
                super::super::keyframe::echo_key(&mut resolved, &c, &owner);
                (c.bindings, c.diff)
            }
            None => {
                let project = &self.base.project;
                let applied = apply_tx(project, tx, &mut MemIds::after(project))?;
                (applied.bindings, applied.diff)
            }
        };
        let mut doc = json!({
            "dryRun": true,
            "txId": tx.tx_id,
            "bindings": bindings,
            "diff": diff,
            "resolved": resolved,
        });
        batch_fonts(&mut doc, fonts);
        Ok(doc)
    }
}
