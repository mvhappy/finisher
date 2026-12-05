//! The stdout reader: decodes the envelope's worker side into events, each stamped when the
//! `read` that returned the bytes completing it returned (the newline, the EOF or error, or the
//! bytes that took a line over [`MAX_LINE`]). Lines completed by one read share its stamp; nothing
//! (decoding, sending) happens between a read returning and its stamp. Its busy flag is cleared
//! on entry to each `read` and set when the read returns, before the stamp: once it is seen
//! clear, everything from earlier reads is queued.
//!
//! A final line without its newline is completed by the read that ended the stream: it and the
//! EOF share that read's stamp, and nothing is read after it. A line over [`MAX_LINE`] is a bad
//! line stamped by the read that took it over, and the reader stops there: an endless line
//! cannot keep it busy.

use std::io::{self, BufRead, BufReader, Read};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Instant;

use fin_jobs::WorkerMsg;
use fin_jobs::codec::{self, Decoded, Line, MAX_LINE};
use fin_jobs::plugin_wire::{self, PLUGIN_PROTOCOL_MINOR};

use super::Event;
use super::link::Stamped;

/// Lines of stderr kept per process.
const STDERR_LINES: usize = 1000;

/// A `Read` that stamps every read and keeps the reader's busy flag.
struct Stamping<R, C> {
    inner: R,
    busy: Arc<AtomicBool>,
    clock: C,
    /// When the last read returned.
    stamp: Option<Instant>,
    /// A read returned the end of the stream (0 bytes, or an error other than `Interrupted`).
    ended: bool,
}

impl<R: Read, C: FnMut() -> Instant> Read for Stamping<R, C> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.busy.store(false, Ordering::SeqCst);
        let n = self.inner.read(buf);
        self.busy.store(true, Ordering::SeqCst);
        self.stamp = Some((self.clock)());
        self.ended |= match &n {
            Ok(k) => *k == 0,
            Err(e) => e.kind() != io::ErrorKind::Interrupted,
        };
        n
    }
}

