//! A picture into an encoder MFT (plan 6B-1 Task 7, 6E Task 33): its NV12 bytes in a sample of
//! system memory, or in a D3D11 texture of the session's device for an MFT that takes only those,
//! at the next 100 ns time of the configured rate; an async MFT is given it on
//! `METransformNeedInput`.

use super::super::codecapi;
use super::super::sys::{self, Hr};
use super::{Kind, MfEncoder};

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
        // AMD's MFT with a device of ours encodes only pictures in textures (from system memory
        // it gave nothing on the RX 9070 XT: measured); the DX12 encoder takes either.
        let s = match (&self.d3d, self.kind) {
            (Some(d), Kind::Hw) => {
                let size = (self.width, self.height);
                sys::texture_input(self.mf, d, bytes, size, time, next - time)?
            }
            _ => sys::input(self.mf, bytes, time, next - time, false)?,
        };
        if self.mft.is_async() {
            while self.need == 0 {
                self.pump(true)?;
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
