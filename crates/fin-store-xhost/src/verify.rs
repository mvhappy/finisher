//! `verify`: the folder as a fresh reader resolves it, and the raw folder evidence.
//!
//! Events: `opened`, `verify` (`Store::verify`), `status`, `chain` (the resolved `main`
//! rows, every branch's rows in `all`, and the quarantine), `hashes` (every branch's head,
//! the state and index hashes), `folder` (every segment with its records' seq, txId and txHash,
//! the lease files: `leases/` records, claims and beats, the probes; and anything else found).

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use fin_core::CoreError;
use fin_store::lease::LeaseState;
use fin_store::scan::{self, Entry};
use fin_store::{MAIN, Store};
use serde_json::{Value, json};

use crate::Args;
use crate::db::Db;
use crate::emit::Emitter;

fn mtime_ms(m: &std::fs::Metadata) -> Option<i64> {
    let t = m.modified().ok()?;
    let d = t.duration_since(UNIX_EPOCH).ok()?;
    i64::try_from(d.as_millis()).ok()
}

fn hash(b: &[u8]) -> String {
    format!("blake3:{}", blake3::hash(b).to_hex())
}

/// One lease record's JSON: a placeholder (a no-hard-links publish cut short, #55), damaged, or
/// the record `decode` reads.
fn record_json(bytes: Option<Vec<u8>>, decode: impl Fn(&[u8]) -> Option<Value>) -> Value {
    match bytes {
        None => Value::Null,
        Some(b) if b.is_empty() => json!({ "placeholder": true }),
        Some(b) => match decode(&b) {
            Some(r) => r,
            None => json!({ "damaged": true, "len": b.len() }),
        },
    }
}

/// `branches[b]`, made empty if missing.
fn entry<'a>(branches: &'a mut serde_json::Map<String, Value>, b: &str) -> &'a mut Value {
    branches
        .entry(b.to_string())
        .or_insert_with(|| json!({ "record": null, "claims": [] }))
}

/// The lease files: `leases/` (U2 stage 3: `main`'s record as `record` and its claims as
/// `claims`, every branch's in `branches`, the beats) and the probes in `.finisher/`; an older
/// build's `lease.json` and claims as `project`. Ids are device hashes.
fn lease_files(dir: &std::path::Path) -> Value {
    use fin_store::lease::names::{self, LeaseFile};
    use fin_store::lease::{beat, record};
    let fin = dir.join(".finisher");
    let leases = fin.join(names::LEASES_DIR);
    let mut branches = serde_json::Map::new();
    let mut beats = Vec::new();
    let mut temps = Vec::new();

    if let Ok(rd) = std::fs::read_dir(&leases) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let mt = e.metadata().ok().as_ref().and_then(mtime_ms);
            match names::parse_leases_entry(&name) {
                Some(LeaseFile::Record(b)) => {
                    let bytes = std::fs::read(e.path()).ok();
                    entry(&mut branches, &b)["record"] =
                        record_json(bytes, |b| record::decode_branch(b).map(|r| json!(r)));
                }
                Some(LeaseFile::Claim(b, epoch)) => {
                    let owner = std::fs::read_to_string(e.path()).unwrap_or_default();
                    let c = json!({ "epoch": epoch, "name": name, "owner": owner.trim(), "mtimeMs": mt });
                    if let Some(v) = entry(&mut branches, &b)["claims"].as_array_mut() {
                        v.push(c);
                    }
                }
                Some(LeaseFile::Beat(server)) => {
                    let beat = record_json(std::fs::read(e.path()).ok(), |b| {
                        beat::decode(b).map(|r| json!(r))
                    });
                    beats.push(json!({ "server": server, "beat": beat, "mtimeMs": mt }));
                }
                None => temps.push(json!({ "name": format!("leases/{name}"), "mtimeMs": mt })),
            }
        }
    }
    for b in branches.values_mut() {
        if let Some(v) = b["claims"].as_array_mut() {
            v.sort_by_key(|c| c["epoch"].as_u64());
        }
    }
    let mut probes = Vec::new();
    let mut old_claims = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&fin) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let mt = e.metadata().ok().as_ref().and_then(mtime_ms);
            if let Some(ep) = name.strip_prefix(names::PROJECT_CLAIM_PREFIX) {
                let owner = std::fs::read_to_string(e.path()).unwrap_or_default();
                old_claims.push(json!({ "epoch": ep.parse::<u64>().ok(), "name": name, "owner": owner.trim(), "mtimeMs": mt }));
            } else if let Some(id) = names::parse_probe(&name) {
                probes.push(json!({ "server": id, "mtimeMs": mt }));
            } else if name.starts_with('.') || name.contains(".tmp") {
                temps.push(json!({ "name": name, "mtimeMs": mt }));
            }
        }
    }
    let old_record = std::fs::read(fin.join(names::RECORD)).ok();
    let main = branches
        .get(fin_store::MAIN)
        .cloned()
        .unwrap_or(Value::Null);
    json!({
        "record": main["record"], "claims": main.get("claims").cloned().unwrap_or(json!([])),
        "branches": branches, "beats": beats, "probes": probes, "temps": temps,
        "project": { "record": record_json(old_record, |b| record::decode(b).map(|r| json!(r))), "claims": old_claims },
    })
}

