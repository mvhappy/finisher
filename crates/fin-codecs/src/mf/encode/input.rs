//! A picture into an encoder MFT (plan 6B-1 Task 7, 6E Task 33): its NV12 bytes in a sample of
//! system memory at the next 100 ns time of the configured rate; an async MFT is given it on
//! `METransformNeedInput`, which a primer picture waits for at most [`PRIMER_WAIT`].

use std::time::{Duration, Instant};

use super::super::codecapi;
use super::super::sys::{self, Hr};
use super::MfEncoder;

/// How long a primer picture waits for an async MFT to ask for it.
const PRIMER_WAIT: Duration = Duration::from_secs(3);

/// `HRESULT_FROM_WIN32(ERROR_TIMEOUT)`: the MFT did not ask for a primer picture in time.
const PRIMER_TIMEOUT: Hr = 0x8007_05B4_u32 as i32;

impl MfEncoder {
    /// Sends one picture's NV12 bytes.
    pub(super) fn feed(&mut self, bytes: &[u8], pts: i64, key: bool) -> Result<(), Hr> {
        sys::startup().map_err(|m| m.0)?;
        if key {
            codecapi::force_key(&self.api).map_err(|r| r.hr)?;
        }
        let (time, next) = (self.frame_time(self.sent), self.frame_time(self.sent + 1));
        self.sent += 1;
        self.pts_of.insert(self.sent - 1, pts);
        let s = sys::input(self.mf, bytes, time, next - time, false)?;
        if self.mft.is_async() {
            // A primer picture waits at most `PRIMER_WAIT` to be asked for: AMD's MFT on the RX
            // 9070 XT takes three pictures, then answers nothing (measured), and its open must
            // fail so that the next candidate opens, not hold the session to its hang deadline.
            let (priming, until) = (self.sets.is_empty(), Instant::now() + PRIMER_WAIT);
            while self.need == 0 {
                self.pump(!priming)?;
                if priming && self.need == 0 {
                    if Instant::now() >= until {
                        return Err(PRIMER_TIMEOUT);
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            self.need -= 1;
            if !self.mft.input(&s)? {
                return Err(windows::Win32::Foundation::E_UNEXPECTED.0);
            }
            return self.pump(false);
        }
        while !self.mft.input(&s)? {
            self.pump(false)?;
        }
        self.pump(false)
    }
}
