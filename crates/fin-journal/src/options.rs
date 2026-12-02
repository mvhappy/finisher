//! The journal's limits and its configured inputs ([`JournalOptions`]).

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use fin_core::events::{Purposes, ScrubCtx};

use crate::{Clock, SystemClock};

/// The journal's limits (Decisions 16, 18, 19). [`Default`] is the shipped configuration.
#[derive(Clone)]
pub struct JournalOptions {
    /// A file rotates before it would grow past this (8 MiB).
    pub max_file_bytes: u64,
    /// The size cap over every `j-*` file (128 MiB; settings `maxMiB`).
    pub max_total_bytes: u64,
    /// The age cap (30 days; settings `retentionDays`).
    pub max_age: Duration,
    /// Data channel capacity in entries (8,192).
    pub channel: usize,
    /// Data channel capacity in `approx_bytes` in flight (8 MiB; the agent-trace store 32 MiB).
    pub channel_bytes: usize,
    /// What the writer holds of blobs no entry has referenced yet (8 MiB; the agent-trace
    /// store 32 MiB): past it the oldest go, and the entry that references one loses its
    /// content.
    pub pending_blob_bytes: usize,
    /// The writer flushes this often (1 s) or at `flush_bytes` buffered (64 KiB).
    pub flush_every: Duration,
    pub flush_bytes: usize,
    /// The stats window (1 minute).
    pub stats_every: Duration,
    pub clock: Arc<dyn Clock>,
    /// An override of the 16-byte keyed hash: tests, and the agent-trace store, which keys with
    /// the diagnostics journal's key ([`crate::Journal::shared_keyer`]). `None`, the default, is the
    /// per-install key in `events/key` (Decision 6), which [`crate::Journal::hash`],
    /// [`crate::Journal::id_ref`] and `record_value`'s wire kinds use; blobs always use the
    /// install key.
    pub key: Option<KeyFn>,
    /// Run on the journal's folder each time the writer makes sure it exists, before the key,
    /// `state.json` or any line is written there: on Windows, finisherd's deny for the agent CLI
    /// tree, so a folder first made while the server runs is covered at once (#228). `None` by
    /// default.
    pub prepare_dir: Option<DirHook>,
    /// What a received payload's free text is scrubbed with again (the server's home, data,
    /// temp, user and host; `fin-core` reads none): [`server_scrub`] in the server. The
    /// default scrubs absolute paths only.
    pub scrub: ScrubCtx,
    /// The purposes this instance records (all, for the diagnostics journal). The agent-trace
    /// store records training only (sp7 §12.1): its consent is the user's with diagnostics
    /// masked off, so it writes nothing, and makes no directory, unless training is on.
    pub purposes: Purposes,
    /// Which `privacy` keys replace [`JournalOptions::max_age`] and
    /// [`JournalOptions::max_total_bytes`].
    pub caps_keys: CapsKeys,
    /// Eviction by the caps removes whole agent sessions (`ctx.actor.session`), oldest
    /// first: when a file goes, every other entry of a session it held goes too, and later
    /// entries of that session are not written (the agent-trace store; never half a
    /// conversation).
    pub whole_sessions: bool,
}

/// The settings keys of an instance's caps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapsKeys {
    /// `privacy.retentionDays` and `privacy.maxMiB`.
    Diagnostics,
    /// `privacy.tracesRetentionDays` and `privacy.tracesMaxMiB`.
    AgentTraces,
}

/// The agent-trace store's defaults (sp7 §12.1): 2 GiB, 90 days.
pub const TRACES_MAX_BYTES: u64 = 2 << 30;
pub const TRACES_MAX_AGE: Duration = Duration::from_secs(90 * 86_400);
/// The agent-trace store's in-flight and pending-blob bounds (#329): a built-in loop request
/// shows up to 12 MiB of images, each a blob attached before the turn that references it, so
/// plan D's 8 MiB (Decision 18, kept for the diagnostics journal) would drop a turn's images.
pub const TRACES_IN_FLIGHT_BYTES: usize = 32 << 20;

