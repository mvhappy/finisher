//! What the callers and the writer share ([`Shared`]), and the callers' side of the channels
//! ([`Handle`]): the gate word, the bounds and drop counters, the published status, the
//! install key and the consent the settings resolved to.

use std::path::PathBuf;
use std::sync::atomic::Ordering::{Relaxed, Release, SeqCst};
use std::sync::atomic::{AtomicU64, AtomicUsize};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::thread::JoinHandle;
use std::time::Duration;

use fin_core::events::Ulid as EventUlid;
use fin_core::events::{AnyPayload, Ctx, Purposes, Source};

use crate::consent::{ConsentState, EnvOverrides, PrivacySettings};
use crate::control::{Control, Data, Pending, SyncSlot, unpack};
use crate::faults::Faults;
use crate::key::{self, Key};
use crate::options::KeyFn;
use crate::status::Snapshot;
use crate::{Journal, JournalError, JournalOptions, encode};

/// What `apply_settings` resolves against: the environment read at open, the last good
/// `privacy` settings, the consent in force, and the caps the options set.
#[derive(Debug)]
pub(crate) struct ConsentCtl {
    pub env: EnvOverrides,
    pub last_good: Option<PrivacySettings>,
    pub state: ConsentState,
    pub base_age_ms: u64,
    pub base_total: u64,
    /// The purposes this instance records ([`JournalOptions::purposes`]).
    pub mask: Purposes,
    pub caps_keys: crate::CapsKeys,
}

/// What the callers and the writer share.
pub(crate) struct Shared {
    /// The gate and the stamp, packed (`control::pack`).
    pub(crate) word: AtomicU64,
    pub(crate) inflight: AtomicUsize,
    /// Data messages queued so far (the writer counts those it handled).
    pub(crate) sent: AtomicU64,
    /// Senders between their enqueue and counting it in `sent`, per epoch (#455): a control
    /// message flips `epoch` and reads `sent` once the old epoch's senders are done
    /// ([`Handle::seen`]). Senders never wait for it.
    pub(crate) sending: [AtomicUsize; 2],
    pub(crate) epoch: AtomicUsize,
    /// One control message counts at a time (their epoch flips must not interleave).
    pub(crate) counting: Mutex<()>,
    /// Drops not yet reported, as one boundary (#455): [`Drops`] packed in one word, so a
    /// sender that drops never waits.
    pub(crate) drops: AtomicU64,
    pub(crate) dropped_total: AtomicU64,
    /// Entries not written because their project was unknown (not a drop).
    pub(crate) skipped_unknown: AtomicU64,
    /// Open [`crate::ProjectScope`]s per project id.
    pub(crate) scopes: Mutex<std::collections::HashMap<String, usize>>,
    /// What callers told this instance of each project, and the instances that follow it.
    pub(crate) projects_sent: Mutex<crate::projects::Sent>,
    pub(crate) status: Mutex<Snapshot>,
    /// The process run (a ULID): every entry's `session` unless `record_value` names another.
    pub(crate) session: EventUlid,
    pub(crate) opts: JournalOptions,
    pub(crate) faults: Faults,
    /// The install key: loaded or made before a purpose turns on, replaced by `purge all`.
    pub(crate) key: RwLock<Option<Arc<Key>>>,
    pub(crate) consent: Mutex<ConsentCtl>,
    /// The caps in force (ms, bytes): the options, or the settings' `retentionDays`/`maxMiB`.
    pub(crate) caps_age: AtomicU64,
    pub(crate) caps_total: AtomicU64,
}

/// Drops not yet reported: entries and their bytes, changed and reset together. Packed in
/// one `u64` ([`Shared::drops`]): the count in the high [`DROP_COUNT_BITS`], the bytes
/// below, each saturating.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Drops {
    pub count: u64,
    pub bytes: u64,
}

const DROP_COUNT_BITS: u32 = 24;
const DROP_BYTES_MAX: u64 = (1 << (64 - DROP_COUNT_BITS)) - 1;
const DROP_COUNT_MAX: u64 = (1 << DROP_COUNT_BITS) - 1;

impl Drops {
    fn unpack(w: u64) -> Drops {
        Drops {
            count: w >> (64 - DROP_COUNT_BITS),
            bytes: w & DROP_BYTES_MAX,
        }
    }

    fn pack(self) -> u64 {
        (self.count.min(DROP_COUNT_MAX) << (64 - DROP_COUNT_BITS)) | self.bytes.min(DROP_BYTES_MAX)
    }
}

impl Shared {
    pub(crate) fn dropped(&self, bytes: usize) {
        self.dropped_n(1, bytes as u64);
    }

