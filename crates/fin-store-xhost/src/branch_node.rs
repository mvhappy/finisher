//! The branch a node writes and reports (U2 stage 3 Task 14, the `branch-*` rows): `--branch
//! <name>` on `holder`, `contender` and `follower` resolves to the branch's id, which the node
//! commits to and whose lease it reports (`lease`, `beat`, `readOnly`, and `leaseBranch` on
//! every event that carries a lease). `--delete-record-at-ms T` deletes the branch's lease
//! record under its holder (§3.13 item 18, `branch-deleted`).

use std::time::{Duration, Instant};

use fin_store::lease::branch::BranchLease;
use fin_store::lease::{LeaseState, names};
use fin_store::{MAIN, ReadOnlyReason, Store};
use serde_json::{Value, json};

use crate::emit::lease_parts;
use crate::node::{LIGHT, Node, same_lease};

/// How long a node waits for its branch to arrive (a share's directory cache may hide the
/// creator's export for a while).
const RESOLVE_FOR: Duration = Duration::from_secs(90);

/// Whether `role` takes `--branch` as the branch it writes (the history roles take it as the
/// display name of the branch they make or merge).
pub fn takes_branch(role: &str) -> bool {
    matches!(role, "holder" | "contender" | "follower")
}

/// The id of branch `name` (a display name or an id; `main` is `main`), importing until it
/// arrives.
pub fn resolve(store: &mut Store, name: &str) -> Result<String, String> {
    if name == MAIN {
        return Ok(MAIN.to_string());
    }
    let until = Instant::now() + RESOLVE_FOR;
    loop {
        let found = (store.branches(true).map_err(|e| e.to_string())?.into_iter())
            .find(|b| b.id == name || b.name == name);
        if let Some(b) = found {
            return Ok(b.id);
        }
        if Instant::now() >= until {
            return Err(format!("branch {name} not found"));
        }
        store.poll_now_for_test();
        store
            .tick_with(Instant::now(), LIGHT)
            .map_err(|e| e.to_string())?;
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// The branches whose lease record in `dir` names `device_hash` and reads released: what a
/// clean close let go, each with the instant its release write landed (`atMs`: the record's
/// mtime, the share's time), logged in `closed` so the analyser tells a re-take of a released
/// record from a takeover. A record already re-taken by then is not listed (the gain's
/// `previous.released` says it).
pub fn released_records(dir: &std::path::Path, device_hash: &str) -> Vec<Value> {
    let leases = dir.join(".finisher").join(names::LEASES_DIR);
    let mut out: Vec<Value> = (std::fs::read_dir(&leases).into_iter().flatten().flatten())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let Some(names::LeaseFile::Record(b)) = names::parse_leases_entry(&name) else {
                return None;
            };
            let r = fin_store::lease::record::decode_branch(&std::fs::read(e.path()).ok()?)?;
            let at = (e.metadata().ok()?.modified().ok()?)
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_millis();
            (r.released && r.server_id == device_hash).then(|| json!({ "branch": b, "atMs": at }))
        })
        .collect();
    out.sort_by(|x, y| x["branch"].as_str().cmp(&y["branch"].as_str()));
    out
}

impl Node<'_> {
    /// The node's branch's lease, as the store sees it (no I/O).
    pub fn lease(&self) -> LeaseState {
        self.store.lease_state_of(&self.branch)
    }

    /// The node's branch's held lease, if any.
    pub fn held(&self) -> Option<&BranchLease> {
        self.store.lease_of(&self.branch)
    }

    /// Why the node's branch is read-only (for `main`: the project's reason, else `main`'s).
    pub fn read_only(&self) -> Option<ReadOnlyReason> {
        if self.branch == MAIN {
            self.store.main_read_only()
        } else {
            self.store.read_only_for(&self.branch)
        }
    }

    /// Deletes the branch's lease record in the folder, as a user or a sync client would
    /// (`--delete-record-at-ms`), and logs it (`recordDeleted`).
    pub fn delete_record(&mut self) {
        let path = (self.a.dir.join(".finisher").join(names::LEASES_DIR))
            .join(names::branch_record(&self.branch));
        let r = std::fs::remove_file(&path);
        let l = self.lease();
        self.em.emit(
            "recordDeleted",
            Some(&l),
            json!({ "ok": r.is_ok(), "error": r.err().map(|e| e.to_string()) }),
        );
    }

    /// Emits what changed in memory: the lease, the read-only reason, heartbeats. No I/O.
    pub fn observe(&mut self, why: &str) {
        let l = self.lease();
        if self.seen.lease.as_ref().is_none_or(|p| !same_lease(p, &l)) {
            let from = self.seen.lease.as_ref().map(|p| lease_parts(p).0);
            let gained = matches!(l, LeaseState::Held { .. });
            self.ever_held |= gained;
            let previous = self.held().filter(|_| gained).map(|x| {
                let p = x.previous();
                json!({ "record": p.record, "damaged": p.damaged, "released": p.released, "claims": p.claims })
            });
            let reason = match &l {
                LeaseState::Lost { reason, .. } => json!(reason),
                _ => Value::Null,
            };
            self.em.emit(
                "lease",
                Some(&l),
                json!({ "from": from, "detail": l, "reason": reason, "previous": previous, "at": why }),
            );
            self.seen.lease = Some(l.clone());
        }
        // A sample at least every 500 ms: the analyser bounds what this process believed
        // between changes by these.
        if self
            .seen
            .alive
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(500))
        {
            self.em.emit("alive", Some(&l), json!({ "at": why }));
            self.seen.alive = Some(Instant::now());
        }
        let ro = self.read_only();
        if self.seen.read_only != Some(ro) {
            self.em.emit("readOnly", Some(&l), json!({ "reason": ro }));
            self.seen.read_only = Some(ro);
        }
        if let Some(x) = self.held() {
            let b = (x.epoch(), x.heartbeats(), x.failed_heartbeats());
            if self.seen.beats != Some(b) {
                let ok = self.seen.beats.is_none_or(|p| p.0 != b.0 || p.1 != b.1);
                self.em.emit(
                    if ok { "beat" } else { "beatFailed" },
                    Some(&l),
                    json!({ "beatEpoch": b.0, "heartbeats": b.1, "failed": b.2 }),
                );
                self.seen.beats = Some(b);
            }
        }
    }
}
