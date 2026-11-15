//! `media.matteEncode` v1 (6D Decision 22; spec §3.3, §11.3; pl §10.3): a matte producer's
//! alpha frames encoded as a luma video, which the host copies into the project's `assets/` and
//! commits as an asset of kind `matte`.
//!
//! - **Input chunks** `in/alpha-NNNNNN.bin` (`NNNNNN` the chunk's index from 0): `gray8`
//!   frames behind a 32-byte header ([`AlphaChunkHeader`]: `FINALPH1`, width, height, the
//!   chunk's first frame and its frame count, 8 reserved zero bytes), row-major and tight. Every
//!   chunk but the last holds exactly [`chunk_frames`] frames (at most [`ALPHA_CHUNK_FRAMES`],
//!   and at most [`ALPHA_CHUNK_MAX_BYTES`] a file), so the names and sizes follow from
//!   `(frames, width, height)` alone ([`MatteEncodeParams::chunk_names`]). The **host** writes
//!   them with `fin-shm::write_input` from a producer's output after the producer exited (spec
//!   §3.4: the host never maps a file a less-trusted process can still write).
//! - **The source's sample table** in `in/table.bin` ([`crate::table_bin`]), written by the
//!   host's `prepare` from the source asset's file. The frame count may not exceed it.
//! - **Output** `out/matte.mp4`: one frame per source frame at the table's times, 8-bit 4:2:0,
//!   luma = alpha in **full range** (`colr` tagged full), chroma 128; AV1 by SVT-AV1 at preset 6,
//!   CRF 12 under `EncodePurpose::Matte` (never a `gpu` encoder).
//! - **Bounds:** each side even and [`MATTE_MIN_SIDE`]…[`MATTE_MAX_SIDE`] (AV1's encoder takes
//!   even sizes of at least 64), and the frames' total at most [`MATTE_MAX_BYTES`]
//!   (`MEDIA_LIMIT {limit: matteBytes}`).
//!
//! `media.testMatteProducer` (test-hooks builds only) writes such chunks of a moving circle into
//! its own `out/`, the producer sub-project 8's plugins replace.

use fin_core::CoreError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::invalid;
use crate::format::VideoCodec;
use crate::info::Size;

/// The chunk header's magic.
pub const ALPHA_MAGIC: [u8; 8] = *b"FINALPH1";
/// The chunk header's size.
pub const ALPHA_HEADER_BYTES: usize = 32;
/// The most frames a chunk holds.
pub const ALPHA_CHUNK_FRAMES: u32 = 64;
/// The largest chunk file.
pub const ALPHA_CHUNK_MAX_BYTES: u64 = 256 << 20;
/// The smallest matte side (SVT-AV1's).
pub const MATTE_MIN_SIDE: u32 = 64;
/// The largest matte side (producers emit `maxSide` frames, pl §10.3).
pub const MATTE_MAX_SIDE: u32 = 4096;
/// The most alpha bytes one encode takes (frames × width × height): staged twice on the host's
/// disk (the producer's copy, then the job's `in/`).
pub const MATTE_MAX_BYTES: u64 = 64 << 30;
/// The source's sample table, in the job's `in/`.
pub const MATTE_TABLE_INPUT: &str = "in/table.bin";
/// The encoded matte, in the job's `out/`.
pub const MATTE_OUTPUT: &str = "out/matte.mp4";
/// SVT-AV1's preset and quality for a matte ("high quality", Decision 22).
pub const MATTE_PRESET: u8 = 6;
pub const MATTE_CRF: u8 = 12;

/// `media.matteEncode` v1: encode the chunks in `in/` against `in/table.bin`. `source` is the
/// asset whose frames the alpha follows; the host's fields (`branch`, `txId`, `producer`, `author`) say
/// where the result is committed and whose chunks `prepare` copies; the worker reads only
/// `frames`, `width` and `height`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatteEncodeParams {
    pub project_id: String,
    /// The source asset (kind `media`, with video).
    pub source: String,
    pub frames: u32,
    pub width: u32,
    pub height: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The transaction the host commits the matte's `asset.add` under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_id: Option<String>,
    /// The finished producer job whose chunks the host staged (`prepare` copies them into `in/`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub producer: Option<String>,
    /// The author of the commit (the caller's, as a `tx.commit`'s).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
}

