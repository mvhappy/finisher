//! Phase 1 (module docs of `compact`): plan the packs of one branch from a view checked with
//! the store (encoding and hashing them without it), then write the snapshot, the packs and
//! the manifest (without it), each fenced, written once and read back; the snapshot's state
//! is read and each pack's `segments` row recorded with the store.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use rusqlite::params;

use super::manifest::{self, Manifest};
use super::planned::{Planned, Point};
use super::snapshot::{SnapPlan, place};
use super::view::{self, View, seg_name};
use super::{Fence, Step, fsio_write, hit};
use crate::chain::SegRef;
use crate::db::to_i64;
use crate::folder::{FolderKey, ReadHow, SegmentStore};
use crate::names::{ManifestName, SegmentName, hash12};
use crate::segment::{self, Header, Replaced};
use crate::snapfile;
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

/// What planning needs from the store, taken with it ([`Ctx::new`]): `.finisher/`, the
/// database's genesis hash, and the packs' and the manifest's `projectId`, `writerId` and
/// `kind`.
pub(super) struct Ctx {
    pub(super) folder: Arc<dyn SegmentStore>,
    pub(super) genesis: String,
    pub(super) project_id: String,
    pub(super) writer_id: String,
    kind: String,
}

impl Ctx {
    pub(super) fn new(store: &Store) -> Result<Ctx, StoreError> {
        Ok(Ctx {
            folder: store.folder.clone(),
            genesis: crate::project_file::db_genesis_hash(&store.conn)?,
            project_id: store.project_id.clone(),
            // The device hash, never the server id (spec 4 §4.9.2 "Privacy").
            writer_id: crate::devices::device_hash(&store.project_id, &store.server_id),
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
/// spans two branch records (Decision 33; the view holds one record's segments already). Nor
/// does a run go on into a segment in `raises` ([`raises`]): export cut there (#59) so an
/// older follower reads the records before, and a pack would undo it.
fn runs<'v>(elig: &[&'v SegRef], raises: &HashSet<&str>) -> Vec<Vec<&'v SegRef>> {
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
                && !raises.contains(s.hash())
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

/// The hashes of the segments in `elig` that raise the chain's `minReaderVersion`: above that
/// of every file of the chain (packs included, `off_chain` not) ending before it starts. As
/// the files' versions follow their records, these are where export cuts (#59), and a run
/// after a pack starts from the pack's version, so nothing after a raise is held back.
fn raises<'v>(v: &View, elig: &[&'v SegRef]) -> HashSet<&'v str> {
    let mut ends: Vec<(u64, u32)> = v
        .segs
        .iter()
        .filter(|s| !v.off_chain.contains(s.hash()))
        .map(|s| (s.header().last_seq, s.header().min_reader_version))
        .collect();
    ends.sort_unstable();
    // `ends[i].1` becomes the most of every file ending at or before `ends[i].0`.
    for i in 1..ends.len() {
        ends[i].1 = ends[i].1.max(ends[i - 1].1);
    }
    elig.iter()
        .filter(|s| {
            let h = s.header();
            let before = ends.partition_point(|e| e.0 < h.first_seq);
            before > 0 && h.min_reader_version > ends[before - 1].1
        })
        .map(|s| s.hash())
        .collect()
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
    let raises = raises(v, &elig);
    for run in runs(&elig, &raises) {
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
        .map(|tx_hash| SnapPlan::new(&ctx, v, seq, tx_hash));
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
    let mut lease_epoch = match planned.check_in(branch, 0) {
        Fence::Held(e) => e,
        Fence::Lost(why) => return Ok(Some(Step::Stopped(why))),
    };
    // A present snapshot at the head that holds the database's state, or a new one (one
    // that differs is left in place, #577).
    let snapshot = match plan.snapshot {
        None => None,
        Some(sp) => match place(access, planned, &plan.ctx, branch, sp)? {
            None => return Ok(None),
            Some(Err(why)) => return Ok(Some(why)),
            Some(Ok(placed)) => placed.name(),
        },
    };
    with!(access, |s| hit(s, super::CompactFail::AfterSnapshot))?;
    for p in &plan.packs {
        planned.at(Point::CompactWrite);
        lease_epoch = match planned.check_in(branch, p.header.epoch) {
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
