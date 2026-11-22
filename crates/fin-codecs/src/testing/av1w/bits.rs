//! A bit writer with named field offsets (AV1 4.10's `f(n)`, `su(n)`, `le(n)`, `leb128()`,
//! `trailing_bits()`, `byte_alignment()`). Each named field records the bit offset it starts at,
//! so a caller can find a field in the written header: what a VA-API encoder (#18) hands the
//! driver as `bit_offset_*` and `size_in_bits_*`.

/// Named bit offsets into written bytes (bit 0 is the first byte's most significant bit).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offsets(Vec<(&'static str, usize)>);

impl Offsets {
    /// The first recorded offset of `name`.
    pub fn get(&self, name: &str) -> Option<usize> {
        self.0.iter().find(|(n, _)| *n == name).map(|&(_, at)| at)
    }

    /// Every recorded offset, in writing order.
    pub fn all(&self) -> &[(&'static str, usize)] {
        &self.0
    }

    /// The offsets moved `bits` later (the payload placed after a header).
    pub fn shifted(&self, bits: usize) -> Offsets {
        Offsets(self.0.iter().map(|&(n, at)| (n, at + bits)).collect())
    }

    /// Appends `other`'s offsets moved `bits` later.
    pub fn extend(&mut self, other: &Offsets, bits: usize) {
        self.0.extend(other.shifted(bits).0);
    }
}

/// Written bytes and the offsets of their named fields.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Written {
    pub data: Vec<u8>,
    pub offsets: Offsets,
}

/// Writes bits most significant first.
#[derive(Debug, Default)]
pub struct BitWriter {
    data: Vec<u8>,
    bits: usize,
    offsets: Offsets,
}

impl BitWriter {
    pub fn new() -> BitWriter {
        BitWriter::default()
    }

    /// Bits written so far.
    pub fn position(&self) -> usize {
        self.bits
    }

    /// `f(n)`: the low `n` bits of `value` (n ≤ 64).
    pub fn put(&mut self, value: u64, n: usize) {
        assert!(n <= 64, "at most 64 bits at once");
        assert!(
            n == 64 || value >> n == 0,
            "{value} does not fit in {n} bits"
        );
        for i in (0..n).rev() {
            self.bit(value >> i & 1 == 1);
        }
    }

    pub fn bit(&mut self, b: bool) {
        if self.bits.is_multiple_of(8) {
            self.data.push(0);
        }
        if b {
            let last = self.data.len() - 1;
            self.data[last] |= 0x80 >> (self.bits % 8);
        }
        self.bits += 1;
    }

    /// Records the current offset as `name`.
    pub fn mark(&mut self, name: &'static str) {
        self.offsets.0.push((name, self.bits));
    }

    /// `f(n)` with its offset recorded as `name`.
    pub fn field(&mut self, name: &'static str, value: u64, n: usize) {
        self.mark(name);
        self.put(value, n);
    }

    /// `su(n)`: `value` in `n` bits, two's complement.
    pub fn su(&mut self, value: i64, n: usize) {
        let lim = 1i64 << (n - 1);
        assert!(
            (-lim..lim).contains(&value),
            "{value} does not fit in su({n})"
        );
        self.put((value as u64) & ((1u64 << n) - 1), n);
    }

    /// `le(n)` bytes at a byte boundary.
    pub fn le(&mut self, value: u64, bytes: usize) {
        assert!(
            self.bits.is_multiple_of(8),
            "le() starts at a byte boundary"
        );
        for i in 0..bytes {
            self.put(value >> (8 * i) & 0xff, 8);
        }
        assert!(
            bytes == 8 || value >> (8 * bytes) == 0,
            "{value} does not fit"
        );
    }

    /// Whole bytes at a byte boundary.
    pub fn bytes(&mut self, data: &[u8]) {
        assert!(
            self.bits.is_multiple_of(8),
            "bytes start at a byte boundary"
        );
        self.data.extend_from_slice(data);
        self.bits += 8 * data.len();
    }

    /// `byte_alignment()`: zero bits to the next byte boundary.
    pub fn byte_alignment(&mut self) {
        while !self.bits.is_multiple_of(8) {
            self.bit(false);
        }
    }

    /// `trailing_bits()`: a one bit, then zero bits to the next byte boundary.
    pub fn trailing_bits(&mut self) {
        self.bit(true);
        self.byte_alignment();
    }

    pub fn finish(self) -> Written {
        assert!(
            self.bits.is_multiple_of(8),
            "a payload ends at a byte boundary"
        );
        Written {
            data: self.data,
            offsets: self.offsets,
        }
    }
}

/// `leb128()` of `value`, in the fewest bytes.
pub fn leb128(mut value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let b = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(b);
            return out;
        }
        out.push(b | 0x80);
    }
}

/// `n` bits of `data` from bit offset `at` (a reader for tests of the offsets).
pub fn read_bits(data: &[u8], at: usize, n: usize) -> u64 {
    (at..at + n).fold(0u64, |v, i| {
        v << 1 | u64::from(data[i / 8] >> (7 - i % 8) & 1)
    })
}

/// The bits needed to write `v` (at least 1).
pub fn bit_length(v: u32) -> usize {
    (32 - v.leading_zeros()).max(1) as usize
}
