//! A CAF file's packet table (Apple's Core Audio Format specification, `pakt`): the priming,
//! valid and remainder frames AAC in CAF is trimmed by (`fin-codecs`' audio reader) and its
//! duration is (`fin-probe`), read here once for both. symphonia's CAF reader hands the three
//! out (`delay`, `num_frames`, `padding`) but not the frames its packets hold, so whether they
//! add up is read here from the chunk headers: the `desc` chunk's frames a packet times the
//! table's packet count, or for packets of varying frames the sum of the table's counts.

use std::io::{BufReader, Read, Seek, SeekFrom};

use fin_core::CoreError;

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
}

impl Pakt {
    /// `(priming, valid, remainder)` when they are non-negative and add up to the packets'
    /// frames.
    pub fn consistent(&self) -> Option<(u64, u64, u64)> {
        let (p, v, r) = (
            u64::try_from(self.priming).ok()?,
            u64::try_from(self.valid).ok()?,
            u64::try_from(self.remainder).ok()?,
        );
        let sum = p.checked_add(v)?.checked_add(r)?;
        (self.frames == Some(sum)).then_some((p, v, r))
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

/// The packet table of the CAF file `r` (`len` bytes, `caff` first): `None` when it has none
/// before its audio data runs to the end of the file, or when a chunk is cut.
pub fn pakt<R: Read + Seek>(r: &mut R, len: u64) -> Result<Option<Pakt>, CoreError> {
    // (bytes a packet, frames a packet) from `desc`, the first chunk.
    let mut desc = None::<(u32, u32)>;
    let mut at = 8u64;
    for _ in 0..MAX_CHUNKS {
        let mut h = [0u8; 12];
        if !read_exact_at(r, at, &mut h)? {
            return Ok(None);
        }
        let size = i64::from_be_bytes(h[4..12].try_into().expect("8 bytes"));
        let Ok(size) = u64::try_from(size) else {
            // A `data` chunk of unknown size runs to the end of the file.
            return Ok(None);
        };
        let body = at + 12;
        match &h[..4] {
            b"desc" => {
                let mut d = [0u8; 32];
                if !read_exact_at(r, body, &mut d)? {
                    return Ok(None);
                }
                let u32_at = |i: usize| u32::from_be_bytes(d[i..i + 4].try_into().expect("4"));
                desc = Some((u32_at(16), u32_at(20)));
            }
            b"pakt" if size >= 24 => {
                let Some((bytes, frames)) = desc else {
                    return Ok(None);
                };
                let mut t = [0u8; 24];
                if !read_exact_at(r, body, &mut t)? {
                    return Ok(None);
                }
                let packets = i64::from_be_bytes(t[..8].try_into().expect("8 bytes"));
                let valid = i64::from_be_bytes(t[8..16].try_into().expect("8 bytes"));
                let priming = i32::from_be_bytes(t[16..20].try_into().expect("4 bytes"));
                let remainder = i32::from_be_bytes(t[20..24].try_into().expect("4 bytes"));
                let total = match u64::try_from(packets) {
                    Err(_) => None,
                    Ok(n) if frames > 0 => n.checked_mul(u64::from(frames)),
                    Ok(n) => {
                        // The rest of the chunk only: a table cut short does not sum.
                        let table = (&mut *r).take(size - 24);
                        table_frames(&mut BufReader::new(table), n, bytes == 0)
                    }
                };
                return Ok(Some(Pakt {
                    valid,
                    priming,
                    remainder,
                    frames: total,
                }));
            }
            _ => {}
        }
        match body.checked_add(size) {
            Some(next) if next <= len => at = next,
            _ => return Ok(None),
        }
    }
    Ok(None)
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

    #[test]
    fn fixed_frames_a_packet() {
        // Three packets of 1,024: 2,112 + 900 + 60 = 3,072.
        let p = read(caf(0, 1024, [3, 900, 2112, 60], &[0x81, 0x00, 7, 9])).unwrap();
        assert_eq!(p.frames, Some(3072));
        assert_eq!(p.consistent(), Some((2112, 900, 60)));
        let p = read(caf(0, 1024, [3, 900, 2112, 0], &[])).unwrap();
        assert_eq!(p.consistent(), None, "the three must add up");
        let p = read(caf(0, 1024, [3, 3072, -1, 1], &[])).unwrap();
        assert_eq!(p.consistent(), None, "a negative count");
    }

    #[test]
    fn varying_frames_are_summed() {
        // Sizes and frames: (200, 1,024), (130, 2,048 = 0x90 0x00).
        let table = [0x81, 0x48, 0x88, 0x00, 0x81, 0x02, 0x90, 0x00];
        let p = read(caf(0, 0, [2, 3000, 72, 0], &table)).unwrap();
        assert_eq!(p.frames, Some(3072));
        assert_eq!(p.consistent(), Some((72, 3000, 0)));
        // A table cut short does not sum.
        let p = read(caf(0, 0, [3, 3000, 72, 0], &table)).unwrap();
        assert_eq!(p.frames, None);
        assert_eq!(varint(&mut &[0xff; 11][..]), None);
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
}
