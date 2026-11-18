//! A CAF file's packet table (Apple's Core Audio Format specification, `pakt`): the priming
//! and valid frames AAC in CAF is trimmed by (`fin-codecs`' audio reader) and its duration is
//! (`fin-probe`), read and validated here once for both, so the two present the same length or
//! both refuse. symphonia's CAF reader hands the counts out (`delay`, `num_frames`, `padding`)
//! but not the frames its packets hold, so they are checked here against the chunk headers: the
//! `desc` chunk's frames a packet times the table's packet count, or for packets of varying
//! frames the sum of the table's counts.
//!
//! The rule (fail closed): the priming and valid frames must fit in the packets' frames; the
//! remainder is not trusted (what follows the valid frames is the packets' rest). A table this
//! walk cannot read the way symphonia does is `MEDIA_CORRUPT`, never symphonia's unvalidated
//! counts: two `pakt` chunks (this walk would take the first, symphonia takes the last), one
//! before `desc`, one shorter than its header or cut, and one this walk did not reach (more
//! than [`MAX_CHUNKS`] chunks) where symphonia read one.

use std::io::{BufReader, Read, Seek, SeekFrom};

use fin_core::CoreError;

use crate::error::corrupt;

/// Chunks walked at most.
const MAX_CHUNKS: usize = 1024;

/// A `pakt` chunk's header, and the frames its packets hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pakt {
    pub valid: i64,
    pub priming: i32,
    pub remainder: i32,
    /// The frames of every packet (`None` when the table could not be summed).
    pub frames: Option<u64>,
    /// The chunk's offset.
    pub at: u64,
}

impl Pakt {
    /// `(priming, valid, padding)` as presented: the priming and valid frames when they are
    /// non-negative and fit in the packets' frames, and the frames after them (the stated
    /// remainder is not used); `None` otherwise, or when the table could not be summed.
    pub fn presented(&self) -> Option<(u64, u64, u64)> {
        let p = u64::try_from(self.priming).ok()?;
        let v = u64::try_from(self.valid).ok()?;
        let rest = self.frames?.checked_sub(p.checked_add(v)?)?;
        Some((p, v, rest))
    }
}

/// What AAC in CAF presents, `(priming, valid, padding)`, from the table [`pakt`] read;
/// `symphonia_read_one`: symphonia's CAF reader stated a delay, padding or length (from a
/// table). `MEDIA_CORRUPT` for a table that does not fit its packets, or one symphonia read
/// that this walk did not; `None` when neither read one.
pub fn aac_presented(
    pakt: Option<&Pakt>,
    symphonia_read_one: bool,
) -> Result<Option<(u64, u64, u64)>, CoreError> {
    match pakt {
        Some(p) => p.presented().map(Some).ok_or_else(|| {
            corrupt(
                format!(
                    "the packet table's {} priming and {} valid frames do not fit in its \
                     packets' {} frames",
                    p.priming,
                    p.valid,
                    p.frames.map_or("unknown".into(), |n| n.to_string())
                ),
                p.at,
                "pakt",
            )
        }),
        None if symphonia_read_one => Err(corrupt(
            "the packet table could not be validated (past the chunks read)",
            0,
            "pakt",
        )),
        None => Ok(None),
    }
}

fn read_exact_at<R: Read + Seek>(r: &mut R, at: u64, buf: &mut [u8]) -> Result<bool, CoreError> {
    let io = |e: std::io::Error| crate::error::io(&e);
    r.seek(SeekFrom::Start(at)).map_err(io)?;
    match r.read_exact(buf) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(false),
        Err(e) => Err(io(e)),
    }
}

/// A CAF variable-length integer (seven bits a byte, most significant first, the high bit set
/// on every byte but the last); `None` when cut or longer than a `u64`.
fn varint(r: &mut impl Read) -> Option<u64> {
    let mut v = 0u64;
    for _ in 0..10 {
        let mut b = [0u8];
        r.read_exact(&mut b).ok()?;
        v = v.checked_mul(128)? | u64::from(b[0] & 0x7f);
        if b[0] & 0x80 == 0 {
            return Some(v);
        }
    }
    None
}

