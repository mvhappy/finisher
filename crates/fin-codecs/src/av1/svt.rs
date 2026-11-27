//! AV1 encoding with SVT-AV1.

use std::collections::VecDeque;

use fin_container::CodecConfig;
use fin_core::{CoreError, Rational};
use fin_media::{ColourTags, PixelFormat, Size};
use serde_json::json;

use super::dav1d_ffi::parse_sequence_header;
use super::svt_ffi::{Encoder, FLAG_EOS, KEY_PICTURE};
use crate::frame::{EncodedPacket, RawFrame};
use crate::traits::VideoEncoder;

/// What an AV1 encode is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Av1EncoderConfig {
    pub size: Size,
    /// Frames per second (VFR sources pass their nominal rate).
    pub rate: Rational,
    /// 0 (slowest) … 13 (fastest).
    pub preset: u8,
    pub rc: Av1Rc,
    /// Frames between keyframes.
    pub keyint: u32,
    /// SVT-AV1's level of parallelism (`lp`), clamped to [`MAX_LP`]; 1 makes the output depend
    /// only on the input.
    pub threads: u32,
    pub colour: ColourTags,
}

/// The highest `lp` SVT-AV1 takes: its levels of parallelism are 0 (its own choice) to 6, and
/// it maps anything above to 6 with a warning (`enc_handle.c`, `PARALLEL_LEVEL_COUNT`). A
/// request for more threads than that is level 6; 0 is 1 (callers ask for a count).
pub(crate) const MAX_LP: u32 = 6;

/// SVT-AV1's rate control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Av1Rc {
    /// Constant quality, 1 … 63 (proxies and fixtures).
    Crf(u8),
    /// One-pass variable bitrate around `kbps` kb/s (exports, plan 6E Task 4): SVT-AV1's
    /// `rc` 1 and `tbr`.
    Vbr { kbps: u32 },
}

/// Testing-only SVT-AV1 settings (6B-2 Task 7, revision 4; feature `testing`): the workspace
/// encoder is 8-bit without film grain, and the stateless AV1 machine's tests also need 10-bit
/// clips and clips with film grain parameters. Never set by shipped code: the only way in is
/// [`open_av1_fixture_encoder`], which exists only with `testing`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SvtKnobs {
    /// `input-depth` 10: the encoder takes P010 pictures (shifted to SVT-AV1's LSB-aligned
    /// 16-bit samples) and writes a 10-bit Main stream.
    pub ten_bit: bool,
    /// SVT-AV1's `film-grain` denoising level, 1 … 50 (0: off): the stream carries film grain
    /// parameters estimated from the source.
    pub film_grain: u8,
    /// `enable-qm` 1: frames use quantiser matrices (6B-2 Task 12's DXVA `qm_*` rows).
    pub quant_matrix: bool,
}

/// The SVT-AV1 parameters for `cfg`, by name, in the order they are set. The CRF list is
/// 6A's, unchanged (the pinned `encode.json` packets); VBR swaps `crf` for `rc` and `tbr`.
#[cfg(test)]
fn params(cfg: &Av1EncoderConfig) -> Vec<(&'static str, String)> {
    params_with(cfg, SvtKnobs::default())
}

