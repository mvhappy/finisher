//! Preparing the next segment of a branch: encoding it, or adopting one a crash left.

use super::rows::broken;
use super::{Attempt, Row};
use crate::folder::{FolderKey, ReadHow, SegmentStore};
use crate::names::{self, SegmentName};
use crate::segment::{self, Header};
use crate::{Store, StoreError};

/// What encoding a branch's next segment needs from the store and the database, read under
/// the store lock ([`Prep::of`]); [`Prep::encode`] runs without it.
#[derive(Debug, Clone)]
pub(super) struct Prep {
    salt: i64,
    genesis_hash: String,
    branch_record: Option<String>,
    pub(super) project_id: String,
    server_id: String,
    /// What the branch's records before this segment need ([`Prep::after`]).
    chain_need: u32,
}

impl Prep {
    /// For the segment of `branch` starting at seq `first`.
    pub(super) fn of(store: &Store, branch: &str, first: u64) -> Result<Prep, StoreError> {
        let salt = match &store.export.salt {
            Some((b, f, ms)) if b == branch && *f == first => *ms,
            _ => 0,
        };
        let genesis_hash = crate::project_file::db_genesis_hash(&store.conn)?;
        // A 4B branch's segments name the `branch` record that made it (Decision 33).
        let branch_record = if branch == crate::MAIN {
            None
        } else {
            let info = crate::branch::index::get(&store.conn, branch)?;
            match info.and_then(|i| i.record) {
                Some(r) => Some(r),
                None => {
                    return Err(broken(
                        branch,
                        "the branch has no branch record in the index".into(),
                    ));
                }
            }
        };
        Ok(Prep {
            salt,
            genesis_hash,
            branch_record,
            project_id: store.project_id.clone(),
            // The device hash, never the server id (spec 4 §4.9.2 "Privacy").
            server_id: crate::devices::device_hash(&store.project_id, &store.server_id),
            chain_need: 0,
        })
    }

    /// The same, after a chain whose records need `minReaderVersion` `need`
    /// (`rows::chain_need`): [`Prep::encode`] cuts only where a record needs more.
    pub(super) fn after(mut self, need: u32) -> Prep {
        self.chain_need = need;
        self
    }

    /// The same, encoding as `writer` with no collision salt: how a lost segment is
    /// reproduced (`restore`), its writer being any server.
    pub(super) fn restoring(mut self, writer: &str) -> Prep {
        self.salt = 0;
        self.server_id = writer.to_string();
        self
    }

    /// Encodes the pack of `rows` (exactly its records) as compaction wrote it
    /// (`compact::pack`): labelled `epoch`, continuing from `prev`, replacing `replaces`, its
    /// `createdAt` the records' latest `committedAt` (the latest of the files it replaced).
    /// Its name, bytes and hash; `None` when it does not fit a segment name.
    pub(super) fn encode_pack(
        &self,
        branch: &str,
        rows: &[Row],
        epoch: u64,
        prev: Option<String>,
        replaces: Vec<segment::Replaced>,
    ) -> Option<(String, Vec<u8>, String)> {
        let lines: Vec<&[u8]> = rows.iter().map(|r| r.bytes.as_slice()).collect();
        let (format_version, min_reader_version) = segment::version_for_branch(branch, &lines);
        let versions = rows.iter().map(|r| r.schema_version);
        let (first, last) = (rows.first()?.seq, rows.last()?.seq);
        let header = Header {
            format_version,
            min_reader_version,
            project_id: self.project_id.clone(),
            branch: branch.to_string(),
            writer_id: self.server_id.clone(),
            epoch,
            first_seq: first,
            last_seq: last,
            prev_segment_hash: prev,
            op_schema_versions: [
                versions.clone().min().unwrap_or(0),
                versions.max().unwrap_or(0),
            ],
            created_at: rows.iter().map(|r| r.committed_at).max().unwrap_or(0) + self.salt,
            genesis_hash: self.genesis_hash.clone(),
            branch_record: self.branch_record.clone(),
            pack: true,
            replaces,
        };
        let (bytes, hash) = segment::encode(&header, &lines);
        let name = names::hash12(&hash).and_then(|h| SegmentName::new(epoch, first, last, h))?;
        Some((name.to_string(), bytes, hash))
    }

    /// Encodes the next segment from `rows`: as many as fit the caps, at least one, and none
    /// from the first that raises the chain's `minReaderVersion` on (#59): one that needs more
    /// than the chain's records so far ([`Prep::after`]) and the segment's before it. The
    /// records before it go out as their own lower-version segment, which an older follower
    /// can still read. Once the chain needs a version, nothing is cut for it again, and a
    /// record after a raise that needs no more stays (an older reader stops at the raise).
    pub(super) fn encode(
        &self,
        branch: &str,
        rows: &[Row],
        lease_epoch: u64,
        prev: Option<String>,
    ) -> Result<Attempt, StoreError> {
        let n = first_raise(branch, self.chain_need, &rows[..fit(rows)]);
        self.encode_as_written(branch, &rows[..n], lease_epoch, prev)
    }

