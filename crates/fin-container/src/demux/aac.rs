//! What an AAC AudioSpecificConfig says a decoder outputs ([`AacOutput`]): the config of an
//! `esds` box's DecoderSpecificInfo (ISO/IEC 14496-1 §7.2.6, 14496-3 §1.6.2.1), or a bare one
//! (symphonia's extra data for AAC in CAF). The MP4 demuxer, `fin-probe` and `fin-codecs`'
//! reader all read it here, so the track, the probe and the decoded audio agree.
//!
//! The core rate stands in when the sample entry's 16.16 rate is absent (0: muxers write 0 for
//! rates past 65,535); the track's media timescale is a time unit and says nothing about it.
//! The channel count is the config's, not the sample entry's: Apple's tools (afconvert, Music)
//! write `channelcount = 2` in the entry of a 5.1 file, and the decoder goes by the config.
//! Explicitly signalled SBR (HE-AAC) decodes at the SBR rate, twice the core rate Apple's
//! entries and CAF `desc` chunks state ([`AacOutput::sbr_factor`]).

const RATES: [u32; 13] = [
    96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000,
    7_350,
];

/// A descriptor's (tag, body) at `b[at..]`, and where the next one starts. The length is the
/// 1–4 byte expandable size.
fn descriptor(b: &[u8], at: usize) -> Option<(u8, &[u8], usize)> {
    let tag = *b.get(at)?;
    let mut len = 0usize;
    let mut i = at + 1;
    for _ in 0..4 {
        let byte = *b.get(i)?;
        i += 1;
        len = len << 7 | usize::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            let end = i.checked_add(len)?;
            return Some((tag, b.get(i..end)?, end));
        }
    }
    None
}

/// `esds` box body (version and flags first) → the AudioSpecificConfig bytes, for an MPEG-4 or
/// MPEG-2 AAC object type indication.
fn asc_of_esds(esds: &[u8]) -> Option<&[u8]> {
    let (tag, es, _) = descriptor(esds, 4)?;
    if tag != 0x03 {
        return None;
    }
    // ES_ID (2) and flags; the optional dependence, URL and OCR fields precede the config.
    let flags = *es.get(2)?;
    let mut at = 3;
    if flags & 0x80 != 0 {
        at += 2;
    }
    if flags & 0x40 != 0 {
        at += 1 + usize::from(*es.get(at)?);
    }
    if flags & 0x20 != 0 {
        at += 2;
    }
    let (tag, dcd, _) = descriptor(es, at)?;
    if tag != 0x04 {
        return None;
    }
    // objectTypeIndication (0x40 Audio ISO/IEC 14496-3, 0x66–0x68 MPEG-2 AAC), streamType,
    // bufferSizeDB (3), maxBitrate, avgBitrate.
    if !matches!(dcd.first()?, 0x40 | 0x66..=0x68) {
        return None;
    }
    let (tag, asc, _) = descriptor(dcd, 13)?;
    (tag == 0x05).then_some(asc)
}

/// What an AudioSpecificConfig says a decoder outputs (14496-3 §1.6.2.1, §1.6.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AacOutput {
    /// The core's sampling rate (`samplingFrequencyIndex`).
    pub core_rate: u32,
    /// The rate a decoder outputs: the SBR extension's when SBR is signalled, else the core's.
    pub rate: u32,
    /// The channels a decoder outputs: the `channelConfiguration`'s or, for 0, the program
    /// config element's; a mono core with parametric stereo is 2. `None` when the config
    /// states no count (a reserved value, a PCE outside a GASpecificConfig) or is cut short.
    pub channels: Option<u16>,
    /// SBR is signalled explicitly (HE-AAC): object type 5 or 29, or the backward-compatible
    /// sync extension 0x2b7 with `sbrPresentFlag`. Implicit (in-band only) SBR is not: the
    /// stated rate stands, which is what AudioToolbox outputs (the core) but not Media
    /// Foundation (the SBR rate), so on Windows such a file is refused `DECODE_FAILED` (a
    /// known limit, spec 6 §8.1).
    pub sbr: bool,
    /// Parametric stereo is signalled (HE-AAC v2): object type 29, or the sync extension 0x548
    /// with `psPresentFlag` after SBR's.
    pub ps: bool,
}

