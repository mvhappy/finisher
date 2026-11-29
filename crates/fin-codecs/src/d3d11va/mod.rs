//! D3D11VA, Finisher's stateless hardware decoding on Windows for **VP9 and AV1 only** (6B-2
//! plan Batch W; OD1, OD15). Task 11: the device, its capabilities and surfaces; Task 12: the
//! decoder.
//!
//! - `adapter`: which adapter decodes (Decision 10: the pinned one when it lists the profile,
//!   else another GPU, noted; the `FIN_D3D11VA_ADAPTER` override; WARP refuses a video device);
//! - `caps`: the VP9 profile 0, VP9 profile 2 and AV1 profile 0 rows, their output formats and
//!   the unencrypted raw-bitstream config (Decision 5, revision 5);
//! - `surfaces`: the texture-array pool's bounds and sizes (Decision 8);
//! - `download`: the staging copy under a deadline shorter than the session's (Decisions 8, 9);
//! - `dxva` (portable, no `unsafe`): the DXVA VP9 and AV1 buffers filled from `PictureDesc`s;
//! - `decode`: the `StatelessBackend` over a device and the `d3d11va` `DecoderBackend`;
//! - `sys` (Windows only, the module's only `unsafe`): DXGI and the D3D11 video device.
//!
//! The logic runs over two small traits, [`DeviceHost`] and [`VideoDevice`], so it is compiled
//! and tested with a scripted fake on every OS (`testing::d3d11va_fake`); `sys` implements them
//! on Windows. [`D3d11va`] is not `Send` (Decision 3a): the `windows` crate's D3D11 interfaces
//! are `Send`, so its marker keeps it on its `DecoderSession`'s thread (revision 5).

use std::marker::PhantomData;
use std::time::Duration;

use fin_core::CoreError;
use fin_media::{ColourTags, VideoCodec};
use serde::Serialize;
use serde_json::json;

use crate::frame::DecodedFrame;
use crate::session_decode::device_removed;
use crate::stateless::{SurfaceFormat, SurfaceId};
use dxva::BufferKind;

mod adapter;
mod caps;
mod decode;
mod download;
pub mod dxva;
mod guard;
mod surfaces;
#[cfg(windows)]
#[allow(unsafe_code)]
mod sys;

pub use adapter::{
    ADAPTER_ENV, AdapterCaps, COPY_PATH, Chosen, choose, env_override, parse_override, report_caps,
};
pub use caps::{
    CapsRow, D3d11vaCaps, DXVA_NO_ENCRYPT, DecoderConfigDesc, DxvaProfile, Guid, PROBE_SIZE,
    choose_config,
};
pub use decode::{D3d11vaBackend, D3d11vaDecoderBackend, open_local};
pub use download::download_deadline;
pub use guard::{
    Frames, MAX_ARRAY_SIZE, StagedLayout, Staging, array_size, check_config_index, check_plan,
};
pub use surfaces::{ArrayPlan, alignment, max_surfaces, plan};
#[cfg(windows)]
pub use sys::{SysDevice, SysHost, sys_lost_codes};

/// The backend's name (`fin-media`'s `BACKENDS`).
pub(crate) const BACKEND: &str = "d3d11va";

/// An adapter as DXGI lists it. The LUID is per boot and never serialised (`fin-media`'s
/// `AdapterId` rule).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterInfo {
    #[serde(skip)]
    pub luid: u64,
    pub vendor_id: u32,
    pub device_id: u32,
    pub software: bool,
    pub driver_major: Option<u32>,
}

/// DXGI's adapters and the video devices on them.
pub trait DeviceHost {
    type Device: VideoDevice;
    /// Every adapter, in DXGI's order.
    fn adapters(&self) -> Result<Vec<AdapterInfo>, CoreError>;
    /// The adapter a session that names none uses (6B-1's: the hardware adapter with the most
    /// dedicated video memory).
    fn default_adapter(&self) -> Option<u64>;
    /// A D3D11 device with video support on `luid`; `Ok(None)` when the adapter refuses one
    /// (WARP's `DXGI_ERROR_UNSUPPORTED`, no `ID3D11VideoDevice`): the no-DXVA answer.
    fn open(&self, luid: u64) -> Result<Option<Self::Device>, CoreError>;
}