/// [`params`] with `knobs`: the default knobs change nothing.
fn params_with(cfg: &Av1EncoderConfig, knobs: SvtKnobs) -> Vec<(&'static str, String)> {
    let (p, t, m, full) = cfg.colour.to_cicp();
    let mut params = vec![
        ("width", cfg.size.width.to_string()),
        ("height", cfg.size.height.to_string()),
        ("fps-num", cfg.rate.num().to_string()),
        ("fps-denom", cfg.rate.den().to_string()),
        ("input-depth", if knobs.ten_bit { "10" } else { "8" }.into()),
        ("preset", cfg.preset.to_string()),
    ];
    match cfg.rc {
        Av1Rc::Crf(crf) => params.push(("crf", crf.to_string())),
        Av1Rc::Vbr { kbps } => {
            params.push(("rc", "1".into()));
            params.push(("tbr", kbps.to_string()));
        }
    }
    params.extend([
        ("keyint", cfg.keyint.max(1).to_string()),
        ("lp", lp(cfg.threads).to_string()),
        ("color-primaries", p.to_string()),
        ("transfer-characteristics", t.to_string()),
        ("matrix-coefficients", m.to_string()),
        ("color-range", (full as u8).to_string()),
    ]);
    if knobs.film_grain > 0 {
        params.push(("film-grain", knobs.film_grain.to_string()));
    }
    if knobs.quant_matrix {
        params.push(("enable-qm", "1".into()));
    }
    params
}

/// The `lp` for a request of `threads` (1 to [`MAX_LP`]).
fn lp(threads: u32) -> u32 {
    threads.clamp(1, MAX_LP)
}

fn failed(code: i32, what: &str) -> CoreError {
    CoreError::new(
        "ENCODE_FAILED",
        format!("SVT-AV1 could not {what} (error {code:#x})"),
    )
    .with_details(json!({ "backend": "svt-av1", "error": code }))
}

struct SvtEncoder {
    enc: Encoder,
    size: Size,
    /// Takes P010 pictures (`SvtKnobs::ten_bit`, testing only).
    ten_bit: bool,
    av1c: Vec<u8>,
    out: VecDeque<EncodedPacket>,
    finished: bool,
    ended: bool,
}

/// The `av1C` record for a sequence header OBU (ISO/IEC AV1 in ISOBMFF §2.3).
fn av1c(seq: &[u8]) -> Result<Vec<u8>, CoreError> {
    let s = parse_sequence_header(seq).ok_or_else(|| failed(-1, "produce a sequence header"))?;
    let b2 = ((s.tier & 1) << 7)
        | ((s.high_bitdepth as u8) << 6)
        | ((s.twelve_bit as u8) << 5)
        | ((s.monochrome as u8) << 4)
        | ((s.subsampling.0 as u8) << 3)
        | ((s.subsampling.1 as u8) << 2)
        | (s.chroma_position & 3);
    let mut out = vec![0x81, (s.profile << 5) | (s.level & 0x1f), b2, 0];
    out.extend_from_slice(seq);
    Ok(out)
}

/// An SVT-AV1 encoder for 8-bit 4:2:0 input (opened only through the registry's
/// `SvtBackend`, plan 6B-1 Decision 2).
pub(crate) fn open_av1_encoder(cfg: &Av1EncoderConfig) -> Result<Box<dyn VideoEncoder>, CoreError> {
    open(cfg, SvtKnobs::default())
}

/// An SVT-AV1 encoder with the testing-only [`SvtKnobs`], for test fixtures (6B-2 Task 7):
/// the encoder policy still decides (`TestFixture`, the software class).
#[cfg(feature = "testing")]
pub(crate) fn open_av1_fixture_encoder(
    cfg: &Av1EncoderConfig,
    knobs: SvtKnobs,
) -> Result<Box<dyn VideoEncoder>, CoreError> {
    use fin_media::backend::{EncodePurpose, VendorClass, encoder_allowed};
    encoder_allowed(
        VendorClass::Software,
        fin_media::VideoCodec::Av1,
        EncodePurpose::TestFixture,
    )
    .map_err(|r| r.to_error("svt-av1"))?;
    open(cfg, knobs)
}

