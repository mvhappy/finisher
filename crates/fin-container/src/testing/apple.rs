//! M4A files laid out as Apple's tools (afconvert, Music/iTunes) write them: AAC whose sample
//! entry says `channelcount = 2` whatever the AudioSpecificConfig says, no edit list, and the
//! gapless trim only in the iTunes `iTunSMPB` freeform item of `moov/udta/meta/ilst`. Built
//! from the muxer's output (fast start: `moov`, then the reserve's `free`, then `mdat`), so the
//! `udta` is spliced into the `moov` out of the `free` and no chunk offset moves.

use std::io::Cursor;

use crate::{AudioTrackConfig, Brands, CodecConfig, Mp4Options, Mp4Writer};

/// An `esds` body around the AudioSpecificConfig `asc` (MPEG-4 audio, 14496-1 §7.2.6).
pub fn esds(asc: &[u8]) -> Vec<u8> {
    let dsi = [&[0x05, asc.len() as u8][..], asc].concat();
    let mut dcd = vec![0x40, 0x15, 0, 0x18, 0];
    dcd.extend_from_slice(&128_000u32.to_be_bytes());
    dcd.extend_from_slice(&128_000u32.to_be_bytes());
    dcd.extend(dsi);
    let dcd = [&[0x04, dcd.len() as u8][..], &dcd].concat();
    let es = [&[0u8, 0, 0][..], &dcd, &[0x06, 1, 0x02]].concat();
    [&[0u8, 0, 0, 0, 0x03, es.len() as u8][..], &es].concat()
}

/// The `iTunSMPB` text afconvert writes: a reserved word, the priming, the padding and the
/// original length in hex, then eight reserved words.
pub fn smpb(priming: u32, padding: u32, length: u64) -> String {
    format!(
        " 00000000 {priming:08X} {padding:08X} {length:016X}{}",
        " 00000000".repeat(8)
    )
}

fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut b = ((body.len() + 8) as u32).to_be_bytes().to_vec();
    b.extend_from_slice(kind);
    b.extend_from_slice(body);
    b
}

/// A `----` (freeform) `ilst` item: `mean`, `name` and a UTF-8 `data` box.
pub fn freeform(mean: &str, name: &str, value: &[u8]) -> Vec<u8> {
    let full = |kind: &[u8; 4], s: &[u8]| boxed(kind, &[&[0u8; 4][..], s].concat());
    let data = boxed(b"data", &[&[0u8, 0, 0, 1, 0, 0, 0, 0][..], value].concat());
    let body = [
        full(b"mean", mean.as_bytes()),
        full(b"name", name.as_bytes()),
        data,
    ]
    .concat();
    boxed(b"----", &body)
}

/// A `udta` holding `meta` (`hdlr` `mdir`, then an `ilst` of `items`). `full_box`: the ISO full
/// box Apple writes (version and flags first); else QuickTime's plain `meta`.
pub fn udta(items: &[Vec<u8>], full_box: bool) -> Vec<u8> {
    let hdlr = boxed(
        b"hdlr",
        &[&[0u8; 8][..], b"mdir", b"appl", &[0u8; 9]].concat(),
    );
    let ilst = boxed(b"ilst", &items.concat());
    let head: &[u8] = if full_box { &[0u8; 4] } else { &[] };
    boxed(b"udta", &boxed(b"meta", &[head, &hdlr, &ilst].concat()))
}

fn u32_at(b: &[u8], at: usize) -> usize {
    u32::from_be_bytes(b[at..at + 4].try_into().expect("4 bytes")) as usize
}

/// `file` (the muxer's fast-start output) with `udta` appended to its `moov`, its bytes taken
/// from the `free` after it.
pub fn splice_udta(file: &[u8], udta: &[u8]) -> Vec<u8> {
    let ftyp = u32_at(file, 0);
    assert_eq!(&file[ftyp + 4..ftyp + 8], b"moov");
    let moov = u32_at(file, ftyp);
    let free_at = ftyp + moov;
    assert_eq!(&file[free_at + 4..free_at + 8], b"free");
    let free = u32_at(file, free_at);
    assert!(free >= udta.len() + 8, "the moov reserve is too small");
    let mut out = file[..free_at].to_vec();
    out[ftyp..ftyp + 4].copy_from_slice(&((moov + udta.len()) as u32).to_be_bytes());
    out.extend_from_slice(udta);
    out.extend_from_slice(&((free - udta.len()) as u32).to_be_bytes());
    out.extend_from_slice(b"free");
    out.extend_from_slice(&file[free_at + 8 + udta.len()..]);
    out
}

/// What [`m4a`] writes.
#[derive(Debug, Clone)]
pub struct AppleM4a {
    pub asc: Vec<u8>,
    /// The sample entry's `channelcount` (2 in Apple's files).
    pub entry_channels: u16,
    /// The sample entry's rate and the media timescale.
    pub rate: u32,
    /// Packets of 1,024 samples.
    pub packets: u32,
    /// `udta` bytes ([`udta`]) to splice into the `moov`.
    pub udta: Option<Vec<u8>>,
    /// An edit list of `(priming, presented)`, which Apple's tools do not write.
    pub edit: Option<(u32, u64)>,
}

impl AppleM4a {
    /// A 48 kHz AAC-LC file of `packets` packets with `asc`, the entry saying stereo, and the
    /// `iTunSMPB` `smpb` (when given).
    pub fn new(asc: &[u8], packets: u32, smpb: Option<&str>) -> Self {
        AppleM4a {
            asc: asc.to_vec(),
            entry_channels: 2,
            rate: 48_000,
            packets,
            udta: smpb.map(|s| {
                udta(
                    &[freeform("com.apple.iTunes", "iTunSMPB", s.as_bytes())],
                    true,
                )
            }),
            edit: None,
        }
    }
}

/// The file `spec` describes; the packets are dummy bytes.
pub fn m4a(spec: &AppleM4a) -> Vec<u8> {
    let opts = Mp4Options {
        brands: Some(Brands {
            major: *b"M4A ",
            compatible: vec![*b"M4A ", *b"mp42", *b"isom"],
        }),
        ..Default::default()
    };
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), opts).expect("writer");
    let (priming, presented) = match spec.edit {
        Some((p, n)) => (p, Some(n)),
        None => (0, None),
    };
    let a = w
        .add_audio(AudioTrackConfig {
            config: CodecConfig::Aac {
                esds: esds(&spec.asc),
            },
            sample_rate: spec.rate,
            channels: spec.entry_channels,
            priming,
            presented,
        })
        .expect("audio track");
    for k in 0..spec.packets {
        let t = i64::from(k) * 1024;
        let data = [k as u8, (k >> 8) as u8, 0x21, 0x10, 0x05];
        w.write(a, &data, t, t, 1024, true).expect("packet");
    }
    let file = w.finish().expect("finish").into_inner();
    match &spec.udta {
        Some(u) => splice_udta(&file, u),
        None => file,
    }
}