/// The frames a table of `packets` entries holds when its packets vary in frames: each entry
/// is the packet's bytes (unless `desc` fixes them) and its frames.
fn table_frames(r: &mut impl Read, packets: u64, sized: bool) -> Option<u64> {
    let mut sum = 0u64;
    for _ in 0..packets {
        if sized {
            varint(r)?;
        }
        sum = sum.checked_add(varint(r)?)?;
    }
    Some(sum)
}

/// The `pakt` chunk at `at` (body at `body`, `size` bytes) given `desc`'s (bytes a packet,
/// frames a packet).
fn read_pakt<R: Read + Seek>(
    r: &mut R,
    at: u64,
    size: u64,
    desc: Option<(u32, u32)>,
) -> Result<Pakt, CoreError> {
    let Some((bytes, frames)) = desc else {
        return Err(corrupt("the packet table comes before desc", at, "pakt"));
    };
    let mut t = [0u8; 24];
    if size < 24 || !read_exact_at(r, at + 12, &mut t)? {
        return Err(corrupt(
            "the packet table's header is cut short",
            at,
            "pakt",
        ));
    }
    let packets = i64::from_be_bytes(t[..8].try_into().expect("8 bytes"));
    let total = match u64::try_from(packets) {
        Err(_) => None,
        Ok(n) if frames > 0 => n.checked_mul(u64::from(frames)),
        Ok(n) => {
            // The rest of the chunk only: a table cut short does not sum.
            let table = (&mut *r).take(size - 24);
            table_frames(&mut BufReader::new(table), n, bytes == 0)
        }
    };
    Ok(Pakt {
        valid: i64::from_be_bytes(t[8..16].try_into().expect("8 bytes")),
        priming: i32::from_be_bytes(t[16..20].try_into().expect("4 bytes")),
        remainder: i32::from_be_bytes(t[20..24].try_into().expect("4 bytes")),
        frames: total,
        at,
    })
}