    /// `count` entries of `bytes` in all were dropped.
    pub(crate) fn dropped_n(&self, count: u64, bytes: u64) {
        let _ = self.drops.try_update(SeqCst, SeqCst, |w| {
            let d = Drops::unpack(w);
            Some(
                Drops {
                    count: d.count.saturating_add(count),
                    bytes: d.bytes.saturating_add(bytes),
                }
                .pack(),
            )
        });
        self.dropped_total.fetch_add(count, Relaxed);
    }

    /// The drops not reported yet, reset to none.
    pub(crate) fn take_drops(&self) -> Drops {
        Drops::unpack(self.drops.swap(0, SeqCst))
    }

    /// The drops not reported yet.
    pub(crate) fn pending_drops(&self) -> Drops {
        Drops::unpack(self.drops.load(SeqCst))
    }

    pub(crate) fn lock_status(&self) -> MutexGuard<'_, Snapshot> {
        self.status.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn lock_consent(&self) -> MutexGuard<'_, ConsentCtl> {
        self.consent.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn key(&self) -> Option<Arc<Key>> {
        self.key.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The 16-byte keyed hash in use: the options' override, else the install key.
    pub(crate) fn hasher(&self) -> Option<KeyFn> {
        key::hasher(self.opts.key.as_ref(), self.key())
    }

    /// Loads the key in `dir`, or makes one in memory (the writer persists it before the
    /// first line), unless one is held already.
    pub(crate) fn ensure_key(&self, dir: &std::path::Path) {
        let mut k = self.key.write().unwrap_or_else(|e| e.into_inner());
        if k.is_none() {
            *k = Key::load_or_generate(dir).map(Arc::new);
        }
    }

    /// After `purge all`: a new key in memory while on, none while off.
    pub(crate) fn reset_key(&self, on: bool) {
        let mut k = self.key.write().unwrap_or_else(|e| e.into_inner());
        *k = if on {
            Key::generate().map(Arc::new)
        } else {
            None
        };
    }
}

pub(crate) struct Handle {
    pub(crate) sh: Arc<Shared>,
    pub(crate) dir: PathBuf,
    pub(crate) data: SyncSender<Data>,
    /// Each control message with the count of data messages queued before it.
    pub(crate) ctl: Sender<(u64, Control)>,
    pub(crate) thread: Mutex<Option<JoinHandle<()>>>,
    /// The writer thread, to unpark ([`Handle::wake`]).
    pub(crate) waker: std::thread::Thread,
}

/// Data in flight past which a sender wakes the writer (its flush size): below it, data waits
/// for the writer's own timer.
pub(crate) const WAKE_BYTES: usize = 64 * 1024;

impl Handle {
    /// Queues a data message unless either bound is reached. It does not wake the writer
    /// (a wake costs the sender a futex call and, on a VM, a cross-CPU interrupt: 10–20 µs on
    /// every commit), unless [`WAKE_BYTES`] are in flight or the channel is full: the writer
    /// takes data on its flush timer.
    pub(crate) fn send(&self, d: Data, bytes: usize) {
        let limit = self.sh.opts.channel_bytes;
        let inflight = self.sh.inflight.fetch_add(bytes, Relaxed) + bytes;
        if inflight > limit {
            self.sh.inflight.fetch_sub(bytes, Relaxed);
            self.sh.dropped(bytes);
            self.wake();
            return;
        }
        if !self.send_raw(d) {
            self.sh.inflight.fetch_sub(bytes, Relaxed);
            self.sh.dropped(bytes);
            self.wake();
        } else if inflight >= WAKE_BYTES {
            self.wake();
        }
    }

    /// Wakes the writer if it waits (cheap when it runs: one atomic swap).
    pub(crate) fn wake(&self) {
        self.waker.unpark();
    }

    /// `try_send`, counting what is queued so a control message knows what came before it:
    /// the enqueue and the count are one step for [`Handle::seen`] (#455).
    pub(crate) fn send_raw(&self, d: Data) -> bool {
        // Registered in the epoch still current after the count: a control message that
        // flipped meanwhile may have drained this bucket already, so count in the new one.
        let sending = loop {
            let e = self.sh.epoch.load(SeqCst);
            let b = &self.sh.sending[e & 1];
            b.fetch_add(1, SeqCst);
            if self.sh.epoch.load(SeqCst) == e {
                break b;
            }
            b.fetch_sub(1, SeqCst);
        };
        let ok = self.data.try_send(d).is_ok();
        if ok {
            self.sh.faults.mid_send();
            self.sh.sent.fetch_add(1, SeqCst);
        }
        sending.fetch_sub(1, SeqCst);
        ok
    }