fn open(cfg: &Av1EncoderConfig, knobs: SvtKnobs) -> Result<Box<dyn VideoEncoder>, CoreError> {
    if !cfg.size.width.is_multiple_of(2)
        || !cfg.size.height.is_multiple_of(2)
        || cfg.size.width < 64
        || cfg.size.height < 64
    {
        return Err(CoreError::new(
            "ENCODE_FAILED",
            "AV1 encoding needs an even size of at least 64×64",
        )
        .with_details(json!({ "backend": "svt-av1", "size": [cfg.size.width, cfg.size.height] })));
    }
    let mut enc = Encoder::new().map_err(|e| failed(e, "start"))?;
    for (k, v) in params_with(cfg, knobs) {
        enc.param(k, &v)
            .map_err(|e| failed(e, &format!("set {k} = {v}")))?;
    }
    enc.init().map_err(|e| failed(e, "initialise"))?;
    let seq = enc
        .header()
        .map_err(|e| failed(e, "write its stream header"))?;
    let av1c = av1c(&seq)?;
    Ok(Box::new(SvtEncoder {
        enc,
        size: cfg.size,
        ten_bit: knobs.ten_bit,
        av1c,
        out: VecDeque::new(),
        finished: false,
        ended: false,
    }))
}

impl SvtEncoder {
    /// A tight P010 picture as SVT-AV1's 10-bit input: LSB-aligned 16-bit samples, planar
    /// chroma (`SvtKnobs::ten_bit`, testing only).
    fn send_p010(&mut self, frame: &RawFrame, pts: i64, force_key: bool) -> Result<(), CoreError> {
        let (w, h) = (self.size.width as usize, self.size.height as usize);
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        let [y, uv, _] = &frame.planes;
        if frame.format != PixelFormat::P010
            || y.stride != 2 * w
            || uv.stride != 4 * cw
            || y.data.len() < 2 * w * h
            || uv.data.len() < 4 * cw * ch
        {
            return Err(
                CoreError::new("ENCODE_FAILED", "the 10-bit encoder takes tight P010")
                    .with_details(json!({ "backend": "svt-av1" })),
            );
        }
        let lsb = |s: &[u8; 2]| (u16::from_le_bytes(*s) >> 6).to_le_bytes();
        let luma: Vec<u8> = y.data[..2 * w * h]
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(lsb)
            .collect();
        let (mut u, mut v) = (
            Vec::with_capacity(2 * cw * ch),
            Vec::with_capacity(2 * cw * ch),
        );
        for &[a, b, c, d] in uv.data[..4 * cw * ch].as_chunks::<4>().0 {
            u.extend(lsb(&[a, b]));
            v.extend(lsb(&[c, d]));
        }
        self.enc
            .send([&luma, &u, &v], self.size, 2, pts, force_key)
            .map_err(|e| failed(e, "take a picture"))?;
        self.collect(false)
    }

    fn collect(&mut self, wait: bool) -> Result<(), CoreError> {
        while !self.ended {
            match self
                .enc
                .packet(wait)
                .map_err(|e| failed(e, "produce a packet"))?
            {
                Some(p) => {
                    self.ended = p.flags & FLAG_EOS != 0;
                    if !p.data.is_empty() {
                        self.out.push_back(EncodedPacket {
                            data: p.data,
                            pts: p.pts,
                            dts: p.dts,
                            keyframe: p.pic_type == KEY_PICTURE,
                        });
                    }
                }
                None => break,
            }
            if !wait {
                break;
            }
        }
        Ok(())
    }
}