impl MatteEncodeParams {
    /// The size and total checks (module docs).
    pub fn check(&self) -> Result<(), CoreError> {
        check_shape(self.frames, self.width, self.height)
    }

    pub fn size(&self) -> Size {
        Size::new(self.width, self.height)
    }

    /// The chunks' names under `in/`, in order.
    pub fn chunk_names(&self) -> Vec<String> {
        (0..chunk_count(self.frames, self.size()))
            .map(|i| format!("in/{}", chunk_file(i)))
            .collect()
    }
}

/// What a `media.matteEncode` answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MatteEncodeResult {
    pub frames: u32,
    pub width: u32,
    pub height: u32,
    pub codec: VideoCodec,
    /// The encoder that made it (`svt-av1`).
    pub backend: String,
}

/// `media.testMatteProducer` v1 (test-hooks builds only): a moving circle's alpha as chunks in
/// the job's `out/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TestMatteProducerParams {
    pub frames: u32,
    pub width: u32,
    pub height: u32,
}

impl TestMatteProducerParams {
    pub fn check(&self) -> Result<(), CoreError> {
        check_shape(self.frames, self.width, self.height)
    }

    /// The chunks' names under `out/`, in order.
    pub fn chunk_names(&self) -> Vec<String> {
        let size = Size::new(self.width, self.height);
        (0..chunk_count(self.frames, size))
            .map(|i| format!("out/{}", chunk_file(i)))
            .collect()
    }
}

/// What the test producer answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TestMatteProducerResult {
    pub frames: u32,
    pub chunks: u32,
    pub width: u32,
    pub height: u32,
}

fn check_shape(frames: u32, width: u32, height: u32) -> Result<(), CoreError> {
    if frames == 0 {
        return Err(invalid("frames", "at least one frame".into()));
    }
    let side = MATTE_MIN_SIDE..=MATTE_MAX_SIDE;
    for (field, v) in [("width", width), ("height", height)] {
        if !side.contains(&v) || !v.is_multiple_of(2) {
            return Err(invalid(
                field,
                format!("an even size from {MATTE_MIN_SIDE} to {MATTE_MAX_SIDE}, not {v}"),
            ));
        }
    }
    let total = u64::from(frames) * u64::from(width) * u64::from(height);
    if total > MATTE_MAX_BYTES {
        return Err(CoreError::new(
            "MEDIA_LIMIT",
            format!("{frames} alpha frames of {width}×{height} pass the matte limit"),
        )
        .with_details(json!({ "limit": "matteBytes", "bytes": total, "max": MATTE_MAX_BYTES }))
        .with_fix("produce the matte at a smaller size (maxSide)"));
    }
    Ok(())
}

/// The frames every chunk but the last holds for frames of `size`.
pub fn chunk_frames(size: Size) -> u32 {
    let frame = u64::from(size.width) * u64::from(size.height);
    let fit = (ALPHA_CHUNK_MAX_BYTES - ALPHA_HEADER_BYTES as u64) / frame.max(1);
    (fit.min(u64::from(ALPHA_CHUNK_FRAMES)) as u32).max(1)
}

/// How many chunks `frames` frames of `size` take.
pub fn chunk_count(frames: u32, size: Size) -> u32 {
    frames.div_ceil(chunk_frames(size))
}

/// Chunk `i`'s file name (`alpha-NNNNNN.bin`).
pub fn chunk_file(i: u32) -> String {
    format!("alpha-{i:06}.bin")
}

/// Chunk `i`'s header in a set of `frames` frames of `size`.
pub fn chunk_header(i: u32, frames: u32, size: Size) -> AlphaChunkHeader {
    let per = chunk_frames(size);
    let first = i * per;
    AlphaChunkHeader {
        width: size.width,
        height: size.height,
        first,
        count: per.min(frames.saturating_sub(first)),
    }
}

/// A chunk's header (module docs). Little-endian.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlphaChunkHeader {
    pub width: u32,
    pub height: u32,
    /// The index of the chunk's first frame.
    pub first: u32,
    pub count: u32,
}

