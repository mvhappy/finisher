//! `fin-shm`'s ring rules as the codec helper must keep them (spec §3.4; media §13.5), audited
//! from the host's side of the job directory after every check (and once more after the helper
//! exits). The client refuses what it reads that breaks them (`SHM_REFUSED`); the audit also
//! sees what it never read:
//! - **no write outside the ring**: each ring file keeps its size, its one link and its
//!   header (once written, never zeroed), and `out/` holds nothing but the two rings;
//! - **nothing past a slot**: every finished slot's length is within the slot size;
//! - **no read past the published head**: a reply answers a request the request ring
//!   published, of an epoch a client of these rings had, never one after it;
//! - **slots released in order**: a reply slot's sequence only grows.
//!
//! Slots are read as `fin-shm` reads them (`RingReader::open_untrusted`, a sequence lock per
//! slot): one being written is read again, and one still busy after that is left for the
//! next audit, never taken for empty. Each breach, and each failure to read a ring, is a `ring`
//! finding, `SHM_REFUSED {reason}` as the host refuses it.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

use fin_core::CoreError;
use fin_plugin_api::protocol::codec::{
    REPLY_SLOT, REPLY_SLOTS, REQUEST_SLOT, REQUEST_SLOTS, ReplyHeader, RequestHeader,
    decode_message, reply_ring_name, request_ring_name,
};
use fin_shm::{HEADER_BYTES, RingReader, RingSpec, SLOT_ENTRY_BYTES, SlotState};
use serde_json::{Value, json};

use super::finding;
use crate::Finding;

/// Reads of a busy slot before it is left for the next audit.
const BUSY_READS: u32 = 50;

/// One ring as the audit reads it.
struct Ring {
    name: &'static str,
    path: PathBuf,
    spec: RingSpec,
    /// Its header has been written: it is never zero again.
    written: bool,
}

/// A slot as read.
enum Slot {
    Empty,
    Ready(u64, Vec<u8>),
    /// Still being written after [`BUSY_READS`] reads.
    Busy,
}

/// The audit of one helper's rings.
pub(super) struct Audit {
    out: PathBuf,
    files: [String; 2],
    request: Ring,
    reply: Ring,
    last_seq: [u64; REPLY_SLOTS as usize],
    /// The epoch of every request the request ring has published, as far as seen.
    epochs: BTreeSet<u64>,
}

fn breach(reason: &str, message: String) -> Finding {
    finding(
        "ring",
        "SHM_REFUSED",
        None,
        message,
        json!({ "reason": reason }),
    )
}

fn header_of<H: serde::de::DeserializeOwned>(slot: &Slot) -> Option<H> {
    match slot {
        Slot::Ready(_, p) => decode_message::<H>(p).ok().map(|h| h.0),
        _ => None,
    }
}

impl Audit {
    pub(super) fn new(root: &Path, id: &str, slot_bytes: u64) -> Audit {
        let path = |name: &str| name.split('/').fold(root.to_path_buf(), |p, s| p.join(s));
        let ring = |name: &'static str, file: &str, slots| Ring {
            name,
            path: path(file),
            spec: RingSpec { slot_bytes, slots },
            written: false,
        };
        let (req, rep) = (request_ring_name(id), reply_ring_name(id));
        let file = |n: &str| n.rsplit('/').next().unwrap_or_default().to_owned();
        Audit {
            out: root.join("out"),
            files: [file(&req), file(&rep)],
            request: ring("request", &req, REQUEST_SLOTS),
            reply: ring("reply", &rep, REPLY_SLOTS),
            last_seq: [0; REPLY_SLOTS as usize],
            epochs: BTreeSet::new(),
        }
    }

    /// Notes the request the client just published (its epoch): called after every request.
    pub(super) fn note(&mut self) {
        let mut ignored = Vec::new();
        if let Some(slots) = read_ring(&mut self.request, &mut ignored)
            && let Some(h) = slots.first().and_then(header_of::<RequestHeader>)
        {
            self.epochs.insert(h.epoch);
        }
    }

    /// The breaches since the last check.
    pub(super) fn check(&mut self) -> Vec<Finding> {
        let mut out = Vec::new();
        self.outside(&mut out);
        // The reply first: whatever it answers was published before the request is read.
        let reply = read_ring(&mut self.reply, &mut out);
        let request = read_ring(&mut self.request, &mut out);
        let (Some(request), Some(reply)) = (request, reply) else {
            return out;
        };
        for (i, slot) in reply.iter().enumerate() {
            let seq = match slot {
                Slot::Busy => continue,
                Slot::Empty => 0,
                Slot::Ready(seq, _) => *seq,
            };
            if seq < self.last_seq[i] {
                out.push(breach(
                    "protocol",
                    format!(
                        "reply slot {i}'s sequence went back from {} to {seq}: slots are released in order",
                        self.last_seq[i]
                    ),
                ));
            }
            self.last_seq[i] = self.last_seq[i].max(seq);
        }
        let asked = &request[REQUEST_SLOT as usize];
        if let Some(h) = header_of::<RequestHeader>(asked) {
            self.epochs.insert(h.epoch);
        }
        let Some(answered) = header_of::<ReplyHeader>(&reply[REPLY_SLOT as usize]) else {
            return out;
        };
        let what = match (asked, header_of::<RequestHeader>(asked)) {
            (Slot::Empty, _) => Some("no request was published".to_owned()),
            (_, Some(a)) if a.epoch == answered.epoch && answered.id > a.id => Some(format!(
                "the published request is {}: no read past the published head",
                a.id
            )),
            _ if !self.epochs.contains(&answered.epoch) => {
                Some("no client of these rings had its epoch".to_owned())
            }
            _ => None,
        };
        if let Some(what) = what {
            out.push(breach(
                "protocol",
                format!(
                    "a reply to request {} of epoch {}, but {what}",
                    answered.id, answered.epoch
                ),
            ));
        }
        out
    }

    /// `out/` holds the two rings and nothing else.
    fn outside(&self, out: &mut Vec<Finding>) {
        let entries = match std::fs::read_dir(&self.out) {
            Ok(e) => e,
            Err(e) => {
                out.push(breach("io", format!("the job's out/ does not read: {e}")));
                return;
            }
        };
        for e in entries {
            match e {
                Ok(e) => {
                    let name = e.file_name().to_string_lossy().into_owned();
                    if !self.files.contains(&name) {
                        out.push(breach(
                            "outside",
                            format!("out/{name} is not a ring: a write outside the rings"),
                        ));
                    }
                }
                Err(e) => out.push(breach("io", format!("the job's out/ does not list: {e}"))),
            }
        }
    }
}

