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
    /// SVT-AV1's level of parallelism; 1 makes the output depend only on the input.
    pub threads: u32,
    pub colour: ColourTags,
}

/// SVT-AV1's rate control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Av1Rc {
    /// Constant quality, 1 … 63 (proxies and fixtures).
    Crf(u8),
    /// One-pass variable bitrate around `kbps` kb/s (exports, plan 6E Task 4): SVT-AV1's
    /// `rc` 1 and `tbr`.
    Vbr { kbps: u32 },
}

/// The SVT-AV1 parameters for `cfg`, by name, in the order they are set. The CRF list is
/// 6A's, unchanged (the pinned `encode.json` packets); VBR swaps `crf` for `rc` and `tbr`.
fn params(cfg: &Av1EncoderConfig) -> Vec<(&'static str, String)> {
    let (p, t, m, full) = cfg.colour.to_cicp();
    let mut params = vec![
        ("width", cfg.size.width.to_string()),
        ("height", cfg.size.height.to_string()),
        ("fps-num", cfg.rate.num().to_string()),
        ("fps-denom", cfg.rate.den().to_string()),
        ("input-depth", "8".into()),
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
        ("lp", cfg.threads.max(1).to_string()),
        ("color-primaries", p.to_string()),
        ("transfer-characteristics", t.to_string()),
        ("matrix-coefficients", m.to_string()),
        ("color-range", (full as u8).to_string()),
    ]);
    params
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
    for (k, v) in params(cfg) {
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
        av1c,
        out: VecDeque::new(),
        finished: false,
        ended: false,
    }))
}

impl SvtEncoder {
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
                    .send([&y.data, &a.data, &b.data], self.size, pts, force_key)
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
                    .send([&y.data, &u, &v], self.size, pts, force_key)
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
}
