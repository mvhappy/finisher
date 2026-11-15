//! Container structure read before decoding, for what the decoders do not report: whether a
//! JPEG or WebP file is whole, how much coded data a JPEG carries, and which kind of picture a
//! WebP holds (so its working set can be counted, [`super::check_limits`]).

/// A JPEG's markers walked from `SOI` to `EOI`.
pub(super) struct Jpeg {
    /// Bytes of entropy-coded data, all scans together.
    pub entropy: usize,
    /// `SOF2`: the decoder keeps every component's coefficients.
    pub progressive: bool,
    /// Each frame component's sampling factors `(h, v)`.
    pub sampling: Vec<(u8, u8)>,
    /// How many components the first scan codes (fewer than the frame's: the decoder keeps
    /// every component's coefficients, as for progressive).
    pub first_scan: usize,
}

/// The JPEG's layout, or `None` when it ends before its `EOI` marker (truncated). Bytes that
/// are not a marker where one should be are skipped, as the decoder does, and left to it to
/// judge; data after `EOI` is ignored.
pub(super) fn jpeg(b: &[u8]) -> Option<Jpeg> {
    let mut l = Jpeg {
        entropy: 0,
        progressive: false,
        sampling: Vec::new(),
        first_scan: 0,
    };
    let mut i = 2;
    let mut scans = 0;
    loop {
        while *b.get(i)? != 0xff {
            i += 1;
        }
        while *b.get(i)? == 0xff {
            i += 1;
        }
        let m = b[i];
        i += 1;
        match m {
            0xd9 => return Some(l),
            0x01 | 0xd0..=0xd8 => continue,
            _ => {}
        }
        let len = usize::from(u16::from_be_bytes([*b.get(i)?, *b.get(i + 1)?]));
        let seg = b.get(i + 2..i + len.max(2))?;
        i += len.max(2);
        match m {
            0xc0..=0xc2 if seg.len() >= 6 => {
                l.progressive = m == 0xc2;
                l.sampling = seg[6..]
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .take(usize::from(seg[5]))
                    .map(|&[_, hv, _]| (hv >> 4, hv & 15))
                    .collect();
            }
            0xda => {
                if scans == 0 {
                    l.first_scan = usize::from(*seg.first()?);
                }
                scans += 1;
                let start = i;
                // Entropy-coded data runs to the first marker that is not a stuffed byte
                // (`FF 00`) or a restart (`FF D0`–`FF D7`).
                loop {
                    if *b.get(i)? == 0xff {
                        match *b.get(i + 1)? {
                            0x00 | 0xd0..=0xd7 => i += 2,
                            0xff => i += 1,
                            _ => break,
                        }
                    } else {
                        i += 1;
                    }
                }
                l.entropy += i - start;
            }
            _ => {}
        }
    }
}

/// What a WebP file's chunks hold.
#[derive(Default)]
pub(super) struct Webp {
    /// A chunk, or the RIFF size, runs past the end of the file.
    pub truncated: bool,
    /// An animation (`ANMF`): the decoder keeps a canvas besides the first frame.
    pub animated: bool,
    /// The (first frame's) picture is lossy (`VP8 `).
    pub lossy: bool,
    /// The (first frame's) picture has a separate alpha plane (`ALPH`).
    pub alpha_plane: bool,
}

/// The chunks of a RIFF `WEBP` file (`b` begins `RIFF....WEBP`).
pub(super) fn webp(b: &[u8]) -> Webp {
    let riff = u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize;
    let mut w = Webp {
        truncated: riff.saturating_add(8) > b.len(),
        ..Webp::default()
    };
    walk(&b[12..], &mut w);
    w
}

/// Chunks in `data`, and those of the first `ANMF` frame (after its 16-byte header).
fn walk(data: &[u8], w: &mut Webp) {
    let mut at = 0;
    while at < data.len() {
        let Some(head) = data.get(at..at + 8) else {
            w.truncated = true;
            return;
        };
        let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let end = (at + 8).saturating_add(size);
        w.truncated |= end > data.len();
        let body = data.get(at + 8..end.min(data.len())).unwrap_or(&[]);
        match &head[..4] {
            b"ANMF" if !w.animated => {
                w.animated = true;
                walk(body.get(16..).unwrap_or(&[]), w);
            }
            b"VP8 " => w.lossy = true,
            b"ALPH" => w.alpha_plane = true,
            _ => {}
        }
        at = end.saturating_add(size % 2);
    }
}
