//! Phase 1 (module docs of `compact`): plan the packs of one branch from a view checked with
//! the store (encoding and hashing them without it), then write the snapshot, the packs and
//! the manifest (without it), each fenced, written once and read back; the snapshot's state
//! is read and each pack's `segments` row recorded with the store.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::params;

use super::manifest::{self, Manifest};
use super::planned::{Planned, Point};
use super::view::{self, View, seg_name};
use super::{Fence, Step, fsio_write, hit};
use crate::chain::SegRef;
use crate::db::to_i64;
use crate::folder::{FolderKey, ReadHow, SegmentStore};
use crate::names::{ManifestName, SegmentName, SnapName, hash12};
use crate::segment::{self, Header, Replaced};
use crate::snapfile::{self, SnapHeader};
use crate::{Store, StoreAccess, StoreError};

/// One pack to write.
pub(super) struct PackPlan {
    pub(super) name: String,
    pub(super) bytes: Vec<u8>,
    pub(super) hash: String,
    pub(super) header: Header,
    /// The names of the segments it replaces.
    pub(super) replaced: Vec<String>,
}

/// The snapshot at the branch head in the folder.
enum SnapPlan {
    /// A verified snapshot at that seq and `txHash` is there already.
    Existing {
        name: String,
        key: FolderKey,
        path: PathBuf,
    },
    /// To write: the state at `seq` (its record `tx_hash`), read with the store.
    New { seq: u64, tx_hash: String },
}

/// What planning needs from the store, taken with it ([`Ctx::new`]): `.finisher/`, the
/// database's genesis hash, and the packs' and the manifest's `projectId`, `writerId` and
/// `kind`.
pub(super) struct Ctx {
    folder: Arc<dyn SegmentStore>,
    genesis: String,
    project_id: String,
    writer_id: String,
    kind: String,
}

impl Ctx {
    pub(super) fn new(store: &Store) -> Result<Ctx, StoreError> {
        Ok(Ctx {
            folder: store.folder.clone(),
            genesis: crate::project_file::db_genesis_hash(&store.conn)?,
            project_id: store.project_id.clone(),
            writer_id: store.server_id.clone(),
            kind: store.storage_kind().to_string(),
        })
    }
}

/// What phase 1 found to do.
pub(super) struct Plan {
    pub(super) packs: Vec<PackPlan>,
    snapshot: Option<SnapPlan>,
    ctx: Ctx,
}

/// What may be packed: every non-pack segment wholly on the resolved chain and exported in
/// the database (so never a stale, malformed, quarantined or pending one), that `protected`
/// (an abandoned compaction's segments) does not hold, that no malformed file names as its
/// predecessor, and whose predecessor is a present segment or one a present pack replaces
/// (the branch start for the first).
fn eligible<'v>(
    v: &'v View,
    protected: &HashSet<String>,
    protected_names: &HashSet<String>,
) -> Vec<&'v SegRef> {
    let mut out: Vec<&SegRef> = v
        .segs
        .iter()
        .filter(|s| {
            let h = s.header();
            let linked = match &h.prev_segment_hash {
                None => Some(h.first_seq) == v.chain_start,
                Some(q) => v.present.contains(q) || v.pack_replaced.contains(q),
            };
            !h.pack
                && linked
                && !v.off_chain.contains(s.hash())
                && !protected.contains(s.hash())
                && !v.malformed_prevs.contains(s.hash())
                && seg_name(s).is_some_and(|n| !protected_names.contains(&n))
                && v.all_exported(s)
        })
        .collect();
    out.sort_by(|a, b| (a.header().first_seq, a.hash()).cmp(&(b.header().first_seq, b.hash())));
    out
}

