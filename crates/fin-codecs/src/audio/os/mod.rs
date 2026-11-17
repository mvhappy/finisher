//! The OS's own audio codecs (6C plan Tasks 15–16): Media Foundation's AAC on Windows 11
//! (`mf.rs`). AudioToolbox (macOS, Task 15) joins here.

#[cfg(windows)]
pub(crate) mod mf;