impl VideoEncoder for SvtEncoder {
    fn send(&mut self, frame: &RawFrame, pts: i64, force_key: bool) -> Result<(), CoreError> {
        let refuse = |message: &str| {
            Err(CoreError::new("ENCODE_FAILED", message.to_string())
                .with_details(json!({ "backend": "svt-av1" })))
        };
        if frame.size != self.size {
            return refuse("the encoder takes pictures of its configured size");
        }
        let (w, cw, ch) = (
            self.size.width as usize,
            self.size.width.div_ceil(2) as usize,
            self.size.height.div_ceil(2) as usize,
        );
        let [y, a, b] = &frame.planes;
        if self.ten_bit {
            return self.send_p010(frame, pts, force_key);
        }
        if y.stride != w || y.data.len() < w * self.size.height as usize {
            return refuse("the encoder takes tight planes");
        }
        match frame.format {
            PixelFormat::I420 => {
                if a.stride != cw
                    || b.stride != cw
                    || a.data.len() < cw * ch
                    || b.data.len() < cw * ch
                {
                    return refuse("the encoder takes tight planes");
                }
                self.enc
                    .send([&y.data, &a.data, &b.data], self.size, 1, pts, force_key)
                    .map_err(|e| failed(e, "take a picture"))?;
            }
            PixelFormat::Nv12 => {
                if a.stride != 2 * cw || a.data.len() < 2 * cw * ch {
                    return refuse("the encoder takes tight planes");
                }
                // SVT-AV1 reads planar chroma: split the interleaved pairs.
                let (u, v): (Vec<u8>, Vec<u8>) = a.data[..2 * cw * ch]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&[u, v]| (u, v))
                    .unzip();
                self.enc
                    .send([&y.data, &u, &v], self.size, 1, pts, force_key)
                    .map_err(|e| failed(e, "take a picture"))?;
            }
            _ => return refuse("the encoder takes 8-bit 4:2:0 (I420 or NV12)"),
        }
        self.collect(false)
    }

    fn receive(&mut self) -> Result<Option<EncodedPacket>, CoreError> {
        if self.out.is_empty() {
            self.collect(self.finished)?;
        }
        Ok(self.out.pop_front())
    }

    fn finish(&mut self) -> Result<(), CoreError> {
        if !self.finished {
            self.enc
                .send_eos()
                .map_err(|e| failed(e, "end the stream"))?;
            self.finished = true;
        }
        Ok(())
    }

    fn config(&self) -> CodecConfig {
        CodecConfig::Av1 {
            av1c: self.av1c.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use fin_media::ColourTags;

    use super::*;

    fn cfg(rc: Av1Rc) -> Av1EncoderConfig {
        Av1EncoderConfig {
            size: Size::new(320, 180),
            rate: Rational::from_int(30),
            preset: 10,
            rc,
            keyint: 15,
            threads: 1,
            colour: ColourTags::BT709,
        }
    }

    fn names(rc: Av1Rc) -> Vec<String> {
        params(&cfg(rc))
            .into_iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect()
    }

    #[test]
    fn crf_sets_6a_parameters_unchanged() {
        assert_eq!(
            names(Av1Rc::Crf(35)),
            [
                "width=320",
                "height=180",
                "fps-num=30",
                "fps-denom=1",
                "input-depth=8",
                "preset=10",
                "crf=35",
                "keyint=15",
                "lp=1",
                "color-primaries=1",
                "transfer-characteristics=1",
                "matrix-coefficients=1",
                "color-range=0",
            ]
        );
    }

    #[test]
    fn vbr_sets_rc_1_and_tbr_in_kbps_and_no_crf() {
        let p = names(Av1Rc::Vbr { kbps: 6000 });
        assert!(p.contains(&"rc=1".into()) && p.contains(&"tbr=6000".into()));
        assert!(!p.iter().any(|k| k.starts_with("crf=")));
        assert_eq!(p.len(), 14);
    }

    /// #113: `lp` stays in SVT-AV1's range (it would clamp 7 and above to 6 with a warning).
    #[test]
    fn lp_is_clamped_to_svt_range() {
        let lp_of = |threads| {
            let c = Av1EncoderConfig {
                threads,
                ..cfg(Av1Rc::Crf(35))
            };
            params(&c)
                .into_iter()
                .find(|(k, _)| *k == "lp")
                .map(|(_, v)| v)
                .unwrap()
        };
        for (threads, want) in [(0, "1"), (1, "1"), (4, "4"), (6, "6"), (8, "6"), (64, "6")] {
            assert_eq!(lp_of(threads), want, "threads {threads}");
        }
    }
}