impl AacOutput {
    /// The factor from a container's `stated` rate (an MP4 sample entry's, a CAF `desc`'s) and
    /// the counts it states in (`iTunSMPB`, `pakt`) to what the decoder outputs: 2 when SBR is
    /// signalled and `stated` is half the SBR rate (the core, as Apple's tools write it), else
    /// 1 (the container already counts at the output rate).
    pub fn sbr_factor(&self, stated: u32) -> u32 {
        match self.sbr && stated > 0 && Some(self.rate) == stated.checked_mul(2) {
            true => 2,
            false => 1,
        }
    }

    /// What the decoder outputs for a container that states `rate` and `channels` (a CAF
    /// `desc`): the rate times [`sbr_factor`](Self::sbr_factor), and two channels for a mono
    /// core with parametric stereo.
    pub fn decoded(&self, rate: u32, channels: u16) -> (u32, u16) {
        let channels = match self.ps && channels == 1 {
            true => 2,
            false => channels,
        };
        (rate.saturating_mul(self.sbr_factor(rate)), channels)
    }
}

/// An `esds` box body (version and flags first) → what its AudioSpecificConfig decodes to.
pub fn from_esds(esds: &[u8]) -> Option<AacOutput> {
    from_asc(asc_of_esds(esds)?)
}

/// A bare AudioSpecificConfig → what it decodes to; `None` when not even its object type and
/// core rate read (a cut config otherwise states the core rate and no channels).
pub fn from_asc(asc: &[u8]) -> Option<AacOutput> {
    let mut bits = Bits(asc, 0);
    let mut object = object_type(&mut bits)?;
    let core_rate = frequency(&mut bits)?;
    let mut out = AacOutput {
        core_rate,
        rate: core_rate,
        channels: None,
        sbr: false,
        ps: object == 29,
    };
    let Some(config) = bits.take(4) else {
        return Some(out);
    };
    let hierarchical = matches!(object, 5 | 29);
    if hierarchical {
        out.sbr = true;
        let Some(rate) = frequency(&mut bits) else {
            return Some(out);
        };
        out.rate = rate;
        let Some(core) = object_type(&mut bits) else {
            return Some(out);
        };
        object = core;
    }
    let ga = matches!(object, 1..=4 | 6 | 7 | 17 | 19..=23);
    let walked = if ga {
        ga_config(&mut bits, object, config)
    } else {
        None
    };
    if walked.is_some()
        && !hierarchical
        && matches!(object, 1..=4 | 6 | 7)
        && let Some((rate, ps)) = sync_extension(&mut bits, core_rate)
    {
        (out.sbr, out.rate, out.ps) = (true, rate, ps);
    }
    let count = match config {
        0 => walked.filter(|n| *n > 0),
        c => configured(c),
    };
    out.channels = count.map(|n| if out.ps && n == 1 { 2 } else { n });
    Some(out)
}

/// A sampling frequency index, with the 24-bit explicit rate behind index 15.
fn frequency(bits: &mut Bits) -> Option<u32> {
    match bits.take(4)? {
        15 => bits.take(24).filter(|r| *r > 0),
        i => RATES.get(i as usize).copied(),
    }
}

fn object_type(bits: &mut Bits) -> Option<u32> {
    match bits.take(5)? {
        31 => Some(32 + bits.take(6)?),
        o => Some(o),
    }
}

/// The channels a `channelConfiguration` stands for (14496-3 Table 1.19, with the 7.1, 6.1, 22.2
/// and 7.1 top-front additions of Amendment 4); `None` for 0 (a program config element) and the
/// reserved values.
fn configured(config: u32) -> Option<u16> {
    match config {
        1..=6 => Some(config as u16),
        7 | 12 | 14 => Some(8),
        11 => Some(7),
        13 => Some(24),
        _ => None,
    }
}

/// Reads a GASpecificConfig (14496-3 §4.4.1, Table 4.1) for `object`: for `channelConfiguration`
/// 0 it holds a program config element, whose channel count is returned (0 otherwise). `None`
/// when it is cut short.
fn ga_config(bits: &mut Bits, object: u32, config: u32) -> Option<u16> {
    bits.take(1)?; // frameLengthFlag
    if bits.take(1)? == 1 {
        bits.take(14)?; // coreCoderDelay
    }
    let extension = bits.take(1)?;
    let count = match config {
        0 => pce(bits)?,
        _ => 0,
    };
    if matches!(object, 6 | 20) {
        bits.take(3)?; // layerNr
    }
    if extension == 1 {
        if object == 22 {
            bits.take(5 + 11)?; // numOfSubFrame, layer_length
        }
        if matches!(object, 17 | 19 | 20 | 23) {
            bits.take(3)?; // the three resilience flags
        }
        bits.take(1)?; // extensionFlag3
    }
    Some(count)
}