impl AlphaChunkHeader {
    pub fn encode(&self) -> [u8; ALPHA_HEADER_BYTES] {
        let mut out = [0u8; ALPHA_HEADER_BYTES];
        out[..8].copy_from_slice(&ALPHA_MAGIC);
        for (at, v) in [self.width, self.height, self.first, self.count]
            .into_iter()
            .enumerate()
        {
            out[8 + 4 * at..12 + 4 * at].copy_from_slice(&v.to_le_bytes());
        }
        out
    }

    /// The header `bytes` start with; `None` for a wrong magic, nonzero reserved bytes or
    /// fewer than [`ALPHA_HEADER_BYTES`].
    pub fn decode(bytes: &[u8]) -> Option<AlphaChunkHeader> {
        let h = bytes.get(..ALPHA_HEADER_BYTES)?;
        if h[..8] != ALPHA_MAGIC || h[24..].iter().any(|&b| b != 0) {
            return None;
        }
        let word = |at: usize| u32::from_le_bytes([h[at], h[at + 1], h[at + 2], h[at + 3]]);
        Some(AlphaChunkHeader {
            width: word(8),
            height: word(12),
            first: word(16),
            count: word(20),
        })
    }

    /// The chunk file's exact size.
    pub fn file_bytes(&self) -> u64 {
        ALPHA_HEADER_BYTES as u64
            + u64::from(self.count) * u64::from(self.width) * u64::from(self.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(frames: u32, width: u32, height: u32) -> MatteEncodeParams {
        MatteEncodeParams {
            project_id: "p".into(),
            source: "a1".into(),
            frames,
            width,
            height,
            branch: None,
            tx_id: None,
            producer: None,
            author: None,
        }
    }

    #[test]
    fn chunks_follow_from_the_shape() {
        let small = Size::new(160, 96);
        assert_eq!(chunk_frames(small), 64);
        assert_eq!(chunk_count(130, small), 3);
        assert_eq!(
            params(130, 160, 96).chunk_names(),
            [
                "in/alpha-000000.bin",
                "in/alpha-000001.bin",
                "in/alpha-000002.bin"
            ]
        );
        let last = chunk_header(2, 130, small);
        assert_eq!((last.first, last.count), (128, 2));
        // 4096² frames are 16 MiB: 15 fit a 256 MiB chunk with its header.
        let big = Size::new(4096, 4096);
        assert_eq!(chunk_frames(big), 15);
        assert!(chunk_header(0, 15, big).file_bytes() <= ALPHA_CHUNK_MAX_BYTES);
    }

    #[test]
    fn header_round_trips_and_refuses_garbage() {
        let h = AlphaChunkHeader {
            width: 160,
            height: 96,
            first: 64,
            count: 3,
        };
        assert_eq!(AlphaChunkHeader::decode(&h.encode()), Some(h));
        let mut bad = h.encode();
        bad[0] = b'X';
        assert_eq!(AlphaChunkHeader::decode(&bad), None);
        let mut reserved = h.encode();
        reserved[31] = 1;
        assert_eq!(AlphaChunkHeader::decode(&reserved), None);
        assert_eq!(AlphaChunkHeader::decode(&h.encode()[..31]), None);
    }

    /// A bounded total: past `MATTE_MAX_BYTES` is `MEDIA_LIMIT {limit: matteBytes}`; odd,
    /// small and large sides are params errors.
    #[test]
    fn shape_is_bounded() {
        assert!(params(10, 160, 96).check().is_ok());
        let e = params(u32::MAX, 4096, 4096).check().unwrap_err();
        assert_eq!(
            (e.code.as_str(), e.details["limit"].as_str()),
            ("MEDIA_LIMIT", Some("matteBytes"))
        );
        for (w, h) in [(161, 96), (32, 96), (8192, 96)] {
            assert_eq!(
                params(1, w, h).check().unwrap_err().code,
                "JOB_PARAMS_INVALID"
            );
        }
        assert_eq!(
            params(0, 160, 96).check().unwrap_err().code,
            "JOB_PARAMS_INVALID"
        );
    }
}
