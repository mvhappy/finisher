//! Key frames read from the bitstream itself, not from a packet's flag (media §13.5: the
//! requested GOP is checked from the bitstream's key frames). Only the few header bits that say
//! so are parsed, never a picture: AV1 (`KEY_FRAME` in a frame header OBU), H.264 (an IDR NAL
//! unit) and HEVC (an IRAP NAL unit), as an MP4 sample carries them (length-prefixed NAL units,
//! low-overhead OBUs) or in Annex B. The harness links no codec: this is a reader of headers.
//!
//! The NAL framing is decided for the whole stream, never packet by packet: a packet in 3-byte
//! Annex B (`00 00 01 xx …`) also reads as one length-prefixed unit of 256–511 bytes whenever its
//! size happens to match, and a length-prefixed packet of that size reads as Annex B. Each unit
//! of a framing must be a valid NAL header (forbidden bit clear, a defined type; HEVC's base
//! layer with a temporal id) with no start code inside it (emulation prevention keeps one out).

/// What the headers of a stream's packets say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Keys {
    /// Packet `i` is a key frame where `keys[i]`.
    Checked(Vec<bool>),
    /// Not a codec read here, or (unless required) no packet reads as one: a plugin's own
    /// payload under a codec's name.
    Unsupported,
    /// Some packets read and others do not, or a required read failed: why.
    Malformed(String),
}

/// The key frames of `packets` (one stream of `codec`, `av1`, `h264` or `hevc`). With
/// `required` (a built-in encoder's output, which must be the codec), a stream that does not
/// read at all is [`Keys::Malformed`] too.
pub fn keys(codec: &str, packets: &[&[u8]], required: bool) -> Keys {
    let read: Vec<Option<bool>> = match codec {
        "av1" => packets.iter().map(|p| av1(p)).collect(),
        "h264" | "hevc" => {
            let framed = [Framing::Length, Framing::AnnexB]
                .into_iter()
                .find_map(|f| {
                    (packets.iter())
                        .map(|p| nal_key(codec, f, p))
                        .collect::<Option<Vec<bool>>>()
                });
            match framed {
                Some(k) => return Keys::Checked(k),
                // Neither framing reads every packet: per packet, for the message.
                None => (packets.iter())
                    .map(|p| {
                        nal_key(codec, Framing::Length, p)
                            .or_else(|| nal_key(codec, Framing::AnnexB, p))
                    })
                    .collect(),
            }
        }
        _ => return Keys::Unsupported,
    };
    let bad: Vec<usize> = (read.iter().enumerate())
        .filter(|(_, k)| k.is_none())
        .map(|(i, _)| i)
        .collect();
    if bad.is_empty() {
        return Keys::Checked(read.into_iter().map(|k| k.unwrap_or(false)).collect());
    }
    if bad.len() == read.len() && !required {
        return Keys::Unsupported;
    }
    Keys::Malformed(format!(
        "{} of {} packets do not read as {codec} (packets {:?})",
        bad.len(),
        read.len(),
        &bad[..bad.len().min(8)]
    ))
}

/// Whether one packet of `codec` holds a key frame, its NAL framing guessed from it alone
/// (length-prefixed first); `None` for another codec or bytes that do not read. A stream's
/// packets go through [`keys`], which decides the framing over all of them.
pub fn keyframe(codec: &str, data: &[u8]) -> Option<bool> {
    match codec {
        "av1" => av1(data),
        "h264" | "hevc" => {
            nal_key(codec, Framing::Length, data).or_else(|| nal_key(codec, Framing::AnnexB, data))
        }
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
enum Framing {
    Length,
    AnnexB,
}

/// Whether `data`, framed so, is a key frame of `codec`; `None` unless every unit is valid.
fn nal_key(codec: &str, framing: Framing, data: &[u8]) -> Option<bool> {
    let units = match framing {
        Framing::Length => length_prefixed(data)?,
        Framing::AnnexB => annex_b(data)?,
    };
    let hevc = codec == "hevc";
    if !units.iter().all(|u| valid_unit(u, hevc)) {
        return None;
    }
    Some(units.iter().any(|u| {
        if hevc {
            (16..=21).contains(&((u[0] >> 1) & 0x3f))
        } else {
            u[0] & 0x1f == 5
        }
    }))
}

/// A NAL unit as an encoder writes one: its header's forbidden bit clear and its type defined
/// (H.264 1–20; HEVC 0–40, on the base layer with a temporal id), no start code inside it.
fn valid_unit(u: &[u8], hevc: bool) -> bool {
    let Some(&h) = u.first() else {
        return false;
    };
    if h & 0x80 != 0 || u.windows(3).any(|w| w == [0, 0, 1]) {
        return false;
    }
    if !hevc {
        return (1..=20).contains(&(h & 0x1f));
    }
    let Some(&h2) = u.get(1) else {
        return false;
    };
    let layer = ((h & 1) << 5) | (h2 >> 3);
    (h >> 1) & 0x3f <= 40 && layer == 0 && h2 & 0x07 != 0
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
#[path = "bitstream_tests.rs"]
mod tests;