/// A program_config_element's output channels (14496-3 §4.4.1.1, Table 4.2);
/// `byte_alignment()` is relative to the start of the AudioSpecificConfig.
fn pce(bits: &mut Bits) -> Option<u16> {
    bits.take(4 + 2 + 4)?; // element_instance_tag, object_type, sampling_frequency_index
    let (front, side, back) = (bits.take(4)?, bits.take(4)?, bits.take(4)?);
    let (lfe, assoc, cc) = (bits.take(2)?, bits.take(3)?, bits.take(4)?);
    if bits.take(1)? == 1 {
        bits.take(4)?; // mono_mixdown_element_number
    }
    if bits.take(1)? == 1 {
        bits.take(4)?; // stereo_mixdown_element_number
    }
    if bits.take(1)? == 1 {
        bits.take(3)?; // matrix_mixdown_idx, pseudo_surround_enable
    }
    let mut count = lfe as u16;
    for _ in 0..front + side + back {
        count += 1 + bits.take(1)? as u16; // is_cpe
        bits.take(4)?; // tag_select
    }
    bits.take(4 * (lfe + assoc) as usize)?;
    bits.take(5 * cc as usize)?; // cc_element_is_ind_sw, valid_cc_element_tag_select
    bits.take((8 - bits.1 % 8) % 8)?;
    let comment = bits.take(8)?; // comment_field_bytes
    bits.take(8 * comment as usize)?;
    Some(count)
}

/// The backward-compatible extension after an AAC config (14496-3 §1.6.2.1, §1.6.5.2): sync
/// 0x2b7 naming SBR with `sbrPresentFlag` set → its extension rate (twice the `core` when it is
/// cut, as SBR doubles it) and whether sync 0x548 with `psPresentFlag` follows. `None` when SBR
/// is not signalled so.
fn sync_extension(bits: &mut Bits, core: u32) -> Option<(u32, bool)> {
    if bits.left() < 16 || bits.take(11)? != 0x2b7 || object_type(bits)? != 5 {
        return None;
    }
    if bits.take(1)? != 1 {
        return None;
    }
    let rate = frequency(bits).unwrap_or(core.saturating_mul(2));
    let ps = bits.left() >= 12 && bits.take(11) == Some(0x548) && bits.take(1) == Some(1);
    Some((rate, ps))
}

struct Bits<'a>(&'a [u8], usize);