    /// Sends a control message and wakes the writer. The writer handles the data queued
    /// before it first, and only that.
    pub(crate) fn control(&self, c: Control) -> bool {
        self.control_storing(c, None)
    }

    /// Sends `c` after the data messages queued so far, then stores `word` as the gate word
    /// when given (a consent change, #521), all under one hold of `counting`.
    ///
    /// The count: it flips the epoch, then waits (yielding) until every sender of the old
    /// epoch is done (#455). A message queued before the flip was sent in the old epoch, so
    /// it is then counted, and everything queued after it comes after it in the channel: the
    /// first `sent` handled hold every message queued before this call, and one queued before
    /// is never handled after the control message. Senders never wait; only the control
    /// caller does, for senders already mid-send (new ones count in the new epoch).
    ///
    /// Sending under the same hold keeps the control channel in count order, so a control
    /// sent later never overtakes this one. Storing the word after the send means an entry
    /// stamped with it is queued after a control message already in the channel, which the
    /// writer handles first; the writer waits for this hold to end before it judges a
    /// consent change (`Writer::on_consent`), so it sees the word by then. Nothing else is
    /// locked under `counting`, and the writer never sends a control message.
    pub(crate) fn control_storing(&self, c: Control, word: Option<u64>) -> bool {
        let sent = {
            let _one = self.sh.counting.lock().unwrap_or_else(|e| e.into_inner());
            let old = self.sh.epoch.fetch_add(1, SeqCst) & 1;
            while self.sh.sending[old].load(SeqCst) != 0 {
                std::thread::yield_now();
            }
            let seen = self.sh.sent.load(SeqCst);
            let sent = self.ctl.send((seen, c)).is_ok();
            if let Some(w) = word {
                self.sh.faults.mid_consent();
                self.sh.word.store(w, Release);
            }
            sent
        };
        self.send_raw(Data::Wake);
        self.wake();
        sent
    }

    /// Writes and flushes `entry` on the writer, waiting at most `timeout`; a timeout counts
    /// a drop unless the writer took it meanwhile (`Journal::record_sync`).
    pub(crate) fn sync(&self, entry: Box<Pending>, timeout: Duration) -> bool {
        let bytes = entry.bytes;
        let slot = Arc::new(SyncSlot::default());
        let (ack, rx) = mpsc::sync_channel(1);
        let msg = Control::Sync {
            entry,
            slot: slot.clone(),
            ack,
        };
        if !self.control(msg) {
            self.sh.dropped(bytes);
            return false;
        }
        match rx.recv_timeout(timeout) {
            Ok(on_disk) => on_disk,
            Err(_) => {
                if slot.cancel() {
                    self.sh.dropped(bytes);
                }
                false
            }
        }
    }

    pub(crate) fn pending(
        &self,
        source: Source,
        ctx: Option<Ctx>,
        mut p: AnyPayload,
        word: u64,
    ) -> Pending {
        // The one write boundary: a payload the tolerant stored read built may hold a name
        // outside the tables; it is written as `other`, like the wire path (arch D51).
        p.scrub_names();
        Pending {
            ts: self.sh.opts.clock.now_ms(),
            session: None,
            source,
            bytes: encode::entry_bytes(ctx.as_ref(), &p),
            ctx,
            payload: p,
            stamp: unpack(word),
        }
    }

    pub(crate) fn flush(&self, timeout: Duration) -> Result<(), JournalError> {
        if Journal::on_writer_thread() {
            return Err(JournalError::new(
                "JOURNAL_BUSY",
                "flush from the writer thread",
            ));
        }
        let (ack, rx) = mpsc::sync_channel(1);
        if !self.control(Control::Flush(ack)) {
            return Err(JournalError::new(
                "JOURNAL_UNAVAILABLE",
                "the journal is closed",
            ));
        }
        rx.recv_timeout(timeout).unwrap_or_else(|_| {
            Err(JournalError::new(
                "JOURNAL_TIMEOUT",
                "the journal writer did not answer",
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Drops;

    #[test]
    fn drops_pack_together_and_saturate() {
        let d = Drops {
            count: 3,
            bytes: 4096,
        };
        assert_eq!(Drops::unpack(d.pack()), d);
        let big = Drops {
            count: u64::MAX,
            bytes: u64::MAX,
        };
        let back = Drops::unpack(big.pack());
        assert_eq!(
            (back.count, back.bytes),
            (super::DROP_COUNT_MAX, super::DROP_BYTES_MAX)
        );
    }
}