/// A staging texture mapped for reading, as its last completed copy wrote it: each luma row,
/// then each interleaved chroma row (NV12/P010), every row its samples only. The row padding
/// D3D11 never writes is in none of them (#979).
pub struct Mapped<'a> {
    luma: Vec<&'a [u8]>,
    chroma: Vec<&'a [u8]>,
}

impl<'a> Mapped<'a> {
    pub fn new(luma: Vec<&'a [u8]>, chroma: Vec<&'a [u8]>) -> Mapped<'a> {
        Mapped { luma, chroma }
    }

    /// The rows `layout` gives out of `bytes`, a whole mapping held in memory (the fake's);
    /// `DECODE_FAILED` when `bytes` is shorter than the layout.
    pub fn from_bytes(bytes: &'a [u8], layout: &StagedLayout) -> Result<Mapped<'a>, CoreError> {
        if bytes.len() < layout.extent {
            return Err(CoreError::new(
                "DECODE_FAILED",
                "the staging texture is smaller than its layout",
            )
            .with_details(json!({
                "backend": BACKEND, "bytes": bytes.len(), "extent": layout.extent,
            })));
        }
        let mut rows = layout.rows().map(|r| &bytes[r]);
        let luma = rows.by_ref().take(layout.luma_rows).collect();
        Ok(Mapped::new(luma, rows.collect()))
    }

    pub fn luma(&self) -> &[&'a [u8]] {
        &self.luma
    }

    pub fn chroma(&self) -> &[&'a [u8]] {
        &self.chroma
    }
}

