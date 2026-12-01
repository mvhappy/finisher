//! The H.264 stream a fake encoder gives instead of its pts packets ([`H264Script`]).

/// An H.264 stream a fake encoder gives instead of its pts packets (6E Task 33's level check,
/// tested through the mux): an `avcC` record of `profile_idc` and `level_idc` (4-byte NAL
/// lengths, one progressive SPS and one PPS), and packet `n` of `sizes[n]` bytes (the last size
/// for every later packet, at least 13): one slice NAL unit after its 4-byte length, its header
/// byte (IDR or not) then its pts. With `in_band` (6E Task 35, as Media Foundation's encoders
/// give them), each keyframe (the first, and each the caller forces) carries the record's SPS
/// and PPS before its slice, each after its own length.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct H264Script {
    pub profile_idc: u8,
    pub level_idc: u8,
    pub sizes: Vec<usize>,
    pub in_band: bool,
}

impl H264Script {
    /// A minimal `avcC` record (ISO/IEC 14496-15 §5.3.3.1) with one SPS and one PPS of its
    /// profile and level, as a muxer takes it.
    pub(super) fn avcc(&self) -> Vec<u8> {
        let (sps, pps) = self.sets();
        let mut a = vec![1, self.profile_idc, 0, self.level_idc, 0xff, 0xe1];
        a.extend((sps.len() as u16).to_be_bytes());
        a.extend(sps);
        a.push(1);
        a.extend((pps.len() as u16).to_be_bytes());
        a.extend(pps);
        // High profiles carry the chroma format and bit depths after the sets.
        if self.profile_idc >= 100 {
            a.extend([0xfd, 0xf8, 0xf8, 0]);
        }
        a
    }

    /// Its SPS and PPS NAL units.
    fn sets(&self) -> (Vec<u8>, Vec<u8>) {
        // ITU-T H.264 7.3.2.1.1 after `level_idc`: `seq_parameter_set_id` 0, for the High
        // profiles 4:2:0 at 8 bits without scaling matrices, then `log2_max_frame_num_minus4` 0,
        // `pic_order_cnt_type` 2, one reference frame, no gaps, one macroblock each way,
        // `frame_mbs_only_flag` 1, `direct_8x8_inference_flag` 1, no cropping, no VUI.
        let high = [100, 110, 122, 244, 44].contains(&self.profile_idc);
        let rest: &[u8] = if high {
            &[0xac, 0xb4, 0xf2]
        } else {
            &[0xda, 0x79]
        };
        let mut sps = vec![0x67, self.profile_idc, 0, self.level_idc];
        sps.extend(rest);
        (sps, vec![0x68, 0xee, 0x3c, 0x80])
    }

    /// Packet `n`'s bytes for frame `pts` (the struct's docs).
    pub(super) fn packet(&self, n: usize, pts: i64, key: bool) -> Vec<u8> {
        let size = (self.sizes.get(n).or(self.sizes.last()))
            .copied()
            .unwrap_or(8);
        let size = size.max(13);
        let mut data = Vec::new();
        if self.in_band && key {
            let (sps, pps) = self.sets();
            for set in [sps, pps] {
                data.extend((set.len() as u32).to_be_bytes());
                data.extend(set);
            }
        }
        data.extend(((size - 4) as u32).to_be_bytes());
        data.push(if key { 0x65 } else { 0x41 });
        data.extend(pts.to_le_bytes());
        data.resize(data.len() + size - 13, 0);
        data
    }
}