    /// The next segment from `rows` without the cut at a raise: as many as fit the caps, at
    /// least one. How a segment of exactly `rows` was written, by this code or by one before
    /// #59 (whose segments may span a raise), so a lost one is reproduced byte for byte
    /// (`restore`).
    pub(super) fn encode_as_written(
        &self,
        branch: &str,
        rows: &[Row],
        lease_epoch: u64,
        prev: Option<String>,
    ) -> Result<Attempt, StoreError> {
        let Prep {
            salt,
            genesis_hash,
            branch_record,
            project_id,
            server_id,
            chain_need: _,
        } = self;
        let salt = *salt;
        let mut n = fit(rows);
        loop {
            let chunk = &rows[..n];
            let first = chunk[0].seq;
            let last = chunk[n - 1].seq;
            let versions = chunk.iter().map(|r| r.schema_version);
            // The highest commit epoch, never the epoch at export (module docs).
            let epoch = chunk.iter().map(|r| r.epoch).max().unwrap_or(0);
            if epoch > lease_epoch {
                return Err(broken(
                    branch,
                    format!(
                        "records committed at epoch {epoch}, above the lease epoch {lease_epoch}"
                    ),
                ));
            }
            let created_at = chunk.iter().map(|r| r.committed_at).max().unwrap_or(0) + salt;
            let lines: Vec<&[u8]> = chunk.iter().map(|r| r.bytes.as_slice()).collect();
            // Every segment stage 2 writes is 4/4 (spec 4 §4.9.2 "One format"), so a re-export
            // (and a restore) is byte-identical.
            let (format_version, min_reader_version) = segment::version_for_branch(branch, &lines);
            let header = Header {
                format_version,
                min_reader_version,
                project_id: project_id.clone(),
                branch: branch.to_string(),
                writer_id: server_id.clone(),
                epoch,
                first_seq: first,
                last_seq: last,
                prev_segment_hash: prev.clone(),
                op_schema_versions: [
                    versions.clone().min().unwrap_or(0),
                    versions.max().unwrap_or(0),
                ],
                created_at,
                genesis_hash: genesis_hash.clone(),
                branch_record: branch_record.clone(),
                pack: false,
                replaces: Vec::new(),
            };
            let (bytes, hash) = segment::encode(&header, &lines);
            if bytes.len() > segment::MAX_BYTES {
                if n > 1 {
                    n -= 1;
                    continue;
                }
                // `too_large` stops export before such a record; never write it.
                return Err(broken(
                    branch,
                    format!("seq {first} does not fit a segment"),
                ));
            }
            let name = names::hash12(&hash)
                .and_then(|h| SegmentName::new(epoch, first, last, h))
                .ok_or_else(|| {
                    broken(
                        branch,
                        format!("epoch {epoch} or seqs {first}..={last} do not fit a segment name"),
                    )
                })?;
            return Ok(Attempt {
                branch: branch.to_string(),
                first_seq: first,
                last_seq: last,
                epoch,
                prev,
                name: name.to_string(),
                bytes,
                hash,
                tx_hashes: chunk.iter().map(|r| r.tx_hash.clone()).collect(),
                failed_reads: 0,
            });
        }
    }
}

/// How many of `rows` fit one segment's caps (records and bytes, frame included): at least one.
fn fit(rows: &[Row]) -> usize {
    let (mut n, mut body) = (0, 0);
    for row in rows {
        let line = row.bytes.len() + 1;
        if n > 0
            && (n == segment::max_records()
                || body + line + segment::FRAME_RESERVE > segment::MAX_BYTES)
        {
            break;
        }
        n += 1;
        body += line;
    }
    n
}

/// The index of the first row of `rows` (after the first) whose `minReaderVersion` alone is
/// above both `chain` (what the records before `rows` need) and the first row's: the first
/// that raises the chain's version (`rows.len()` when none does). Never 0, so a segment holds
/// at least one record; a raise at the first row is already a segment boundary.
fn first_raise(branch: &str, chain: u32, rows: &[Row]) -> usize {
    let need = |r: &Row| segment::version_for_branch(branch, &[r.bytes.as_slice()]).1;
    let most = rows.first().map_or(0, need).max(chain);
    rows.iter()
        .skip(1)
        .position(|r| need(r) > most)
        .map_or(rows.len(), |i| i + 1)
}

/// A segment already in `dir` that holds exactly our next records from the same predecessor:
/// left by a crash between the rename and the marking. The longest one wins.
pub(super) fn adoptable(
    folder: &dyn SegmentStore,
    project_id: &str,
    branch: &str,
    dir: &FolderKey,
    rows: &[Row],
    prev: Option<&str>,
) -> Option<Attempt> {
    let first = rows[0].seq;
    let last = rows[rows.len() - 1].seq;
    let mut candidates: Vec<SegmentName> = folder
        .list_names(dir, false)
        .ok()?
        .entries
        .into_iter()
        .filter_map(|e| SegmentName::parse(e.key?.name()?))
        .filter(|n| n.first_seq() == first && n.last_seq() <= last)
        .collect();
    candidates.sort_by_key(|n| std::cmp::Reverse(n.last_seq()));
    candidates.into_iter().find_map(|name| {
        let key = dir.child(&name.to_string()).ok()?;
        let bytes = folder.read(&key, ReadHow::Uncached).ok()?;
        let seg = segment::decode(&bytes).ok()?;
        let h = &seg.header;
        let same = h.branch == branch
            && h.project_id == project_id
            && h.prev_segment_hash.as_deref() == prev
            && !h.pack
            && h.epoch == name.epoch()
            && names::hash12(&seg.hash) == Some(name.hash12())
            && seg.records.len() as u64 == name.last_seq() - first + 1
            && seg.records.iter().zip(rows).all(|(r, row)| *r == row.bytes);
        same.then(|| Attempt {
            branch: branch.to_string(),
            first_seq: first,
            last_seq: name.last_seq(),
            epoch: h.epoch,
            prev: prev.map(str::to_string),
            name: name.to_string(),
            bytes: Vec::new(),
            hash: seg.hash.clone(),
            tx_hashes: rows[..seg.records.len()]
                .iter()
                .map(|r| r.tx_hash.clone())
                .collect(),
            failed_reads: 0,
        })
    })
}
