//! Container structure read before decoding, for what the decoders do not report: whether a
//! JPEG or WebP file is whole, how much coded data a JPEG carries, and which kind of picture a
//! WebP holds (so its working set can be counted, [`super::check_limits`]).

/// A JPEG's markers walked from `SOI` to `EOI`.
pub(super) struct Jpeg {
    /// Bytes of entropy-coded data, all scans together.
    pub entropy: usize,
    /// How many scans (`SOS`) it has.
    pub scans: usize,
    /// It ends inside its last scan's entropy-coded data, without `EOI`.
    pub open: bool,
    /// Its scans code every coefficient (0 to 63) of every frame component to full precision
    /// (a scan with `Al = 0` covering it): a file cut where one scan ends and the next begins
    /// does not.
    pub covered: bool,
    /// `SOF2`: the decoder keeps every component's coefficients.
    pub progressive: bool,
    /// Each frame component's sampling factors `(h, v)`.
    pub sampling: Vec<(u8, u8)>,
    /// How many components the first scan codes (fewer than the frame's: the decoder keeps
    /// every component's coefficients, as for progressive).
    pub first_scan: usize,
}

/// The JPEG's layout, or `None` when it ends anywhere but inside a scan's entropy-coded data
/// before its `EOI` marker (truncated). The walk stops, leaving the file to the decoder, at
/// `EOI` or at a marker that cannot follow a scan; bytes that are not a marker where one should
/// be are skipped, as the decoder does; data after `EOI` is ignored.
pub(super) fn jpeg(b: &[u8]) -> Option<Jpeg> {
    let mut l = Jpeg {
        entropy: 0,
        scans: 0,
        open: false,
        covered: false,
        progressive: false,
        sampling: Vec::new(),
        first_scan: 0,
    };
    // Each frame component's id, and the coefficients full-precision scans have coded for it.
    let mut ids: Vec<u8> = Vec::new();
    let mut done: Vec<(u8, u64)> = Vec::new();
    let mut i = 2;
    loop {
        l.covered = covered(&ids, &done);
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
                ids = seg[6..]
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .take(usize::from(seg[5]))
                    .map(|c| c[0])
                    .collect();
            }
            0xda => {
                // `Ns`, `Ns × (Cs, Td/Ta)`, `Ss`, `Se`, `Ah/Al`.
                let ns = usize::from(*seg.first()?);
                if l.scans == 0 {
                    l.first_scan = ns;
                }
                l.scans += 1;
                if let (Some(comps), Some(&[ss, se, a])) =
                    (seg.get(1..1 + 2 * ns), seg.get(1 + 2 * ns..4 + 2 * ns))
                    && a & 15 == 0
                    && ss <= se
                    && se < 64
                {
                    let bits = (u64::MAX >> (63 - se)) & (u64::MAX << ss);
                    for c in comps.iter().step_by(2) {
                        match done.iter_mut().find(|d| d.0 == *c) {
                            Some(d) => d.1 |= bits,
                            None => done.push((*c, bits)),
                        }
                    }
                }
                let start = i;
                // Entropy-coded data runs to the first marker that is not a stuffed byte
                // (`FF 00`) or a restart (`FF D0`–`FF D7`).
                let next = loop {
                    match (b.get(i), b.get(i + 1)) {
                        (None, _) | (Some(0xff), None) => {
                            l.entropy += b.len() - start;
                            l.open = true;
                            l.covered = covered(&ids, &done);
                            return Some(l);
                        }
                        (Some(0xff), Some(0x00 | 0xd0..=0xd7)) => i += 2,
                        (Some(0xff), Some(0xff)) => i += 1,
                        (Some(0xff), Some(&m)) => break m,
                        _ => i += 1,
                    }
                };
                l.entropy += i - start;
                // After a scan: another scan, tables, a restart interval, comments,
                // application data, `DNL` or `EOI`. Anything else is the decoder's to judge.
                if !matches!(next, 0xc4 | 0xd9 | 0xda..=0xdd | 0xe0..=0xef | 0xfe) {
                    return Some(l);
                }
            }
            _ => {}
        }
    }
}

/// Whether every frame component (`ids`) has had all 64 coefficients coded to full precision.
fn covered(ids: &[u8], done: &[(u8, u64)]) -> bool {
    !ids.is_empty()
        && ids
            .iter()
            .all(|id| done.iter().any(|&(c, m)| c == *id && m == u64::MAX))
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