/// One D3D11 video device: the calls the capabilities, the pool and the download make.
pub trait VideoDevice {
    /// `GetVideoDecoderProfileCount` and `GetVideoDecoderProfile`: every profile listed.
    fn profiles(&mut self) -> Result<Vec<Guid>, CoreError>;
    /// `CheckVideoDecoderFormat`.
    fn check_format(&mut self, profile: Guid, format: SurfaceFormat) -> Result<bool, CoreError>;
    /// `GetVideoDecoderConfigCount` and `GetVideoDecoderConfig` for a decoder of `profile` at
    /// `size` into `format` (empty past the decoder's limits).
    fn configs(
        &mut self,
        profile: Guid,
        size: (u32, u32),
        format: SurfaceFormat,
    ) -> Result<Vec<DecoderConfigDesc>, CoreError>;
    /// Makes the texture array (`plan.count` slices, decoder-bound; [`check_plan`] refuses a
    /// count D3D11 does not take, or a picture larger than the array, before anything is made)
    /// and a decoder output view per slice. The previous array, its decoder and any begun frame
    /// are gone after the call, whether it succeeds or not.
    fn create_array(&mut self, plan: &ArrayPlan) -> Result<(), CoreError>;
    /// Releases the texture array, its views and the staging texture.
    fn drop_array(&mut self);
    /// Copies slice `slice` into the staging texture and marks the copy with an event query.
    fn copy_out(&mut self, slice: u32) -> Result<(), CoreError>;
    /// Whether the GPU finished the last copy (the event query; never blocks); `DECODE_FAILED`
    /// with no copy issued.
    fn copy_done(&mut self) -> Result<bool, CoreError>;
    /// Maps the staging texture for reading while `read` runs: only after the copy of slice
    /// `slice` completed ([`Self::copy_done`] answered `true`; [`Staging`]), else
    /// `DECODE_FAILED`.
    fn read_staging(
        &mut self,
        slice: u32,
        read: &mut dyn FnMut(&Mapped<'_>),
    ) -> Result<(), CoreError>;
    /// The device's removal, typed ([`hr_error`]), or `None` while it is fine.
    fn removed(&mut self) -> Option<CoreError>;
    /// `CreateVideoDecoder` for `plan`'s profile, format and picture size with `config`, after
    /// [`Self::create_array`] of the same plan; `config.index` must be one the device lists
    /// ([`check_config_index`]). [`Self::drop_array`] drops it too.
    fn create_decoder(
        &mut self,
        plan: &ArrayPlan,
        config: &DecoderConfigDesc,
    ) -> Result<(), CoreError>;
    /// `DecoderBeginFrame` into slice `slice`'s output view: `Ok(false)` while the driver
    /// answers `E_PENDING` or `D3DERR_WASSTILLDRAWING` ([`begin_pending`]: its surfaces busy;
    /// the caller retries under its deadline). Refused inside a begun frame ([`Frames`]).
    fn begin_frame(&mut self, slice: u32) -> Result<bool, CoreError>;
    /// Each buffer through `GetDecoderBuffer` (refused when it does not fit), a copy and
    /// `ReleaseDecoderBuffer`, then one `SubmitDecoderBuffers` of them all; only inside a frame
    /// [`Self::begin_frame`] began.
    fn submit_buffers(&mut self, buffers: &[(BufferKind, &[u8])]) -> Result<(), CoreError>;
    /// `DecoderEndFrame` of the begun frame (refused without one).
    fn end_frame(&mut self) -> Result<(), CoreError>;
}

/// DXGI's device-lost codes (`DXGI_ERROR_DEVICE_REMOVED`, `_HUNG`, `_RESET`,
/// `_DRIVER_INTERNAL_ERROR`): the DXGI part of `mf::sys::device_lost`.
const LOST: [u32; 4] = [0x887A_0005, 0x887A_0006, 0x887A_0007, 0x887A_0020];

/// Whether `hr` says the device is gone, not the data bad.
pub fn device_lost(hr: i32) -> bool {
    LOST.contains(&(hr as u32))
}

/// `E_PENDING` and `D3DERR_WASSTILLDRAWING` (the `windows` 0.62 crate has constants for
/// neither): `DecoderBeginFrame`'s answers while the target is still busy.
const BEGIN_BUSY: [u32; 2] = [0x8000_000A, 0x8876_021C];

/// Whether `DecoderBeginFrame`'s `hr` says to try again (the caller retries under its
/// deadline), not that it failed.
pub fn begin_pending(hr: i32) -> bool {
    BEGIN_BUSY.contains(&(hr as u32))
}

/// A failed D3D11 call `call`: a lost device is `GPU_UNAVAILABLE {reason: deviceRemoved}`
/// (a session treats it as a hang, Decision 9), anything else `DECODE_FAILED`.
pub fn hr_error(hr: i32, call: &str) -> CoreError {
    let hex = format!("{:#010x}", hr as u32);
    if device_lost(hr) {
        let mut e = device_removed(BACKEND);
        e.details["hr"] = json!(hex);
        e.details["call"] = json!(call);
        return e;
    }
    CoreError::new("DECODE_FAILED", format!("D3D11 {call} failed ({hex})"))
        .with_details(json!({ "backend": BACKEND, "call": call, "hr": hex }))
}

/// A D3D11VA device for one codec on its chosen adapter, with its surfaces. Not `Send`.
pub struct D3d11va<D: VideoDevice> {
    device: D,
    codec: VideoCodec,
    adapter: AdapterInfo,
    caps: D3d11vaCaps,
    other_adapter: bool,
    array: Option<ArrayPlan>,
    config: Option<DecoderConfigDesc>,
    /// Decision 3a: created and used on one thread only.
    _local: PhantomData<*const ()>,
}

impl<D: VideoDevice> D3d11va<D> {
    pub fn new(chosen: Chosen<D>, codec: VideoCodec) -> D3d11va<D> {
        D3d11va {
            device: chosen.device,
            codec,
            adapter: chosen.adapter,
            caps: chosen.caps,
            other_adapter: chosen.other_adapter,
            array: None,
            config: None,
            _local: PhantomData,
        }
    }

    pub fn caps(&self) -> &D3d11vaCaps {
        &self.caps
    }

    pub fn adapter(&self) -> AdapterInfo {
        self.adapter
    }

    pub fn other_adapter(&self) -> bool {
        self.other_adapter
    }

    /// The texture array now, and the config its decoder is made with (Task 12).
    pub fn array(&self) -> Option<(ArrayPlan, DecoderConfigDesc)> {
        self.array.zip(self.config)
    }