impl JournalOptions {
    /// The agent-trace store's options (`<server-data>/agent-traces/`): training only, its
    /// own caps and keys, whole-session eviction.
    pub fn agent_traces() -> JournalOptions {
        JournalOptions {
            max_total_bytes: TRACES_MAX_BYTES,
            max_age: TRACES_MAX_AGE,
            purposes: Purposes::TRAINING,
            caps_keys: CapsKeys::AgentTraces,
            whole_sessions: true,
            channel_bytes: TRACES_IN_FLIGHT_BYTES,
            pending_blob_bytes: TRACES_IN_FLIGHT_BYTES,
            ..JournalOptions::default()
        }
    }
}

/// The server's [`ScrubCtx`]: its home, `server_data`, temp dir, user and host names, from
/// the environment (`HOME`/`USERPROFILE`, `USER`/`USERNAME`, `HOSTNAME`/`COMPUTERNAME`, then
/// `/etc/hostname` on unix).
///
/// **Pass `host`** (from `finisherd`, Node's `os.hostname()`): macOS shells rarely export
/// `HOSTNAME` and have no `/etc/hostname`, so without it the host name is not scrubbed there.
/// `host` wins over the environment.
pub fn server_scrub(server_data: &std::path::Path, host: Option<String>) -> ScrubCtx {
    let var = |names: &[&str]| {
        names
            .iter()
            .find_map(|n| std::env::var(n).ok().filter(|v| !v.trim().is_empty()))
    };
    let host = host.filter(|h| !h.trim().is_empty()).or_else(|| {
        var(&["HOSTNAME", "COMPUTERNAME"]).or_else(|| {
            ["/etc/hostname", "/proc/sys/kernel/hostname"]
                .iter()
                .find_map(|p| std::fs::read_to_string(p).ok())
                .map(|h| h.trim().to_owned())
                .filter(|h| !h.is_empty())
        })
    });
    ScrubCtx {
        home: var(&["HOME", "USERPROFILE"]),
        server_data: Some(server_data.to_string_lossy().into_owned()),
        tmp: Some(std::env::temp_dir().to_string_lossy().into_owned()),
        user: var(&["USER", "USERNAME", "LOGNAME"]),
        host,
    }
}

/// A keyed hash of a byte string, 16 bytes ([`JournalOptions::key`]).
pub type KeyFn = Arc<dyn Fn(&[u8]) -> [u8; 16] + Send + Sync>;

/// What [`JournalOptions::prepare_dir`] runs on the journal's folder.
pub type DirHook = Arc<dyn Fn(&std::path::Path) -> std::io::Result<()> + Send + Sync>;

impl Default for JournalOptions {
    fn default() -> Self {
        JournalOptions {
            max_file_bytes: 8 << 20,
            max_total_bytes: 128 << 20,
            max_age: Duration::from_secs(30 * 86_400),
            channel: 8192,
            channel_bytes: 8 << 20,
            pending_blob_bytes: 8 << 20,
            flush_every: Duration::from_secs(1),
            flush_bytes: 64 << 10,
            stats_every: Duration::from_secs(60),
            clock: Arc::new(SystemClock),
            key: None,
            prepare_dir: None,
            scrub: ScrubCtx::default(),
            purposes: Purposes::ALL,
            caps_keys: CapsKeys::Diagnostics,
            whole_sessions: false,
        }
    }
}

impl fmt::Debug for JournalOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JournalOptions")
            .field("max_file_bytes", &self.max_file_bytes)
            .field("max_total_bytes", &self.max_total_bytes)
            .field("max_age", &self.max_age)
            .field("channel", &self.channel)
            .field("channel_bytes", &self.channel_bytes)
            .field("pending_blob_bytes", &self.pending_blob_bytes)
            .field("flush_every", &self.flush_every)
            .field("flush_bytes", &self.flush_bytes)
            .field("stats_every", &self.stats_every)
            .field("key", &self.key.as_ref().map(|_| "<set>"))
            .field("prepare_dir", &self.prepare_dir.as_ref().map(|_| "<set>"))
            .field("purposes", &self.purposes)
            .field("caps_keys", &self.caps_keys)
            .field("whole_sessions", &self.whole_sessions)
            .finish_non_exhaustive()
    }
}
