//! `fin server reset-id` (sub-project 4 spec §4.9.7 check 4, U2 stage 2): offline, it marks this
//! server data's id for renewal at the next open (`renewed_reason` `reset`), and refuses
//! `SERVER_RUNNING` while a finisherd holds this server data's `finisherd.lock`.

use crate::support;

use std::fs::{File, OpenOptions};

use fin_store::server_id::{server_id, server_identity};
use serde_json::json;
use support::{assert_error, fin, ok};

#[test]
fn reset_id_renews_the_id_at_the_next_open() {
    let tmp = tempfile::tempdir().unwrap();
    let sd = tmp.path().join("server-data");
    let cwd = tmp.path();
    // No id yet: nothing to reset, and nothing created.
    let none = ok(fin(&sd, cwd, &["server", "reset-id"]));
    assert_eq!(none, json!({ "reset": false }));
    assert!(!sd.join("server-id").exists());
    let old = server_id(&sd).unwrap();
    let done = ok(fin(&sd, cwd, &["server", "reset-id"]));
    assert_eq!(done, json!({ "reset": true, "serverId": old }));
    let next = server_identity(&sd).unwrap();
    assert_ne!(next.id(), old);
    assert_eq!(next.renewed_reason(), Some("reset"));
    let p = "01jbcdefghjkmnpqrstvwxyz00";
    assert_ne!(
        fin_store::devices::device_hash(p, &old),
        fin_store::devices::device_hash(p, next.id())
    );
    assert_eq!(server_identity(&sd).unwrap().renewed(), None, "once");
}

#[test]
fn reset_id_refuses_while_finisherd_runs() {
    let tmp = tempfile::tempdir().unwrap();
    let sd = tmp.path().join("server-data");
    let id = server_id(&sd).unwrap();
    // A running finisherd holds `finisherd.lock` (apps/finisherd/src/lock.ts) for its lifetime.
    let lock: File = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(sd.join("finisherd.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    let run = fin(&sd, tmp.path(), &["server", "reset-id"]);
    assert_error(&run, 5, "SERVER_RUNNING");
    drop(lock);
    assert_eq!(server_identity(&sd).unwrap().id(), id, "nothing marked");
    // Never with --dry-run or --idem-key: it changes the server data, offline.
    for flag in ["--dry-run", "--idem-key=k"] {
        let run = fin(&sd, tmp.path(), &["server", "reset-id", flag]);
        assert_eq!(run.code, 2, "{flag}: {}", run.stdout);
    }
    assert_eq!(server_identity(&sd).unwrap().id(), id);
}
