//! Files whose sample tables are large and whose bytes are few (readiness audit MEDIAIO-2): a
//! few bytes of `stts`, `stsc` and `stsz` declare `n` one-byte samples, or one `trun` with no
//! per-sample fields does, or a WebM's blocks are a few bytes each, so a probe's limits are
//! tested without committing big media.

use std::io::{BufWriter, Write};
use std::path::Path;

pub(super) fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut b = ((body.len() + 8) as u32).to_be_bytes().to_vec();
    b.extend_from_slice(kind);
    b.extend_from_slice(body);
    b
}

pub(super) fn full(kind: &[u8; 4], flags: u32, body: &[u8]) -> Vec<u8> {
    let mut b = flags.to_be_bytes().to_vec(); // version 0
    b.extend_from_slice(body);
    bx(kind, &b)
}

pub(super) fn be(parts: &[u32]) -> Vec<u8> {
    parts.iter().flat_map(|p| p.to_be_bytes()).collect()
}

const MATRIX: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];

/// One track whose table declares `n` samples of one byte each, all in one chunk at `mdat`,
/// one tick apiece (`n` 0: an empty table, for a fragmented file). With `ctts`, the table has a
/// one-entry `ctts` (every offset 0), so the container expands an audio track's as it does an
/// AAC track's rather than keeping a uniform table as runs (#224: the worst a table can cost).
fn trak(id: u32, video: bool, n: u32, mdat: u32, ctts: bool) -> Vec<u8> {
    let (tkhd, media, stsd) = heads(id, video);
    let stbl = if n == 0 {
        [
            stsd,
            full(b"stts", 0, &be(&[0])),
            full(b"stsc", 0, &be(&[0])),
            full(b"stsz", 0, &be(&[0, 0])),
            full(b"stco", 0, &be(&[0])),
        ]
        .concat()
    } else {
        let ctts = match ctts {
            true => full(b"ctts", 0, &be(&[1, n, 0])),
            false => Vec::new(),
        };
        [
            stsd,
            full(b"stts", 0, &be(&[1, n, 1])),
            ctts,
            full(b"stsc", 0, &be(&[1, 1, n, 1])),
            full(b"stsz", 0, &be(&[1, n])),
            full(b"stco", 0, &be(&[1, mdat])),
        ]
        .concat()
    };
    let minf = bx(b"minf", &bx(b"stbl", &stbl));
    let mdia = bx(b"mdia", &[media, minf].concat());
    bx(b"trak", &[tkhd, mdia].concat())
}

/// A track's `tkhd`, its `mdhd` and `hdlr`, and its `stsd` (an `mp4v` or `mp4a` entry), as
/// boxes.
pub(super) fn heads(id: u32, video: bool) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    // creation, modification, track id, reserved, duration, reserved ×2 (version 0)
    let mut tkhd = be(&[0, 0, id, 0, 0, 0, 0]);
    tkhd.extend_from_slice(&[0; 8]); // layer, group, volume, reserved
    tkhd.extend(be(&MATRIX));
    tkhd.extend(be(&[320 << 16, 180 << 16]));
    let mdhd = [be(&[0, 0, 1000, 0]), vec![0x55, 0xc4, 0, 0]].concat();
    let handler: &[u8; 4] = if video { b"vide" } else { b"soun" };
    let hdlr = [be(&[0]), handler.to_vec(), vec![0; 13]].concat();
    let entry = if video {
        let mut e = vec![0u8; 78];
        e[7] = 1; // data reference index
        e[24..26].copy_from_slice(&320u16.to_be_bytes());
        e[26..28].copy_from_slice(&180u16.to_be_bytes());
        bx(b"mp4v", &e)
    } else {
        let mut e = vec![0u8; 28];
        e[7] = 1;
        e[16..18].copy_from_slice(&2u16.to_be_bytes()); // channels
        e[18..20].copy_from_slice(&16u16.to_be_bytes());
        e[24..28].copy_from_slice(&(48_000u32 << 16).to_be_bytes());
        bx(b"mp4a", &e)
    };
    (
        full(b"tkhd", 3, &tkhd),
        [full(b"mdhd", 0, &mdhd), full(b"hdlr", 0, &hdlr)].concat(),
        full(b"stsd", 0, &[be(&[1]), entry].concat()),
    )
}

