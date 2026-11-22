//! D3D11VA decoding of VP9 and AV1 (6B-2 Task 12, Decision 7): the [`StatelessBackend`] over a
//! [`VideoDevice`], and the `d3d11va` [`DecoderBackend`] that opens a stateless decoder (the
//! codec's machine over that backend) on its `DecoderSession`'s thread.
//!
//! Per picture: `begin_picture` fills the picture parameters ([`Assembler`]) and calls
//! `DecoderBeginFrame` on the target's output view (a busy answer, `E_PENDING` or
//! `D3DERR_WASSTILLDRAWING`, is retried until the backend's deadline, then `GPU_UNAVAILABLE
//! {reason: stalled}`); each `submit` adds the frame (VP9) or a tile group (AV1) to the
//! picture's bitstream and control buffers; `end_picture` copies the three buffers in
//! (`GetDecoderBuffer`, `ReleaseDecoderBuffer`), submits them (`SubmitDecoderBuffers`) and
//! calls `DecoderEndFrame`, which every begun frame gets, also after a failure (a device lost
//! there wins over the submission's error). A download copies the surface out at the size of
//! the picture decoded into it (a smaller VP9 frame sits in a larger surface, Decision 8).
//!
//! The backend's deadline (its `E_PENDING` wait and every download) is the session's
//! [`download_deadline`]: a GPU that never answers is a stall the session handles as a hang
//! (fallback and replay) before its own deadline would abandon the thread. This task registers
//! no probe candidate (Task 13 does).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use fin_core::CoreError;
use fin_media::backend::BackendEntry;
use fin_media::{ColourTags, VideoCodec};
use serde_json::json;

use super::dxva::{Assembler, BufferKind};
use super::{BACKEND, D3d11va, D3d11vaCaps, DeviceHost, VideoDevice, choose, download_deadline};
use crate::config::{DecoderConfig, StreamDesc};
use crate::frame::DecodedFrame;
use crate::registry::{DecoderBackend, entry};
use crate::session_decode::{DeadlineRule, LocalDecoder, is_gpu_hang};
use crate::stateless::av1::Av1Machine;
use crate::stateless::vp9::{Vp9Machine, Vp9Options};
use crate::stateless::{
    CodecPicture, Limits, PictureDesc, StatelessBackend, StatelessDecoder, SurfaceFormat,
    SurfaceId, Unit,
};
use crate::traits::{BackendId, VideoDecoder};

/// The colour a picture's bitstream signals: AV1's colour config (CICP), VP9's colour space
/// (a matrix only; primaries and transfer unspecified) and range.
fn colour(pic: &PictureDesc<'_>) -> ColourTags {
    match &pic.codec {
        CodecPicture::Av1 { seq, .. } => {
            let c = &seq.color_config;
            ColourTags::from_cicp(
                c.color_primaries as u16,
                c.transfer_characteristics as u16,
                c.matrix_coefficients as u16,
                c.color_range,
            )
        }
        CodecPicture::Vp9 { header, .. } => {
            use cros_codecs::codec::vp9::parser::{ColorRange, ColorSpace};
            let matrix = match header.color_space {
                ColorSpace::Bt601 | ColorSpace::Smpte170 => 6,
                ColorSpace::Bt709 => 1,
                ColorSpace::Smpte240 => 7,
                ColorSpace::Bt2020 => 9,
                ColorSpace::CsSrgb => 0,
                ColorSpace::Unknown | ColorSpace::Reserved2 => 2,
            };
            ColourTags::from_cicp(2, 2, matrix, header.color_range == ColorRange::FullSwing)
        }
    }
}

/// D3D11VA as a [`StatelessBackend`]. Not `Send` ([`D3d11va`]'s marker, Decision 3a).
pub struct D3d11vaBackend<D: VideoDevice> {
    dev: D3d11va<D>,
    asm: Assembler,
    /// The picture last decoded into each surface: its coded size and colour.
    content: HashMap<SurfaceId, ((u32, u32), ColourTags)>,
    /// The picture begun: `DecoderBeginFrame` succeeded, `DecoderEndFrame` is owed.
    open: Option<(SurfaceId, (u32, u32), ColourTags)>,
    deadline: Duration,
}

