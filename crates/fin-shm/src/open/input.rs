//! Host inputs streamed into a job's `in/` (plan 8C Task 16, Decision 15) and the bounded
//! whole read of a checked file.

use std::io::{Read, Write};
use std::path::Path;

use fin_core::CoreError;

use super::{Mode, create_new_input, io_refusal, open_checked, os, refusal, to_error};
use crate::checks::{Fail, Reason};

/// The buffer a streamed input is copied through.
const CHUNK: usize = 1 << 20;

/// Writes exactly `len` bytes of `src` as `dir/name` for a worker to read: `name` is a plain
/// name, the file is made new (`O_EXCL`, no segment a link, mode 0600; an entry of that name,
/// a link included, is `SHM_REFUSED {reason: exists}`), filled from `src` and synced. A source
/// that ends before `len` bytes is `truncated`, one that fails `io`; either way the file is
/// removed (through the still-open handle on Windows, by a no-follow walk on Unix), so nothing
/// is left. Bytes of `src` past `len` are not read.
pub fn write_input_from(
    dir: &Path,
    name: &str,
    len: u64,
    src: &mut impl Read,
) -> Result<(), CoreError> {
    let plain =
        !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', '\0']);
    if !plain {
        return Err(refusal(
            Path::new(name),
            Reason::BadName,
            "an input's name is a plain file name",
        ));
    }
    let path = dir.join(name);
    let mut opened = create_new_input(&path)?;
    let done = fill(&mut opened.file, len, src).map_err(|f| to_error(&path, f));
    let Err(mut e) = done else { return Ok(()) };
    // Through the file's own handle where the system allows it (Windows), else by a no-follow
    // walk: never by a path that a link swapped in meanwhile could redirect.
    if os::discard(opened, &path).is_err() {
        // The caller must not take the input as gone (`leftover`).
        e.message = format!("{}; the partial input may remain", e.message);
        if let Some(d) = e.details.as_object_mut() {
            d.insert("leftover".into(), true.into());
        }
    }
    Err(e)
}

fn fill(file: &mut std::fs::File, len: u64, src: &mut impl Read) -> Result<(), Fail> {
    let mut buf = vec![0u8; CHUNK.min(len.max(1) as usize)];
    let mut at = 0u64;
    while at < len {
        let want = (len - at).min(buf.len() as u64) as usize;
        let n = match src.read(&mut buf[..want]) {
            Ok(0) => {
                return Err(Fail::new(
                    Reason::Truncated,
                    format!("the source ended at {at} of {len} bytes"),
                ));
            }
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Fail::io(e)),
        };
        file.write_all(&buf[..n]).map_err(Fail::io)?;
        at += n as u64;
    }
    crate::sync::sync_file(file).map_err(Fail::io)
}

/// `path` read whole through [`crate::checked_open`] (no link at any segment, a regular file
/// with one link, at most `cap` bytes); a file that changes size while it is read is
/// `truncated` or `changed`.
pub fn read_checked(path: &Path, cap: u64) -> Result<Vec<u8>, CoreError> {
    let opened = open_checked(path, cap, Mode::Read)?;
    let size = opened.facts.size;
    let mut bytes = Vec::with_capacity(size as usize);
    let mut file = opened.file;
    Read::by_ref(&mut file)
        .take(cap.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| io_refusal(path, &e))?;
    if (bytes.len() as u64) < size {
        return Err(refusal(
            path,
            Reason::Truncated,
            "the file shrank while it was read",
        ));
    }
    if bytes.len() as u64 > size {
        return Err(refusal(
            path,
            Reason::Changed,
            "the file grew while it was read",
        ));
    }
    Ok(bytes)
}
