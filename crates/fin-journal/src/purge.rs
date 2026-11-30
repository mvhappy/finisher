//! Purge and the caps (plan D, Decisions 16, 20 and 29), on the writer thread so one owner
//! touches the files. A purge closes the active file, rewrites each affected closed file
//! without the matching entries (temp-then-rename, fsynced: a kill leaves the old file or the
//! new one, never a mix), deletes files left empty, lowers the blob counts of what it
//! removed and deletes the blobs left at zero. Retention and `maxMiB` delete whole files,
//! oldest first, counting blobs, through the same blob bookkeeping; the caps pass first closes
//! an idle active file whose day has passed, so retention reaches it.

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, ErrorKind};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc;
use std::time::Duration;

use fin_core::events::{Envelope, ProjectId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::blobs::{self, blob_dir};
use crate::control::Control;
use crate::files::{self, DAY_MS, FileMeta};
use crate::key::{self, KEY_FILE};
use crate::state::STATE_FILE;
use crate::writer::{CAPS_EVERY_MS, Writer};
use crate::{Journal, JournalError};

/// What to purge (`fin diagnostics purge`, `diagnostics.purge`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PurgeSelector {
    /// Everything: every file, every blob, the key and `state.json`.
    All,
    /// The entries of one project (`ctx.project`; a project id, lower-cased).
    Project(String),
    /// The entries with `ts` before this (ms since the epoch).
    Before(u64),
}

/// What a purge removed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PurgeReport {
    /// Entries (`removedTotal`).
    #[serde(rename = "removedTotal")]
    pub removed: u64,
    /// Files deleted or rewritten (`filesTotal`).
    #[serde(rename = "filesTotal")]
    pub files: u64,
    pub blobs: u64,
}

fn lines(text: &[u8]) -> impl Iterator<Item = &[u8]> {
    text.split_inclusive(|b| *b == b'\n')
        .filter(|l| l.ends_with(b"\n"))
}