    #[cfg(feature = "testing")]
    pub fn device_mut(&mut self) -> &mut D {
        &mut self.device
    }

    /// The row decoding this codec into `format`, else `CODEC_UNAVAILABLE {reason: bitDepth}`.
    fn row(&self, format: SurfaceFormat) -> Result<CapsRow, CoreError> {
        self.caps.row_for(self.codec, format).ok_or_else(|| {
            CoreError::new(
                "CODEC_UNAVAILABLE",
                "the GPU does not decode this bit depth",
            )
            .with_details(json!({
                "reason": "bitDepth", "backend": BACKEND, "codec": self.codec,
                "format": format!("{format:?}").to_ascii_lowercase(),
            }))
        })
    }

    /// The decoder config for pictures of `size` into `format` ([`choose_config`]).
    pub fn config(
        &mut self,
        format: SurfaceFormat,
        size: (u32, u32),
    ) -> Result<DecoderConfigDesc, CoreError> {
        let row = self.row(format)?;
        choose_config(&mut self.device, row.profile, format, size)
    }

    /// `count` surfaces of `format` at `size` (`StatelessBackend::alloc_surfaces`): the
    /// bounds first, then the decoder's size limits, then the array, replacing the old one.
    pub fn alloc_surfaces(
        &mut self,
        format: SurfaceFormat,
        size: (u32, u32),
        count: usize,
    ) -> Result<Vec<SurfaceId>, CoreError> {
        let row = self.row(format)?;
        let plan = plan(row.profile, format, size, count)?;
        let config = choose_config(&mut self.device, row.profile, format, size)?;
        if self.array.take().is_some() {
            self.config = None;
            self.device.drop_array();
        }
        self.device.create_array(&plan)?;
        if let Err(e) = self.device.create_decoder(&plan, &config) {
            self.device.drop_array();
            return Err(e);
        }
        self.array = Some(plan);
        self.config = Some(config);
        Ok((0..count as u32).map(SurfaceId).collect())
    }

    /// The array's plan, or `DECODE_FAILED` before any allocation.
    fn plan(&self) -> Result<ArrayPlan, CoreError> {
        self.array.ok_or_else(|| {
            CoreError::new("DECODE_FAILED", "no decoder surfaces")
                .with_details(json!({ "backend": BACKEND }))
        })
    }

    /// Begins a picture into surface `s`, retrying a busy answer ([`begin_pending`]) until
    /// `deadline` (then `GPU_UNAVAILABLE {reason: stalled}`, the session's hang path).
    pub fn begin_frame(&mut self, s: SurfaceId, deadline: Duration) -> Result<(), CoreError> {
        let plan = self.plan()?;
        download::check_slice(s.0, plan.count)?;
        download::wait(deadline, || self.device.begin_frame(s.0))
    }

    /// Submits one picture's buffers.
    pub fn submit(&mut self, buffers: &[(BufferKind, &[u8])]) -> Result<(), CoreError> {
        self.plan()?;
        self.device.submit_buffers(buffers)
    }

    /// Ends the picture begun.
    pub fn end_frame(&mut self) -> Result<(), CoreError> {
        self.device.end_frame()
    }

    /// Copies surface `s` out as a picture of `size` under `deadline`, which the caller makes
    /// [`download_deadline`] of its session's.
    pub fn download(
        &mut self,
        s: SurfaceId,
        size: (u32, u32),
        colour: ColourTags,
        deadline: Duration,
    ) -> Result<DecodedFrame, CoreError> {
        let Some(plan) = self.array else {
            return Err(CoreError::new("DECODE_FAILED", "no decoder surfaces")
                .with_details(json!({ "backend": BACKEND })));
        };
        if s.0 as usize >= plan.count || size.0 > plan.width || size.1 > plan.height {
            return Err(
                CoreError::new("DECODE_FAILED", "the surface is not in the array").with_details(
                    json!({
                        "backend": BACKEND, "surface": s.0, "count": plan.count,
                        "width": size.0, "height": size.1,
                    }),
                ),
            );
        }
        download::download(&mut self.device, s.0, plan.format, size, colour, deadline)
    }
}