/// Runs of segments that follow one another by seq with non-decreasing epochs and name the
/// same `branch` record: a pack never mixes an epoch below one before it, so its label (the
/// highest it replaces, that of its last segment) changes no epoch-rule verdict, and never
/// spans two branch records (Decision 33; the view holds one record's segments already).
fn runs<'v>(elig: &[&'v SegRef]) -> Vec<Vec<&'v SegRef>> {
    let mut runs: Vec<Vec<&SegRef>> = vec![];
    let mut cur: Vec<&SegRef> = vec![];
    for &s in elig {
        let h = s.header();
        if let Some(last) = cur.last().map(|l| l.header()) {
            if h.first_seq <= last.last_seq {
                continue; // a duplicate of a range already covered: considered below
            }
            if h.first_seq == last.last_seq + 1
                && h.epoch >= last.epoch
                && h.branch_record == last.branch_record
            {
                cur.push(s);
                continue;
            }
            runs.push(std::mem::take(&mut cur));
        }
        cur.push(s);
    }
    if !cur.is_empty() {
        runs.push(cur);
    }
    runs
}

/// Plans the packs and the snapshot for `v` (`None`: nothing worth packing). Without the
/// store: `v` was checked against the database with it, and what it needs from the store is
/// in `ctx`; the pack and manifest writes check again that nothing overtook the run.
pub(super) fn plan(
    ctx: Ctx,
    branch: &str,
    v: &View,
    protected: &HashSet<String>,
    protected_names: &HashSet<String>,
) -> Result<Option<Plan>, StoreError> {
    let elig = eligible(v, protected, protected_names);
    let mut packs = vec![];
    for run in runs(&elig) {
        let mut i = 0;
        while i < run.len() {
            let mut take = vec![];
            let (mut n, mut body) = (0usize, 0usize);
            for &s in &run[i..] {
                let rn = s.segment().records.len();
                let rb: usize = s.records().map(|r| r.len() + 1).sum();
                // Room for the header's `replaces` list (one hash per replaced file).
                let reserve = segment::FRAME_RESERVE + 80 * (take.len() + 1);
                if !take.is_empty()
                    && (n + rn > segment::max_records() || body + rb + reserve > segment::MAX_BYTES)
                {
                    break;
                }
                take.push(s);
                n += rn;
                body += rb;
            }
            i += take.len().max(1);
            while take.len() >= 2 {
                let p = encode(&ctx, branch, &take, &elig)?;
                if p.bytes.len() <= segment::MAX_BYTES {
                    packs.push(p);
                    break;
                }
                take.pop();
                i -= 1;
            }
        }
    }
    if packs.is_empty() {
        return Ok(None);
    }
    let seq = v.exported_through;
    let snapshot = v
        .chain
        .get(&seq)
        .map(|tx_hash| snapshot_plan(&ctx, v, seq, tx_hash));
    Ok(Some(Plan {
        packs,
        snapshot,
        ctx,
    }))
}

