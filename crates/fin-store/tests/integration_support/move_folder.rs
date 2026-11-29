//! [`move_folder`]: a person moving a project folder while a store has it open (#861).

use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

/// `fs::rename(from, to)` as a person moving a folder does it: on Windows, retried while it is
/// refused for a moment. NTFS refuses to rename a folder while any handle below it is open
/// (a file, even one opened with `FILE_SHARE_DELETE`, or a directory being listed), and an
/// open store's beat opens its lease files for a moment every pass, so a move can land in one
/// of those windows (`ERROR_ACCESS_DENIED`). Explorer offers "Try again" for the same reason.
/// Bounded: a handle held for longer than 5 s still fails the move, so a store that kept one
/// open would still be caught. Elsewhere a rename is never refused for an open handle.
pub fn move_folder(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    let (from, to) = (from.as_ref(), to.as_ref());
    let until = Instant::now() + Duration::from_secs(5);
    let mut wait = Duration::from_millis(5);
    loop {
        match std::fs::rename(from, to) {
            Err(e) if cfg!(windows) && busy(&e) && Instant::now() < until => {
                std::thread::sleep(wait);
                wait = (wait * 2).min(Duration::from_millis(100));
            }
            done => return done,
        }
    }
}

/// `ERROR_ACCESS_DENIED` (5) or `ERROR_SHARING_VIOLATION` (32).
fn busy(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(5 | 32))
}