/// The packet table of the CAF file `r` (`len` bytes, `caff` first): `None` when it has none in
/// the chunks walked (up to audio data that runs to the end of the file, the end of the file,
/// a chunk past it, or [`MAX_CHUNKS`]); `MEDIA_CORRUPT` for a table read differently by
/// symphonia (the module's rule).
pub fn pakt<R: Read + Seek>(r: &mut R, len: u64) -> Result<Option<Pakt>, CoreError> {
    // (bytes a packet, frames a packet) from `desc`, the first chunk.
    let mut desc = None::<(u32, u32)>;
    let mut found = None::<Pakt>;
    let mut at = 8u64;
    for _ in 0..MAX_CHUNKS {
        let mut h = [0u8; 12];
        if !read_exact_at(r, at, &mut h)? {
            return Ok(found);
        }
        let size = i64::from_be_bytes(h[4..12].try_into().expect("8 bytes"));
        let size = u64::try_from(size).ok();
        let body = at + 12;
        match &h[..4] {
            b"desc" => {
                let mut d = [0u8; 32];
                if !read_exact_at(r, body, &mut d)? {
                    return Ok(found);
                }
                let u32_at = |i: usize| u32::from_be_bytes(d[i..i + 4].try_into().expect("4"));
                desc = Some((u32_at(16), u32_at(20)));
            }
            b"pakt" => {
                if found.is_some() {
                    return Err(corrupt("the file has several packet tables", at, "pakt"));
                }
                let size =
                    size.ok_or_else(|| corrupt("the packet table has no size", at, "pakt"))?;
                found = Some(read_pakt(r, at, size, desc)?);
            }
            _ => {}
        }
        // A `data` chunk of unknown size runs to the end of the file; nothing follows a chunk
        // that runs past it.
        match size.and_then(|n| body.checked_add(n)) {
            Some(next) if next <= len => at = next,
            _ => return Ok(found),
        }
    }
    match found {
        Some(p) => Err(corrupt(
            format!("more than {MAX_CHUNKS} chunks: another packet table may follow"),
            p.at,
            "pakt",
        )),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn chunk(out: &mut Vec<u8>, id: &[u8; 4], body: &[u8]) {
        out.extend_from_slice(id);
        out.extend_from_slice(&(body.len() as i64).to_be_bytes());
        out.extend_from_slice(body);
    }

    /// A CAF head: `desc` with `bytes`/`frames` a packet, then `pakt` with `table`.
    fn caf(bytes: u32, frames: u32, head: [i64; 4], table: &[u8]) -> Vec<u8> {
        let mut desc = 48_000f64.to_be_bytes().to_vec();
        desc.extend_from_slice(b"aac \0\0\0\x02");
        for v in [bytes, frames, 2, 0] {
            desc.extend_from_slice(&v.to_be_bytes());
        }
        let mut pakt = head[0].to_be_bytes().to_vec();
        pakt.extend_from_slice(&head[1].to_be_bytes());
        pakt.extend_from_slice(&(head[2] as i32).to_be_bytes());
        pakt.extend_from_slice(&(head[3] as i32).to_be_bytes());
        pakt.extend_from_slice(table);
        let mut out = b"caff\0\x01\0\0".to_vec();
        chunk(&mut out, b"desc", &desc);
        chunk(&mut out, b"free", &[0; 5]);
        chunk(&mut out, b"pakt", &pakt);
        out
    }

    fn read(b: Vec<u8>) -> Option<Pakt> {
        let len = b.len() as u64;
        pakt(&mut Cursor::new(b), len).unwrap()
    }

    fn corrupt(r: Result<Option<Pakt>, CoreError>) -> String {
        let e = r.expect_err("refused");
        assert_eq!(e.code, "MEDIA_CORRUPT", "{e:?}");
        e.message
    }

    fn try_read(b: Vec<u8>) -> Result<Option<Pakt>, CoreError> {
        let len = b.len() as u64;
        pakt(&mut Cursor::new(b), len)
    }

    #[test]
    fn fixed_frames_a_packet() {
        // Three packets of 1,024: 2,112 + 900 + 60 = 3,072.
        let p = read(caf(0, 1024, [3, 900, 2112, 60], &[0x81, 0x00, 7, 9])).unwrap();
        assert_eq!(p.frames, Some(3072));
        assert_eq!(p.presented(), Some((2112, 900, 60)));
        // The remainder is not trusted: what follows the valid frames is the packets' rest.
        let p = read(caf(0, 1024, [3, 900, 2112, 0], &[])).unwrap();
        assert_eq!(
            p.presented(),
            Some((2112, 900, 60)),
            "the remainder is ignored"
        );
        let p = read(caf(0, 1024, [3, 960, 2112, -5], &[])).unwrap();
        assert_eq!(p.presented(), Some((2112, 960, 0)), "to the last frame");
        // Priming and valid frames past the packets', or negative, are no presentation.
        let p = read(caf(0, 1024, [3, 961, 2112, 0], &[])).unwrap();
        assert_eq!(p.presented(), None, "one frame past the packets");
        let p = read(caf(0, 1024, [3, 3072, -1, 1], &[])).unwrap();
        assert_eq!(p.presented(), None, "a negative priming");
        let p = read(caf(0, 1024, [3, -1, 0, 0], &[])).unwrap();
        assert_eq!(p.presented(), None, "a negative length");
    }

    #[test]
    fn varying_frames_are_summed() {
        // Sizes and frames: (200, 1,024), (130, 2,048 = 0x90 0x00).
        let table = [0x81, 0x48, 0x88, 0x00, 0x81, 0x02, 0x90, 0x00];
        let p = read(caf(0, 0, [2, 3000, 72, 0], &table)).unwrap();
        assert_eq!(p.frames, Some(3072));
        assert_eq!(p.presented(), Some((72, 3000, 0)));
        // A table cut short does not sum, so presents nothing.
        let p = read(caf(0, 0, [3, 3000, 72, 0], &table)).unwrap();
        assert_eq!((p.frames, p.presented()), (None, None));
        assert_eq!(varint(&mut &[0xff; 11][..]), None);
    }

    /// Constant bytes a packet, varying frames: the table holds each packet's frames only.
    #[test]
    fn frames_only_table() {
        // Frames 1,024 (0x88 0x00) and 2,048 (0x90 0x00), no sizes.
        let p = read(caf(400, 0, [2, 3000, 72, 0], &[0x88, 0x00, 0x90, 0x00])).unwrap();
        assert_eq!(p.frames, Some(3072));
        assert_eq!(p.presented(), Some((72, 3000, 0)));
        // Read as sized entries, the same bytes would be one packet of 2,048 frames.
        let p = read(caf(400, 0, [1, 2000, 0, 0], &[0x88, 0x00, 0x90, 0x00])).unwrap();
        assert_eq!(p.frames, Some(1024));
    }

    #[test]
    fn no_table() {
        let mut b = caf(0, 1024, [1, 1, 0, 0], &[]);
        b.truncate(8 + 12 + 32);
        assert_eq!(read(b.clone()), None);
        // Audio data of unknown size before any table.
        chunk(&mut b, b"data", &[]);
        let n = b.len();
        b[n - 8..].copy_from_slice(&(-1i64).to_be_bytes());
        b.extend_from_slice(&[0; 16]);
        assert_eq!(read(b), None);
    }

    /// A table symphonia would read differently, or not as this one does, is refused: two
    /// `pakt` chunks (symphonia keeps the last), one before `desc`, one shorter than its
    /// header or cut by the end of the file.
    #[test]
    fn ambiguous_tables_are_corrupt() {
        let one = caf(0, 1024, [3, 900, 2112, 60], &[]);
        let mut two = one.clone();
        chunk(&mut two, b"pakt", &one[one.len() - 24..]);
        assert!(corrupt(try_read(two)).contains("several"));
        let mut early = b"caff\0\x01\0\0".to_vec();
        chunk(&mut early, b"pakt", &one[one.len() - 24..]);
        early.extend_from_slice(&one[8..]);
        corrupt(try_read(early));
        let mut short = one[..one.len() - 36].to_vec();
        chunk(&mut short, b"pakt", &[0; 23]);
        corrupt(try_read(short));
        corrupt(try_read(one[..one.len() - 1].to_vec()));
        // A table after the walk's last chunk is not known to be the only one.
        let mut far = b"caff\0\x01\0\0".to_vec();
        far.extend_from_slice(&one[8..8 + 44]);
        for _ in 0..MAX_CHUNKS {
            chunk(&mut far, b"free", &[]);
        }
        chunk(&mut far, b"pakt", &one[one.len() - 24..]);
        let mut found = one.clone();
        for _ in 0..MAX_CHUNKS {
            chunk(&mut found, b"free", &[]);
        }
        assert_eq!(
            try_read(far.clone()).unwrap(),
            None,
            "no table before the cap"
        );
        corrupt(try_read(found));
    }

    /// AAC in CAF: the table read here, validated, or none when symphonia read none either.
    #[test]
    fn aac_presentation() {
        let good = read(caf(0, 1024, [3, 900, 2112, 0], &[])).unwrap();
        assert_eq!(
            aac_presented(Some(&good), true).unwrap(),
            Some((2112, 900, 60))
        );
        let past = read(caf(0, 1024, [3, 961, 2112, 0], &[])).unwrap();
        let e = aac_presented(Some(&past), true).unwrap_err();
        assert_eq!(e.code, "MEDIA_CORRUPT", "{e:?}");
        // symphonia read a table this walk did not reach: its counts are unvalidated.
        let e = aac_presented(None, true).unwrap_err();
        assert_eq!(e.code, "MEDIA_CORRUPT", "{e:?}");
        assert_eq!(aac_presented(None, false).unwrap(), None);
    }
}
