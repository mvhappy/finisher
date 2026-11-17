//! The sampling rate and channel count of an `esds` box: the AAC AudioSpecificConfig inside its
//! DecoderSpecificInfo (ISO/IEC 14496-1 §7.2.6, 14496-3 §1.6.2.1). The rate is used when the
//! sample entry's 16.16 rate is absent (0: muxers write 0 for rates past 65,535); the track's
//! media timescale is a time unit and says nothing about it. The channel count is the
//! config's, not the sample entry's: Apple's tools (afconvert, Music) write `channelcount = 2`
//! in the entry of a 5.1 file, and the decoder goes by the config.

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

/// `esds` box body (version and flags first) → the AudioSpecificConfig's sampling rate.
pub(crate) fn sample_rate(esds: &[u8]) -> Option<u32> {
    asc_rate(asc_of_esds(esds)?)
}

/// `esds` box body → the channels the AudioSpecificConfig decodes to ([`asc_channels`]).
pub(crate) fn channels(esds: &[u8]) -> Option<u16> {
    asc_channels(asc_of_esds(esds)?)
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

/// The output rate: the config's own, or for explicitly signalled SBR/PS (object types 5 and
/// 29) the extension rate, which the core `samplingFrequencyIndex` halves.
fn asc_rate(asc: &[u8]) -> Option<u32> {
    let mut bits = Bits(asc, 0);
    let object = object_type(&mut bits)?;
    let core = frequency(&mut bits)?;
    if matches!(object, 5 | 29) {
        bits.take(4)?; // channelConfiguration
        return frequency(&mut bits).or(Some(core));
    }
    Some(core)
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

/// The channels an AudioSpecificConfig decodes to: its `channelConfiguration`, or for 0 the
/// program config element in its GASpecificConfig (each single channel and LFE element one,
/// each channel pair two; coupling and data elements none). Parametric stereo (object type 29,
/// or a PS sync extension after an AAC config) decodes a mono config as stereo. `None` when the
/// config states no count (a reserved value, a PCE outside a GASpecificConfig) or is cut short:
/// the sample entry's count is used then.
fn asc_channels(asc: &[u8]) -> Option<u16> {
    let mut bits = Bits(asc, 0);
    let mut object = object_type(&mut bits)?;
    frequency(&mut bits)?;
    let config = bits.take(4)?;
    let mut ps = object == 29;
    let hierarchical = matches!(object, 5 | 29);
    if hierarchical {
        frequency(&mut bits)?; // extensionSamplingFrequency
        object = object_type(&mut bits)?;
    }
    let ga = matches!(object, 1..=4 | 6 | 7 | 17 | 19..=23);
    let walked = if ga {
        ga_config(&mut bits, object, config)
    } else {
        None
    };
    let count = match config {
        0 => walked.filter(|n| *n > 0)?,
        c => configured(c)?,
    };
    if count == 1 && walked.is_some() && !hierarchical && matches!(object, 1..=4 | 6 | 7) {
        ps = sync_ps(&mut bits);
    }
    Some(if ps && count == 1 { 2 } else { count })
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
    // afconvert's AAC_Octagonal config ends at the alignment, without the comment's length.
    if bits.left() > 0 {
        let comment = bits.take(8)?;
        bits.take(8 * comment as usize)?;
    }
    Some(count)
}

/// The backward-compatible extension after an AAC config (14496-3 §1.6.2.1): sync 0x2b7 naming
/// SBR with `sbrPresentFlag` set, then sync 0x548 with `psPresentFlag` set.
fn sync_ps(bits: &mut Bits) -> bool {
    let mut ps = || -> Option<bool> {
        if bits.left() < 16 || bits.take(11)? != 0x2b7 || object_type(bits)? != 5 {
            return Some(false);
        }
        if bits.take(1)? != 1 {
            return Some(false);
        }
        frequency(bits)?;
        Some(bits.left() >= 12 && bits.take(11)? == 0x548 && bits.take(1)? == 1)
    };
    ps().unwrap_or(false)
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
