//! The one sequence parameter set field the level check needs (review finding 3):
//! `frame_mbs_only_flag` (ITU-T H.264 7.3.2.1.1). A stream that may code fields has pictures of
//! half a frame's macroblocks and A.3's field fR (1 ÷ (172 · 2)), which the measure does not
//! follow, so such a stream is refused rather than measured as frames.

/// The SPS profiles that carry `chroma_format_idc` and the fields after it (7.3.2.1.1).
const CHROMA_PROFILES: [u8; 13] = [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135];

/// An RBSP read a bit at a time; `None` past its end.
struct Bits {
    rbsp: Vec<u8>,
    at: usize,
}

impl Bits {
    /// The RBSP of the NAL unit `nal` (its header byte dropped, each emulation prevention byte
    /// `00 00 03` read as `00 00`).
    fn new(nal: &[u8]) -> Bits {
        let mut rbsp = Vec::with_capacity(nal.len());
        let mut zeros = 0;
        for &b in nal.iter().skip(1) {
            if zeros >= 2 && b == 3 {
                zeros = 0;
                continue;
            }
            zeros = if b == 0 { zeros + 1 } else { 0 };
            rbsp.push(b);
        }
        Bits { rbsp, at: 0 }
    }

    fn u(&mut self, n: u32) -> Option<u32> {
        let mut v = 0u32;
        for _ in 0..n {
            let byte = *self.rbsp.get(self.at / 8)?;
            v = (v << 1) | u32::from((byte >> (7 - self.at % 8)) & 1);
            self.at += 1;
        }
        Some(v)
    }

    fn flag(&mut self) -> Option<bool> {
        self.u(1).map(|b| b == 1)
    }

    /// `ue(v)` (9.1); `None` for more than 31 leading zeros.
    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.u(1)? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        let rest = self.u(zeros)?;
        u32::try_from((1u64 << zeros) - 1 + u64::from(rest)).ok()
    }

    /// `se(v)`; only its length matters here.
    fn se(&mut self) -> Option<()> {
        self.ue().map(|_| ())
    }

    /// `scaling_list` (7.3.2.1.1.1) of `size` coefficients, skipped.
    fn scaling_list(&mut self, size: usize) -> Option<()> {
        let (mut last, mut next) = (8i64, 8i64);
        for _ in 0..size {
            if next != 0 {
                let k = i64::from(self.ue()?);
                let delta = if k % 2 == 1 { (k + 1) / 2 } else { -(k / 2) };
                next = (last + delta).rem_euclid(256);
            }
            if next != 0 {
                last = next;
            }
        }
        Some(())
    }
}