/// `fin-shm`'s refusal as a finding: its reason, its message.
fn refused(ring: &Ring, e: &CoreError) -> Finding {
    let reason = e
        .details
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("io");
    breach(reason, format!("the {} ring: {}", ring.name, e.message))
}

/// Every slot of `ring`, or `None` (with its finding) when the file breaks a rule or does not
/// read. The file is opened once, with `fin-shm`'s checks (no link in its path, one link, a
/// regular file within the ring's size) and its exact size. A ring whose header is still zero
/// has not been written: its slot table, read through the same handle, must be zero too,
/// unless the writer wrote the header meanwhile (it is read again before that is a breach).
fn read_ring(ring: &mut Ring, out: &mut Vec<Finding>) -> Option<Vec<Slot>> {
    let fail =
        |reason: &str, what: String| breach(reason, format!("the {} ring {what}", ring.name));
    let Ok(layout) = ring.spec.layout() else {
        out.push(fail("overCap", "has no layout".into()));
        return None;
    };
    let file = match fin_shm::checked_open(&ring.path, layout.file_bytes) {
        Ok(f) => f,
        Err(e) => {
            out.push(refused(ring, &e));
            return None;
        }
    };
    match file.metadata() {
        Ok(m) if m.len() == layout.file_bytes => {}
        Ok(m) => {
            let what = format!(
                "is {} bytes, not its {}: a write outside the ring",
                m.len(),
                layout.file_bytes
            );
            out.push(fail("sizeMismatch", what));
            return None;
        }
        Err(e) => {
            out.push(fail("io", format!("does not read: {e}")));
            return None;
        }
    }
    let zero = |at: u64, len: usize, out: &mut Vec<Finding>| -> Option<bool> {
        let mut bytes = vec![0u8; len];
        match read_at(&file, at, &mut bytes) {
            Ok(()) => Some(bytes.iter().all(|b| *b == 0)),
            Err(e) => {
                out.push(fail("io", format!("does not read: {e}")));
                None
            }
        }
    };
    let header = HEADER_BYTES as usize;
    if zero(0, header, out)? {
        if ring.written {
            out.push(fail(
                "header",
                "header was zeroed after it was written".into(),
            ));
            return None;
        }
        let table = SLOT_ENTRY_BYTES as usize * ring.spec.slots as usize;
        if zero(layout.seq_offset(0), table, out)? {
            return Some((0..ring.spec.slots).map(|_| Slot::Empty).collect());
        }
        if zero(0, header, out)? {
            out.push(fail("header", "has slots written under no header".into()));
            return None;
        }
        // The writer opened the ring between the two reads: read it as written.
    }
    ring.written = true;
    let mut reader = match RingReader::open_untrusted(&ring.path, layout.file_bytes) {
        Ok(r) => r,
        Err(e) => {
            out.push(refused(ring, &e));
            return None;
        }
    };
    if reader.spec() != ring.spec {
        out.push(fail(
            "header",
            "header was rewritten to another ring".into(),
        ));
        return None;
    }
    let mut slots = Vec::new();
    for i in 0..ring.spec.slots {
        slots.push(match read_slot(&mut reader, i) {
            Ok(s) => s,
            Err(e) => {
                out.push(refused(ring, &e));
                return None;
            }
        });
    }
    Some(slots)
}

/// A slot as `fin-shm` reads it, read again while it is being written.
fn read_slot(reader: &mut RingReader, i: u32) -> Result<Slot, CoreError> {
    let mut buf = Vec::new();
    for _ in 0..BUSY_READS {
        match reader.read_slot(i, &mut buf)? {
            SlotState::Empty => return Ok(Slot::Empty),
            SlotState::Ready { seq, .. } => return Ok(Slot::Ready(seq, std::mem::take(&mut buf))),
            // wall-clock: a writer mid-slot (the liveness counter) is done within microseconds.
            SlotState::Busy => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    Ok(Slot::Busy)
}

/// `buf.len()` bytes of `file` at `at`, through the one handle (`&File` reads and seeks).
fn read_at(mut file: &File, at: u64, buf: &mut [u8]) -> std::io::Result<()> {
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(buf)
}
