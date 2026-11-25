//! `backend`'s reading of a server's plan (`tx.commit {dryRun: true}`, spec 4 §4.9.7 question
//! 10) and the `server.hello` features that announce it.

use fin_core::{CommittedTx, CoreError, Tx};
use serde_json::{Value, json};

use super::CommitOpts;

/// The `server.hello` feature of a server that plans `tx.commit {dryRun: true}`
/// (`@finisher/contracts` `TX_COMMIT_DRY_RUN_CAPABILITY`).
pub const DRY_RUN_CAPABILITY: &str = "tx.commit.dryRun";

/// The `server.hello` feature of a server whose plan of a txId already committed answers that
/// commit marked `deduped: true` (`@finisher/contracts` `TX_COMMIT_DEDUPED_CAPABILITY`, #617).
pub const DEDUPED_CAPABILITY: &str = "tx.commit.dryRun.deduped";

/// `tx.commit`'s payload for `tx` (a plan adds `dryRun`): the snapshot's `generation`, and
/// `opts`' `expectRev` and `seenGeneration` when set.
pub(super) fn commit_payload(
    project_id: &str,
    tx: &Tx,
    generation: Option<&Value>,
    opts: &CommitOpts,
) -> Value {
    let mut payload = json!({ "projectId": project_id, "tx": tx });
    if let Some(g) = generation {
        payload["generation"] = g.clone();
    }
    if let Some(rev) = opts.expect_rev {
        payload["expectRev"] = json!(rev);
    }
    if let Some(g) = &opts.seen_generation {
        payload["seenGeneration"] = g.clone();
    }
    payload
}

/// A server's answer to `tx.commit {dryRun: true}`: the commit the tx would make, or, when its
/// txId is already committed, that commit (the store dedupes on the key).
#[derive(Debug, Clone, PartialEq)]
pub struct ServerPlan {
    pub commit: CommittedTx,
    /// `Some(true)`: `commit` is the txId's commit, not a plan; `Some(false)`: a plan; `None`:
    /// a server that does not announce [`DEDUPED_CAPABILITY`], whose answer may be either.
    pub deduped: Option<bool>,
}

impl ServerPlan {
    /// `value`, the answer, from a server that marks (`marks`) or does not.
    pub(super) fn read(value: Value, marks: bool) -> Result<Self, CoreError> {
        let deduped = marks.then(|| value.get("deduped") == Some(&Value::Bool(true)));
        let commit = serde_json::from_value(value.clone())
            .map_err(|e| super::unexpected("tx.commit", e, &value))?;
        Ok(Self { commit, deduped })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn answer(deduped: Option<bool>) -> Value {
        let mut v = json!({
            "rev": 2,
            "tx": { "txId": "k", "author": "a", "branch": "main", "baseRev": 1,
                    "schemaVersion": fin_core::SCHEMA_VERSION, "ops": [] },
            "bindings": {},
            "diff": { "changes": [], "shifts": [] },
        });
        if let Some(d) = deduped {
            v["deduped"] = json!(d);
        }
        v
    }

    /// A marking server's `deduped: true` is the key's commit, its absence a plan; an older
    /// server's answer is neither (#617).
    #[test]
    fn reads_the_marker_only_from_a_server_that_marks() {
        let read = |v, marks| ServerPlan::read(v, marks).unwrap().deduped;
        assert_eq!(read(answer(Some(true)), true), Some(true));
        assert_eq!(read(answer(None), true), Some(false));
        assert_eq!(read(answer(None), false), None);
        assert_eq!(read(answer(Some(true)), false), None);
        let plan = ServerPlan::read(answer(Some(true)), true).unwrap();
        assert_eq!(plan.commit.rev, 2);
        assert_eq!(plan.commit.tx.tx_id, "k");
    }
}
