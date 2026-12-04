//! The OS's own audio codecs (6C plan Decision 9): AudioToolbox on macOS (Task 15,
//! `toolbox.rs`) and Media Foundation's AAC on Windows 11 (Task 16, `mf.rs`). Each backend is
//! target-gated; `unsafe` lives only in these files, each block with a `// SAFETY:` comment.

#[cfg(windows)]
pub(crate) mod mf;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub(crate) mod toolbox;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod toolbox_sys;
#[cfg(target_os = "macos")]
mod toolbox_thread;