pub(super) fn mvhd() -> Vec<u8> {
    let mut mvhd = be(&[0, 0, 1000, 0, 0x0001_0000]);
    mvhd.extend_from_slice(&[1, 0]);
    mvhd.extend_from_slice(&[0; 10]);
    mvhd.extend(be(&MATRIX));
    mvhd.extend_from_slice(&[0; 24]);
    mvhd.extend(be(&[3]));
    full(b"mvhd", 0, &mvhd)
}

/// `head`, then an `mdat` of `n` zero bytes.
fn write_with_mdat(path: &Path, head: &[Vec<u8>], n: u64) {
    let mut f = BufWriter::new(std::fs::File::create(path).unwrap());
    for b in head {
        f.write_all(b).unwrap();
    }
    let size = u32::try_from(n + 8).expect("an mdat under 4 GiB");
    f.write_all(&size.to_be_bytes()).unwrap();
    f.write_all(b"mdat").unwrap();
    let zeros = vec![0u8; 1 << 20];
    let mut left = n as usize;
    while left > 0 {
        let k = left.min(zeros.len());
        f.write_all(&zeros[..k]).unwrap();
        left -= k;
    }
    f.flush().unwrap();
}

/// An MP4 whose video and audio tracks each declare `n` one-byte samples over one `mdat` of `n`
/// bytes: a file of about `n` bytes whose video table expands to `n` samples (the audio's, of
/// one size and no `ctts`, is kept as runs).
pub fn write_sample_table_mp4(path: &Path, n: u32) {
    write_tables(path, n, false);
}

/// [`write_sample_table_mp4`] whose audio table has a one-entry `ctts`, so both tracks expand to
/// `n` samples each (#224: the worst two tracks of tables cost).
pub fn write_sample_table_av_mp4(path: &Path, n: u32) {
    write_tables(path, n, true);
}

fn write_tables(path: &Path, n: u32, audio_ctts: bool) {
    let ftyp = bx(b"ftyp", b"isom\0\0\0\0isom");
    let moov = |mdat: u32| {
        let tracks = [
            trak(1, true, n, mdat, false),
            trak(2, false, n, mdat, audio_ctts),
        ];
        bx(b"moov", &[vec![mvhd()], tracks.to_vec()].concat().concat())
    };
    // The chunk offset is the mdat body's, after ftyp, moov and the mdat header.
    let at = (ftyp.len() + moov(0).len() + 8) as u32;
    write_with_mdat(path, &[ftyp, moov(at)], n.into());
}

/// A fragmented MP4 of one video track whose single `trun` declares `n` samples with no
/// per-sample fields (one byte and one tick each, from `trex`) over an `mdat` of `n` bytes.
pub fn write_fragmented_mp4(path: &Path, n: u32) {
    write_fragments(path, n, false);
}

/// [`write_fragmented_mp4`] with an audio track too: one `moof` whose two `traf`s each declare
/// `n` one-byte samples, the video's then the audio's in an `mdat` of `2n` bytes.
pub fn write_fragmented_av_mp4(path: &Path, n: u32) {
    write_fragments(path, n, true);
}

