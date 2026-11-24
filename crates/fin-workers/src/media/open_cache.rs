//! Open sources, kept across the jobs of a warm worker (plan 6A Decision 6): a
//! [`FrameReader`] (the parsed container, its `MediaInfo` and sample table, a decoder and its
//! recent frames) per original, keyed by the asset's fingerprint and the file's path, size,
//! mtime and file id as the manifest recorded them, so a changed or swapped file is a new
//! entry. A source that cannot be read is kept as its issue. At most [`MAX_OPEN`] entries, the
//! least recently used out first.
//!
//! **Reuse re-checks the file** (plan 6A Task 11-12 review M4): the input is opened again through
//! the no-follow opener, which checks it against the binding's size, mtime and id, and the
//! handle it gives must be the file the entry holds (device and inode); otherwise the entry is
//! dropped and the source opened afresh. A file replaced or rewritten between two jobs of one
//! worker is therefore never read through the old handle.
//!
//! **Memory** (review M2): the decoded frames of all entries together are kept under
//! [`FRAME_BUDGET`] (each entry under a quarter of it), least recently used entry first, and
//! the decoder refuses pictures over [`WORKER_MAX_PIXELS`] (`LOOK_MAX_SIDE`²), so the family's
//! `MEDIA_MEMORY` limit (half the RAM, at most 6 GiB, `apps/finisherd/src/jobs/kinds/media.look.ts`)
//! holds with room for the GPU's staging, the PNG encoder and the decoders' frames in flight.
//!
//! Originals open by name through the job's [`Inputs`] (`bound.rs`, #327): `fin-library`'s
//! no-follow opener, refused when the file's size, mtime or id differ from the binding's.
//!
//! **Cancel** (#555): every reader handed out carries the running job's cancel flag, and a job
//! that ended cancelled after it checked out a reader closes every entry
//! ([`OpenCache::end_job`]): a cancel latches a hardware decoder's session dead. A job that
//! decoded nothing through the cache (`media.capabilities`, `media.pcm`) leaves them be. The
//! open itself runs before the flag is set, bounded by the decoder session's open deadline.

use std::fs::File;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use fin_codecs::{DecodeThreads, FrameReader, ProbeResult};
use fin_compositor::LayerIssue;
use fin_container::Limits;
use fin_media::jobs::{LOOK_MAX_SIDE, ManifestAsset, ManifestProxy};
use serde_json::{Value, json};

use super::bound::{FileInput, Inputs};
use super::proxy_source::{self, ProxySide, Refusal};

/// Sources kept open.
pub const MAX_OPEN: usize = 8;

/// The decoded frames all open sources keep, together (1 GiB).
pub const FRAME_BUDGET: usize = 1 << 30;

/// The largest picture a worker decodes: a frame it could not composite is not worth
/// allocating for.
pub const WORKER_MAX_PIXELS: u32 = LOOK_MAX_SIDE * LOOK_MAX_SIDE;

/// Why an original could not be opened: `ORIGINALS_MISSING {reason}`.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenRefusal {
    pub reason: &'static str,
    pub message: String,
}

/// What to do about an original the host refused as `changed`: its content is not the model's.
pub const CHANGED_FIX: &str =
    "the file changed since it was added: re-add the asset, or restore the file";

/// Why `asset` has no original here, as `ORIGINALS_MISSING` says it: the message and the
/// details (`{asset, reason, fix?}`). The reason is the binding's (the host's refusal: `link`,
/// `escapes`, `changed`, `cloudOnly`, `io`: 6E Task 7b), else `notFound`; `changed` carries the
/// way back in `fix`, which finisherd lifts to the error's.
pub fn absent(asset: &str, why: Option<&str>) -> (String, Value) {
    match why {
        Some("changed") => (
            format!("asset {asset}'s file changed since it was added"),
            json!({ "asset": asset, "reason": "changed", "fix": CHANGED_FIX }),
        ),
        Some(why) => (
            format!("asset {asset}'s file may not be read ({why})"),
            json!({ "asset": asset, "reason": why }),
        ),
        None => (
            format!("asset {asset}'s file is not on this machine"),
            json!({ "asset": asset, "reason": "notFound" }),
        ),
    }
}

