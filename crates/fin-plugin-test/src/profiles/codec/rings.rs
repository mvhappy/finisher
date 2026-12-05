//! `fin-shm`'s ring rules as the codec helper must keep them (spec §3.4; media §13.5), audited
//! from the host's side of the job directory after every check. The client refuses what it
//! reads that breaks them (`SHM_REFUSED`); the audit also sees what it never read:
//! - **no write outside the ring**: each ring file keeps its size, its one link and its
//!   header, and `out/` holds nothing but the two rings;
//! - **nothing past a slot**: every finished slot's length is within the slot size;
//! - **no read past the published head**: the reply answers the request published in the
//!   request ring, never one after it;
//! - **slots released in order**: a reply slot's sequence only grows.
//!
//! Each breach is a `ring` finding, `SHM_REFUSED {reason}` as the host refuses it.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use fin_plugin_api::protocol::codec::{
    REPLY_SLOT, REPLY_SLOTS, REQUEST_SLOT, ReplyHeader, RequestHeader, decode_message,
    reply_ring_name, request_ring_name,
};
use fin_shm::{HEADER_BYTES, RingSpec, encode_header};
use serde_json::json;

use super::finding;
use crate::Finding;

/// One ring as the audit reads it.
struct Ring {
    name: &'static str,
    path: PathBuf,
    spec: RingSpec,
}

/// A slot as read: `(seq, len, payload)` when finished and within its slot.
type Slot = Option<(u64, Vec<u8>)>;

/// The audit of one helper's rings.
pub(super) struct Audit {
    out: PathBuf,
    files: [String; 2],
    request: Ring,
    reply: Ring,
    last_seq: [u64; REPLY_SLOTS as usize],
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

impl Audit {
    pub(super) fn new(root: &Path, id: &str, slot_bytes: u64) -> Audit {
        let path = |name: &str| name.split('/').fold(root.to_path_buf(), |p, s| p.join(s));
        let spec = |slots| RingSpec { slot_bytes, slots };
        let (req, rep) = (request_ring_name(id), reply_ring_name(id));
        let file = |n: &str| n.rsplit('/').next().unwrap_or_default().to_owned();
        Audit {
            out: root.join("out"),
            files: [file(&req), file(&rep)],
            request: Ring {
                name: "request",
                path: path(&req),
                spec: spec(fin_plugin_api::protocol::codec::REQUEST_SLOTS),
            },
            reply: Ring {
                name: "reply",
                path: path(&rep),
                spec: spec(REPLY_SLOTS),
            },
            last_seq: [0; REPLY_SLOTS as usize],
        }
    }

    /// The breaches since the last check.
    pub(super) fn check(&mut self) -> Vec<Finding> {
        let mut out = Vec::new();
        self.outside(&mut out);
        // The reply first: whatever it answers was published before the request is read.
        let reply = read_ring(&self.reply, &mut out);
        let request = read_ring(&self.request, &mut out);
        let (Some(request), Some(reply)) = (request, reply) else {
            return out;
        };
        for (i, slot) in reply.iter().enumerate() {
            let seq = slot.as_ref().map_or(0, |s| s.0);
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
        let asked = request[REQUEST_SLOT as usize].as_ref().and_then(|(_, p)| {
            decode_message::<RequestHeader>(p)
                .ok()
                .map(|h| (h.0.epoch, h.0.id))
        });
        let answered = reply[REPLY_SLOT as usize].as_ref().and_then(|(_, p)| {
            decode_message::<ReplyHeader>(p)
                .ok()
                .map(|h| (h.0.epoch, h.0.id))
        });
        if let (Some((e1, asked)), Some((e2, answered))) = (asked, answered)
            && e1 == e2
            && answered > asked
        {
            out.push(breach(
                "protocol",
                format!(
                    "a reply to request {answered}, past the published request {asked}: no read past the published head"
                ),
            ));
        }
        out
    }

    /// `out/` holds the two rings and nothing else.
    fn outside(&self, out: &mut Vec<Finding>) {
        let Ok(entries) = std::fs::read_dir(&self.out) else {
            out.push(breach("outside", "the job's out/ is gone".into()));
            return;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !self.files.contains(&name) {
                out.push(breach(
                    "outside",
                    format!("out/{name} is not a ring: a write outside the rings"),
                ));
            }
        }
    }
}

/// Every slot of `ring`, or `None` (with its breach) when the file itself breaks a rule.
fn read_ring(ring: &Ring, out: &mut Vec<Finding>) -> Option<Vec<Slot>> {
    let fail =
        |reason: &str, what: String| breach(reason, format!("the {} ring {what}", ring.name));
    let Some(layout) = ring.spec.layout().ok() else {
        out.push(fail("overCap", "has no layout".into()));
        return None;
    };
    let meta = match std::fs::symlink_metadata(&ring.path) {
        Ok(m) => m,
        Err(_) => {
            out.push(fail("changed", "is gone".into()));
            return None;
        }
    };
    if !meta.file_type().is_file() {
        out.push(fail("changed", "is no longer a regular file".into()));
        return None;
    }
    if meta.len() != layout.file_bytes {
        let what = format!(
            "is {} bytes, not its {}: a write outside the ring",
            meta.len(),
            layout.file_bytes
        );
        out.push(fail("changed", what));
        return None;
    }
    if links(&meta) != 1 {
        out.push(fail("hardLinked", format!("has {} links", links(&meta))));
        return None;
    }
    let mut file = File::open(&ring.path).ok()?;
    let mut head = vec![0u8; layout.data_offset as usize];
    file.read_exact(&mut head).ok()?;
    let header = &head[..HEADER_BYTES as usize];
    if header.iter().any(|b| *b != 0) && header != encode_header(&ring.spec) {
        out.push(fail("header", "header was rewritten".into()));
        return None;
    }
    let mut slots = Vec::new();
    for i in 0..ring.spec.slots {
        let at = layout.seq_offset(i) as usize;
        let word = |o: usize| u64::from_le_bytes(head[o..o + 8].try_into().unwrap_or([0; 8]));
        let (seq, len) = (word(at), word(at + 8));
        if seq == 0 || seq & 1 == 1 {
            slots.push(None);
            continue;
        }
        if len > ring.spec.slot_bytes {
            let what = format!(
                "slot {i} says it holds {len} bytes, past its slot of {}",
                ring.spec.slot_bytes
            );
            out.push(fail("protocol", what));
            slots.push(None);
            continue;
        }
        let mut payload = vec![0u8; len as usize];
        let read = file
            .seek(SeekFrom::Start(layout.slot_offset(i)))
            .and_then(|_| file.read_exact(&mut payload));
        slots.push(read.ok().map(|_| (seq, payload)));
    }
    Some(slots)
}

#[cfg(unix)]
fn links(meta: &std::fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::nlink(meta)
}

#[cfg(not(unix))]
fn links(_meta: &std::fs::Metadata) -> u64 {
    1
}
