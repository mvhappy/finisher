//! An MP4 whose tables are written out sample by sample (#224): on a video and an audio track,
//! `stsz` gives each sample its size, `stco` puts each sample in a chunk of its own, `stss` names
//! every sample and `ctts` has an entry per two samples, each box as long as `maxBoxBytes`
//! (64 MiB) lets its body be at [`EXPLICIT_MAX_SAMPLES`]: the most tables a file declares
//! sample by sample can cost. Past that count `stsz` itself is refused (`maxBoxBytes`), before
//! the worker's sample limit is met. Written as it is made (about 530 MB at the most).

use std::io::{BufWriter, Write};
use std::path::Path;

use super::tables::{be, bx, full, heads, mvhd};

/// The most samples a `stsz` with a size per sample declares within `maxBoxBytes`: its body is
/// version and flags, the common size (0), the count and 4 bytes a sample.
pub const EXPLICIT_MAX_SAMPLES: u32 = ((64 << 20) - 12) / 4;

/// A box header of a body of `len` bytes.
fn head(kind: &[u8; 4], len: u64) -> Vec<u8> {
    let mut b = u32::try_from(len + 8)
        .expect("a box under 4 GiB")
        .to_be_bytes()
        .to_vec();
    b.extend_from_slice(kind);
    b
}

/// The sizes of one track's `ctts`, `stss`, `stsz` and `stco` bodies for `n` samples.
fn bodies(n: u64) -> [u64; 4] {
    [8 + 8 * n.div_ceil(2), 8 + 4 * n, 12 + 4 * n, 8 + 4 * n]
}

/// An MP4 of a video and an audio track of `n` one-byte samples each, one tick apiece, both over
/// one `mdat` of `n` bytes, their tables written out sample by sample (module docs).
pub fn write_explicit_tables_mp4(path: &Path, n: u32) {
    let big = bodies(n.into());
    let small = |video: bool| {
        let (tkhd, media, stsd) = heads(1 + u32::from(!video), video);
        let stts = full(b"stts", 0, &be(&[1, n, 1]));
        let stsc = full(b"stsc", 0, &be(&[1, 1, 1, 1]));
        (tkhd, media, [stsd, stts].concat(), stsc)
    };
    let tables: u64 = big.iter().map(|b| b + 8).sum();
    let trak_len = |video: bool| {
        let (tkhd, media, first, stsc) = small(video);
        let stbl = (first.len() + stsc.len()) as u64 + tables;
        let mdia = media.len() as u64 + 8 + (8 + stbl);
        (tkhd.len() as u64 + 8 + mdia, mdia, stbl)
    };
    let ftyp = bx(b"ftyp", b"isom\0\0\0\0isom");
    let mvhd = mvhd();
    let moov = mvhd.len() as u64 + 16 + trak_len(true).0 + trak_len(false).0;
    let mdat = ftyp.len() as u64 + 8 + moov + 8;
    let mut f = BufWriter::with_capacity(1 << 20, std::fs::File::create(path).unwrap());
    let mut put = |b: &[u8]| f.write_all(b).unwrap();
    put(&ftyp);
    put(&head(b"moov", moov));
    put(&mvhd);
    for video in [true, false] {
        let (tkhd, media, first, stsc) = small(video);
        let (trak, mdia, stbl) = trak_len(video);
        put(&head(b"trak", trak));
        put(&tkhd);
        put(&head(b"mdia", mdia));
        put(&media);
        put(&head(b"minf", 8 + stbl));
        put(&head(b"stbl", stbl));
        put(&first);
        // Every offset 0: the composition order is the decode order.
        put(&head(b"ctts", big[0]));
        put(&be(&[0, n.div_ceil(2)]));
        for i in 0..n.div_ceil(2) {
            put(&be(&[if 2 * i + 1 < n { 2 } else { 1 }, 0]));
        }
        put(&head(b"stss", big[1]));
        put(&be(&[0, n]));
        for i in 0..n {
            put(&(i + 1).to_be_bytes());
        }
        put(&stsc);
        put(&head(b"stsz", big[2]));
        put(&be(&[0, 0, n]));
        for _ in 0..n {
            put(&1u32.to_be_bytes());
        }
        put(&head(b"stco", big[3]));
        put(&be(&[0, n]));
        for i in 0..n {
            let at = u32::try_from(mdat + u64::from(i)).expect("an offset under 4 GiB");
            put(&at.to_be_bytes());
        }
    }
    put(&head(b"mdat", n.into()));
    let zeros = vec![0u8; 1 << 20];
    let mut left = n as usize;
    while left > 0 {
        let k = left.min(zeros.len());
        put(&zeros[..k]);
        left -= k;
    }
    drop(put);
    f.flush().unwrap();
}
