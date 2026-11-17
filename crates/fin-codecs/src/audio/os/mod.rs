//! The OS's own audio codecs (6C plan Decision 9): AudioToolbox on macOS (Task 15); Media
//! Foundation on Windows is Task 16's (`mf.rs`). Each backend is target-gated; `unsafe` lives
//! only in these files, each block with a `// SAFETY:` comment.

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub(crate) mod toolbox;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod toolbox_sys;