fn write_fragments(path: &Path, n: u32, audio: bool) {
    let ftyp = bx(b"ftyp", b"iso6\0\0\0\0iso6");
    // track, sample description, duration, size, flags
    let trex = |id: u32| full(b"trex", 0, &be(&[id, 1, 1, 1, 0]));
    let mut moov = vec![mvhd(), trak(1, true, 0, 0, false)];
    let mut mvex = trex(1);
    if audio {
        moov.push(trak(2, false, 0, 0, false));
        mvex.extend(trex(2));
    }
    moov.push(bx(b"mvex", &mvex));
    let moov = bx(b"moov", &moov.concat());
    let traf = |id: u32, offset: u32| {
        bx(
            b"traf",
            &[
                full(b"tfhd", 0, &be(&[id])),
                full(b"tfdt", 0, &be(&[0])),
                full(b"trun", 0x1, &be(&[n, offset])),
            ]
            .concat(),
        )
    };
    let moof = |offset: u32| {
        let mut body = vec![full(b"mfhd", 0, &be(&[1])), traf(1, offset)];
        if audio {
            body.push(traf(2, offset + n));
        }
        bx(b"moof", &body.concat())
    };
    // The data offset is from the moof's start to the mdat body.
    let offset = (moof(0).len() + 8) as u32;
    let tracks = 1 + u64::from(audio);
    write_with_mdat(path, &[ftyp, moov, moof(offset)], tracks * u64::from(n));
}

/// A QuickTime file of one 48 kHz stereo 16-bit PCM track (`sowt`) of `frames` samples of 4 bytes
/// each, the way camera originals store PCM: one `stsz` size for every sample, `per_chunk`
/// samples a chunk, and `gap` bytes between chunks (0: contiguous). Sample `i`'s bytes are
/// `(i as u32).to_le_bytes()`.
pub fn write_pcm_mov(path: &Path, frames: u32, per_chunk: u32, gap: u32) {
    let chunks = frames.div_ceil(per_chunk);
    let ftyp = bx(b"ftyp", b"qt  \0\0\0\0qt  ");
    let moov = |first: u32| {
        let mut tkhd = be(&[0, 0, 1, 0, 0, 0, 0]);
        tkhd.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0x01, 0x00]); // layer, group, volume 1.0
        tkhd.extend(be(&MATRIX));
        tkhd.extend(be(&[0, 0]));
        let mdhd = [be(&[0, 0, 48_000, frames]), vec![0x55, 0xc4, 0, 0]].concat();
        let hdlr = [be(&[0]), b"soun".to_vec(), vec![0; 13]].concat();
        let mut e = vec![0u8; 28];
        e[7] = 1;
        e[16..18].copy_from_slice(&2u16.to_be_bytes());
        e[18..20].copy_from_slice(&16u16.to_be_bytes());
        e[24..28].copy_from_slice(&(48_000u32 << 16).to_be_bytes());
        let offsets: Vec<u32> = (0..chunks)
            .map(|c| first + c * (per_chunk * 4 + gap))
            .collect();
        let stbl = [
            full(b"stsd", 0, &[be(&[1]), bx(b"sowt", &e)].concat()),
            full(b"stts", 0, &be(&[1, frames, 1])),
            full(b"stsc", 0, &be(&[1, 1, per_chunk, 1])),
            full(b"stsz", 0, &be(&[4, frames])),
            full(b"stco", 0, &[be(&[chunks]), be(&offsets)].concat()),
        ]
        .concat();
        let mdia = bx(
            b"mdia",
            &[
                full(b"mdhd", 0, &mdhd),
                full(b"hdlr", 0, &hdlr),
                bx(b"minf", &bx(b"stbl", &stbl)),
            ]
            .concat(),
        );
        let trak = bx(b"trak", &[full(b"tkhd", 3, &tkhd), mdia].concat());
        bx(b"moov", &[mvhd(), trak].concat())
    };
    let first = (ftyp.len() + moov(0).len() + 8) as u32;
    let body = u64::from(frames) * 4 + u64::from(chunks) * u64::from(gap);
    let mut f = BufWriter::new(std::fs::File::create(path).unwrap());
    f.write_all(&ftyp).unwrap();
    f.write_all(&moov(first)).unwrap();
    f.write_all(&((body + 8) as u32).to_be_bytes()).unwrap();
    f.write_all(b"mdat").unwrap();
    let pad = vec![0u8; gap as usize];
    for c in 0..chunks {
        let end = (c * per_chunk + per_chunk).min(frames);
        for i in c * per_chunk..end {
            f.write_all(&i.to_le_bytes()).unwrap();
        }
        f.write_all(&pad).unwrap();
    }
    f.flush().unwrap();
}
