//! Test-only helpers (feature `testing`): a WebM/Matroska writer, so the WebM demuxer's tests
//! and the fuzz seeds generate their files, and M4A files laid out as Apple's tools write them
//! (no media files are committed).

pub mod apple;
pub mod webm_writer;
