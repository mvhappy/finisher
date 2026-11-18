//! CAF with `lpcm` (16-bit big-endian integers or 32-bit little-endian floats), and CAF with
//! AAC packets (`desc`, `kuki`, `pakt`, `data`).

use super::int_be;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CafFormat {
    I16Be,
    F32Le,
}

/// A CAF file of `pcm` (interleaved): `desc` and a sized `data` chunk.
pub fn caf(pcm: &[f32], channels: u16, rate: u32, format: CafFormat) -> Vec<u8> {
    let (flags, bits): (u32, u32) = match format {
        CafFormat::I16Be => (0, 16),
        // kCAFLinearPCMFormatFlagIsFloat | kCAFLinearPCMFormatFlagIsLittleEndian
        CafFormat::F32Le => (1 | 2, 32),
    };
    let mut desc = Vec::new();
    desc.extend_from_slice(&(rate as f64).to_be_bytes());
    desc.extend_from_slice(b"lpcm");
    desc.extend_from_slice(&flags.to_be_bytes());
    desc.extend_from_slice(&(channels as u32 * bits / 8).to_be_bytes());
    desc.extend_from_slice(&1u32.to_be_bytes());
    desc.extend_from_slice(&(channels as u32).to_be_bytes());
    desc.extend_from_slice(&bits.to_be_bytes());
    let mut data = vec![0u8; 4]; // mEditCount
    for &x in pcm {
        match format {
            CafFormat::I16Be => int_be(x, 16, &mut data),
            CafFormat::F32Le => data.extend_from_slice(&x.to_le_bytes()),
        }
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"caff");
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    chunk(&mut out, b"desc", &desc);
    chunk(&mut out, b"data", &data);
    out
}

/// A `pakt` header: mNumberValidFrames, mPrimingFrames, mRemainderFrames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PacketTable {
    pub valid: i64,
    pub priming: i32,
    pub remainder: i32,
}

/// A CAF file of AAC `packets` of `frames_per_packet` frames each (1,024 for AAC-LC) at `rate`
/// with `channels`: `desc` (`aac `, variable bytes a packet), `kuki` (the magic cookie, the
/// MPEG-4 ES_Descriptor of an `esds` body without its version and flags), `pakt` (`table` and
/// each packet's size) and a sized `data` chunk.
pub fn caf_aac(
    packets: &[Vec<u8>],
    cookie: &[u8],
    rate: u32,
    channels: u16,
    frames_per_packet: u32,
    table: PacketTable,
) -> Vec<u8> {
    let mut desc = Vec::new();
    desc.extend_from_slice(&(rate as f64).to_be_bytes());
    desc.extend_from_slice(b"aac ");
    // mFormatFlags: kMPEG4Object_AAC_LC; mBytesPerPacket 0 (variable), mBitsPerChannel 0.
    for v in [2, 0, frames_per_packet, channels as u32, 0] {
        desc.extend_from_slice(&v.to_be_bytes());
    }
    let mut pakt = Vec::new();
    pakt.extend_from_slice(&(packets.len() as i64).to_be_bytes());
    pakt.extend_from_slice(&table.valid.to_be_bytes());
    pakt.extend_from_slice(&table.priming.to_be_bytes());
    pakt.extend_from_slice(&table.remainder.to_be_bytes());
    for p in packets {
        varint(p.len() as u64, &mut pakt);
    }
    let mut data = vec![0u8; 4]; // mEditCount
    for p in packets {
        data.extend_from_slice(p);
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"caff");
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    chunk(&mut out, b"desc", &desc);
    chunk(&mut out, b"kuki", cookie);
    chunk(&mut out, b"pakt", &pakt);
    chunk(&mut out, b"data", &data);
    out
}

/// `file` (a CAF from this module) with `chunks` (type, body) inserted before its first chunk
/// of type `before` (at the end without one).
pub fn insert_chunks(file: &[u8], before: &[u8; 4], chunks: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
    let mut at = 8;
    while at + 12 <= file.len() && &file[at..at + 4] != before {
        let size = i64::from_be_bytes(file[at + 4..at + 12].try_into().expect("8 bytes"));
        at += 12 + size as usize;
    }
    let at = at.min(file.len());
    let mut out = file[..at].to_vec();
    for (id, body) in chunks {
        chunk(&mut out, id, body);
    }
    out.extend_from_slice(&file[at..]);
    out
}

/// A CAF variable-length integer: seven bits a byte, most significant first, the high bit set
/// on every byte but the last.
fn varint(v: u64, out: &mut Vec<u8>) {
    let mut groups = vec![(v & 0x7f) as u8];
    let mut rest = v >> 7;
    while rest > 0 {
        groups.push(0x80 | (rest & 0x7f) as u8);
        rest >>= 7;
    }
    out.extend(groups.iter().rev());
}

fn chunk(out: &mut Vec<u8>, id: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(id);
    out.extend_from_slice(&(body.len() as i64).to_be_bytes());
    out.extend_from_slice(body);
}
