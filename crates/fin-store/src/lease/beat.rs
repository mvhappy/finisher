//! A server's beat (spec 4 §4.9.3 "Layout", "Liveness: one beat per server"):
//! `leases/<deviceHash>.beat`, 512 bytes framed as the lease record ([`super::record::frame`]),
//! created once and rewritten in place every beat by the one process of a server data that
//! holds its `beat.lock`. Every branch lease the server holds lives by it; the heartbeat
//! counter moves here from the record.
//!
//! It has no `holder` (§4.9.2 "Privacy": the record names the holder). `serverId` is the
//! device hash ([`super::names::own_id`]); [`decode`] refuses anything else there.

use serde::{Deserialize, Serialize};

use super::names::is_device_hash;
use super::record::{RECORD_SIZE, frame_cut, unframe};

pub const MAGIC: &str = "finisher-beat";
pub const VERSION: u32 = 1;

/// The fields of a beat, serialised in this order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Beat {
    pub magic: String,
    pub version: u32,
    /// The beating server's device hash in the project.
    pub server_id: String,
    /// The beating process's run (a ULID minted per process): a record naming another run of
    /// this server was taken by a process that is gone.
    pub run: String,
    /// Incremented by every beat of this run.
    pub beat: u64,
    /// The server's server time when it wrote this beat; observers judge staleness against
    /// their own server time, never their wall clock.
    pub probe_server_ms: i64,
}

impl Beat {
    pub fn new(server_id: &str, run: &str, beat: u64, probe_server_ms: i64) -> Self {
        Beat {
            magic: MAGIC.to_string(),
            version: VERSION,
            server_id: server_id.to_string(),
            run: run.to_string(),
            beat,
            probe_server_ms,
        }
    }
}

/// The 512 bytes of `b`. Its id is a device hash and its run a server-id-shaped ULID, so the
/// body always fits.
pub fn encode(b: &Beat) -> [u8; RECORD_SIZE] {
    debug_assert!(is_device_hash(&b.server_id), "a beat's id is a device hash");
    let body = serde_json::to_vec(b).unwrap_or_default();
    debug_assert!(body.len() + 10 <= RECORD_SIZE, "{} bytes", body.len());
    frame_cut(&body)
}

/// The beat in `bytes`, or `None` unless they are exactly one well-formed beat: 512 bytes, a
/// matching CRC, space padding, our magic and version 1, every field present, its server id
/// a device hash. A newer version, a record or a torn read is `None`.
pub fn decode(bytes: &[u8]) -> Option<Beat> {
    let b: Beat = serde_json::from_slice(unframe(bytes)?).ok()?;
    (b.magic == MAGIC
        && b.version == VERSION
        && is_device_hash(&b.server_id)
        && super::valid_server_id(&b.run))
    .then_some(b)
}