impl<D: VideoDevice> D3d11vaBackend<D> {
    /// `deadline` bounds each wait on the GPU: [`download_deadline`] of the session's.
    pub fn new(dev: D3d11va<D>, deadline: Duration) -> D3d11vaBackend<D> {
        D3d11vaBackend {
            dev,
            asm: Assembler::default(),
            content: HashMap::new(),
            open: None,
            deadline,
        }
    }

    pub fn device(&self) -> &D3d11va<D> {
        &self.dev
    }

    #[cfg(feature = "testing")]
    pub fn device_mut(&mut self) -> &mut D3d11va<D> {
        &mut self.dev
    }

    /// Pictures begun so far (the last status-report number).
    pub fn pictures(&self) -> u32 {
        self.asm.pictures()
    }
}

impl<D: VideoDevice> StatelessBackend for D3d11vaBackend<D> {
    fn alloc_surfaces(
        &mut self,
        format: SurfaceFormat,
        size: (u32, u32),
        count: usize,
    ) -> Result<Vec<SurfaceId>, CoreError> {
        self.content.clear();
        self.dev.alloc_surfaces(format, size, count)
    }

    fn begin_picture(&mut self, pic: &PictureDesc<'_>) -> Result<(), CoreError> {
        if self.open.is_some() {
            return Err(
                CoreError::new("DECODE_FAILED", "a picture began inside another")
                    .with_details(json!({ "backend": BACKEND })),
            );
        }
        self.asm.begin(pic)?;
        if let Err(e) = self.dev.begin_frame(pic.target, self.deadline) {
            self.asm.abort();
            return Err(e);
        }
        self.open = Some((pic.target, pic.coded, colour(pic)));
        Ok(())
    }

    fn submit(&mut self, unit: &Unit<'_>) -> Result<(), CoreError> {
        self.asm.add(unit)
    }

    fn end_picture(&mut self) -> Result<(), CoreError> {
        let Some((target, coded, colour)) = self.open.take() else {
            self.asm.abort();
            return Err(
                CoreError::new("DECODE_FAILED", "a picture ended that never began")
                    .with_details(json!({ "backend": BACKEND })),
            );
        };
        let submitted = self.asm.finish().and_then(|a| {
            let buffers = a.buffers();
            let views: Vec<(BufferKind, &[u8])> =
                buffers.iter().map(|(k, b)| (*k, b.as_slice())).collect();
            self.dev.submit(&views)
        });
        // Every begun frame is ended, also when its buffers failed; a device lost there is
        // the answer over the submission's own failure (the session's hang path).
        let ended = self.dev.end_frame();
        match (submitted, ended) {
            (Err(s), Err(e)) if is_gpu_hang(&e) && !is_gpu_hang(&s) => return Err(e),
            (Err(s), _) | (Ok(()), Err(s)) => return Err(s),
            (Ok(()), Ok(())) => {}
        }
        self.content.insert(target, (coded, colour));
        Ok(())
    }

    fn download(&mut self, s: SurfaceId, deadline: Duration) -> Result<DecodedFrame, CoreError> {
        let (size, colour) = *self.content.get(&s).ok_or_else(|| {
            CoreError::new("DECODE_FAILED", "the surface holds no picture")
                .with_details(json!({ "backend": BACKEND, "surface": s.0 }))
        })?;
        self.dev
            .download(s, size, colour, deadline.min(self.deadline))
    }

    fn backend(&self) -> BackendId {
        BackendId(BACKEND)
    }

    fn device_luid(&self) -> Option<u64> {
        Some(self.dev.adapter().luid)
    }
}

