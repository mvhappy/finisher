//! Where an H.264 stream signals its level, so an export can write the level its stream fits
//! (6E Task 35, owner decision 2026-11-28): the `avcC` record's `AVCLevelIndication` (ISO/IEC
//! 14496-15 §5.3.3.1, byte 3) and each SPS's `level_idc` (ITU-T H.264 7.3.2.1.1), in the record
//! and in band.
//!
//! `level_idc` is byte [`SPS_LEVEL_AT`] of the SPS NAL unit: after its header, `profile_idc`
//! and the constraint flags, all fixed-length. An emulation prevention byte (7.4.1: a `03` after
//! `00 00`) could come before it only after two zero bytes among the header and `profile_idc` or
//! `profile_idc` and the flags; the header byte of an SPS is never zero, and an SPS whose
//! `profile_idc` and flags are both zero is refused ([`Unpatchable::Sps`]). Writing one non-zero
//! level over another can neither make nor unmake an emulation prevention byte (each needs the
//! level byte to be zero), so a level of zero is refused too ([`Unpatchable::Level`]). Nothing
//! else changes: the rest stays byte-equal.
//!
//! Assumed, not rewritten (review of 6E Task 35): an SPS's own `nal_hrd_parameters` (its bit
//! rate and CPB size) stay as the encoder wrote them, which a higher level still admits; no
//! export backend writes them in its VBR modes. Level 1b (`level_idc` 11 with
//! `constraint_set3_flag` in Baseline or Main) keeps its flag when raised, harmless above 1.1,
//! and no export derives 1b.

use fin_media::export::fit::H264Level;

/// The offset of `level_idc` in an SPS NAL unit (header byte first).
pub const SPS_LEVEL_AT: usize = 3;

/// Why a stream's level cannot be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unpatchable {
    /// A sample's NAL unit lengths do not walk it exactly.
    Lengths,
    /// An SPS too short to hold `level_idc`, or whose `profile_idc` and constraint flags are
    /// both zero.
    Sps,
    /// An SPS whose `level_idc` is zero.
    Level,
    /// An `avcC` record too short for what it declares.
    Record,
}

impl Unpatchable {
    /// The name `ENCODE_FAILED {reason: level, limit: record, unpatchable}` gives it.
    pub fn name(self) -> &'static str {
        match self {
            Unpatchable::Lengths => "lengths",
            Unpatchable::Sps => "sps",
            Unpatchable::Level => "level",
            Unpatchable::Record => "record",
        }
    }
}

/// The offset of `level_idc` in the SPS NAL unit `nal` and the level there (module docs).
fn level_of(nal: &[u8]) -> Result<(usize, u8), Unpatchable> {
    let (Some(&profile), Some(&flags), Some(&level)) =
        (nal.get(1), nal.get(2), nal.get(SPS_LEVEL_AT))
    else {
        return Err(Unpatchable::Sps);
    };
    if profile == 0 && flags == 0 {
        return Err(Unpatchable::Sps);
    }
    if level == 0 {
        return Err(Unpatchable::Level);
    }
    Ok((SPS_LEVEL_AT, level))
}

fn is_sps(nal: &[u8]) -> bool {
    nal.first().is_some_and(|h| h & 0x1f == 7)
}

/// Each SPS in `sample` (NAL units each after a big-endian length of `length` bytes): the
/// offset of its `level_idc` in the sample and the level it says.
pub fn sps_levels(sample: &[u8], length: usize) -> Result<Vec<(usize, u8)>, Unpatchable> {
    let (mut at, mut out) = (0usize, Vec::new());
    while at < sample.len() {
        let head = sample.get(at..at + length).ok_or(Unpatchable::Lengths)?;
        let n = head.iter().fold(0usize, |a, &b| (a << 8) | usize::from(b));
        at += length;
        if n == 0 || n > sample.len() - at {
            return Err(Unpatchable::Lengths);
        }
        let nal = &sample[at..at + n];
        if is_sps(nal) {
            let (off, level) = level_of(nal)?;
            out.push((at + off, level));
        }
        at += n;
    }
    Ok(out)
}

/// `avcc` with `level` as its `AVCLevelIndication` and every SPS's `level_idc`; the rest
/// byte-equal.
pub fn avcc_at_level(avcc: &[u8], level: H264Level) -> Result<Vec<u8>, Unpatchable> {
    let mut out = avcc.to_vec();
    let count = usize::from(*avcc.get(5).ok_or(Unpatchable::Record)? & 0x1f);
    out[3] = level.idc;
    let mut at = 6;
    for _ in 0..count {
        let n = avcc.get(at..at + 2).ok_or(Unpatchable::Record)?;
        let n = usize::from(u16::from_be_bytes([n[0], n[1]]));
        let nal = avcc.get(at + 2..at + 2 + n).ok_or(Unpatchable::Record)?;
        if !is_sps(nal) {
            return Err(Unpatchable::Record);
        }
        let (off, _) = level_of(nal)?;
        out[at + 2 + off] = level.idc;
        at += 2 + n;
    }
    Ok(out)
}

#[cfg(test)]
#[path = "resignal_tests.rs"]
mod tests;