/// The pack of `primaries` (consecutive), replacing them and every other eligible segment
/// wholly inside their range whose epoch is not above the last one's.
fn encode(
    ctx: &Ctx,
    branch: &str,
    primaries: &[&SegRef],
    elig: &[&SegRef],
) -> Result<PackPlan, StoreError> {
    let first = primaries[0].header();
    let last = primaries[primaries.len() - 1].header();
    let epoch = last.epoch;
    let mut replaced: Vec<&SegRef> = primaries.to_vec();
    for &s in elig {
        let h = s.header();
        if h.first_seq >= first.first_seq
            && h.last_seq <= last.last_seq
            && h.epoch <= epoch
            && h.branch_record == first.branch_record
            && !replaced.iter().any(|r| r.hash() == s.hash())
        {
            replaced.push(s);
        }
    }
    let mut replaces: Vec<Replaced> = replaced
        .iter()
        .map(|s| Replaced {
            hash: s.hash().to_string(),
            last_tx_hash: s
                .txs()
                .last()
                .map(|m| m.tx_hash.clone())
                .unwrap_or_default(),
        })
        .collect();
    replaces.sort();
    let lines: Vec<&[u8]> = primaries.iter().flat_map(|s| s.records()).collect();
    // The highest its records need: v1 while they are all edits.
    let (format_version, min_reader_version) = segment::version_for_branch(branch, &lines);
    let header = Header {
        format_version,
        min_reader_version,
        project_id: ctx.project_id.clone(),
        branch: branch.to_string(),
        writer_id: ctx.writer_id.clone(),
        epoch,
        first_seq: first.first_seq,
        last_seq: last.last_seq,
        prev_segment_hash: first.prev_segment_hash.clone(),
        op_schema_versions: [
            primaries
                .iter()
                .map(|s| s.header().op_schema_versions[0])
                .min()
                .unwrap_or(0),
            primaries
                .iter()
                .map(|s| s.header().op_schema_versions[1])
                .max()
                .unwrap_or(0),
        ],
        // Deterministic, so a pack planned again after a crash is the same file.
        created_at: replaced
            .iter()
            .map(|s| s.header().created_at)
            .max()
            .unwrap_or(0),
        genesis_hash: ctx.genesis.clone(),
        // A branch's pack names the same `branch` record as the segments it replaces.
        branch_record: first.branch_record.clone(),
        pack: true,
        replaces,
    };
    let (bytes, hash) = segment::encode(&header, &lines);
    let name = hash12(&hash)
        .and_then(|h| SegmentName::new(epoch, first.first_seq, last.last_seq, h))
        .ok_or_else(|| fin_core::CoreError::new("DB_ERROR", "a pack does not fit a segment name"))?
        .to_string();
    let mut names: Vec<(u64, String)> = replaced
        .iter()
        .filter_map(|s| Some((s.header().first_seq, seg_name(s)?)))
        .collect();
    names.sort();
    Ok(PackPlan {
        name,
        bytes,
        hash,
        header,
        replaced: names.into_iter().map(|(_, n)| n).collect(),
    })
}

fn snapshot_plan(ctx: &Ctx, v: &View, seq: u64, tx_hash: &str) -> SnapPlan {
    match v.snaps.iter().find(|s| {
        s.header.seq == seq
            && s.header.tx_hash == tx_hash
            && s.header.project_id == ctx.project_id
            && s.header.genesis_hash == ctx.genesis
    }) {
        Some(s) => SnapPlan::Existing {
            name: s.name.to_string(),
            key: s.key.clone(),
            path: s.path.clone(),
        },
        None => SnapPlan::New {
            seq,
            tx_hash: tx_hash.to_string(),
        },
    }
}

/// The new snapshot of `project` (the state at `seq`, record `tx_hash`) at `lease_epoch`:
/// its name, bytes and hash, unless it is above the cap (without the store).
fn snapshot_new(
    ctx: &Ctx,
    branch: &str,
    (seq, tx_hash): (u64, String),
    project: &fin_core::Project,
    lease_epoch: u64,
) -> Option<(String, Vec<u8>, String)> {
    let header = SnapHeader {
        format_version: snapfile::FORMAT_VERSION,
        min_reader_version: snapfile::MIN_READER_VERSION,
        project_id: ctx.project_id.clone(),
        branch: branch.to_string(),
        seq,
        tx_hash,
        model_schema_version: project.schema_version,
        min_model_schema_version: fin_core::upgrade::floor_for(project.schema_version),
        writer_id: ctx.writer_id.clone(),
        epoch: lease_epoch,
        genesis_hash: ctx.genesis.clone(),
    };
    let (bytes, hash) = snapfile::encode(&header, project);
    if bytes.len() as u64 > crate::scan::SNAPSHOT_CAP {
        return None;
    }
    let name = hash12(&hash).and_then(|h| SnapName::new(seq, h))?;
    Some((name.to_string(), bytes, hash))
}