impl Bits<'_> {
    fn take(&mut self, n: usize) -> Option<u32> {
        let mut v = 0u32;
        for _ in 0..n {
            let byte = *self.0.get(self.1 / 8)?;
            v = v << 1 | u32::from(byte >> (7 - self.1 % 8) & 1);
            self.1 += 1;
        }
        Some(v)
    }

    fn left(&self) -> usize {
        (self.0.len() * 8).saturating_sub(self.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_rate(esds: &[u8]) -> Option<u32> {
        from_esds(esds).map(|o| o.rate)
    }

    fn channels(esds: &[u8]) -> Option<u16> {
        from_esds(esds).and_then(|o| o.channels)
    }

    fn esds(asc: &[u8]) -> Vec<u8> {
        let dsi = [&[0x05, asc.len() as u8][..], asc].concat();
        let mut dcd = vec![0x40, 0x15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        dcd.extend(dsi);
        let dcd = [&[0x04, dcd.len() as u8][..], &dcd].concat();
        let es = [&[0u8, 1, 0][..], &dcd, &[0x06, 1, 2]].concat();
        [&[0u8, 0, 0, 0, 0x03, es.len() as u8][..], &es].concat()
    }

    #[test]
    fn reads_the_table_rate() {
        // AAC-LC (2), index 3 (48 kHz), stereo.
        assert_eq!(sample_rate(&esds(&[0x11, 0x90])), Some(48_000));
        // Index 4 (44.1 kHz).
        assert_eq!(sample_rate(&esds(&[0x12, 0x10])), Some(44_100));
    }

    #[test]
    fn reads_an_explicit_rate() {
        // AAC-LC, index 15, 24-bit 96,000 = 0x017700, then channel bits.
        let asc = [0x17, 0x80, 0xBB, 0x80, 0x10];
        assert_eq!(sample_rate(&esds(&asc)), Some(96_000));
    }

    #[test]
    fn explicit_sbr_signals_the_output_rate() {
        // HE-AAC (5), core index 6 (24 kHz), stereo, extension index 3 (48 kHz), then AAC-LC.
        // 00101 0110 0010 0011 00010 -> 0x2B 0x11 0x88 (+ padding).
        assert_eq!(sample_rate(&esds(&[0x2B, 0x11, 0x88, 0x00])), Some(48_000));
        // Without the extension bytes the core rate stands.
        assert_eq!(sample_rate(&esds(&[0x2B, 0x10])), Some(24_000));
    }

    #[test]
    fn backward_compatible_sbr_signals_the_output_rate() {
        // afconvert `-d aach`: AAC-LC 24 kHz stereo, then sync 0x2b7, SBR, sbrPresentFlag 1,
        // extension index 3 (48 kHz).
        let o = from_asc(&[0x13, 0x10, 0x56, 0xE5, 0x98]).unwrap();
        assert_eq!((o.core_rate, o.rate, o.channels), (24_000, 48_000, Some(2)));
        assert!(o.sbr && !o.ps, "{o:?}");
        assert_eq!((o.sbr_factor(24_000), o.sbr_factor(48_000)), (2, 1));
        assert_eq!(
            (o.decoded(24_000, 2), o.decoded(48_000, 2)),
            ((48_000, 2), (48_000, 2))
        );
        // sbrPresentFlag 0: plain LC at the core rate.
        let o = from_asc(&[0x13, 0x10, 0x56, 0xE5, 0x18]).unwrap();
        assert_eq!((o.rate, o.sbr, o.sbr_factor(24_000)), (24_000, false, 1));
        // The extension rate cut (index 15 without its 24 bits): SBR doubles the core.
        let o = from_asc(&[0x13, 0x10, 0x56, 0xE5, 0xF8]).unwrap();
        assert_eq!((o.rate, o.sbr), (48_000, true));
        // afconvert `-d aacp`: mono core, SBR, then PS: stereo at 48 kHz.
        let o = from_asc(&[0x13, 0x08, 0x56, 0xE5, 0x9D, 0x48, 0x80]).unwrap();
        assert_eq!(
            (o.rate, o.channels, o.sbr, o.ps),
            (48_000, Some(2), true, true)
        );
        assert_eq!(o.decoded(24_000, 1), (48_000, 2));
        // Explicit PS (29): mono core, 48 kHz extension.
        let o = from_asc(&[0xEB, 0x09, 0x88, 0x00]).unwrap();
        assert_eq!((o.core_rate, o.rate, o.channels), (24_000, 48_000, Some(2)));
        assert!(o.sbr && o.ps, "{o:?}");
        // Plain LC: no factor whatever the container states.
        let o = from_asc(&[0x11, 0x90]).unwrap();
        assert_eq!((o.sbr_factor(24_000), o.sbr_factor(48_000)), (1, 1));
    }

    #[test]
    fn refuses_a_non_audio_object_type() {
        let mut e = esds(&[0x11, 0x90]);
        let at = e.iter().position(|b| *b == 0x40).unwrap();
        e[at] = 0x21; // H.264 video
        assert_eq!(sample_rate(&e), None);
    }

    #[test]
    fn channels_are_the_configs() {
        assert_eq!(channels(&esds(&[0x11, 0xB0])), Some(6));
        assert_eq!(channels(&esds(&[0x11, 0x90])), Some(2));
        // A PCE of C, L/R, Ls/Rs and an LFE: 5.1.
        let pce = [0x11, 0x80, 0x04, 0xC8, 0x05, 0x00, 0x01, 0x19, 0x00, 0x00];
        assert_eq!(channels(&esds(&pce)), Some(6));
        // A declared comment that is not there is a cut config.
        let mut cut = pce;
        cut[9] = 0x01;
        assert_eq!(channels(&esds(&cut)), None);
        // Object type 0 (no codec) has no GASpecificConfig to hold a PCE.
        assert_eq!(channels(&esds(&[0x01, 0x80, 0x04, 0xC8])), None);
        assert_eq!(channels(&esds(&[0x11])), None);
        assert_eq!(channels(&[]), None);
    }

    #[test]
    fn refuses_a_reserved_index_and_short_input() {
        assert_eq!(sample_rate(&esds(&[0x17, 0x10])), None); // index 14
        assert_eq!(sample_rate(&esds(&[0x11])), None);
        assert_eq!(sample_rate(&[]), None);
        assert_eq!(sample_rate(&[0, 0, 0, 0, 0x03, 0xff]), None);
    }
}
