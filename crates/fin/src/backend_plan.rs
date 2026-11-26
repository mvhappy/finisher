//! `backend`'s reading of a server's plan (`tx.commit {dryRun: true}`, spec 4 §4.9.7 question
//! 10) and the `server.hello` features that announce it; the snapshot a commit is planned on and
//! what is sent with the commit (`CommitOpts`, the floor of #720).

use fin_core::upgrade::{RECORD_FLOOR_KEY, floor_for};
use fin_core::{CommittedTx, CoreError, Project, SCHEMA_VERSION, Tx};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The `server.hello` feature of a server that plans `tx.commit {dryRun: true}`
/// (`@finisher/contracts` `TX_COMMIT_DRY_RUN_CAPABILITY`).
pub const DRY_RUN_CAPABILITY: &str = "tx.commit.dryRun";

/// The `server.hello` feature of a server whose plan of a txId already committed answers that
/// commit marked `deduped: true` (`@finisher/contracts` `TX_COMMIT_DEDUPED_CAPABILITY`, #617).
pub const DEDUPED_CAPABILITY: &str = "tx.commit.dryRun.deduped";

/// The floor to send beside this build's tx to a server whose snapshot is at `served` (#720,
/// owner ruling option 1, as the WASM client's `Session::send_floor`): this build's reader floor
/// when the server is behind it, so the older server reads the edit strictly and stores it at
/// its own version; `None` to a server at this build's version (the form it always got).
pub fn send_floor(served: u32) -> Option<u32> {
    (served < SCHEMA_VERSION)
        .then(|| floor_for(SCHEMA_VERSION))
        .flatten()
}

/// A project at a revision. `generation` (`{incarnation, n}`, read together with `rev`) is
/// sent back with the commit, so a branch rewound or a database rebuilt in between refuses it
/// with `HISTORY_REWOUND` instead of rebasing it over a history this command never saw.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub rev: u64,
    pub project: Project,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<Value>,
    /// The model schema the server served the project at (`project.schemaVersion` on the wire),
    /// read before anything upcasts it ([`Snapshot::from_served`]): how far behind this build
    /// the server is (#720, [`send_floor`]). `None` for a snapshot no server served.
    #[serde(skip)]
    pub served_schema: Option<u32>,
}

/// How a commit is sent, beyond the tx: `expect_rev`, the branch head the edits were written
/// against (`tx.commit`'s `expectRev`; `fin apply`'s `expect.rev`); `seen_generation`, the
/// generation `tx.seenRev` was read at (`seenGeneration`, arch D41, `seen::write`);
/// `min_schema_version`, the floor sent beside the tx (`tx.minSchemaVersion`) to a server behind
/// this build (#720, [`send_floor`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommitOpts {
    pub expect_rev: Option<u64>,
    pub seen_generation: Option<Value>,
    pub min_schema_version: Option<u32>,
}

impl Snapshot {
    /// A `snapshot.get` answer as the server sent it: [`Snapshot::served_schema`] is the
    /// version on the wire (#720), whatever the project is read as after.
    pub fn from_served(v: Value) -> Result<Snapshot, serde_json::Error> {
        let served = v
            .pointer("/project/schemaVersion")
            .and_then(Value::as_u64)
            .and_then(|s| u32::try_from(s).ok());
        let mut snapshot: Snapshot = serde_json::from_value(v)?;
        snapshot.served_schema = served;
        Ok(snapshot)
    }
}

/// `tx.commit`'s payload for `tx` (a plan adds `dryRun`): the snapshot's `generation`,
/// `opts`' `expectRev` and `seenGeneration` when set, and its floor in the tx
/// (`tx.minSchemaVersion`) when set and the tx is at this build's version.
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
    if let Some(floor) = opts
        .min_schema_version
        .filter(|_| tx.schema_version == SCHEMA_VERSION)
    {
        payload["tx"][RECORD_FLOOR_KEY] = json!(floor);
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

    /// #720: `fin` one model step ahead of its server sends its floor beside its version, and a
    /// server one step behind stores a plain edit at its own version. The server one step
    /// behind this build is older code; its rule is relative to its version (a tx one above it
    /// whose floor it meets), so the sent tx is shifted up one step and given to this build's
    /// reader (`accept_ahead`, then the strict decode) and store, as a server at
    /// `SCHEMA_VERSION` one step behind a writer at `SCHEMA_VERSION + 1` would read it.
    #[test]
    fn a_tx_to_a_server_behind_carries_the_floor_and_is_stored_at_its_version() {
        assert_eq!(
            send_floor(SCHEMA_VERSION),
            None,
            "a server at this version: no floor"
        );
        assert_eq!(send_floor(SCHEMA_VERSION - 1), floor_for(SCHEMA_VERSION));
        // After a breaking last step (schema 11, #724) no server behind reads this build's
        // edits: nothing to send it a floor with, so the rest needs an additive last step.
        let Some(floor) = send_floor(SCHEMA_VERSION - 1) else {
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let rate = fin_core::Rational::from_int(30);
        let mut store = fin_store::Store::create(
            &tmp.path().join("server-data"),
            &tmp.path().join("p"),
            "Demo",
            rate,
            None,
        )
        .unwrap();
        let (rev, head) = store.snapshot("main").unwrap();
        let ops = json!([{ "op": "marker.add", "id": "$m", "timeline": head.timelines[0].id,
                           "at": "1", "label": "m" }]);
        let tx = Tx {
            tx_id: "01JC0000000000000000000720".into(),
            author: "fin".into(),
            branch: "main".into(),
            base_rev: rev,
            schema_version: SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
            ops: serde_json::from_value(ops).unwrap(),
        };
        let opts = CommitOpts {
            min_schema_version: Some(floor),
            ..CommitOpts::default()
        };
        let mut sent = commit_payload("p1", &tx, None, &opts)["tx"].take();
        assert_eq!(sent["schemaVersion"], json!(SCHEMA_VERSION));
        assert_eq!(sent[RECORD_FLOOR_KEY], json!(floor));
        // A tx at another version than this build's goes without it.
        let older = Tx {
            schema_version: SCHEMA_VERSION - 1,
            ..tx.clone()
        };
        assert!(
            commit_payload("p1", &older, None, &opts)["tx"]
                .get(RECORD_FLOOR_KEY)
                .is_none()
        );
        // One step up: the writer one step ahead, the server at this build's version.
        sent["schemaVersion"] = json!(SCHEMA_VERSION + 1);
        sent[RECORD_FLOOR_KEY] = json!(floor + 1);
        let ahead = fin_core::upgrade::accept_ahead(&mut sent).unwrap();
        assert_eq!(
            ahead,
            Some(SCHEMA_VERSION + 1),
            "the server meets the floor"
        );
        let read: Tx = serde_json::from_value(sent).unwrap();
        let c = store.commit(read).unwrap();
        assert_eq!(
            c.tx.schema_version, SCHEMA_VERSION,
            "stored at the server's version"
        );
        assert_eq!(c.rev, rev + 1);
    }
}
