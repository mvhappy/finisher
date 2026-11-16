//! `test-hooks` builds only: the faults a `media.render` job's tests inject through
//! `start.job.extra.testFaults` (6E plan Task 12): `{dropLastVideoPacket: true}` (the muxer
//! skips the last video packet, so verification sees a short track), `{failWrite: "audio" |
//! "video"}` (the first write of `out/audio.pkt` or of the export's MP4 fails with a full disk)
//! and `{escapeCreate: "<path>"}` (after the render, the worker tries to create that file and
//! answers the `errno` as `testEscape`: the sandbox rows). A render sets them at its start and
//! clears them at its end; no host ever sends them (`scripts/check-test-hooks.mjs`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};

use fin_jobs::JobError;
use serde::Deserialize;
use serde_json::Value;

const DROP_LAST: u8 = 1;
const FAIL_AUDIO: u8 = 2;
const FAIL_VIDEO: u8 = 4;

static FAULTS: AtomicU8 = AtomicU8::new(0);

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Wire {
    #[serde(default)]
    drop_last_video_packet: bool,
    #[serde(default)]
    fail_write: Option<String>,
    #[serde(default)]
    escape_create: Option<PathBuf>,
}

/// Which output a write fault hits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    Audio,
    Video,
}

/// The faults of one job; set while it runs.
pub struct Faults {
    pub escape_create: Option<PathBuf>,
}

impl Faults {
    /// Reads `extra.testFaults` and sets the switches (cleared when it is absent).
    pub fn set(extra: Option<&Value>) -> Result<Faults, JobError> {
        let wire: Wire = match extra.and_then(|e| e.get("testFaults")) {
            Some(v) => serde_json::from_value(v.clone()).map_err(|e| {
                JobError::new("JOB_PARAMS_INVALID", format!("extra.testFaults: {e}"))
            })?,
            None => Wire::default(),
        };
        let mut bits = 0;
        if wire.drop_last_video_packet {
            bits |= DROP_LAST;
        }
        match wire.fail_write.as_deref() {
            None => {}
            Some("audio") => bits |= FAIL_AUDIO,
            Some("video") => bits |= FAIL_VIDEO,
            Some(other) => {
                return Err(JobError::new(
                    "JOB_PARAMS_INVALID",
                    format!("extra.testFaults.failWrite: {other:?}"),
                ));
            }
        }
        FAULTS.store(bits, Ordering::SeqCst);
        Ok(Faults {
            escape_create: wire.escape_create,
        })
    }
}

impl Drop for Faults {
    fn drop(&mut self) {
        FAULTS.store(0, Ordering::SeqCst);
    }
}

/// The muxer skips the last video packet.
pub fn drop_last_video() -> bool {
    FAULTS.load(Ordering::SeqCst) & DROP_LAST != 0
}

/// A write to `out` fails with a full disk.
pub fn fail_write(out: Output) -> Option<std::io::Error> {
    let bit = match out {
        Output::Audio => FAIL_AUDIO,
        Output::Video => FAIL_VIDEO,
    };
    // ENOSPC; Windows' ERROR_DISK_FULL.
    let code = if cfg!(unix) { 28 } else { 112 };
    (FAULTS.load(Ordering::SeqCst) & bit != 0).then(|| std::io::Error::from_raw_os_error(code))
}

/// The `escapeCreate` attempt: `None` when the file was made (and removed again), else the
/// `errno`.
pub fn escape(path: &std::path::Path) -> Option<i32> {
    match std::fs::File::create(path) {
        Ok(_) => {
            let _ = std::fs::remove_file(path);
            None
        }
        Err(e) => Some(e.raw_os_error().unwrap_or(-1)),
    }
}