/// Every verified segment with its records; other entries by kind.
fn segments(dir: &std::path::Path) -> Value {
    // Refreshed like an import's listing (a Mac's smbfs caches listings up to 60 s).
    let entries =
        match scan::Scanner::new().scan_for(dir, fin_store::storage_kind::StorageKind::Network) {
            Ok(e) => e,
            Err(e) => return json!({ "error": e.to_string() }),
        };
    let mut segs = Vec::new();
    let mut other = Vec::new();
    for e in entries {
        match e {
            Entry::Segment { branch, name, seg } => {
                let recs: Vec<Value> = seg
                    .records
                    .iter()
                    .map(|b| {
                        let r: Value = serde_json::from_slice(b).unwrap_or(Value::Null);
                        json!([r["seq"], r["txId"], hash(b), r["parentHash"], r["author"]])
                    })
                    .collect();
                let h = &seg.header;
                segs.push(json!({
                    "branch": branch, "name": name.to_string(), "hash": seg.hash,
                    "epoch": h.epoch, "writer": h.writer_id, "firstSeq": h.first_seq,
                    "lastSeq": h.last_seq, "prev": h.prev_segment_hash, "pack": h.pack,
                    "createdAt": h.created_at, "records": recs,
                }));
            }
            other_entry => other.push(
                format!("{other_entry:?}")
                    .chars()
                    .take(300)
                    .collect::<String>(),
            ),
        }
    }
    json!({ "segments": segs, "other": other })
}

pub fn run(a: &Args, em: &mut Emitter) -> Result<(), String> {
    let t0 = Instant::now();
    let mut store = Store::open(&a.data, &a.dir).map_err(|e| {
        let e: CoreError = e.into();
        format!("open: {}: {}", e.code, e.message)
    })?;
    em.server = Some(store.server_id().to_string());
    let lease = store.lease_state();
    if matches!(lease, LeaseState::Held { .. }) {
        em.emit(
            "warning",
            Some(&lease),
            json!({ "what": "verifierAcquired" }),
        );
    }
    // Never acquires from here on, never exports.
    store.set_test_lease(0, false);
    em.emit(
        "opened",
        Some(&lease),
        json!({ "role": "verify", "projectId": store.project_id(), "storage": store.storage_kind(), "openMs": t0.elapsed().as_millis() as u64 }),
    );
    // Let directory caches settle, then import once more.
    let settle = Instant::now() + Duration::from_millis(a.settle_ms);
    while Instant::now() < settle {
        std::thread::sleep(Duration::from_millis(250));
    }
    store.poll_now_for_test();
    let r = store
        .tick_report(Instant::now())
        .map_err(|e| e.to_string())?;
    let applied = r
        .events
        .iter()
        .filter(|e| matches!(e, fin_store::StoreEvent::Applied(_)))
        .count();
    let report = store.verify();
    em.emit(
        "verify",
        None,
        json!({ "ok": report.ok, "checks": report.checks, "appliedAfterSettle": applied }),
    );
    let status = store.status();
    em.emit(
        "status",
        None,
        json!({ "status": status, "head": store.head(MAIN) }),
    );
    let db = Db::open(store.db_path())?;
    em.emit(
        "chain",
        None,
        json!({ "rows": db.chain()?, "all": db.all_rows()?, "quarantine": db.quarantine()? }),
    );
    em.emit("hashes", None, crate::hashes::of(&store, &db));
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    em.emit(
        "folder",
        None,
        json!({ "lease": lease_files(&a.dir), "scan": segments(&a.dir), "readAtMs": now_ms }),
    );
    Ok(())
}