/// Reads and decodes the snapshot `key` (folder I/O, without the store), its directory
/// validated first.
pub(super) fn read_snapshot(
    folder: &dyn SegmentStore,
    key: &FolderKey,
) -> Result<snapfile::Snapshot, String> {
    let dir = key.parent().unwrap_or_else(FolderKey::root);
    let bytes = folder
        .validate(std::slice::from_ref(&dir))
        .and_then(|()| folder.read(key, ReadHow::Uncached))
        .map_err(|e| format!("{}: {e}", folder.describe(key).display()))?;
    snapfile::decode(&bytes).map_err(|e| format!("{}: {e}", folder.describe(key).display()))
}

/// Whether `snap` (read from `path`, [`read_snapshot`]) holds the database's state at its
/// seq (with the store).
pub(super) fn snapshot_matches(
    store: &Store,
    branch: &str,
    path: &Path,
    snap: &snapfile::Snapshot,
) -> Result<Result<(), String>, StoreError> {
    let at = crate::db::hash_at(&store.conn, branch, snap.header.seq)?;
    let on_chain = at.as_deref() == Some(snap.header.tx_hash.as_str());
    // A snapshot of a newer model holds what this Finisher may not read: skew, never damage
    // (arch D39). On the chain it is the newer writer's, and is kept as it is.
    if snap.header.model_schema_version > fin_core::SCHEMA_VERSION && on_chain {
        return Ok(Ok(()));
    }
    let ours = view::state_at(store, branch, snap.header.seq)?;
    let theirs = snapfile::body_value(snap).and_then(|v| fin_core::upcast_snapshot(v).ok());
    if theirs.as_ref() != Some(&ours) || !on_chain {
        return Ok(Err(format!(
            "{} does not hold the state at seq {}",
            path.display(),
            snap.header.seq
        )));
    }
    Ok(Ok(()))
}

/// Records pack `p` in `segments` (state `imported`: a pack carries other writers' records),
/// with the store, unless the run was overtaken.
fn record(
    store: &mut Store,
    planned: &Planned,
    branch: &str,
    p: &PackPlan,
) -> Result<Result<(), Step<(ManifestName, Manifest)>>, StoreError> {
    if !planned.fresh(store) {
        return Ok(Err(Step::Overtaken));
    }
    let h = &p.header;
    store.conn.execute(
        "INSERT INTO segments (branch, hash, name, epoch, first_seq, last_seq, pack, replaces, state)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, 'imported') ON CONFLICT(hash) DO NOTHING",
        params![
            branch,
            p.hash,
            p.name,
            to_i64(h.epoch)?,
            to_i64(h.first_seq)?,
            to_i64(h.last_seq)?,
            serde_json::to_string(&h.replaces)?,
        ],
    )?;
    hit(store, super::CompactFail::AfterPack)?;
    Ok(Ok(()))
}