/// The `frame_mbs_only_flag` of the SPS NAL unit `nal` (header byte first); `None` for one too
/// short or malformed to reach it.
pub(super) fn frame_mbs_only(nal: &[u8]) -> Option<bool> {
    if nal.first()? & 0x1f != 7 {
        return None;
    }
    let mut b = Bits::new(nal);
    let profile_idc = u8::try_from(b.u(8)?).ok()?;
    b.u(16)?; // constraint flags, level_idc
    b.ue()?; // seq_parameter_set_id
    if CHROMA_PROFILES.contains(&profile_idc) {
        let chroma_format_idc = b.ue()?;
        if chroma_format_idc == 3 {
            b.flag()?; // separate_colour_plane_flag
        }
        b.ue()?; // bit_depth_luma_minus8
        b.ue()?; // bit_depth_chroma_minus8
        b.flag()?; // qpprime_y_zero_transform_bypass_flag
        if b.flag()? {
            let lists = if chroma_format_idc == 3 { 12 } else { 8 };
            for i in 0..lists {
                if b.flag()? {
                    b.scaling_list(if i < 6 { 16 } else { 64 })?;
                }
            }
        }
    }
    b.ue()?; // log2_max_frame_num_minus4
    match b.ue()? {
        0 => {
            b.ue()?; // log2_max_pic_order_cnt_lsb_minus4
        }
        1 => {
            b.flag()?; // delta_pic_order_always_zero_flag
            b.se()?; // offset_for_non_ref_pic
            b.se()?; // offset_for_top_to_bottom_field
            let cycle = b.ue()?;
            if cycle > 255 {
                return None;
            }
            for _ in 0..cycle {
                b.se()?;
            }
        }
        _ => {}
    }
    b.ue()?; // max_num_ref_frames
    b.flag()?; // gaps_in_frame_num_value_allowed_flag
    b.ue()?; // pic_width_in_mbs_minus1
    b.ue()?; // pic_height_in_map_units_minus1
    b.flag()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Writes bits for an SPS a test builds.
    #[derive(Default)]
    pub(crate) struct Writer {
        bits: Vec<bool>,
    }

    impl Writer {
        pub(crate) fn u(&mut self, n: u32, v: u32) -> &mut Self {
            for i in (0..n).rev() {
                self.bits.push((v >> i) & 1 == 1);
            }
            self
        }

        pub(crate) fn ue(&mut self, v: u32) -> &mut Self {
            let x = u64::from(v) + 1;
            let len = 64 - x.leading_zeros();
            for _ in 1..len {
                self.bits.push(false);
            }
            for i in (0..len).rev() {
                self.bits.push((x >> i) & 1 == 1);
            }
            self
        }

        /// The RBSP with its stop bit, emulation prevention added.
        pub(crate) fn rbsp(&mut self) -> Vec<u8> {
            self.bits.push(true);
            while !self.bits.len().is_multiple_of(8) {
                self.bits.push(false);
            }
            let mut out = Vec::new();
            let mut zeros = 0;
            for c in self.bits.chunks(8) {
                let b = c.iter().fold(0u8, |a, &x| (a << 1) | u8::from(x));
                if zeros >= 2 && b <= 3 {
                    out.push(3);
                    zeros = 0;
                }
                zeros = if b == 0 { zeros + 1 } else { 0 };
                out.push(b);
            }
            out
        }
    }

    /// A High 4.0 SPS of a 1080 × 1920 picture with `scaling` lists and POC type 1, coding
    /// frames only or (`frames: false`) fields too.
    pub(crate) fn sps(frames: bool, scaling: bool) -> Vec<u8> {
        let mut w = Writer::default();
        w.u(8, 100).u(8, 0).u(8, 40).ue(0);
        w.ue(1).ue(0).ue(0).u(1, 0).u(1, u32::from(scaling));
        if scaling {
            // List 0 present (16 deltas of +1), the other seven absent.
            w.u(1, 1);
            for _ in 0..16 {
                w.ue(1); // se +1
            }
            for _ in 1..8 {
                w.u(1, 0);
            }
        }
        w.ue(0).ue(1).u(1, 0).ue(0).ue(0).ue(3);
        for _ in 0..3 {
            w.ue(4); // se −2
        }
        w.ue(4).u(1, 0).ue(67);
        // Frames: 120 map units of frames; fields: 60 of field pairs, MBAFF off.
        if frames {
            w.ue(119).u(1, 1).u(1, 1);
        } else {
            w.ue(59).u(1, 0).u(1, 0).u(1, 1);
        }
        w.u(1, 0).u(1, 0);
        let mut nal = vec![0x67];
        nal.extend(w.rbsp());
        nal
    }

    #[test]
    fn reads_frame_mbs_only() {
        assert_eq!(frame_mbs_only(&sps(true, false)), Some(true));
        assert_eq!(frame_mbs_only(&sps(false, false)), Some(false));
        assert_eq!(frame_mbs_only(&sps(true, true)), Some(true));
        assert_eq!(frame_mbs_only(&sps(false, true)), Some(false));
        // Main (no chroma fields) and the fake encoder's minimal sets.
        let mut w = Writer::default();
        w.u(8, 77)
            .u(8, 0)
            .u(8, 40)
            .ue(0)
            .ue(0)
            .ue(2)
            .ue(1)
            .u(1, 0)
            .ue(0)
            .ue(0)
            .u(1, 0);
        let mut main = vec![0x67];
        main.extend(w.rbsp());
        assert_eq!(frame_mbs_only(&main), Some(false));
        assert_eq!(
            frame_mbs_only(&[0x67, 100, 0, 40, 0xac, 0xb4, 0xf2]),
            Some(true)
        );
        assert_eq!(frame_mbs_only(&[0x67, 77, 0, 40, 0xda, 0x79]), Some(true));
        // Too short, or not an SPS.
        let full = sps(true, true);
        assert_eq!(frame_mbs_only(&full[..full.len() - 4]), None);
        assert_eq!(frame_mbs_only(&[0x68, 0xee, 0x3c, 0x80]), None);
        assert_eq!(frame_mbs_only(&[]), None);
    }
}