/// One line into `buf` (cleared first), as [`codec::read_line`] reads it, except that a line
/// over `max` bytes is reported at the read that took it over (`len`: its bytes so far), with
/// nothing more read.
fn read_line_capped(r: &mut impl BufRead, buf: &mut Vec<u8>, max: usize) -> io::Result<Line> {
    buf.clear();
    loop {
        let chunk = match r.fill_buf() {
            Ok(c) => c,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if chunk.is_empty() {
            return Ok(if buf.is_empty() {
                Line::Eof
            } else {
                Line::Line
            });
        }
        let (take, done) = match chunk.iter().position(|&b| b == b'\n') {
            Some(i) => (i, true),
            None => (chunk.len(), false),
        };
        let len = buf.len() + take;
        if len > max {
            return Ok(Line::TooLong { len });
        }
        buf.extend_from_slice(&chunk[..take]);
        r.consume(if done { take + 1 } else { take });
        if done {
            return Ok(Line::Line);
        }
    }
}

/// Decodes `stdout` into stamped events until EOF or a bad line (the last one sent).
pub(crate) fn read_worker(
    stdout: impl Read,
    tx: &mpsc::Sender<Stamped>,
    busy: Arc<AtomicBool>,
    clock: impl FnMut() -> Instant,
) {
    let mut r = BufReader::new(Stamping {
        inner: stdout,
        busy,
        clock,
        stamp: None,
        ended: false,
    });
    let mut buf = Vec::new();
    let mut seq = 1;
    // Decided by `hello`: a newer plugin protocol minor's unknown types are dropped (the job
    // host's rule for the `plugin` family).
    let mut lenient = false;
    loop {
        let line = read_line_capped(&mut r, &mut buf, MAX_LINE);
        // Every line ends in a read (it reads until a newline, the cap or the end).
        let at = r.get_ref().stamp.expect("a line ends in a read");
        let event = match line {
            Ok(Line::Line) => match codec::decode_worker(&buf, seq, lenient) {
                Ok(Decoded::Msg(m)) => {
                    if let WorkerMsg::Hello(h) = &m {
                        lenient = h
                            .plugin
                            .as_ref()
                            .and_then(|p| plugin_wire::parse_protocol(&p.protocol))
                            .is_some_and(|(_, minor)| minor > PLUGIN_PROTOCOL_MINOR);
                    }
                    Event::Msg(m)
                }
                Ok(Decoded::Unknown { t, .. }) => Event::Unknown(t),
                Err(e) => Event::Bad(e.to_string()),
            },
            Ok(Line::TooLong { len }) => {
                Event::Bad(format!("a line over 1 MiB ({len} bytes with no newline)"))
            }
            Ok(Line::Eof) | Err(_) => Event::Eof,
        };
        seq += 1;
        let last = matches!(event, Event::Eof | Event::Bad(_));
        if tx.send((event, at)).is_err() || last {
            return;
        }
        if r.get_ref().ended {
            // The read that completed this line ended the stream: the EOF shares its stamp.
            let _ = tx.send((Event::Eof, at));
            return;
        }
    }
}

pub(crate) fn read_stderr(stderr: impl Read, lines: &Mutex<Vec<String>>) {
    let mut r = BufReader::new(stderr);
    let mut buf = Vec::new();
    while let Ok(Line::Line | Line::TooLong { .. }) = codec::read_line(&mut r, &mut buf, 64 * 1024)
    {
        let line = String::from_utf8_lossy(&buf).into_owned();
        if let Ok(mut l) = lines.lock()
            && l.len() < STDERR_LINES
        {
            l.push(line);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;
    use std::rc::Rc;
    use std::time::Duration;

    use super::*;

    fn alive(seq: u64) -> Vec<u8> {
        fin_jobs::codec::encode(seq, &WorkerMsg::Alive {}).unwrap()
    }

    /// A `Read` returning scripted chunks, then EOF. On entry to each read it checks the busy
    /// flag is clear and takes what the reader has queued so far (as the host would).
    struct Chunks {
        chunks: VecDeque<Vec<u8>>,
        busy: Arc<AtomicBool>,
        rx: mpsc::Receiver<Stamped>,
        /// What was queued before each read, by read.
        seen: Rc<RefCell<Vec<Vec<Stamped>>>>,
    }

    impl Read for Chunks {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            assert!(
                !self.busy.load(Ordering::SeqCst),
                "the flag is clear inside read"
            );
            self.seen.borrow_mut().push(self.rx.try_iter().collect());
            let Some(c) = self.chunks.pop_front() else {
                return Ok(0);
            };
            buf[..c.len()].copy_from_slice(&c);
            Ok(c.len())
        }
    }

    /// Read 1 returns two whole lines; read 2 a line's head; read 3 its tail and the head of
    /// another; read 4 that one's tail; read 5 the EOF. The clock advances a second per call,
    /// so a stamp taken anywhere but right after its read (after decoding, per line) would
    /// differ; and each read finds everything from the earlier reads already queued.
    #[test]
    fn lines_from_one_read_share_its_stamp_and_decoding_does_not_move_it() {
        let a = alive(1);
        let b = alive(2);
        let c = alive(3);
        let d = alive(4);
        let mut first = a.clone();
        first.extend(&b);
        let (c_head, c_tail) = c.split_at(5);
        let (d_head, d_tail) = d.split_at(7);
        let mut third = c_tail.to_vec();
        third.extend(d_head);
        let chunks = VecDeque::from([first, c_head.to_vec(), third, d_tail.to_vec()]);
        let base = Instant::now();
        let calls = Rc::new(Cell::new(0u32));
        let counted = Rc::clone(&calls);
        let clock = move || {
            counted.set(counted.get() + 1);
            base + Duration::from_secs(u64::from(counted.get()))
        };
        let busy = Arc::new(AtomicBool::new(true));
        let (tx, rx) = mpsc::channel();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let src = Chunks {
            chunks,
            busy: Arc::clone(&busy),
            rx,
            seen: Rc::clone(&seen),
        };
        read_worker(src, &tx, busy, clock);
        let at = |n: u64| base + Duration::from_secs(n);
        let seen = seen.borrow();
        let alive_at = |s: u64| (Event::Msg(WorkerMsg::Alive {}), at(s));
        assert_eq!(seen.len(), 5, "one entry per read: {seen:?}");
        assert!(seen[0].is_empty());
        // Read 1's two lines, both stamped with read 1.
        assert_eq!(seen[1], vec![alive_at(1), alive_at(1)]);
        assert!(seen[2].is_empty(), "read 2 completed nothing");
        assert_eq!(seen[3], vec![alive_at(3)]);
        assert_eq!(seen[4], vec![alive_at(4)]);
        // One clock read per read: decoding four lines read it no more.
        assert_eq!(calls.get(), 5);
    }

    /// The EOF is stamped by the read that returned it.
    #[test]
    fn the_eof_is_stamped_by_its_read() {
        let base = Instant::now();
        let busy = Arc::new(AtomicBool::new(true));
        let (tx, rx) = mpsc::channel();
        let (_keep_tx, held_rx) = mpsc::channel();
        let src = Chunks {
            chunks: VecDeque::from([alive(1)]),
            busy: Arc::clone(&busy),
            rx: held_rx,
            seen: Rc::default(),
        };
        let mut n = 0;
        read_worker(src, &tx, busy, move || {
            n += 1;
            base + Duration::from_secs(n)
        });
        let got: Vec<Stamped> = rx.try_iter().collect();
        assert_eq!(
            got,
            vec![
                (
                    Event::Msg(WorkerMsg::Alive {}),
                    base + Duration::from_secs(1)
                ),
                (Event::Eof, base + Duration::from_secs(2)),
            ]
        );
    }
}