impl Writer {
    /// Retention and `maxMiB` (whole closed files; blobs count, and go with their last
    /// reference), then the blobs nothing references. Retention removes every closed file
    /// whose last entry is past it (after the clock went back, a later file can hold older
    /// entries); `maxMiB` then removes the first written ones until the total fits. An idle
    /// active file is closed first once its UTC day has passed or its last entry is past
    /// retention (rotation otherwise waits for the next entry), so it can age out too; the
    /// next entry opens a new file.
    pub fn apply_caps(&mut self, now: u64) -> io::Result<()> {
        self.next_caps = now + CAPS_EVERY_MS;
        let max_age = self.sh.caps_age.load(Relaxed);
        let max_total = self.sh.caps_total.load(Relaxed);
        let cutoff = now.saturating_sub(max_age);
        if self.active.is_some()
            && let Some(m) = self.files.last()
            && (now / DAY_MS > m.day || m.end_ts < cutoff)
        {
            self.flush_buf()?;
            if let Some(f) = self.active.take() {
                files::sync_file(&f)?;
            }
        }
        let closed =
            self.files.len() - usize::from(self.active.is_some() && !self.files.is_empty());
        let mut gone: Vec<bool> = self.files[..closed]
            .iter()
            .map(|f| f.end_ts < cutoff)
            .collect();
        let files_total: u64 = self.files.iter().map(|f| f.bytes).sum();
        let blobs_live = self.blobs.total_bytes() - self.blobs.orphan_bytes();
        let freed = |w: &Writer, gone: &[bool]| {
            let sel = || {
                w.files
                    .iter()
                    .zip(gone)
                    .filter(|(_, g)| **g)
                    .map(|(f, _)| f)
            };
            sel().map(|f| f.bytes).sum::<u64>() + w.blobs.freed_by(sel().map(|f| f.name.as_str()))
        };
        let mut next = 0;
        while files_total + blobs_live - freed(self, &gone) > max_total {
            let Some(i) = (next..closed).find(|i| !gone[*i]) else {
                break;
            };
            gone[i] = true;
            next = i + 1;
        }
        let doomed: Vec<FileMeta> = self.files[..closed]
            .iter()
            .zip(&gone)
            .filter(|(_, g)| **g)
            .map(|(f, _)| f.clone())
            .collect();
        let sessions = match self.sh.opts.whole_sessions && !doomed.is_empty() {
            true => self.sessions_in(&doomed)?,
            false => Default::default(),
        };
        let mut result = Ok(());
        let mut removed = BTreeSet::new();
        for f in &doomed {
            match files::remove(&self.dir.join(&f.name)) {
                Ok(()) => {
                    removed.insert(f.name.clone());
                }
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        if !removed.is_empty() {
            self.files.retain(|f| !removed.contains(&f.name));
            for name in &removed {
                self.blobs.drop_file(name);
            }
            result = result.and(files::sync_dir(&self.dir));
        }
        if result.is_ok() {
            result = self.evict_sessions(sessions);
        }
        result = result.and(self.blobs.gc(&self.dir).map(|_| ()));
        self.publish();
        result
    }

    /// A purge, from its control message.
    pub fn purge(&mut self, sel: &PurgeSelector) -> io::Result<PurgeReport> {
        if !self.scanned && !self.listed {
            self.list_only();
        }
        self.flush_buf()?;
        if let Some(f) = self.active.take() {
            files::sync_file(&f)?;
        }
        let mut r = match sel {
            PurgeSelector::All => self.purge_all()?,
            PurgeSelector::Project(id) => {
                let needle = format!("\"project\":\"{id}\"");
                let needles = vec![needle];
                self.rewrite_each(
                    |f| (false, &needles, f.bytes > 0),
                    |e| {
                        e.ctx
                            .as_ref()
                            .and_then(|c| c.project.as_ref())
                            .is_some_and(|p| p.as_str() == id)
                    },
                )?
            }
            PurgeSelector::Before(ts) => {
                let ts = *ts;
                // An open stats window or a drop count begun before the cutoff may cover what
                // came before it, and its entry, written later, would come after the purge
                // (#995): it goes too (neither can be split at the cutoff). The process's drop
                // total stays.
                if self.windows.started_before(ts) {
                    self.windows.drop_open();
                }
                if self.drops_since < ts {
                    self.sh.take_drops();
                    self.drops_since = self.now();
                }
                self.rewrite_each(|f| (f.end_ts < ts, &[], f.start_ts < ts), |e| e.ts < ts)?
            }
        };
        r.blobs += self.blobs.gc(&self.dir)?;
        self.publish();
        Ok(r)
    }

    fn purge_all(&mut self) -> io::Result<PurgeReport> {
        let mut r = PurgeReport::default();
        for f in std::mem::take(&mut self.files) {
            let path = self.dir.join(&f.name);
            r.removed += fs::read(&path).map_or(0, |t| lines(&t).count() as u64);
            key::remove(&self.dir, &f.name)?;
            r.files += 1;
        }
        let bdir = blob_dir(&self.dir);
        match fs::read_dir(&bdir) {
            Ok(rd) => {
                for e in rd.flatten() {
                    files::remove(&e.path())?;
                    r.blobs += 1;
                }
                fs::remove_dir(&bdir)?;
            }
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {}
            Err(e) => return Err(e),
        }
        self.blobs.clear();
        key::remove(&self.dir, KEY_FILE)?;
        // The caller swapped in a new key before this message; a flush in between may have
        // written it, and the file is gone now: it is written again before the next line.
        if let Some(k) = self.sh.key() {
            k.forget_persisted();
        }
        key::remove(&self.dir, STATE_FILE)?;
        self.state_dirty = true;
        self.state_other.clear();
        // Nothing recorded before the purge is written after it (spec §21.1, #358): the open
        // stats window and the drops not yet reported go too; the process's drop total stays.
        self.windows = Default::default();
        self.sh.take_drops();
        self.drops_since = self.now();
        if self.dir.exists() {
            files::sync_dir(&self.dir)?;
            // Empty now: the next allowed write makes it again.
            let _ = fs::remove_dir(&self.dir);
        }
        Ok(r)
    }

    /// For each file, `plan` says (delete whole, byte strings a matching line must contain one
    /// of, none: every line is a candidate; rewrite at all); a rewrite drops the lines `hit`
    /// matches. A file holding none of the strings is not parsed.
    pub(crate) fn rewrite_each<'n>(
        &mut self,
        plan: impl Fn(&FileMeta) -> (bool, &'n [String], bool),
        hit: impl Fn(&Envelope) -> bool,
    ) -> io::Result<PurgeReport> {
        let mut r = PurgeReport::default();
        let mut i = 0;
        while i < self.files.len() {
            let f = self.files[i].clone();
            let path = self.dir.join(&f.name);
            let (whole, needles, rewrite) = plan(&f);
            if !whole && !rewrite {
                i += 1;
                continue;
            }
            let text = match fs::read(&path) {
                Ok(t) => t,
                Err(e) if e.kind() == ErrorKind::NotFound => {
                    self.blobs.drop_file(&f.name);
                    self.files.remove(i);
                    continue;
                }
                Err(e) => return Err(e),
            };
            if whole {
                r.removed += lines(&text).count() as u64;
                key::remove(&self.dir, &f.name)?;
                files::sync_dir(&self.dir)?;
                self.blobs.drop_file(&f.name);
                self.files.remove(i);
                r.files += 1;
                continue;
            }
            let any = |hay: &[u8]| {
                needles.is_empty() || needles.iter().any(|n| blobs::contains(hay, n.as_bytes()))
            };
            if !any(&text) {
                i += 1;
                continue;
            }
            let mut kept = Vec::with_capacity(text.len());
            let mut removed = 0;
            for l in lines(&text) {
                let candidate = any(l);
                let e = candidate
                    .then(|| serde_json::from_slice::<Envelope>(l).ok())
                    .flatten();
                if e.as_ref().is_some_and(&hit) {
                    removed += 1;
                    continue;
                }
                kept.extend_from_slice(l);
            }
            if removed == 0 {
                i += 1;
                continue;
            }
            r.removed += removed;
            r.files += 1;
            if kept.is_empty() {
                key::remove(&self.dir, &f.name)?;
                files::sync_dir(&self.dir)?;
                self.blobs.drop_file(&f.name);
                self.files.remove(i);
            } else {
                self.sh.faults.purge_write()?;
                let tmp = key::write_temp(&self.dir, &f.name, &kept)?;
                self.sh.faults.before_purge_rename();
                files::rename(&tmp, &path)?;
                files::sync_dir(&self.dir)?;
                self.blobs.set_file(&f.name, &blobs::blobs_in(&kept));
                let m = &mut self.files[i];
                m.bytes = kept.len() as u64;
                m.end_ts = files::last_ts(&path, m.bytes).unwrap_or(m.start_ts);
                i += 1;
            }
            self.sh.faults.in_purge();
        }
        Ok(r)
    }
}

impl Journal {
    /// Purges on the writer thread and waits for its report (at most 60 s). Works while off:
    /// a purge only deletes. `all` also deletes the key (old and new hashes are then
    /// unlinkable) and `state.json`. Blocks: call it off the JS thread.
    pub fn purge(&self, sel: PurgeSelector) -> Result<PurgeReport, JournalError> {
        let Some(h) = &self.h else {
            return Ok(PurgeReport::default());
        };
        let sel = match sel {
            PurgeSelector::Project(p) => {
                let p = p.to_ascii_lowercase();
                if ProjectId::parse(&p).is_none() {
                    return Err(JournalError::new(
                        "INVALID_ARGS",
                        format!("{p:?} is not a project id"),
                    ));
                }
                PurgeSelector::Project(p)
            }
            s => s,
        };
        if sel == PurgeSelector::All {
            // Entries recorded from now on hash with a new key; the queued ones are purged.
            h.sh.reset_key(self.gate().is_some());
        }
        let (ack, rx) = mpsc::sync_channel(1);
        if !h.control(Control::Purge { sel, ack }) {
            return Err(JournalError::new(
                "JOURNAL_UNAVAILABLE",
                "the journal is closed",
            ));
        }
        rx.recv_timeout(Duration::from_secs(60))
            .unwrap_or_else(|_| {
                Err(JournalError::new(
                    "JOURNAL_TIMEOUT",
                    "the journal writer did not answer",
                ))
            })
    }
}