/// `ORIGINALS_MISSING` for `asset`.
pub fn missing(asset: &str, reason: &str, message: Option<&str>) -> LayerIssue {
    let mut details = json!({ "asset": asset, "reason": reason });
    if let Some(m) = message {
        details["message"] = json!(m);
    }
    LayerIssue {
        code: "ORIGINALS_MISSING".into(),
        details,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Original {
        fingerprint: String,
        path: String,
        size: u64,
        mtime_ns: String,
        file_id: Option<String>,
    },
    /// A proxy cache entry (plan 6B-1 Task 16): its key says everything, the directory is where
    /// the job's binding places it.
    Proxy {
        fingerprint: String,
        key: String,
        dir: std::path::PathBuf,
    },
}

/// An open source: its reader and a second handle on the same file, for the identity check
/// on reuse. A proxy entry's `proxy` holds the original's table and display facts.
pub struct Opened {
    pub reader: FrameReader<File>,
    held: File,
    pub proxy: Option<ProxySide>,
}

pub enum Entry {
    Open(Box<Opened>),
    Failed(LayerIssue),
}

/// Whether `a` and `b` are the same file: device and inode, or the Windows volume serial and
/// file id (`fin_library::same_file`; size and mtime alone missed a swap there).
fn same_file(a: &File, b: &File) -> bool {
    fin_library::same_file(a, b)
}

/// Whether `o` still opens, under the binding's checks, to the file `held`.
fn still_there(o: &FileInput, held: &File) -> bool {
    o.open().is_ok_and(|now| same_file(&now, held))
}

#[derive(Default)]
pub struct OpenCache {
    /// Most recently used last.
    entries: Vec<(Key, Entry)>,
    /// The running job's inputs (`MediaFamily::run` clears them before each job, so a job never
    /// reaches another's by name).
    inputs: Inputs,
    /// The running job's cancel (#555); a fresh, unset flag until a job sets its own.
    cancel: Arc<AtomicBool>,
    /// Whether the running job checked out a reader (gave one its cancel).
    armed: bool,
}

/// What [`OpenCache::get`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Got {
    /// Opened now.
    Opened,
    /// Already open (or already known unreadable).
    Reused,
}

impl OpenCache {
    /// The running job's inputs from now on.
    pub fn set_inputs(&mut self, inputs: Inputs) {
        self.inputs = inputs;
    }

    /// The running job's inputs.
    pub fn inputs(&self) -> &Inputs {
        &self.inputs
    }

    /// The running job's cancel from now on (`CancelToken::cancel_flag`, set by
    /// `MediaFamily::run` before each job like [`set_inputs`](Self::set_inputs)): every reader
    /// [`get`](Self::get) or [`get_proxy`](Self::get_proxy) hands out, kept or new, carries it, so
    /// a kept reader never holds an earlier job's.
    pub fn set_cancel(&mut self, flag: Arc<AtomicBool>) {
        self.cancel = flag;
        self.armed = false;
    }

    /// The running job's cancel, for the readers a job opens outside the cache.
    pub fn cancel(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
    }

    /// After each job: a job that ended cancelled after it checked out a reader closes every
    /// entry, as a cancel latches a hardware decoder's session dead and the next job must not
    /// inherit it. A job that checked none out (one that keeps a warm worker's sources on
    /// purpose, `media.capabilities`) closes nothing.
    pub fn end_job(&mut self) {
        if std::mem::take(&mut self.armed) && self.cancel.load(Ordering::Acquire) {
            self.close_all();
        }
    }

    /// Gives the most recently used entry's reader the running job's cancel.
    fn arm_last(&mut self) {
        if let Some((_, Entry::Open(o))) = self.entries.last_mut() {
            o.reader.set_cancel(Arc::clone(&self.cancel));
            self.armed = true;
        }
    }

    /// Moves the entry `key` to the most recently used end when it is there and `valid`, drops
    /// it when it is not; whether it is there to use.
    fn reuse(&mut self, key: &Key, valid: impl FnOnce(&Entry) -> bool) -> bool {
        let Some(i) = self.entries.iter().position(|(k, _)| k == key) else {
            return false;
        };
        let e = self.entries.remove(i);
        let ok = valid(&e.1);
        if ok {
            self.entries.push(e);
        }
        ok
    }

    /// Makes room for one more entry, then keeps `entry` as the most recently used.
    fn push(&mut self, key: Key, entry: Entry) {
        if self.entries.len() >= MAX_OPEN {
            self.entries.remove(0);
        }
        self.entries.push((key, entry));
    }

    /// The entry of `asset`, whose original is bound as `o`, opened now if it is not open.
    pub fn get(
        &mut self,
        asset: &ManifestAsset,
        o: &FileInput,
        caps: &ProbeResult,
    ) -> (&mut Entry, Got) {
        let f = &o.facts;
        let key = Key::Original {
            fingerprint: asset.fingerprint.clone(),
            path: f.path.clone(),
            size: f.size,
            mtime_ns: f.mtime_ns.clone(),
            file_id: f.file_id.clone(),
        };
        let reused = self.reuse(&key, |e| match e {
            Entry::Open(open) => still_there(o, &open.held),
            Entry::Failed(_) => true,
        });
        let got = if reused { Got::Reused } else { Got::Opened };
        if !reused {
            let entry = open(&asset.asset, o, caps);
            self.push(key, entry);
        }
        self.arm_last();
        self.enforce_budget(FRAME_BUDGET);
        let (_, entry) = self.entries.last_mut().expect("just pushed");
        (entry, got)
    }

