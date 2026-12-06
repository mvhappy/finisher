//! Key frames read from the bitstream itself, not from a packet's flag (media §13.5: the
//! requested GOP is checked from the bitstream's key frames). Only the few header bits that say
//! so are parsed, never a picture: AV1 (`KEY_FRAME` in a frame header OBU), H.264 (an IDR NAL
//! unit) and HEVC (an IRAP NAL unit), as an MP4 sample carries them (length-prefixed NAL units,
//! low-overhead OBUs) or in Annex B. The harness links no codec: this is a reader of headers.

/// Whether packet `data` of `codec` (`av1`, `h264`, `hevc`) holds a key frame; `None` for
/// another codec or bytes that do not parse as one.
pub fn keyframe(codec: &str, data: &[u8]) -> Option<bool> {
    match codec {
        "av1" => av1(data),
        "h264" => {
            nal_units(data).map(|n| n.iter().any(|u| u.first().is_some_and(|b| b & 0x1f == 5)))
        }
        "hevc" => nal_units(data).map(|n| {
            n.iter().any(|u| {
                u.first()
                    .is_some_and(|b| (16..=21).contains(&((b >> 1) & 0x3f)))
            })
        }),
        _ => None,
    }
}

/// The NAL units of `data`: 4-byte big-endian length prefixes that cover it exactly, else
/// Annex B start codes (`data` must start with one).
fn nal_units(data: &[u8]) -> Option<Vec<&[u8]>> {
    length_prefixed(data).or_else(|| annex_b(data))
}

fn length_prefixed(mut data: &[u8]) -> Option<Vec<&[u8]>> {
    let mut out = Vec::new();
    while !data.is_empty() {
        let (len, rest) = data.split_first_chunk::<4>()?;
        let len = u32::from_be_bytes(*len) as usize;
        if len == 0 || len > rest.len() {
            return None;
        }
        let (unit, rest) = rest.split_at(len);
        out.push(unit);
        data = rest;
    }
    (!out.is_empty()).then_some(out)
}

fn annex_b(data: &[u8]) -> Option<Vec<&[u8]>> {
    let starts: Vec<usize> = (0..data.len().saturating_sub(2))
        .filter(|&i| data[i..i + 3] == [0, 0, 1])
        .collect();
    let first = *starts.first()?;
    if data[..first].iter().any(|b| *b != 0) {
        return None;
    }
    let ends = starts.iter().skip(1).copied().chain([data.len()]);
    let units: Vec<&[u8]> = starts
        .iter()
        .zip(ends)
        .map(|(s, e)| {
            let unit = &data[s + 3..e];
            // A 4-byte start code's leading zero belongs to it, not to this unit.
            let trailing = unit.iter().rev().take_while(|b| **b == 0).count();
            &unit[..unit.len() - trailing]
        })
        .filter(|u| !u.is_empty())
        .collect();
    (!units.is_empty()).then_some(units)
}

/// AV1's OBU types read here.
const OBU_SEQUENCE_HEADER: u8 = 1;
const OBU_FRAME_HEADER: u8 = 3;
const OBU_FRAME: u8 = 6;

/// A temporal unit of low-overhead OBUs (each with its size): whether a frame header in it is a
/// `KEY_FRAME`; `None` when it holds no frame header or does not parse.
fn av1(mut data: &[u8]) -> Option<bool> {
    let mut reduced = false;
    let mut seen = None;
    while !data.is_empty() {
        let header = data[0];
        if header & 0x80 != 0 {
            return None;
        }
        let kind = (header >> 3) & 0x0f;
        let extension = header & 0x04 != 0;
        let has_size = header & 0x02 != 0;
        let mut at = 1 + usize::from(extension);
        let size = if has_size {
            let (v, n) = leb128(data.get(at..)?)?;
            at += n;
            usize::try_from(v).ok()?
        } else {
            data.len().checked_sub(at)?
        };
        let payload = data.get(at..at.checked_add(size)?)?;
        match kind {
            // seq_profile (3 bits), still_picture (1), reduced_still_picture_header (1).
            OBU_SEQUENCE_HEADER => reduced = payload.first()? & 0x08 != 0,
            OBU_FRAME_HEADER | OBU_FRAME => {
                let key = if reduced {
                    true
                } else {
                    // show_existing_frame (1 bit), frame_type (2 bits; KEY_FRAME is 0).
                    let b = *payload.first()?;
                    b & 0x80 == 0 && (b >> 5) & 0x03 == 0
                };
                seen = Some(seen.unwrap_or(false) || key);
            }
            _ => {}
        }
        data = &data[at + size..];
    }
    seen
}

/// An unsigned LEB128 value and the bytes it took (at most 8, as AV1 allows).
fn leb128(data: &[u8]) -> Option<(u64, usize)> {
    let mut v = 0u64;
    for (i, b) in data.iter().take(8).enumerate() {
        v |= u64::from(b & 0x7f) << (7 * i);
        if b & 0x80 == 0 {
            return Some((v, i + 1));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obu(kind: u8, payload: &[u8]) -> Vec<u8> {
        let mut v = vec![(kind << 3) | 0x02, payload.len() as u8];
        v.extend_from_slice(payload);
        v
    }

    #[test]
    fn av1_key_and_inter_frames() {
        let td = obu(2, &[]);
        let seq = obu(OBU_SEQUENCE_HEADER, &[0x00, 0x00]);
        let key = [td.clone(), seq, obu(OBU_FRAME, &[0x10, 0xaa])].concat();
        let inter = [td.clone(), obu(OBU_FRAME, &[0x30, 0xaa])].concat();
        let shown = [td, obu(OBU_FRAME_HEADER, &[0x80])].concat();
        assert_eq!(keyframe("av1", &key), Some(true));
        assert_eq!(keyframe("av1", &inter), Some(false));
        assert_eq!(keyframe("av1", &shown), Some(false));
        assert_eq!(keyframe("av1", &[0x80]), None);
        // A reduced still-picture header makes every frame a key frame.
        let still = [obu(OBU_SEQUENCE_HEADER, &[0x18]), obu(OBU_FRAME, &[0x30])].concat();
        assert_eq!(keyframe("av1", &still), Some(true));
    }

    #[test]
    fn h264_and_hevc_in_both_framings() {
        let idr = [0, 0, 0, 3, 0x65, 1, 2];
        let slice = [0, 0, 0, 2, 0x41, 9];
        assert_eq!(
            keyframe("h264", &[&[0, 0, 0, 2, 0x67, 1][..], &idr].concat()),
            Some(true)
        );
        assert_eq!(keyframe("h264", &slice), Some(false));
        assert_eq!(
            keyframe("h264", &[0, 0, 0, 1, 0x65, 1, 0, 0, 1, 0x41]),
            Some(true)
        );
        assert_eq!(keyframe("h264", &[0, 0, 1, 0x41, 3]), Some(false));
        // IDR_W_RADL (19) and TRAIL_R (1).
        assert_eq!(keyframe("hevc", &[0, 0, 0, 3, 19 << 1, 1, 7]), Some(true));
        assert_eq!(keyframe("hevc", &[0, 0, 0, 3, 1 << 1, 1, 7]), Some(false));
        assert_eq!(keyframe("hevc", &[7, 7, 7]), None);
        assert_eq!(keyframe("raw", &[0, 0, 1, 0x65]), None);
    }
}
