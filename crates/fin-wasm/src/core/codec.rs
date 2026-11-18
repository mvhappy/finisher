//! The WebCodecs configuration of the proxy's tracks (6F Decision 9): the codec string and
//! `description` of the video track (`av1C`/`avcC`), and the Opus track's `OpusHead` (from
//! `dOps`).

use fin_container::CodecConfig;
use fin_core::CoreError;
use serde_json::json;

fn unavailable(config: &CodecConfig) -> CoreError {
    let fourcc = String::from_utf8_lossy(&config.fourcc()).into_owned();
    CoreError::new(
        "CODEC_UNAVAILABLE",
        format!("the browser preview does not decode {fourcc} proxies"),
    )
    .with_details(json!({ "direction": "decode", "where": "client", "fourcc": fourcc }))
    .with_fix("request the proxy with codec av1")
}

/// The WebCodecs codec string and description of a video configuration: AV1 (`av01.P.LLT.DD`
/// from `av1C`) and H.264 (`avc1.PPCCLL` from `avcC`), the proxy codecs (spec §7.1).
pub fn video_codec(config: &CodecConfig) -> Result<(String, Vec<u8>), CoreError> {
    let short = |what: &str| {
        CoreError::new(
            "MEDIA_CORRUPT",
            format!("the {what} record is shorter than 4 bytes"),
        )
        .with_details(json!({ "at": what }))
    };
    match config {
        CodecConfig::Av1 { av1c } => {
            let b = av1c.get(..4).ok_or_else(|| short("av1C"))?;
            let (profile, level) = (b[1] >> 5, b[1] & 0x1f);
            let tier = if b[2] & 0x80 != 0 { 'H' } else { 'M' };
            // twelve_bit is only read on Professional (AV1 §5.5.2, color_config).
            let depth = match (b[2] & 0x40 != 0, b[2] & 0x20 != 0) {
                (false, _) => 8,
                (true, true) if profile == 2 => 12,
                (true, _) => 10,
            };
            Ok((
                format!("av01.{profile}.{level:02}{tier}.{depth:02}"),
                av1c.clone(),
            ))
        }
        CodecConfig::Avc { avcc } => {
            let b = avcc.get(..4).ok_or_else(|| short("avcC"))?;
            Ok((
                format!("avc1.{:02x}{:02x}{:02x}", b[1], b[2], b[3]),
                avcc.clone(),
            ))
        }
        other => Err(unavailable(other)),
    }
}

/// An `OpusHead` (RFC 7845 §5.1, little-endian, what WebCodecs' Opus `description` is) from a
/// `dOps` body (ISO/IEC 23003-5 §4.3.2, big-endian): version 1, the same channels, pre-skip 0
/// (the priming is trimmed by our code), input rate, gain, family and (family ≠ 0) the mapping
/// table.
pub fn opus_head(dops: &[u8]) -> Result<Vec<u8>, CoreError> {
    let corrupt = |why: &str| {
        CoreError::new("MEDIA_CORRUPT", format!("the dOps box is malformed: {why}"))
            .with_details(json!({ "at": "dOps", "reason": why }))
    };
    if dops.len() < 11 {
        return Err(corrupt("shorter than 11 bytes"));
    }
    if dops[0] != 0 {
        return Err(corrupt("version is not 0"));
    }
    let channels = dops[1];
    let mut h = Vec::with_capacity(21 + channels as usize);
    h.extend_from_slice(b"OpusHead");
    h.push(1);
    h.push(channels);
    // Pre-skip 0: our code trims the priming from the edit list (6F Decision 13), so the
    // browser's decoder must not trim it as well. `ProxyAudio::priming` keeps the value.
    h.extend(0u16.to_le_bytes());
    h.extend(u32::from_be_bytes([dops[4], dops[5], dops[6], dops[7]]).to_le_bytes());
    h.extend(i16::from_be_bytes([dops[8], dops[9]]).to_le_bytes());
    let family = dops[10];
    h.push(family);
    if family != 0 {
        let table = dops
            .get(11..13 + channels as usize)
            .ok_or_else(|| corrupt("the channel mapping table is cut"))?;
        h.extend_from_slice(table);
    }
    Ok(h)
}