/// `CODEC_UNAVAILABLE` for a stream no adapter here decodes through D3D11VA.
fn unavailable(s: &StreamDesc, reason: &str) -> CoreError {
    CoreError::new(
        "CODEC_UNAVAILABLE",
        "no GPU here decodes this stream through D3D11VA",
    )
    .with_details(json!({
        "reason": reason, "backend": BACKEND, "codec": s.codec, "bitDepth": s.bit_depth,
    }))
}

/// Opens a stateless decoder for `cfg`'s stream on `host` (on the calling thread: a
/// `DecoderSession`'s): the adapter by Decision 10 (the config's adapter pinned, the
/// `FIN_D3D11VA_ADAPTER` override), the codec's machine (VP9 with the device's reference
/// scaling), the backend's deadline [`download_deadline`] of the session's.
pub fn open_local<H: DeviceHost>(
    host: &H,
    cfg: &DecoderConfig,
) -> Result<Box<dyn LocalDecoder>, CoreError>
where
    H::Device: 'static,
{
    let s = cfg.stream();
    if !matches!(s.codec, VideoCodec::Vp9 | VideoCodec::Av1) {
        return Err(unavailable(&s, "codec"));
    }
    let pinned = cfg.adapter.and_then(|a| a.luid);
    let over = super::env_override()?;
    let chosen = choose(host, pinned, over, s.codec, s.bit_depth)?
        .ok_or_else(|| unavailable(&s, "profile"))?;
    let deadline = download_deadline(DeadlineRule::DECODE.of(&cfg.track.table));
    let limits = Limits {
        max_pixels: cfg.max_pixels,
        ..Limits::default()
    };
    let ref_scaling = chosen.caps.vp9_ref_scaling;
    let backend = D3d11vaBackend::new(D3d11va::new(chosen, s.codec), deadline);
    Ok(match s.codec {
        VideoCodec::Vp9 => Box::new(StatelessDecoder::new(
            move || Vp9Machine::new(Vp9Options { ref_scaling }),
            backend,
            limits,
            deadline,
        )),
        _ => Box::new(StatelessDecoder::new(
            Av1Machine::new,
            backend,
            limits,
            deadline,
        )),
    })
}

/// The `d3d11va` decoder: `gpu` class, hardware, no registry adapter while planes go through
/// the CPU (Decision 10), decoding what its capabilities list. It opens only inside a
/// `DecoderSession` ([`DecoderBackend::open_local`]); its device is made there.
pub struct D3d11vaDecoderBackend<H> {
    host: Arc<H>,
    caps: D3d11vaCaps,
}

impl<H> D3d11vaDecoderBackend<H> {
    /// `caps`: what the probe found (Task 13), the rows `decodes` answers from.
    pub fn new(host: H, caps: D3d11vaCaps) -> D3d11vaDecoderBackend<H> {
        D3d11vaDecoderBackend {
            host: Arc::new(host),
            caps,
        }
    }

    pub fn caps(&self) -> &D3d11vaCaps {
        &self.caps
    }
}

impl<H> DecoderBackend for D3d11vaDecoderBackend<H>
where
    H: DeviceHost + Send + Sync + 'static,
    H::Device: 'static,
{
    fn entry(&self) -> &'static BackendEntry {
        entry(BACKEND)
    }

    fn hw(&self) -> bool {
        true
    }

    fn decodes(&self, s: &StreamDesc) -> bool {
        self.caps.decodes(s)
    }

    fn open(&self, cfg: &DecoderConfig) -> Result<Box<dyn VideoDecoder>, CoreError> {
        Err(CoreError::new(
            "CODEC_UNAVAILABLE",
            "the d3d11va decoder opens only inside a decoder session",
        )
        .with_details(
            json!({ "reason": "session", "backend": BACKEND, "codec": cfg.stream().codec }),
        ))
    }

    fn open_local(&self, cfg: &DecoderConfig) -> Result<Box<dyn LocalDecoder>, CoreError> {
        open_local(&*self.host, cfg)
    }
}