/// Writes `plan` through `access`: snapshot, packs (each recorded in `segments` once read
/// back), manifest. The folder I/O and the fences run without the store; a step overtaken
/// before the manifest writes no manifest (the packs are duplicates readers skip). `None`:
/// `access` lost the store.
pub(super) fn write<A: StoreAccess>(
    access: &mut A,
    planned: &Planned,
    branch: &str,
    plan: Plan,
    now_ms: i64,
) -> Result<Option<Step<(ManifestName, Manifest)>>, StoreError> {
    let folder = plan.ctx.folder.clone();
    let folder = folder.as_ref();
    let to_wait = |e: crate::folder::KeyError| Ok(Some(Step::Wait(e.to_string())));
    let mut lease_epoch = match planned.check(0) {
        Fence::Held(e) => e,
        Fence::Lost(why) => return Ok(Some(Step::Stopped(why))),
    };
    let snapshot = match plan.snapshot {
        None => None,
        Some(SnapPlan::Existing { name, key, path }) => {
            let read = read_snapshot(folder, &key);
            let ok = with!(access, |s| -> Result<Result<(), Step<_>>, StoreError> {
                if !planned.fresh(s) {
                    return Ok(Err(Step::Overtaken));
                }
                Ok(match read {
                    Ok(snap) => snapshot_matches(s, branch, &path, &snap)?.map_err(Step::Wait),
                    Err(why) => Err(Step::Wait(why)),
                })
            })?;
            if let Err(step) = ok {
                return Ok(Some(step));
            }
            Some(name)
        }
        Some(SnapPlan::New { seq, tx_hash }) => {
            let project = with!(access, |s| -> Result<Option<Option<_>>, StoreError> {
                if !planned.fresh(s) {
                    return Ok(None);
                }
                // No `.fsnap` of a partial state (arch D39, `crate::partial`): the state at
                // `seq`, which may rest on another basis than the head's.
                if crate::partial::mark_at(&s.conn, branch, seq)?.is_some_and(|m| m.covers(seq)) {
                    return Ok(Some(None));
                }
                view::state_at(s, branch, seq).map(|p| Some(Some(p)))
            })?;
            let Some(project) = project else {
                return Ok(Some(Step::Overtaken));
            };
            // Encoded and hashed without the store; none above the cap.
            let new = project
                .and_then(|p| snapshot_new(&plan.ctx, branch, (seq, tx_hash), &p, lease_epoch));
            match new {
                None => None,
                Some((name, bytes, hash)) => {
                    let dir = match FolderKey::snapshots(branch) {
                        Ok(d) => d,
                        Err(e) => return to_wait(e),
                    };
                    let check = |b: &[u8]| snapfile::decode(b).is_ok_and(|s| s.hash == hash);
                    if let Err(why) = fsio_write(folder, &dir, &name, &bytes, &check) {
                        return Ok(Some(Step::Wait(why)));
                    }
                    Some(name)
                }
            }
        }
    };
    with!(access, |s| hit(s, super::CompactFail::AfterSnapshot))?;
    for p in &plan.packs {
        planned.at(Point::CompactWrite);
        lease_epoch = match planned.check(p.header.epoch) {
            Fence::Held(e) => e,
            Fence::Lost(why) => return Ok(Some(Step::Stopped(why))),
        };
        let dir = match FolderKey::segments(branch) {
            Ok(d) => d,
            Err(e) => return to_wait(e),
        };
        let check = |b: &[u8]| segment::decode(b).is_ok_and(|s| s.hash == p.hash);
        if let Err(why) = fsio_write(folder, &dir, &p.name, &p.bytes, &check) {
            return Ok(Some(Step::Wait(why)));
        }
        if let Err(step) = with!(access, |s| record(s, planned, branch, p))? {
            return Ok(Some(step));
        }
    }
    let m = Manifest {
        magic: manifest::MAGIC.to_string(),
        format_version: manifest::FORMAT_VERSION,
        min_reader_version: manifest::FORMAT_VERSION,
        project_id: plan.ctx.project_id.clone(),
        writer_id: plan.ctx.writer_id.clone(),
        epoch: lease_epoch,
        branch: branch.to_string(),
        replaced: plan.packs.iter().flat_map(|p| p.replaced.clone()).collect(),
        packs: plan.packs.iter().map(|p| p.name.clone()).collect(),
        snapshot,
        created_ms: now_ms,
        kind: plan.ctx.kind.clone(),
    };
    if !with!(access, |s| planned.fresh(s)) {
        return Ok(Some(Step::Overtaken));
    }
    if let Fence::Lost(why) = planned.check(0) {
        return Ok(Some(Step::Stopped(why)));
    }
    let name = ManifestName::new();
    let bytes = m.encode();
    let check = |b: &[u8]| b == bytes.as_slice();
    let dir = FolderKey::compaction();
    if let Err(why) = fsio_write(folder, &dir, &name.to_string(), &bytes, &check) {
        return Ok(Some(Step::Wait(why)));
    }
    with!(access, |s| hit(s, super::CompactFail::AfterManifest))?;
    Ok(Some(Step::Done((name, m))))
}
