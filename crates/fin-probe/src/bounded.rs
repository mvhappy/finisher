//! The probe's handle, ended at the length captured with its metadata (#469): a file that grows
//! after the capture reads as it was (its size and fingerprint describe those bytes), so the
//! sniff, the parsers and an audio scan never see what was appended.

use std::io::{self, Read, Seek, SeekFrom};

/// `r` read and sought as if it ended at `len`.
pub(crate) struct Bounded<'a, R> {
    r: &'a mut R,
    len: u64,
    pos: u64,
}

impl<'a, R: Seek> Bounded<'a, R> {
    /// `r` from its start, ended at `len`.
    pub(crate) fn new(r: &'a mut R, len: u64) -> io::Result<Self> {
        r.seek(SeekFrom::Start(0))?;
        Ok(Bounded { r, len, pos: 0 })
    }
}

impl<R> Bounded<'_, R> {
    /// The captured length.
    pub(crate) fn len(&self) -> u64 {
        self.len
    }
}

impl<R: Read> Read for Bounded<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = usize::try_from(self.len.saturating_sub(self.pos)).unwrap_or(usize::MAX);
        let want = buf.len().min(left);
        // Nothing to read: the handle is not asked (some refuse an empty read).
        if want == 0 {
            return Ok(0);
        }
        let n = self.r.read(&mut buf[..want])?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl<R: Seek> Seek for Bounded<'_, R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(d) => self.len.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        }
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before the start"))?;
        self.pos = self.r.seek(SeekFrom::Start(target))?;
        Ok(self.pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bounded handle ends at the captured length: reads clamp there, seeks resolve against
    /// it (from the end, from the current position, past it and back), and a seek before the
    /// start or past `u64::MAX` is refused.
    #[test]
    fn bounded_ends_at_the_captured_length() {
        let mut raw = io::Cursor::new((0u8..20).collect::<Vec<u8>>());
        let mut b = Bounded::new(&mut raw, 10).unwrap();
        assert_eq!(b.len(), 10);
        let mut buf = [0u8; 8];
        assert_eq!(b.read(&mut buf).unwrap(), 8);
        assert_eq!(b.read(&mut buf).unwrap(), 2);
        assert_eq!(&buf[..2], &[8, 9]);
        assert_eq!(b.read(&mut buf).unwrap(), 0);
        assert_eq!(b.seek(SeekFrom::End(-3)).unwrap(), 7);
        let mut all = Vec::new();
        b.read_to_end(&mut all).unwrap();
        assert_eq!(all, [7, 8, 9]);
        assert_eq!(b.seek(SeekFrom::Start(15)).unwrap(), 15);
        assert_eq!(b.read(&mut buf).unwrap(), 0);
        assert_eq!(b.seek(SeekFrom::Current(-10)).unwrap(), 5);
        assert_eq!(b.read(&mut buf[..1]).unwrap(), 1);
        assert_eq!(buf[0], 5);
        assert!(b.seek(SeekFrom::End(-11)).is_err());
        assert!(b.seek(SeekFrom::Current(-7)).is_err());
        b.seek(SeekFrom::Start(u64::MAX)).unwrap();
        assert!(b.seek(SeekFrom::Current(1)).is_err());
    }

    /// A length of 0 reads nothing, whatever the handle holds.
    #[test]
    fn bounded_at_zero_reads_nothing() {
        let mut raw = io::Cursor::new(b"\x89PNG\r\n\x1a\n".to_vec());
        let mut b = Bounded::new(&mut raw, 0).unwrap();
        let mut all = Vec::new();
        assert_eq!(b.read_to_end(&mut all).unwrap(), 0);
    }

    /// At or past the captured length nothing is asked of the handle: a reader that refuses an
    /// empty read (codex-o review of #469) still reads to its end.
    #[test]
    fn bounded_never_asks_the_handle_for_nothing() {
        struct NoEmpty(io::Cursor<Vec<u8>>);
        impl Read for NoEmpty {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                if buf.is_empty() {
                    return Err(io::Error::other("an empty read"));
                }
                self.0.read(buf)
            }
        }
        impl Seek for NoEmpty {
            fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
                self.0.seek(to)
            }
        }
        let mut raw = NoEmpty(io::Cursor::new(b"<svg/>".to_vec()));
        let mut b = Bounded::new(&mut raw, 6).unwrap();
        let mut all = Vec::new();
        assert_eq!(b.read_to_end(&mut all).unwrap(), 6);
        assert_eq!(b.read(&mut [0u8; 4]).unwrap(), 0);
    }

    /// The probe's handles are `Send + Sync` (`probe_reader`'s bound), so the bounded one is.
    #[test]
    fn bounded_is_send_and_sync() {
        fn check<T: Read + Seek + Send + Sync>() {}
        check::<Bounded<'static, io::Cursor<Vec<u8>>>>();
    }
}