    /// The open proxy entry `p` of `asset`, bound at `dir`, opened now if it is not open. A
    /// proxy that cannot be
    /// used is a [`Refusal`] and no entry (the layer reads the original; a later job asks
    /// again, as the entry may be back). The entry just returned is the most recently used one:
    /// [`last_proxy`](Self::last_proxy) reaches it again.
    pub fn get_proxy(
        &mut self,
        asset: &ManifestAsset,
        p: &ManifestProxy,
        dir: &std::path::Path,
        caps: &ProbeResult,
    ) -> Result<Got, Refusal> {
        let key = Key::Proxy {
            fingerprint: asset.fingerprint.clone(),
            key: p.key.clone(),
            dir: dir.to_path_buf(),
        };
        let reused = self.reuse(&key, |e| match e {
            Entry::Open(open) => open
                .proxy
                .as_ref()
                .is_some_and(|side| proxy_source::still_there(dir, side)),
            Entry::Failed(_) => false,
        });
        if !reused {
            let o = proxy_source::open(dir, p, &asset.fingerprint, caps)?;
            self.push(
                key,
                Entry::Open(Box::new(Opened {
                    reader: o.reader,
                    held: o.held,
                    proxy: Some(o.side),
                })),
            );
        }
        self.arm_last();
        self.enforce_budget(FRAME_BUDGET);
        Ok(if reused { Got::Reused } else { Got::Opened })
    }

    /// The most recently used entry, which [`get_proxy`](Self::get_proxy) just made current,
    /// as an open proxy.
    pub fn last_proxy(&mut self) -> Option<(&mut FrameReader<File>, &ProxySide)> {
        match self.entries.last_mut() {
            Some((Key::Proxy { .. }, Entry::Open(o))) => {
                let side = o.proxy.as_ref()?;
                Some((&mut o.reader, side))
            }
            _ => None,
        }
    }

    /// The decoded frames all entries keep, in bytes.
    pub fn cached_bytes(&self) -> usize {
        self.entries
            .iter()
            .map(|(_, e)| match e {
                Entry::Open(o) => o.reader.cached_bytes(),
                Entry::Failed(_) => 0,
            })
            .sum()
    }

    /// Drops the cached frames of the least recently used entries until all together fit
    /// `budget`; the entry in use (the last) goes last.
    fn enforce_budget(&mut self, budget: usize) {
        let mut total = self.cached_bytes();
        for (_, e) in &mut self.entries {
            if total <= budget {
                break;
            }
            if let Entry::Open(o) = e {
                total -= o.reader.cached_bytes();
                o.reader.drop_cache();
            }
        }
    }

    /// Closes every entry (a new avoid set: `Warm::use_avoid`).
    pub fn close_all(&mut self) {
        self.entries.clear();
    }

    /// Forgets the failed entries (a failure that may pass, such as an I/O error, is
    /// asked again by the next job).
    pub fn forget_failures(&mut self) {
        self.entries.retain(|(_, e)| match e {
            Entry::Open(_) => true,
            Entry::Failed(issue) => !transient(issue),
        });
    }
}

/// Failures the next job asks again: an original that was missing, changed or unreadable may
/// be back; a codec the worker has no decoder for or a corrupt file stays as it is for the same
/// key.
fn transient(issue: &LayerIssue) -> bool {
    issue.code == "ORIGINALS_MISSING" || issue.code == "IO_ERROR"
}

fn open(asset: &str, o: &FileInput, caps: &ProbeResult) -> Entry {
    let file = match o.open() {
        Ok(f) => f,
        Err(r) => return Entry::Failed(missing(asset, r.reason, Some(&r.message))),
    };
    let held = match file.try_clone() {
        Ok(h) => h,
        Err(e) => return Entry::Failed(missing(asset, "io", Some(&e.to_string()))),
    };
    let reader = FrameReader::open_with_limit(
        file,
        &Limits::default(),
        caps,
        DecodeThreads::default(),
        WORKER_MAX_PIXELS,
    );
    match reader {
        Ok(mut reader) => {
            reader.set_cache_cap(FRAME_BUDGET / 4);
            Entry::Open(Box::new(Opened {
                reader,
                held,
                proxy: None,
            }))
        }
        Err(e) => {
            let mut details = match e.details {
                Value::Object(m) => Value::Object(m),
                _ => json!({}),
            };
            details["asset"] = json!(asset);
            details["message"] = json!(e.message);
            Entry::Failed(LayerIssue {
                code: e.code,
                details,
            })
        }
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // tests write fixtures and stat files by path
#[path = "open_cache_tests.rs"]
mod tests;
